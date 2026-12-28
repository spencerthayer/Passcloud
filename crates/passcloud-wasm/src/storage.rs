//! The vault and the recovery secret in the page's `localStorage`: one entry for each file of the vault.

use std::any::Any;

use passcloud_app::Keeper;
use passcloud_core::{Error, Files, Id, RecoverySecret, Result, Stamp};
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

/// Every file of the vault is kept under this and its path.
const VAULT: &str = "passcloud.v4/";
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

fn writes() -> u64 {
    get(WRITES).ok().flatten().and_then(|count| count.parse().ok()).unwrap_or(0)
}

fn count_a_write() -> Result<()> {
    set_item(WRITES, &(writes() + 1).to_string()).map_err(unwritable)
}

/// The vault. The page holds a lock across tabs around every call into the app, so [`Files::lock`] has no
/// writer left to keep out.
pub struct Vault;

impl Files for Vault {
    fn read(&self, path: &str) -> Result<Option<String>> {
        get(&format!("{VAULT}{path}"))
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
        // First: if it cannot be counted, nothing is written that another tab would miss.
        count_a_write()?;
        set_item(&format!("{VAULT}{path}"), text).map_err(unwritable)
    }

    fn item_ids(&self) -> Result<Vec<Id>> {
        let mut ids = Vec::new();
        for index in 0.. {
            let Some(key) = key_at(index).map_err(unreadable)? else { break };
            let name = key.strip_prefix(VAULT).and_then(|path| path.strip_prefix("items/")?.strip_suffix(".pc"));
            ids.extend(name.and_then(|name| name.parse::<Id>().ok()));
        }
        Ok(ids)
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
        remove_item(&format!("{VAULT}vault.json")).map_err(unwritable)?;
        self.remove_items()
    }

    fn location(&self) -> String {
        "this browser".into()
    }
}

impl Vault {
    fn remove_items(&self) -> Result<()> {
        for id in self.item_ids()? {
            remove_item(&format!("{VAULT}items/{id}.pc")).map_err(unwritable)?;
        }
        Ok(())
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

    /// A page holds one vault, so these are all its own.
    fn forget_all(&self) {
        let keys = (0..).map_while(|index| key_at(index).ok().flatten());
        let ours: Vec<String> = keys.filter(|key| key.starts_with(SECRET)).collect();
        for key in ours {
            let _ = remove_item(&key);
        }
    }
}
