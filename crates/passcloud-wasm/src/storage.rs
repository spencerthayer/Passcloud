//! The vaults and the recovery secrets in the page's `localStorage`: one entry for each file of a vault.

use std::any::Any;

use passcloud_app::{Device, Keeper};
use passcloud_core::{Error, Files, Id, RecoverySecret, Result, Stamp, VaultStore};
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = localStorage, js_name = getItem, catch)]
    fn get_item(key: &str) -> std::result::Result<Option<String>, JsValue>;
    #[wasm_bindgen(js_namespace = localStorage, js_name = setItem, catch)]
    fn set_item(key: &str, value: &str) -> std::result::Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = localStorage, js_name = removeItem, catch)]
    fn remove_item(key: &str) -> std::result::Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = localStorage, js_name = key, catch)]
    fn key_at(index: u32) -> std::result::Result<Option<String>, JsValue>;
}

/// The first vault. Its files are kept under this and their path.
const DEFAULT: &str = "default";
const FIRST: &str = "passcloud.v4/";
/// The files of every other vault are under this, its name and `/`.
const OTHERS: &str = "passcloud.v4.vault/";
/// What only this browser holds about a vault, such as its usage history.
const LOCAL: &str = "passcloud.v4.local/";
const CURRENT: &str = "passcloud.v4.current";
const PREFERENCE: &str = "passcloud.v4.preference/";
/// Counts the writes, so that another tab sees that there was one.
const WRITES: &str = "passcloud.v4.writes";
const SECRET: &str = "passcloud.v4.secret/";

fn unreadable(_: JsValue) -> Error {
    Error::Io("This browser would not let Passcloud read its storage.".into())
}

fn unwritable(_: JsValue) -> Error {
    Error::Io("Nothing was saved: this browser's storage is full or turned off.".into())
}

fn get(key: &str) -> Result<Option<String>> {
    get_item(key).map_err(unreadable)
}

/// Every key in the storage.
fn keys() -> impl Iterator<Item = Result<String>> {
    (0..).map_while(|index| key_at(index).map_err(unreadable).transpose())
}

fn writes() -> u64 {
    get(WRITES).ok().flatten().and_then(|count| count.parse().ok()).unwrap_or(0)
}

fn count_a_write() -> Result<()> {
    set_item(WRITES, &(writes() + 1).to_string()).map_err(unwritable)
}

/// The vaults of this browser.
pub struct Browser;

impl Device for Browser {
    fn vaults(&self) -> Vec<String> {
        let mut others: Vec<String> = keys()
            .filter_map(std::result::Result::ok)
            .filter_map(|key| Some(key.strip_prefix(OTHERS)?.strip_suffix("/vault.json")?.to_owned()))
            .collect();
        others.sort_by_cached_key(|name| name.to_lowercase());
        // The first one is listed while it is there, or while it is all there is.
        if others.is_empty() || matches!(get(&format!("{FIRST}vault.json")), Ok(Some(_))) {
            others.insert(0, DEFAULT.into());
        }
        others
    }

    fn store(&self, vault: &str) -> VaultStore {
        VaultStore::new(Vault::named(vault))
    }

    fn read(&self, vault: &str, name: &str) -> Option<String> {
        get(&format!("{LOCAL}{vault}/{name}")).ok().flatten()
    }

    fn write(&self, vault: &str, name: &str, text: &str) -> std::result::Result<(), String> {
        set_item(&format!("{LOCAL}{vault}/{name}"), text).map_err(|e| unwritable(e).to_string())
    }

    fn remembered(&self) -> Option<String> {
        get(CURRENT).ok().flatten()
    }

    fn remember(&self, vault: &str) {
        // The first vault is where the page starts anyway.
        let _ = if vault == DEFAULT { remove_item(CURRENT) } else { set_item(CURRENT, vault) };
    }

    fn preference(&self, name: &str) -> Option<String> {
        get(&format!("{PREFERENCE}{name}")).ok().flatten()
    }

    fn set_preference(&self, name: &str, text: &str) -> std::result::Result<(), String> {
        set_item(&format!("{PREFERENCE}{name}"), text).map_err(|e| unwritable(e).to_string())
    }

    fn forget(&self, vault: &str) {
        let prefix = format!("{LOCAL}{vault}/");
        let ours: Vec<String> =
            keys().filter_map(std::result::Result::ok).filter(|key| key.starts_with(&prefix)).collect();
        for key in ours {
            let _ = remove_item(&key);
        }
        if get(CURRENT).ok().flatten().as_deref() == Some(vault) {
            let _ = remove_item(CURRENT);
        }
    }
}

/// One vault. The page holds a lock across tabs around every call into the app, so [`Files::lock`] has no
/// writer left to keep out.
pub struct Vault {
    prefix: String,
}

impl Vault {
    pub fn named(name: &str) -> Self {
        let prefix = if name == DEFAULT { FIRST.into() } else { format!("{OTHERS}{name}/") };
        Self { prefix }
    }

    fn key(&self, path: &str) -> String {
        format!("{}{path}", self.prefix)
    }

    /// The names of the files in a folder of the vault.
    fn names(&self, folder: &str) -> Result<Vec<String>> {
        let folder = self.key(folder);
        keys().filter_map(|key| key.map(|key| key.strip_prefix(&folder).map(str::to_owned)).transpose()).collect()
    }

    fn remove_items(&self) -> Result<()> {
        for folder in ["items/", "attachments/"] {
            for name in self.names(folder)? {
                self.remove(&format!("{folder}{name}"))?;
            }
        }
        Ok(())
    }
}

impl Files for Vault {
    fn read(&self, path: &str) -> Result<Option<String>> {
        get(&self.key(path))
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
        // First: if it cannot be counted, nothing is written that another tab would miss.
        count_a_write()?;
        set_item(&self.key(path), text).map_err(unwritable)
    }

    fn item_ids(&self) -> Result<Vec<Id>> {
        Ok(self.names("items/")?.iter().filter_map(|name| name.strip_suffix(".pc")?.parse().ok()).collect())
    }

    fn blob_names(&self) -> Result<Vec<String>> {
        self.names("attachments/")
    }

    fn remove(&self, path: &str) -> Result<()> {
        remove_item(&self.key(path)).map_err(unwritable)
    }

    fn lock(&self) -> Result<Box<dyn Any>> {
        // Accounts without a header are what making a vault left when storage ran out. Unlike a folder,
        // nothing else can lose the header, and there is no way for the user to remove them.
        if self.read("vault.json")?.is_none() {
            self.remove_items()?;
        }
        Ok(Box::new(()))
    }

    fn stamp(&self) -> Stamp {
        [writes(), u64::from(matches!(self.read("vault.json"), Ok(Some(_))))]
    }

    fn clear(&self) -> Result<()> {
        count_a_write()?;
        self.remove("vault.json")?;
        self.remove_items()
    }

    fn location(&self) -> String {
        "this browser".into()
    }
}

/// Recovery secrets, apart from the vault and never in a backup.
pub struct Secrets;

impl Keeper for Secrets {
    fn load(&self, profile: &Id) -> Option<RecoverySecret> {
        let text = Zeroizing::new(get(&format!("{SECRET}{profile}")).ok()??);
        RecoverySecret::parse(&text).ok()
    }

    fn save(&self, profile: &Id, secret: &RecoverySecret) -> std::result::Result<(), String> {
        set_item(&format!("{SECRET}{profile}"), &secret.reveal())
            .map_err(|_| "Could not keep the recovery secret in this browser.".into())
    }

    fn forget(&self, profile: &Id) {
        let _ = remove_item(&format!("{SECRET}{profile}"));
    }

    /// Only asked for where there is one vault, so these are all its own.
    fn forget_all(&self) {
        let ours: Vec<String> =
            keys().filter_map(std::result::Result::ok).filter(|key| key.starts_with(SECRET)).collect();
        for key in ours {
            let _ = remove_item(&key);
        }
    }
}
