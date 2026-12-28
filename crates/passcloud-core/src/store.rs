//! A vault where it is kept, and this device's memory of it.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

use crate::{
    Credentials, Error, Files, Folder, Header, Id, ImportReport, Item, Keys, Memory, RecoverySecret, Result, Session,
    Settings, Stamp, VaultFile, Version,
    attachments::{check_room, contents},
    files::MAX_FILE,
};

/// Every write happens under a lock, after reading the latest version, and replaces one file in one step.
///
/// A *mirror* is a second copy, kept where only this device writes. A synced folder can put back older
/// files; whatever the mirror has seen that is newer is put back over them, the older version going into
/// the account's history.
#[derive(Clone)]
pub struct VaultStore {
    files: Arc<dyn Files>,
    mirror: Option<Arc<dyn Files>>,
}

impl VaultStore {
    pub fn new(files: impl Files + 'static) -> Self {
        Self { files: Arc::new(files), mirror: None }
    }

    pub fn folder(path: impl AsRef<Path>) -> Self {
        Self::new(Folder(path.as_ref().to_owned()))
    }

    pub fn mirrored(mut self, mirror: impl Files + 'static) -> Self {
        self.mirror = Some(Arc::new(mirror));
        self
    }

    pub fn location(&self) -> String {
        self.files.location()
    }

    pub fn exists(&self) -> bool {
        matches!(self.files.read("vault.json"), Ok(Some(_)) | Err(_))
    }

    /// There is no vault here, but this device remembers one.
    pub fn remembered(&self) -> bool {
        !self.exists() && self.mirrored_header().is_some()
    }

    fn mirrored_header(&self) -> Option<Header> {
        let text = self.mirror.as_ref()?.read("vault.json").ok()??;
        Header::parse(&text).ok()
    }

    /// The newest `vault.json` this device knows of, or `None` if there is no vault.
    pub fn header(&self) -> Result<Option<Header>> {
        let Some(header) = self.files.read("vault.json")?.map(|text| Header::parse(&text)).transpose()? else {
            return Ok(None);
        };
        Ok(Some(match self.mirrored_header() {
            Some(seen) if seen.supersedes(&header) => seen,
            _ => header,
        }))
    }

    /// Unlocks the vault. Writes only to put back what an older copy had replaced, which
    /// [`Session::take_restored`] tells about.
    pub fn open(&self, keys: Keys) -> Result<Session> {
        let header = self.header()?.ok_or(Error::NoVault)?;
        let mut session = Session::unlock(header, keys)?;
        session.sources = self.places().cloned().collect();
        let held = self.load(self.files.as_ref(), &mut session)?;
        self.heal(&mut session, &held)?;
        Ok(session)
    }

    /// Writes back the vault this device remembers, after it went missing.
    pub fn recover(&self, keys: Keys) -> Result<Session> {
        let header = self.mirrored_header().ok_or(Error::NoVault)?;
        let mut session = Session::unlock(header, keys)?;
        if let Some(mirror) = &self.mirror {
            self.load(mirror.as_ref(), &mut session)?;
        }
        self.create(&mut session)?;
        Ok(session)
    }

    /// The header of the vault [`VaultStore::recover`] would bring back.
    pub fn remembered_header(&self) -> Option<Header> {
        self.mirrored_header()
    }

    /// Stops remembering a vault.
    pub fn forget(&self) -> Result<()> {
        self.mirror.as_ref().map_or(Ok(()), |mirror| mirror.clear())
    }

    /// Removes the vault and the memory of it. There is no way back.
    pub fn discard(&self) -> Result<()> {
        self.forget()?;
        self.files.clear()
    }

    /// Writes a new or restored vault. Never replaces one.
    ///
    /// Account files already there without their header, from a header lost by a sync tool or a restore
    /// that was cut off, are merged in, the newer edit winning. One the vault's key cannot open stops it.
    pub fn create(&self, session: &mut Session) -> Result<()> {
        let _lock = self.files.lock()?;
        if self.exists() {
            return Err(Error::VaultExists);
        }
        for id in self.files.item_ids()? {
            match refresh(self.files.as_ref(), session, &id) {
                Ok(_) => {}
                Err(Error::DamagedItem(_)) => return Err(Error::OrphanedItems),
                Err(e) => return Err(e),
            }
        }
        // Attachments first, so that no saved record refers to one that is not there.
        session.staged.iter().try_for_each(|(path, text)| self.files.write(path, text))?;
        if let Some(mirror) = &self.mirror {
            Self::copy_missing(session, mirror.as_ref(), self.files.as_ref())?;
        }
        session.files().iter().try_for_each(|file| self.write(file))?;
        // Last, so a vault only exists once all of it does.
        self.write(&session.header_file())?;
        session.sources = self.places().cloned().collect();
        session.staged.clear();
        self.remember(session);
        Ok(())
    }

    /// Changes whenever any program writes an account or the header.
    pub fn stamp(&self) -> Stamp {
        self.files.stamp()
    }

    /// Takes in what other programs have written since.
    pub fn reload(&self, session: &mut Session) -> Result<()> {
        self.same_vault(session)?;
        let held = self.load(self.files.as_ref(), session)?;
        self.heal(session, &held)
    }

    /// Saves an edit of the version the session holds. Refused if another program has saved a newer one,
    /// which the session then holds.
    pub fn save(&self, session: &mut Session, item: Item, now_ms: u64) -> Result<()> {
        let _lock = self.lock_for(session)?;
        let id = item.id.clone();
        refresh(self.files.as_ref(), session, &id)?;
        let before = session.items.get(&id).cloned();
        if before.as_ref().is_some_and(|known| known.updated != item.updated) {
            return Err(Error::ChangedElsewhere);
        }
        check_room(session, contents(Some(&item)).into_values().map(|a| (a.id, a.size)))?;
        let file = session.put(item, now_ms)?;
        self.write_or_forget(session, &file, id, before)
    }

    /// Changes settings on top of the latest saved ones, so that no one else's change is undone.
    pub fn save_settings(&self, session: &mut Session, change: impl FnOnce(&mut Settings), now_ms: u64) -> Result<()> {
        let _lock = self.lock_for(session)?;
        let id = Item::settings_id();
        refresh(self.files.as_ref(), session, &id)?;
        let before = session.items.get(&id).cloned();
        let mut settings = session.settings();
        change(&mut settings);
        let file = session.set_settings(settings, now_ms)?;
        self.write_or_forget(session, &file, id, before)
    }

    /// [`Session::remove`], written to disk, and the attachments nothing else refers to with it.
    pub fn remove(&self, session: &mut Session, id: &Id, now_ms: u64) -> Result<()> {
        let mut attached = BTreeSet::new();
        self.change(session, id, |session| {
            attached.extend(contents(session.entry(id)).into_keys());
            session.remove(id, now_ms)
        })?;
        if !attached.is_empty() {
            // The item is gone either way; what is left over is swept up later.
            let _ = self.remove_unused(session, attached);
        }
        Ok(())
    }

    /// Puts an item in the trash, keeping it and its history.
    pub fn trash(&self, session: &mut Session, id: &Id, now_ms: u64) -> Result<()> {
        self.change(session, id, |session| session.trash(id, now_ms))
    }

    /// Takes an item out of the trash.
    pub fn untrash(&self, session: &mut Session, id: &Id, now_ms: u64) -> Result<()> {
        self.change(session, id, |session| session.untrash(id, now_ms))
    }

    /// Changes one item on top of its latest saved version.
    fn change(
        &self,
        session: &mut Session,
        id: &Id,
        change: impl FnOnce(&mut Session) -> Result<VaultFile>,
    ) -> Result<()> {
        let _lock = self.lock_for(session)?;
        refresh(self.files.as_ref(), session, id)?;
        let before = session.items.get(id).cloned();
        let file = change(session)?;
        self.write_or_forget(session, &file, id.clone(), before)
    }

    /// What could not be written must not look saved.
    fn write_or_forget(&self, session: &mut Session, file: &VaultFile, id: Id, before: Option<Item>) -> Result<()> {
        self.write(file).inspect_err(|_| {
            match before {
                Some(item) => session.items.insert(id, item),
                None => session.items.remove(&id),
            };
        })?;
        self.see(file);
        Ok(())
    }

    pub fn import(
        &self,
        session: &mut Session,
        text: &str,
        now_ms: u64,
        credentials: Option<Credentials>,
    ) -> Result<ImportReport> {
        let _lock = self.lock_for(session)?;
        self.load(self.files.as_ref(), session)?;
        let before = session.items.clone();
        let (report, files) = session.import(text, now_ms, credentials)?;
        if let Err(e) = files.iter().try_for_each(|file| self.write(file)) {
            session.items = before;
            // Keep what did reach the disk.
            let _ = self.load(self.files.as_ref(), session);
            return Err(e);
        }
        files.iter().for_each(|file| self.see(file));
        Ok(report)
    }

    /// [`Session::rekey`], written to disk.
    pub fn rekey(
        &self,
        session: &mut Session,
        master: &str,
        secret: Option<&RecoverySecret>,
        memory: Memory,
    ) -> Result<()> {
        let _lock = self.lock_for(session)?;
        let (header, kek) = session.rewrapped(master, secret, memory)?;
        let file = VaultFile { path: "vault.json".into(), text: crate::session::json(&header) };
        self.write(&file)?;
        session.adopt(header, kek);
        self.see(&file);
        Ok(())
    }

    fn same_vault(&self, session: &Session) -> Result<()> {
        match self.header()? {
            Some(header) if header == *session.header() => Ok(()),
            _ => Err(Error::Replaced),
        }
    }

    /// Locks the vault, and makes sure the place still holds the one that is open: writing into another
    /// would leave files its key cannot read.
    pub(crate) fn lock_for(&self, session: &Session) -> Result<Box<dyn std::any::Any>> {
        if !self.exists() {
            return Err(Error::Replaced);
        }
        let lock = self.files.lock()?;
        self.same_vault(session)?;
        Ok(lock)
    }

    /// The vault, then its mirror.
    pub(crate) fn places(&self) -> impl Iterator<Item = &Arc<dyn Files>> {
        std::iter::once(&self.files).chain(&self.mirror)
    }

    pub(crate) fn load_all(&self, session: &mut Session) -> Result<()> {
        self.load(self.files.as_ref(), session).map(drop)
    }

    /// Removes one file from the vault and the mirror, as well as it goes.
    pub(crate) fn unlink(&self, path: &str) {
        for files in self.places() {
            let _ = files.remove(path);
        }
    }

    /// Reads every account, and says which version of each the files hold.
    fn load(&self, files: &dyn Files, session: &mut Session) -> Result<BTreeMap<Id, Version>> {
        let mut held = BTreeMap::new();
        for id in files.item_ids()? {
            // One damaged file must not lock someone out of the rest. The session keeps a list.
            match refresh(files, session, &id) {
                Ok(version) => held.extend(version.map(|version| (id, version))),
                Err(Error::DamagedItem(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(held)
    }

    /// Puts back what the mirror has seen and the vault has lost or holds an older copy of, then brings the
    /// mirror up to date. `held` is what the vault's files had.
    fn heal(&self, session: &mut Session, held: &BTreeMap<Id, Version>) -> Result<()> {
        let Some(mirror) = self.mirror.clone() else { return Ok(()) };
        // A mirror of some other vault that was here before is of no use; it is written over.
        let same = self.mirrored_header().is_some_and(|seen| seen.vault_id == session.header().vault_id);
        if !same {
            self.remember(session);
            return Ok(());
        }
        for id in mirror.item_ids()? {
            // What the mirror cannot open is not worth stopping for.
            if !session.unreadable().contains(&id)
                && let Ok(Some(text)) = mirror.read(&format!("items/{id}.pc"))
            {
                session.absorb_copy(id, &text);
            }
        }
        // A file that does not open is never written over: it may be from a newer version.
        let behind: Vec<Id> = session
            .items
            .iter()
            .filter(|(id, item)| {
                let current = held.get(*id).is_some_and(|(at, set)| *at == item.updated && *set == item.settings);
                !current && !session.unreadable().contains(id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        let header = self.files.read("vault.json")?.and_then(|text| Header::parse(&text).ok());
        let old_header = header.is_some_and(|header| session.header().supersedes(&header));
        // Attachments the folder lost, before the records that refer to them are put back.
        Self::copy_missing(session, mirror.as_ref(), self.files.as_ref())?;
        if !behind.is_empty() || old_header {
            let _lock = self.files.lock()?;
            for id in &behind {
                self.write(&session.file(id))?;
            }
            if old_header {
                self.write(&session.header_file())?;
            }
            let accounts = behind.iter().filter(|id| session.get(id).is_some()).count();
            session.restored += accounts.max(1);
        }
        self.remember(session);
        Ok(())
    }

    /// Copies the whole open vault into the mirror. Best done, not required: a full disk must not stop work
    /// that the vault itself accepted.
    fn remember(&self, session: &Session) {
        if let Some(mirror) = &self.mirror {
            let other = self.mirrored_header().is_some_and(|seen| seen.vault_id != session.header().vault_id);
            if other {
                let _ = mirror.clear();
            }
            let _ = Self::copy_missing(session, self.files.as_ref(), mirror.as_ref());
            for file in session.files() {
                self.see(&file);
            }
            self.see(&session.header_file());
        }
    }

    /// Puts one file in the mirror, unless it is there already.
    pub(crate) fn see(&self, file: &VaultFile) {
        let Some(mirror) = &self.mirror else { return };
        if mirror.read(&file.path).ok().flatten().as_deref() != Some(&file.text) {
            let _ = mirror.write(&file.path, &file.text);
        }
    }

    pub(crate) fn write(&self, file: &VaultFile) -> Result<()> {
        // It could be written, but never read back.
        if file.text.len() as u64 > MAX_FILE {
            return Err(Error::Io("That is too large to keep.".into()));
        }
        self.files.write(&file.path, &file.text)
    }
}

/// Takes in the file of one account, if there is one, and says which version it holds.
fn refresh(files: &dyn Files, session: &mut Session, id: &Id) -> Result<Option<Version>> {
    files.read(&format!("items/{id}.pc"))?.map(|text| session.absorb(id.clone(), &text)).transpose()
}
