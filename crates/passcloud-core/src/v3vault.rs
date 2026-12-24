use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Deserialize;
use zeroize::Zeroizing;

use crate::{Error, MasterKey, Result, SiteConfig, stream::subkey};

/// A v3 backup file, or the browser's saved copy, which has the same form. v4 never writes it.
#[derive(Deserialize)]
struct Sealed {
    format: String,
    version: u32,
    iv: String,
    data: String,
}

#[derive(Deserialize)]
struct Vault {
    version: u32,
    sites: Vec<SiteConfig>,
}

/// The saved sites in a v3 backup.
pub fn open_v3_backup(key: &MasterKey, text: &str) -> Result<Vec<SiteConfig>> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::NotAVaultFile)?;
    let sealed: Sealed = serde_json::from_value(value).map_err(|_| Error::NotAV3VaultFile)?;
    if sealed.format != "passcloud-vault" || sealed.version != 3 {
        return Err(Error::NotAV3VaultFile);
    }
    let decode = |text: &str| BASE64_STANDARD.decode(text).map_err(|_| Error::WrongMasterOrDamaged);
    let iv: [u8; 12] = decode(&sealed.iv)?.try_into().map_err(|_| Error::WrongMasterOrDamaged)?;
    let data = decode(&sealed.data)?;
    let vault_key = subkey(key.as_bytes(), "passcloud-v3/vault");
    let plain = Aes256Gcm::new((&*vault_key).into())
        .decrypt(&iv.into(), Payload { msg: &data, aad: b"passcloud-vault-v3" })
        .map(Zeroizing::new)
        .map_err(|_| Error::WrongMasterOrDamaged)?;
    let vault: Vault = serde_json::from_slice(&plain).map_err(|_| Error::WrongMasterOrDamaged)?;
    if vault.version != 3 {
        return Err(Error::UnsupportedVersion);
    }
    Ok(vault.sites)
}
