use std::{collections::BTreeMap, sync::Arc};

use crate::{
    Argon2Settings, Error, Files, Header, Hlc, Id, Item, ItemKind, Keys, Memory, ProfileFile, RecoverySecret, Result,
    RootKey, Settings, SiteConfig, SiteRecipe,
    hlc::Clock,
    keys::{derive_kek, secret_for},
    login_name,
    merge::merge,
    normalize_login, normalize_site,
    seal::{DataKey, ItemFile},
    site_name,
};

/// What one item file holds, for telling whether it is behind what is known: when it was edited, and the
/// settings in it, which merge one by one and so can gain a choice without getting a later time.
pub type Version = (Hlc, Option<Settings>);

/// A file to write, relative to the vault folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFile {
    pub path: String,
    pub text: String,
}

/// An unlocked vault. Dropping it locks the vault: the keys and items leave memory.
///
/// It writes nothing itself. Files come in through [`Session::unlock`] and [`Session::absorb`], and changes
/// come out as [`VaultFile`]s. Only attachment content is read on demand, from where the vault is kept.
pub struct Session {
    pub(crate) keys: Keys,
    pub(crate) data: DataKey,
    pub(crate) header: Header,
    /// Including deleted ones, which have to win over older copies elsewhere.
    pub(crate) items: BTreeMap<Id, Item>,
    unreadable: Vec<Id>,
    pub(crate) clock: Clock,
    /// Accounts that an older copy had replaced, put back since last asked.
    pub(crate) restored: usize,
    /// Where the vault was opened from, and its mirror: for reading attachments.
    pub(crate) sources: Vec<Arc<dyn Files>>,
    /// Attachment files a restore brought that are not written yet, by path.
    pub(crate) staged: BTreeMap<String, String>,
}

impl Session {
    /// A new, empty vault for a profile. Nothing exists on disk until it is written.
    pub fn create(master: &str, secret: Option<&RecoverySecret>, setup: &ProfileFile) -> Result<Self> {
        Self::create_with(Keys::derive(master, secret, setup)?, setup)
    }

    /// [`Session::create`] with keys already derived for that setup.
    pub fn create_with(keys: Keys, setup: &ProfileFile) -> Result<Self> {
        setup.validate()?;
        if keys.root.profile != setup.profile.profile_id {
            return Err(Error::OtherProfile);
        }
        let data = DataKey::random(Id::random());
        let header =
            Header::new(data.vault_id.clone(), setup.profile.clone(), setup.vault_kdf, &keys.kek, &data.key, 1);
        let mut session = Self::with(keys, data, header);
        if setup.settings != Settings::default() {
            session.merge_in(Item::holding(setup.settings.clone()));
        }
        Ok(session)
    }

    /// Unlocks an existing vault. Add its items with [`Session::absorb`].
    pub fn unlock(header: Header, keys: Keys) -> Result<Self> {
        header.validate()?;
        if keys.root.profile != header.profile.profile_id {
            return Err(Error::OtherProfile);
        }
        let data = DataKey { key: header.open_data_key(&keys.kek)?, vault_id: header.vault_id.clone() };
        Ok(Self::with(keys, data, header))
    }

    fn with(keys: Keys, data: DataKey, header: Header) -> Self {
        let mut writer = [0; 4];
        getrandom::fill(&mut writer).expect("the system has random numbers");
        let clock = Clock::new(u32::from_be_bytes(writer));
        let (items, staged) = (BTreeMap::new(), BTreeMap::new());
        Self { keys, data, header, items, unreadable: Vec::new(), clock, restored: 0, sources: Vec::new(), staged }
    }

    /// Takes in one item file, merging it with what is already here, and says which version the file holds.
    /// A damaged one is noted and left out.
    pub fn absorb(&mut self, id: Id, text: &str) -> Result<Version> {
        let opened = serde_json::from_str::<ItemFile>(text)
            .map_err(|_| Error::DamagedItem(id.clone()))
            .and_then(|file| self.data.open_item(&id, &file));
        match opened {
            Ok(item) => {
                // It may have been repaired since.
                self.unreadable.retain(|damaged| *damaged != id);
                let version = (item.updated.clone(), item.settings.clone());
                self.merge_in(item);
                Ok(version)
            }
            Err(e) => {
                if !self.unreadable.contains(&id) {
                    self.unreadable.push(id);
                }
                Err(e)
            }
        }
    }

    /// Merges an item file of a second copy. One this vault cannot open is ignored, and says so with `false`:
    /// it does not count as [`Session::unreadable`].
    pub fn absorb_copy(&mut self, id: Id, text: &str) -> bool {
        let opened = self.open_item_file(&id, text).ok();
        let held = opened.is_some();
        if let Some(item) = opened {
            self.merge_in(item);
        }
        held
    }

    /// What an item file holds, without taking it in.
    pub fn open_item_file(&self, id: &Id, text: &str) -> Result<Item> {
        serde_json::from_str::<ItemFile>(text)
            .map_err(|_| Error::DamagedItem(id.clone()))
            .and_then(|file| self.data.open_item(id, &file))
    }

    /// An item as it is held, deleted ones included.
    pub fn held(&self, id: &Id) -> Option<&Item> {
        self.items.get(id)
    }

    /// The file of an item as it is held, to write to the vault.
    pub fn item_file(&self, id: &Id) -> Option<VaultFile> {
        self.items.contains_key(id).then(|| self.file(id))
    }

    /// How many accounts were put back over an older copy since this was last asked.
    pub fn take_restored(&mut self) -> usize {
        std::mem::take(&mut self.restored)
    }

    pub(crate) fn merge_in(&mut self, item: Item) {
        self.clock.observe(&item.updated);
        // A setting can carry a later time than the item it arrives in. A change made here has to beat it.
        item.settings.iter().flat_map(|settings| settings.changed.values()).for_each(|at| self.clock.observe(at));
        let merged = match self.items.remove(&item.id) {
            Some(known) => merge(known, item),
            None => item,
        };
        self.items.insert(merged.id.clone(), merged);
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn root(&self) -> &RootKey {
        &self.keys.root
    }

    pub fn fingerprint(&self) -> String {
        self.keys.root.fingerprint()
    }

    /// A recipe for this vault's profile. It records how the settings read names today, so that changing
    /// them later changes no saved password.
    pub fn recipe(&self, mut config: SiteConfig) -> SiteRecipe {
        let settings = self.settings();
        (config.keep_www, config.exact_login) = (!settings.ignore_www, !settings.login_ignores_case);
        SiteRecipe::new(self.header.profile.profile_id.clone(), config)
    }

    fn saved_settings(&self) -> Option<&Settings> {
        self.items.get(&Item::settings_id()).and_then(|item| item.settings.as_ref())
    }

    pub fn settings(&self) -> Settings {
        self.saved_settings().cloned().unwrap_or_default()
    }

    pub fn appearance(&self) -> crate::Appearance {
        self.saved_settings()
            .map(|s| crate::Appearance {
                palette: s.theme.palette(&s.custom_themes),
                theme: s.theme.clone(),
                mode: s.color_mode,
                header: s.header,
                icon: s.app_icon,
            })
            .unwrap_or_default()
    }

    pub fn auto_lock_minutes(&self) -> u32 {
        self.saved_settings().map_or(crate::settings::DEFAULT_AUTO_LOCK_MINUTES, |s| {
            if s.auto_lock_on_system { 0 } else { s.auto_lock_minutes }
        })
    }

    pub fn locks_on_system_event(&self) -> bool {
        self.saved_settings().is_some_and(|s| s.auto_lock_on_system || s.lock_on_device_events)
    }

    pub fn set_settings(&mut self, settings: Settings, now_ms: u64) -> Result<VaultFile> {
        let id = Item::settings_id();
        let mut item = self.items.get(&id).cloned().unwrap_or_else(|| Item::holding(Settings::default()));
        let mut settings = settings;
        settings.stamp(self.settings(), &self.clock.tick(now_ms));
        item.settings = Some(settings);
        self.put(item, now_ms)
    }

    /// What another device needs to make the same passwords the same way. Holds no secret.
    pub fn profile_file(&self) -> ProfileFile {
        let mut setup = self.header.setup();
        setup.settings = self.settings();
        setup
    }

    /// Every account not deleted, by title.
    pub fn items(&self) -> Vec<&Item> {
        let mut items: Vec<_> = self
            .items
            .values()
            .filter(|item| !item.deleted && item.kind == ItemKind::Record && item.trashed.is_none())
            .collect();
        items.sort_by_cached_key(|item| (item.title.to_lowercase(), item.login().to_lowercase(), item.id.clone()));
        items
    }

    pub fn get(&self, id: &Id) -> Option<&Item> {
        self.items.get(id).filter(|item| !item.deleted && item.kind == ItemKind::Record)
    }

    /// Items for a site, or titled like it: "github.com", a URL, or "Home Wi-Fi".
    ///
    /// An account spelled exactly as asked wins over ones that only match by ignoring `www.` or capitals.
    pub fn find(&self, name: &str, login: Option<&str>) -> Vec<&Item> {
        let mut found = self.items();
        let loose = normalize_site(name);
        found.retain(|item| {
            item.site.as_deref().is_some_and(|site| normalize_site(site) == loose)
                || normalize_login(&item.title) == normalize_login(name)
        });
        narrow(&mut found, |item| item.site == Some(site_name(name, true)));
        if let Some(login) = login {
            found.retain(|item| normalize_login(item.login()) == normalize_login(login));
            narrow(&mut found, |item| login_name(item.login(), true) == login_name(login, true));
        }
        found
    }

    /// Files that did not open. They are never overwritten.
    pub fn unreadable(&self) -> &[Id] {
        &self.unreadable
    }

    /// Saves an edit. The version it replaces goes into the item's history.
    pub fn put(&mut self, mut item: Item, now_ms: u64) -> Result<VaultFile> {
        if self.unreadable.contains(&item.id) {
            return Err(Error::DamagedItem(item.id));
        }
        let at = self.clock.tick(now_ms);
        if !self.items.contains_key(&item.id) {
            item.created = at.clone();
        }
        item.updated = at;
        item.deleted = false;
        let id = item.id.clone();
        self.merge_in(item);
        Ok(self.file(&id))
    }

    /// Deletes an item and its history. What is left only says that it is gone.
    ///
    /// Copies made earlier, in backups or a synced folder's history, still hold it.
    pub fn remove(&mut self, id: &Id, now_ms: u64) -> Result<VaultFile> {
        let mut item = self.live(id)?.clone();
        let at = self.clock.tick(now_ms);
        item.updated = at.clone();
        item.purged = Some(at);
        item.deleted = true;
        item.title.clear();
        item.site = None;
        item.tags.clear();
        item.fields.clear();
        item.history.clear();
        item.extra.clear();
        item.custom.clear();
        item.aliases.clear();
        item.folder = None;
        item.view = None;
        item.definition = None;
        item.schema.clear();
        (item.favorite, item.pinned, item.archived, item.trashed) = (false, false, false, None);
        self.merge_in(item);
        Ok(self.file(id))
    }

    /// Locks the data key again under new vault key settings. No password and no item changes.
    ///
    /// Older copies of `vault.json` still open with the settings they were made with.
    pub fn rekey(&mut self, master: &str, secret: Option<&RecoverySecret>, memory: Memory) -> Result<VaultFile> {
        let (header, kek) = self.rewrapped(master, secret, memory)?;
        self.adopt(header, kek);
        Ok(self.header_file())
    }

    pub(crate) fn rewrapped(
        &self,
        master: &str,
        secret: Option<&RecoverySecret>,
        memory: Memory,
    ) -> Result<(Header, zeroize::Zeroizing<[u8; 32]>)> {
        let secret = secret_for(self.header.profile.security_mode, secret)?;
        // A mistyped master password must not become the only one that opens the vault.
        let current = derive_kek(master, secret, &self.header.kdf)?;
        self.header.open_data_key(&current)?;
        let kdf = Argon2Settings::new(memory);
        let kek = derive_kek(master, secret, &kdf)?;
        let revision = self.header.revision + 1;
        let profile = self.header.profile.clone();
        let header = Header::new(self.data.vault_id.clone(), profile, kdf, &kek, &self.data.key, revision);
        Ok((header, kek))
    }

    pub(crate) fn adopt(&mut self, header: Header, kek: zeroize::Zeroizing<[u8; 32]>) {
        self.header = header;
        self.keys.kek = kek;
    }

    pub(crate) fn file(&self, id: &Id) -> VaultFile {
        let file = self.data.seal_item(&self.items[id]);
        VaultFile { path: format!("items/{id}.pc"), text: json(&file) }
    }

    /// Encrypts device-local data about this vault. It is never written into the vault folder.
    pub fn seal_local(&self, name: &str, plain: &[u8]) -> String {
        self.data.seal_local(name, plain)
    }

    pub fn open_local(&self, name: &str, text: &str) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        self.data.open_local(name, text)
    }

    /// Every item file, deleted ones included.
    pub fn files(&self) -> Vec<VaultFile> {
        self.items.keys().map(|id| self.file(id)).collect()
    }

    pub fn header_file(&self) -> VaultFile {
        VaultFile { path: "vault.json".into(), text: json(&self.header) }
    }
}

/// Keeps only the exact matches, if there are any.
fn narrow(found: &mut Vec<&Item>, exact: impl Fn(&Item) -> bool) {
    if found.iter().any(|item| exact(item)) {
        found.retain(|item| exact(item));
    }
}

pub(crate) fn json(value: &impl serde::Serialize) -> String {
    let mut text = serde_json::to_string(value).expect("valid JSON");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FieldDef, Keys, Memory, SecurityMode};

    #[test]
    fn deleting_for_good_keeps_nothing_of_a_record() {
        let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
        let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
        let mut session = Session::create_with(keys, &setup).unwrap();
        let mut item = Item::record("login", "private title");
        item.custom = vec![FieldDef::new("x", "private label", "short-text")];
        item.aliases = vec!["private alias".into()];
        let id = item.id.clone();
        session.put(item, 1).unwrap();
        session.remove(&id, 2).unwrap();
        let left = serde_json::to_string(&session.items[&id]).unwrap();
        assert!(!left.contains("private"), "{left}");
    }
}
