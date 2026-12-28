//! From the master password to the two keys: the one passwords come from, and the one that locks the vault.
//! They use separate salts and separate Argon2id runs.

use std::fmt;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    Argon2Settings, Error, Id, ProfileFile, RecoverySecret, Result, SecurityMode,
    kmac::kmac256,
    profile::{ITERATIONS, PARALLELISM},
    stream::Stream,
    words::WORDS,
};

const VAULT_KEK: &str = "passcloud.kmac.v1.vault-kek";
const FINGERPRINT: &str = "passcloud.kmac.v1.fingerprint";

/// Every password of one profile is reachable from this. Wiped when dropped; never printed or saved.
pub struct RootKey {
    pub(crate) key: Zeroizing<[u8; 64]>,
    pub(crate) profile: Id,
}

impl RootKey {
    pub fn from_bytes(profile: Id, key: [u8; 64]) -> Self {
        Self { key: Zeroizing::new(key), profile }
    }

    /// Two words that identify this key, so a mistyped master password is easy to spot.
    /// About 26 bits: enough against typos, no defense against anyone.
    pub fn fingerprint(&self) -> String {
        let mut s = Stream::derive(&*self.key, &[], FINGERPRINT, "passcloud.kmac.v1.stream.fingerprint");
        let first = s.pick(&WORDS);
        format!("{first} {}", s.pick(&WORDS))
    }
}

impl fmt::Debug for RootKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RootKey([hidden])")
    }
}

/// What unlocking gives. Kept in memory while unlocked.
pub struct Keys {
    pub(crate) root: RootKey,
    /// The key that wraps the vault's data key.
    pub(crate) kek: Zeroizing<[u8; 32]>,
}

impl Keys {
    /// Runs Argon2id twice, so it is slow on purpose.
    pub fn derive(master: &str, secret: Option<&RecoverySecret>, setup: &ProfileFile) -> Result<Self> {
        setup.validate()?;
        let mode = setup.profile.security_mode;
        let secret = secret_for(mode, secret)?;
        let root = argon2id(master, secret, &setup.profile.argon2)?;
        let kek = derive_kek(master, secret, &setup.vault_kdf)?;
        Ok(Self { root: RootKey { key: root, profile: setup.profile.profile_id.clone() }, kek })
    }

    /// For tests and vectors, which give the keys directly.
    pub fn from_bytes(profile: Id, root: [u8; 64], kek: [u8; 32]) -> Self {
        Self { root: RootKey::from_bytes(profile, root), kek: Zeroizing::new(kek) }
    }

    pub fn root(&self) -> &RootKey {
        &self.root
    }

    pub fn fingerprint(&self) -> String {
        self.root.fingerprint()
    }
}

/// High Security needs the recovery secret, and Standard must not be handed one and seem to use it.
pub(crate) fn secret_for(mode: SecurityMode, secret: Option<&RecoverySecret>) -> Result<Option<&RecoverySecret>> {
    match (mode, secret) {
        (SecurityMode::HighSecurity, None) => Err(Error::NeedsRecoverySecret),
        (SecurityMode::Standard, Some(_)) => Err(Error::UnexpectedRecoverySecret),
        _ => Ok(secret),
    }
}

pub(crate) fn derive_kek(
    master: &str,
    secret: Option<&RecoverySecret>,
    settings: &Argon2Settings,
) -> Result<Zeroizing<[u8; 32]>> {
    let out = argon2id(master, secret, settings)?;
    Ok(kmac256(&*out, &[], VAULT_KEK))
}

/// Argon2id as in RFC 9106: the NFC master password as `P`, the recovery secret as `K`.
fn argon2id(master: &str, secret: Option<&RecoverySecret>, settings: &Argon2Settings) -> Result<Zeroizing<[u8; 64]>> {
    if master.is_empty() {
        return Err(Error::EmptyMaster);
    }
    let memory = settings.memory()?;
    // NFC makes UTF-8 at most three times as long, so this never moves and leaves a copy behind.
    let mut normalized = Zeroizing::new(String::with_capacity(master.len() * 3));
    normalized.extend(master.nfc());
    let params = Params::new(memory.mib() * 1024, ITERATIONS, PARALLELISM, Some(64)).expect("valid parameters");
    let argon2 = match secret {
        Some(secret) => Argon2::new_with_secret(secret.as_bytes(), Algorithm::Argon2id, Version::V0x13, params)
            .expect("a 32-byte secret"),
        None => Argon2::new(Algorithm::Argon2id, Version::V0x13, params),
    };
    // Our own blocks, so they can be wiped: they are enough to redo the last steps.
    let count = argon2.params().block_count();
    let mut blocks = Vec::new();
    blocks.try_reserve_exact(count).map_err(|_| Error::OutOfMemory)?;
    blocks.resize(count, Block::new());
    let mut out = Zeroizing::new([0; 64]);
    let done = argon2.hash_password_into_with_memory(normalized.as_bytes(), &settings.salt.0, &mut *out, &mut blocks);
    blocks.iter_mut().for_each(Zeroize::zeroize);
    done.expect("salt and output lengths are valid");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use argon2::{AssociatedData, ParamsBuilder};

    use super::*;

    /// RFC 9106, section 5.3. Proves the library computes Argon2id with a secret input as standardized.
    #[test]
    fn rfc_9106_argon2id_test_vector() {
        let params = ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .data(AssociatedData::new(&[4; 12]).unwrap())
            .build()
            .unwrap();
        let mut out = [0; 32];
        Argon2::new_with_secret(&[3; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into(&[1; 32], &[2; 16], &mut out)
            .unwrap();
        let hex: String = out.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659");
    }
}
