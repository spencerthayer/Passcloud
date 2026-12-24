use std::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

/// Fixed by design: the master password alone determines the key, so nothing else must be remembered.
const SALT: &[u8] = b"passcloud.v3.master";

/// Everything a vault holds is reachable from this. Wiped when dropped; never printed or saved.
pub struct MasterKey(Zeroizing<[u8; 32]>);

impl MasterKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey([hidden])")
    }
}

/// Argon2id, 3 passes over 64 MiB. Slow on purpose. `None` for an empty master password.
pub fn derive_master_key(master: &str) -> Option<MasterKey> {
    if master.is_empty() {
        return None;
    }
    let normalized: Zeroizing<String> = Zeroizing::new(master.nfc().collect());
    let params = Params::new(64 * 1024, 3, 1, Some(32)).expect("valid Argon2 parameters");
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(normalized.as_bytes(), SALT, &mut *key)
        .expect("salt and output lengths are valid");
    Some(MasterKey(key))
}
