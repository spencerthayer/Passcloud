//! What a device keeps outside any vault: which vaults it has, and how each one's records are used.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use passcloud_core::{Session, UsageLog, VaultStore};

/// The vaults of this device, and a place next to each for data that only this device holds. What is
/// written here is sealed by the caller and is never part of a vault.
pub trait Device: Send {
    /// Whether there can be more than the one vault.
    fn many(&self) -> bool {
        true
    }
    /// The names of the vaults there are, in the order to list them.
    fn vaults(&self) -> Vec<String>;
    /// The vault of a name, whether or not it has been made yet.
    fn store(&self, vault: &str) -> VaultStore;
    fn read(&self, vault: &str, name: &str) -> Option<String>;
    fn write(&self, vault: &str, name: &str, text: &str) -> Result<(), String>;
    /// The folder of a vault, where vaults are folders.
    fn folder(&self, _vault: &str) -> Option<std::path::PathBuf> {
        None
    }
    /// The vault used last, to open on it again.
    fn remembered(&self) -> Option<String> {
        None
    }
    fn remember(&self, _vault: &str) {}
    /// Drops everything this device holds about a vault that is deleted.
    fn forget(&self, vault: &str);
    /// A choice about this device rather than a vault, such as its shortcuts. It holds no secret.
    fn preference(&self, name: &str) -> Option<String>;
    fn set_preference(&self, name: &str, text: &str) -> Result<(), String>;
}

/// One vault, and device data that lasts only as long as the program.
pub(crate) struct Alone {
    name: String,
    store: VaultStore,
    kept: Mutex<HashMap<(String, String), String>>,
}

impl Alone {
    pub(crate) fn new(name: String, store: VaultStore) -> Self {
        Self { name, store, kept: Mutex::default() }
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), String>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Device for Alone {
    fn many(&self) -> bool {
        false
    }

    fn vaults(&self) -> Vec<String> {
        vec![self.name.clone()]
    }

    fn store(&self, _: &str) -> VaultStore {
        self.store.clone()
    }

    fn read(&self, vault: &str, name: &str) -> Option<String> {
        self.kept().get(&(vault.to_owned(), name.to_owned())).cloned()
    }

    fn write(&self, vault: &str, name: &str, text: &str) -> Result<(), String> {
        self.kept().insert((vault.to_owned(), name.to_owned()), text.to_owned());
        Ok(())
    }

    fn forget(&self, vault: &str) {
        self.kept().retain(|(of, _), _| of != vault);
    }

    fn preference(&self, name: &str) -> Option<String> {
        // No vault is called nothing.
        self.read("", name)
    }

    fn set_preference(&self, name: &str, text: &str) -> Result<(), String> {
        self.write("", name, text)
    }
}

/// The name of the usage log, in a device's storage and in its seal.
pub(crate) const USAGE: &str = "usage";

/// A usage log as it was saved. One that cannot be read starts over.
pub(crate) fn open_usage(session: &Session, saved: Option<String>) -> UsageLog {
    saved
        .and_then(|text| session.open_local(USAGE, &text))
        .and_then(|plain| serde_json::from_slice(&plain).ok())
        .unwrap_or_default()
}

pub(crate) fn seal_usage(session: &Session, usage: &UsageLog) -> String {
    let plain = zeroize::Zeroizing::new(serde_json::to_vec(usage).expect("valid JSON"));
    session.seal_local(USAGE, &plain)
}
