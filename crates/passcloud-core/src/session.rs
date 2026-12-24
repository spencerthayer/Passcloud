use std::collections::BTreeMap;

use crate::{
    Error, Id, Item, MasterKey, Result, fingerprint,
    hlc::Clock,
    merge::merge,
    normalize_login, normalize_site,
    seal::{Header, ItemFile, VaultKey},
};

/// A file to write, relative to the vault folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFile {
    pub path: String,
    pub text: String,
}

/// An unlocked vault. Dropping it locks the vault: the keys and items leave memory.
///
/// It does no reading or writing itself. Files come in through [`Session::open`] and [`Session::absorb`],
/// and changes come out as [`VaultFile`]s.
pub struct Session {
    pub(crate) master: MasterKey,
    pub(crate) key: VaultKey,
    pub(crate) header: Header,
    /// Including deleted ones, which have to win over older copies elsewhere.
    pub(crate) items: BTreeMap<Id, Item>,
    unreadable: Vec<Id>,
    clock: Clock,
}

impl Session {
    /// A new, empty vault. Nothing exists on disk until something is saved.
    pub fn create(master: MasterKey) -> Self {
        let key = VaultKey::new(&master, Id::random());
        let header = key.create_header();
        Self::with(master, key, header)
    }

    /// Unlocks an existing vault, given the text of its `vault.json`. Add its items with [`Session::absorb`].
    pub fn open(master: MasterKey, header: &str) -> Result<Self> {
        let header = Header::parse(header)?;
        let key = VaultKey::unlock(&master, &header)?;
        Ok(Self::with(master, key, header))
    }

    fn with(master: MasterKey, key: VaultKey, header: Header) -> Self {
        let mut writer = [0; 4];
        getrandom::fill(&mut writer).expect("the system has random numbers");
        let clock = Clock::new(u32::from_be_bytes(writer));
        Self { master, key, header, items: BTreeMap::new(), unreadable: Vec::new(), clock }
    }

    /// Moves this session's items into the vault with the given header.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn rekey(&mut self, header: &str) -> Result<()> {
        let header = Header::parse(header)?;
        self.key = VaultKey::unlock(&self.master, &header)?;
        self.header = header;
        Ok(())
    }

    /// Takes in one item file, merging it with what is already here. A damaged one is noted and left out.
    pub fn absorb(&mut self, id: Id, text: &str) -> Result<()> {
        let opened = serde_json::from_str::<ItemFile>(text)
            .map_err(|_| Error::DamagedItem(id.clone()))
            .and_then(|file| self.key.open_item(&id, &file));
        match opened {
            Ok(item) => {
                // It may have been repaired since.
                self.unreadable.retain(|damaged| *damaged != id);
                self.merge_in(item);
                Ok(())
            }
            Err(e) => {
                if !self.unreadable.contains(&id) {
                    self.unreadable.push(id);
                }
                Err(e)
            }
        }
    }

    pub(crate) fn merge_in(&mut self, item: Item) {
        self.clock.observe(&item.updated);
        let merged = match self.items.remove(&item.id) {
            Some(known) => merge(known, item),
            None => item,
        };
        self.items.insert(merged.id.clone(), merged);
    }

    pub fn master(&self) -> &MasterKey {
        &self.master
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.master)
    }

    /// Everything not deleted, by title.
    pub fn items(&self) -> Vec<&Item> {
        let mut items: Vec<_> = self.items.values().filter(|item| !item.deleted).collect();
        items.sort_by_cached_key(|item| (item.title.to_lowercase(), item.login().to_lowercase(), item.id.clone()));
        items
    }

    pub fn get(&self, id: &Id) -> Option<&Item> {
        self.items.get(id).filter(|item| !item.deleted)
    }

    /// Items for a site, or titled like it: "github.com", a URL, or "Home Wi-Fi".
    pub fn find(&self, name: &str, login: Option<&str>) -> Vec<&Item> {
        let site = normalize_site(name);
        let login = login.map(normalize_login);
        let mut found = self.items();
        found.retain(|item| item.site.as_ref() == Some(&site) || normalize_login(&item.title) == normalize_login(name));
        found.retain(|item| login.as_ref().is_none_or(|login| normalize_login(item.login()) == *login));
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
    pub fn remove(&mut self, id: &Id, now_ms: u64) -> Result<VaultFile> {
        let mut item = self.get(id).ok_or(Error::NoSuchItem)?.clone();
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
        self.merge_in(item);
        Ok(self.file(id))
    }

    pub(crate) fn file(&self, id: &Id) -> VaultFile {
        let file = self.key.seal_item(&self.items[id]);
        VaultFile { path: format!("items/{id}.pc"), text: json(&file) }
    }

    pub fn header_file(&self) -> VaultFile {
        VaultFile { path: "vault.json".into(), text: json(&self.header) }
    }
}

pub(crate) fn json(value: &impl serde::Serialize) -> String {
    let mut text = serde_json::to_string(value).expect("valid JSON");
    text.push('\n');
    text
}
