//! Where things are on a computer or phone.

use std::{
    env,
    path::{Path, PathBuf},
};

use passcloud_core::{Folder, VaultStore};
use sha3::{Digest, Sha3_256};

fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "passcloud")
}

/// The vault every Passcloud program on this computer uses, unless told otherwise.
pub fn default_vault() -> Option<PathBuf> {
    dirs().map(|dirs| dirs.data_dir().join("default"))
}

/// The vault in a folder, with this device's own copy of it kept aside to notice when the folder is put
/// back to an older state. `PASSCLOUD_STATE_DIR` moves that copy elsewhere.
pub fn vault_at(folder: &Path) -> VaultStore {
    let store = VaultStore::folder(folder);
    let state = env::var_os("PASSCLOUD_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs().map(|dirs| dirs.data_local_dir().to_owned()));
    let Some(state) = state else { return store };
    let full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    let name: String =
        Sha3_256::digest(full.as_os_str().as_encoded_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect();
    store.mirrored(Folder(state.join("seen").join(name)))
}
