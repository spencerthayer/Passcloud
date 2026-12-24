use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Error, Id, Item, MasterKey, Result, stream::subkey};

const VERSION: u32 = 4;
const PAD: usize = 512;
const CANARY: &[u8] = b"passcloud";

/// `vault.json`. Not secret. `check` tells a wrong master password before any item is touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Header {
    format: String,
    version: u32,
    pub vault_id: Id,
    check: Sealed,
}

/// `items/<id>.pc`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ItemFile {
    v: u32,
    #[serde(flatten)]
    sealed: Sealed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Sealed {
    iv: String,
    ct: String,
}

pub(crate) struct VaultKey {
    cipher: Aes256Gcm,
    vault_id: Id,
}

impl VaultKey {
    pub fn new(master: &MasterKey, vault_id: Id) -> Self {
        let key = subkey(master.as_bytes(), &format!("passcloud-v4/vault/{vault_id}"));
        Self { cipher: Aes256Gcm::new((&*key).into()), vault_id }
    }

    pub fn create_header(&self) -> Header {
        Header {
            format: "passcloud-vault".into(),
            version: VERSION,
            vault_id: self.vault_id.clone(),
            check: self.seal(CANARY, &self.header_context()),
        }
    }

    /// The key for an existing vault, once its header proves the master password is the right one.
    pub fn unlock(master: &MasterKey, header: &Header) -> Result<Self> {
        let key = Self::new(master, header.vault_id.clone());
        let check = key.open(&header.check, &key.header_context()).ok_or(Error::WrongMaster)?;
        if **check == *CANARY { Ok(key) } else { Err(Error::WrongMaster) }
    }

    pub fn seal_item(&self, item: &Item) -> ItemFile {
        let json = Zeroizing::new(serde_json::to_vec(item).expect("an item is valid JSON"));
        // Rounded up, so a file's size says little about what is in it.
        let mut plain = Zeroizing::new(Vec::with_capacity((4 + json.len()).next_multiple_of(PAD)));
        plain.extend_from_slice(&u32::try_from(json.len()).expect("an item under 4 GB").to_be_bytes());
        plain.extend_from_slice(&json);
        let padded = plain.len().next_multiple_of(PAD);
        plain.resize(padded, 0);
        ItemFile { v: VERSION, sealed: self.seal(&plain, &self.item_context(&item.id)) }
    }

    pub fn open_item(&self, id: &Id, file: &ItemFile) -> Result<Item> {
        let damaged = || Error::DamagedItem(id.clone());
        let plain = self.open(&file.sealed, &self.item_context(id)).ok_or_else(damaged)?;
        let (length, rest) = plain.split_first_chunk().ok_or_else(damaged)?;
        let json = rest.get(..u32::from_be_bytes(*length) as usize).ok_or_else(damaged)?;
        let item: Item = serde_json::from_slice(json).map_err(|_| damaged())?;
        if item.id == *id { Ok(item) } else { Err(damaged()) }
    }

    fn header_context(&self) -> String {
        format!("passcloud-vault-v4|{}", self.vault_id)
    }

    /// Ties a file to its vault and ID, so one cannot be passed off as another.
    fn item_context(&self, id: &Id) -> String {
        format!("passcloud-item-v4|{}|{id}", self.vault_id)
    }

    fn seal(&self, plain: &[u8], context: &str) -> Sealed {
        let mut iv = [0; 12];
        getrandom::fill(&mut iv).expect("the system has random numbers");
        let ct = self
            .cipher
            .encrypt(&iv.into(), Payload { msg: plain, aad: context.as_bytes() })
            .expect("the text is short enough");
        Sealed { iv: BASE64_STANDARD.encode(iv), ct: BASE64_STANDARD.encode(ct) }
    }

    fn open(&self, sealed: &Sealed, context: &str) -> Option<Zeroizing<Vec<u8>>> {
        let iv: [u8; 12] = BASE64_STANDARD.decode(&sealed.iv).ok()?.try_into().ok()?;
        let ct = BASE64_STANDARD.decode(&sealed.ct).ok()?;
        self.cipher.decrypt(&iv.into(), Payload { msg: &ct, aad: context.as_bytes() }).ok().map(Zeroizing::new)
    }
}

impl Header {
    pub fn parse(text: &str) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::NotAVaultFile)?;
        if value["format"] != "passcloud-vault" {
            return Err(Error::NotAVaultFile);
        }
        if value["version"] != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        serde_json::from_value(value).map_err(|_| Error::NotAVaultFile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Secret, SiteConfig, V3Recipe};

    fn key(byte: u8, vault: u8) -> VaultKey {
        VaultKey::new(&MasterKey::from_bytes([byte; 32]), Id::from_bytes([vault; 16]))
    }

    #[test]
    fn the_header_tells_a_wrong_master_password() {
        let header = Header::parse(&serde_json::to_string(&key(7, 1).create_header()).unwrap()).unwrap();
        assert!(VaultKey::unlock(&MasterKey::from_bytes([7; 32]), &header).is_ok());
        assert_eq!(VaultKey::unlock(&MasterKey::from_bytes([8; 32]), &header).err(), Some(Error::WrongMaster));
    }

    #[test]
    fn an_item_opens_only_where_it_belongs() {
        let item = Item::kept("Wi-Fi", "", Secret::new("hunter2"));
        let file = key(7, 1).seal_item(&item);
        assert_eq!(key(7, 1).open_item(&item.id, &file), Ok(item.clone()));
        let other = Id::random();
        assert_eq!(key(7, 1).open_item(&other, &file), Err(Error::DamagedItem(other)));
        for wrong in [key(7, 2), key(8, 1)] {
            assert!(wrong.open_item(&item.id, &file).is_err());
        }
        let mut ct = BASE64_STANDARD.decode(&file.sealed.ct).unwrap();
        ct[9] ^= 1;
        let sealed = Sealed { ct: BASE64_STANDARD.encode(ct), ..file.sealed.clone() };
        assert!(key(7, 1).open_item(&item.id, &ItemFile { v: 4, sealed }).is_err());
    }

    #[test]
    fn sizes_are_rounded_and_no_two_files_are_alike() {
        let item = Item::derived(V3Recipe::new(SiteConfig::new("x.com", "me")));
        let (a, b) = (key(7, 1).seal_item(&item), key(7, 1).seal_item(&item));
        assert_ne!(a.sealed, b.sealed);
        assert_eq!((BASE64_STANDARD.decode(a.sealed.ct).unwrap().len() - 16) % PAD, 0);
    }
}
