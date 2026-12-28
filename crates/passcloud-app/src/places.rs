//! Where things are on a computer or phone.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use passcloud_core::{Files, Folder, Item, Session, UsageLog, VaultStore};
use sha3::{Digest, Sha3_256};

use crate::device::{Device, USAGE, open_usage, seal_usage};

const DEFAULT: &str = "default";
/// The file naming the vault used last.
const CURRENT: &str = "current-vault";

fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "passcloud")
}

/// The vault every Passcloud program on this computer uses, unless told otherwise.
pub fn default_vault() -> Option<PathBuf> {
    dirs().map(|dirs| dirs.data_dir().join(DEFAULT))
}

/// Where this device keeps what only it holds. `PASSCLOUD_STATE_DIR` moves it elsewhere.
fn state_dir() -> Option<PathBuf> {
    env::var_os("PASSCLOUD_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs().map(|dirs| dirs.data_local_dir().to_owned()))
}

/// A name for a vault folder, for what this device keeps about it.
fn key(folder: &Path) -> String {
    let full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    Sha3_256::digest(full.as_os_str().as_encoded_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// The vault in a folder, with this device's own copy of it kept aside to notice when the folder is put
/// back to an older state.
pub fn vault_at(folder: &Path) -> VaultStore {
    mirrored(folder, state_dir().as_deref())
}

fn mirrored(folder: &Path, state: Option<&Path>) -> VaultStore {
    let store = VaultStore::folder(folder);
    match state {
        Some(state) => store.mirrored(Folder(state.join("seen").join(key(folder)))),
        None => store,
    }
}

/// What this device keeps about one vault folder.
fn local(state: &Path, folder: &Path) -> Folder {
    Folder(state.join("local").join(key(folder)))
}

/// The record uses this device has seen of the vault in a folder, as the apps keep them.
pub fn load_usage(folder: &Path, session: &Session) -> UsageLog {
    let saved = state_dir().and_then(|state| local(&state, folder).read(USAGE).ok().flatten());
    open_usage(session, saved)
}

/// Notes a use of a record of the vault in a folder, for ranking searches and finding unused secrets.
pub fn record_use(
    folder: &Path,
    session: &Session,
    item: &Item,
    field: Option<&str>,
    action: passcloud_core::Action,
    now_ms: u64,
) -> Result<(), String> {
    let state = state_dir().ok_or("There is nowhere to keep it on this device.")?;
    let mut usage = load_usage(folder, session);
    usage.record(item, field, action, now_ms);
    local(&state, folder).write(USAGE, &seal_usage(session, &usage)).map_err(|e| e.to_string())
}

/// The vaults of a computer or phone: the folder the app was opened on, the default one, and those made
/// here, each in a folder of its name.
pub struct Folders {
    home: PathBuf,
    data: PathBuf,
    state: Option<PathBuf>,
}

impl Folders {
    pub fn new(home: PathBuf) -> Self {
        let data = dirs().map(|dirs| dirs.data_dir().to_owned()).unwrap_or_else(|| home.clone());
        Self { home, data, state: state_dir() }
    }

    /// As [`Folders::new`], keeping new vaults and device data where told.
    pub fn in_dirs(home: PathBuf, data: PathBuf, state: PathBuf) -> Self {
        Self { home, data, state: Some(state) }
    }

    fn home_name(&self) -> String {
        self.home.file_name().map_or_else(|| DEFAULT.into(), |name| name.to_string_lossy().into_owned())
    }

    fn path(&self, vault: &str) -> PathBuf {
        if vault == self.home_name() {
            self.home.clone()
        } else if vault == DEFAULT {
            self.data.join(DEFAULT)
        } else {
            self.data.join("vaults").join(vault)
        }
    }
}

impl Device for Folders {
    fn vaults(&self) -> Vec<String> {
        // A renamed vault.json still counts: unlocking offers to put it back.
        let holds = |folder: &Path| folder.join("vault.json").exists() || crate::sync::missing_header(folder).is_some();
        let home = self.home_name();
        let mut others: Vec<String> = fs::read_dir(self.data.join("vaults"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| holds(&entry.path()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        others.sort_by_cached_key(|name| name.to_lowercase());
        let default = holds(&self.data.join(DEFAULT)).then(|| DEFAULT.to_owned());
        let mut all = vec![home.clone()];
        all.extend(default.into_iter().chain(others).filter(|name| *name != home));
        all
    }

    fn folder(&self, vault: &str) -> Option<PathBuf> {
        Some(self.path(vault))
    }

    fn store(&self, vault: &str) -> VaultStore {
        mirrored(&self.path(vault), self.state.as_deref())
    }

    fn read(&self, vault: &str, name: &str) -> Option<String> {
        local(self.state.as_deref()?, &self.path(vault)).read(name).ok().flatten()
    }

    fn write(&self, vault: &str, name: &str, text: &str) -> Result<(), String> {
        let state = self.state.as_deref().ok_or("There is nowhere to keep it on this device.")?;
        local(state, &self.path(vault)).write(name, text).map_err(|e| e.to_string())
    }

    // Only for the default folder: one named on the command line is the one to open.
    fn remembered(&self) -> Option<String> {
        let state = self.state.as_deref().filter(|_| self.home == self.data.join(DEFAULT))?;
        Folder(state.to_owned()).read(CURRENT).ok().flatten()
    }

    fn remember(&self, vault: &str) {
        if let Some(state) = self.state.as_deref().filter(|_| self.home == self.data.join(DEFAULT)) {
            let _ = Folder(state.to_owned()).write(CURRENT, vault);
        }
    }

    fn preference(&self, name: &str) -> Option<String> {
        Folder(self.state.clone()?).read(name).ok().flatten()
    }

    fn set_preference(&self, name: &str, text: &str) -> Result<(), String> {
        let state = self.state.clone().ok_or("There is nowhere to keep it on this device.")?;
        Folder(state).write(name, text).map_err(|e| e.to_string())
    }

    fn forget(&self, vault: &str) {
        if let Some(state) = &self.state {
            let _ = fs::remove_dir_all(local(state, &self.path(vault)).0);
        }
    }
}
