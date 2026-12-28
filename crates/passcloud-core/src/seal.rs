//! The vault format, version 4.
//!
//! A random data key locks the items. The data key is itself locked by a key from the master password,
//! so that key's settings can change without touching a password or an item.

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};
use zeroize::Zeroizing;

use crate::{Argon2Settings, Error, Id, Item, Profile, ProfileFile, Result, encode::Fields, kmac::kmac256};

pub(crate) const VERSION: u32 = 4;
const FORMAT: &str = "passcloud-vault";
const PAD: usize = 512;
const RECORD_KEY: &str = "passcloud.kmac.v1.record";

/// `vault.json`. Not secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Header {
    format: String,
    version: u32,
    pub vault_id: Id,
    /// Goes up each time the vault key settings change, which tells an older `vault.json` from a newer one.
    pub revision: u32,
    pub profile: Profile,
    /// The Argon2id settings of the key that wraps the data key.
    pub kdf: Argon2Settings,
    /// The data key, encrypted. Opening it is what proves the master password right.
    key: Sealed,
    /// SHA3-256 of everything above: tells a damaged file from a wrong master password. It is no defense
    /// against someone who changes the file on purpose; the encryption of `key` covers that.
    checksum: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sealed {
    iv: String,
    ct: String,
}

impl Header {
    pub(crate) fn new(
        vault_id: Id,
        profile: Profile,
        kdf: Argon2Settings,
        kek: &[u8; 32],
        data_key: &[u8; 32],
        revision: u32,
    ) -> Self {
        let mut header = Self {
            format: FORMAT.into(),
            version: VERSION,
            vault_id,
            revision,
            profile,
            kdf,
            key: Sealed { iv: String::new(), ct: String::new() },
            checksum: String::new(),
        };
        header.key = seal(kek, data_key, &header.authenticated());
        header.checksum = header.digest();
        header
    }

    pub fn parse(text: &str) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::NotAVaultFile)?;
        if value["format"] != FORMAT {
            return Err(Error::NotAVaultFile);
        }
        if value["version"] != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        // Made before profiles existed. Its passwords came from a derivation that is gone.
        if value.get("check").is_some() {
            return Err(Error::Prerelease);
        }
        let header: Self = serde_json::from_value(value).map_err(|_| Error::DamagedHeader)?;
        header.validate()?;
        Ok(header)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.format != FORMAT || self.version != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        self.profile.validate()?;
        self.kdf.memory()?;
        if self.checksum == self.digest() { Ok(()) } else { Err(Error::DamagedHeader) }
    }

    /// Whether this is a later `vault.json` of the same vault than `other`.
    pub(crate) fn supersedes(&self, other: &Self) -> bool {
        self.vault_id == other.vault_id && self.profile == other.profile && self.revision > other.revision
    }

    /// What unlocking and exporting a profile need.
    pub fn setup(&self) -> ProfileFile {
        ProfileFile::from_parts(self.profile.clone(), self.kdf)
    }

    pub(crate) fn open_data_key(&self, kek: &[u8; 32]) -> Result<Zeroizing<[u8; 32]>> {
        let plain = open(kek, &self.key, &self.authenticated()).ok_or(Error::WrongMaster)?;
        let key: [u8; 32] = plain.as_slice().try_into().map_err(|_| Error::DamagedHeader)?;
        Ok(Zeroizing::new(key))
    }

    /// Every field that matters, so that none can be changed without the data key failing to open.
    fn authenticated(&self) -> Vec<u8> {
        let fields =
            Fields::new("passcloud.vault-header").u32(self.version).str(self.vault_id.as_str()).u32(self.revision);
        self.kdf.encode(self.profile.encode(fields)).finish()
    }

    fn digest(&self) -> String {
        let bytes = Fields::new("passcloud.vault-header.checksum")
            .bytes(&self.authenticated())
            .str(&self.key.iv)
            .str(&self.key.ct)
            .finish();
        BASE64_STANDARD.encode(Sha3_256::digest(bytes))
    }
}

/// AES-256-GCM with a random 96-bit nonce and a 128-bit tag.
fn seal(key: &[u8; 32], plain: &[u8], context: &[u8]) -> Sealed {
    let mut iv = [0; 12];
    getrandom::fill(&mut iv).expect("the system has random numbers");
    let ct = Aes256Gcm::new(key.into())
        .encrypt(&iv.into(), Payload { msg: plain, aad: context })
        .expect("the text is short enough");
    Sealed { iv: BASE64_STANDARD.encode(iv), ct: BASE64_STANDARD.encode(ct) }
}

fn open(key: &[u8; 32], sealed: &Sealed, context: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let iv: [u8; 12] = BASE64_STANDARD.decode(&sealed.iv).ok()?.try_into().ok()?;
    let ct = BASE64_STANDARD.decode(&sealed.ct).ok()?;
    Aes256Gcm::new(key.into()).decrypt(&iv.into(), Payload { msg: &ct, aad: context }).ok().map(Zeroizing::new)
}

/// `items/<id>.pc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ItemFile {
    v: u32,
    /// New for every write, and gives that write its own key.
    salt: String,
    #[serde(flatten)]
    sealed: SealedFields,
}

/// `attachments/<id>.<index>.pc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChunkFile {
    v: u32,
    /// When the content was added. Authenticated.
    pub added: u64,
    salt: String,
    iv: String,
    ct: String,
}

/// `serde` cannot flatten into a type that refuses unknown fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SealedFields {
    iv: String,
    ct: String,
}

/// An open vault's data key.
pub(crate) struct DataKey {
    pub(crate) key: Zeroizing<[u8; 32]>,
    pub(crate) vault_id: Id,
}

impl DataKey {
    pub fn random(vault_id: Id) -> Self {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *key).expect("the system has random numbers");
        Self { key, vault_id }
    }

    /// A key for one write of one item. No AES key is ever used twice, so devices that cannot see each
    /// other, or a vault restored from a backup, can never repeat a key and nonce, and no count of
    /// encryptions has to be kept.
    fn record_key(&self, id: &Id, salt: &[u8]) -> Zeroizing<[u8; 32]> {
        let input = Fields::new("passcloud.record").str(self.vault_id.as_str()).str(id.as_str()).bytes(salt).finish();
        kmac256(&*self.key, &input, RECORD_KEY)
    }

    /// Ties a file to its vault and ID, so one cannot be passed off as another.
    fn item_context(&self, id: &Id) -> Vec<u8> {
        Fields::new("passcloud.item").u32(VERSION).str(self.vault_id.as_str()).str(id.as_str()).finish()
    }

    pub fn seal_item(&self, item: &Item) -> ItemFile {
        let json = Zeroizing::new(serde_json::to_vec(item).expect("an item is valid JSON"));
        // Rounded up, so a file's size says little about what is in it.
        let mut plain = Zeroizing::new(Vec::with_capacity((4 + json.len()).next_multiple_of(PAD)));
        plain.extend_from_slice(&u32::try_from(json.len()).expect("an item under 4 GB").to_be_bytes());
        plain.extend_from_slice(&json);
        let padded = plain.len().next_multiple_of(PAD);
        plain.resize(padded, 0);
        let mut salt = [0; 32];
        getrandom::fill(&mut salt).expect("the system has random numbers");
        let Sealed { iv, ct } = seal(&self.record_key(&item.id, &salt), &plain, &self.item_context(&item.id));
        ItemFile { v: VERSION, salt: BASE64_STANDARD.encode(salt), sealed: SealedFields { iv, ct } }
    }

    pub fn open_item(&self, id: &Id, file: &ItemFile) -> Result<Item> {
        let damaged = || Error::DamagedItem(id.clone());
        if file.v != VERSION {
            return Err(damaged());
        }
        let salt = BASE64_STANDARD.decode(&file.salt).map_err(|_| damaged())?;
        if salt.len() != 32 {
            return Err(damaged());
        }
        let sealed = Sealed { iv: file.sealed.iv.clone(), ct: file.sealed.ct.clone() };
        let plain = open(&self.record_key(id, &salt), &sealed, &self.item_context(id)).ok_or_else(damaged)?;
        let (length, rest) = plain.split_first_chunk().ok_or_else(damaged)?;
        let json = rest.get(..u32::from_be_bytes(*length) as usize).ok_or_else(damaged)?;
        let item: Item = serde_json::from_slice(json).map_err(|_| damaged())?;
        if item.id == *id { Ok(item.upgrade()) } else { Err(damaged()) }
    }

    /// A key for one write of one attachment chunk.
    fn chunk_key(&self, id: &Id, salt: &[u8]) -> Zeroizing<[u8; 32]> {
        let input = Fields::new("passcloud.chunk-key").str(self.vault_id.as_str()).str(id.as_str()).bytes(salt);
        kmac256(&*self.key, &input.finish(), RECORD_KEY)
    }

    /// Ties a chunk to its vault, content, place and number of places, so chunks cannot be moved, swapped,
    /// left out or added.
    fn chunk_context(&self, id: &Id, index: u32, total: u32, added: u64) -> Vec<u8> {
        let fields = Fields::new("passcloud.chunk").u32(VERSION).str(self.vault_id.as_str()).str(id.as_str());
        fields.u32(index).u32(total).u64(added).finish()
    }

    /// Bytes a chunk of `length` bytes of content holds: rounded up like items.
    pub fn padded(length: usize) -> usize {
        length.max(1).next_multiple_of(PAD)
    }

    pub fn seal_chunk(&self, id: &Id, index: u32, total: u32, added: u64, content: &[u8]) -> ChunkFile {
        let mut plain = Zeroizing::new(Vec::with_capacity(Self::padded(content.len())));
        plain.extend_from_slice(content);
        plain.resize(Self::padded(content.len()), 0);
        let mut salt = [0; 32];
        getrandom::fill(&mut salt).expect("the system has random numbers");
        let context = self.chunk_context(id, index, total, added);
        let Sealed { iv, ct } = seal(&self.chunk_key(id, &salt), &plain, &context);
        ChunkFile { v: VERSION, added, salt: BASE64_STANDARD.encode(salt), iv, ct }
    }

    /// The padded content, or `None` if the file is not that chunk of that content of this vault.
    pub fn open_chunk(&self, id: &Id, index: u32, total: u32, file: &ChunkFile) -> Option<Zeroizing<Vec<u8>>> {
        let salt = BASE64_STANDARD.decode(&file.salt).ok().filter(|s| file.v == VERSION && s.len() == 32)?;
        let sealed = Sealed { iv: file.iv.clone(), ct: file.ct.clone() };
        open(&self.chunk_key(id, &salt), &sealed, &self.chunk_context(id, index, total, file.added))
    }

    fn local_context(&self, name: &str) -> Fields {
        Fields::new("passcloud.local").u32(VERSION).str(self.vault_id.as_str()).str(name)
    }

    /// Encrypts something this device keeps about the vault and never syncs, such as usage history.
    pub fn seal_local(&self, name: &str, plain: &[u8]) -> String {
        let mut salt = [0; 32];
        getrandom::fill(&mut salt).expect("the system has random numbers");
        let key = kmac256(&*self.key, &self.local_context(name).bytes(&salt).finish(), RECORD_KEY);
        let Sealed { iv, ct } = seal(&key, plain, &self.local_context(name).finish());
        let file = ItemFile { v: VERSION, salt: BASE64_STANDARD.encode(salt), sealed: SealedFields { iv, ct } };
        serde_json::to_string(&file).expect("valid JSON")
    }

    /// `None` if it was not sealed by this vault under this name.
    pub fn open_local(&self, name: &str, text: &str) -> Option<Zeroizing<Vec<u8>>> {
        let file: ItemFile = serde_json::from_str(text).ok()?;
        let salt = BASE64_STANDARD.decode(&file.salt).ok().filter(|s| file.v == VERSION && s.len() == 32)?;
        let key = kmac256(&*self.key, &self.local_context(name).bytes(&salt).finish(), RECORD_KEY);
        let sealed = Sealed { iv: file.sealed.iv, ct: file.sealed.ct };
        open(&key, &sealed, &self.local_context(name).finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Memory, Salt, Secret, SecurityMode, SiteConfig, SiteRecipe};

    fn data_key(byte: u8, vault: u8) -> DataKey {
        DataKey { key: Zeroizing::new([byte; 32]), vault_id: Id::from_bytes([vault; 16]) }
    }

    #[test]
    fn local_data_opens_only_for_its_vault_and_name() {
        let key = data_key(1, 2);
        let sealed = key.seal_local("usage", b"history");
        assert!(!sealed.contains("history"));
        assert_eq!(key.open_local("usage", &sealed).unwrap().as_slice(), b"history");
        assert!(key.open_local("other", &sealed).is_none());
        assert!(data_key(1, 3).open_local("usage", &sealed).is_none());
        assert!(data_key(9, 2).open_local("usage", &sealed).is_none());
    }

    fn header(kek: u8) -> Header {
        let settings = |salt| Argon2Settings::with_salt(Memory::Mib64, Salt([salt; 16]));
        let profile = Profile::new(Id::from_bytes([1; 16]), SecurityMode::Standard, settings(2));
        Header::new(Id::from_bytes([3; 16]), profile, settings(4), &[kek; 32], &[5; 32], 1)
    }

    /// A header with one field changed and the checksum made to match, as someone tampering would.
    fn forged(change: impl FnOnce(&mut Header)) -> Header {
        let mut header = header(7);
        change(&mut header);
        header.checksum = header.digest();
        Header::parse(&serde_json::to_string(&header).unwrap()).unwrap()
    }

    #[test]
    fn only_the_right_key_and_an_untouched_header_give_the_data_key() {
        let header = header(7);
        assert_eq!(*header.open_data_key(&[7; 32]).unwrap(), [5; 32]);
        assert_eq!(header.open_data_key(&[8; 32]).err(), Some(Error::WrongMaster));
        let settings = Argon2Settings::with_salt(Memory::Mib64, Salt([9; 16]));
        let bigger = Argon2Settings::with_salt(Memory::Mib128, header.kdf.salt);
        for tampered in [
            forged(|h| h.vault_id = Id::from_bytes([9; 16])),
            forged(|h| h.profile.profile_id = Id::from_bytes([9; 16])),
            forged(|h| h.profile.security_mode = SecurityMode::HighSecurity),
            forged(|h| h.profile.argon2 = settings),
            forged(|h| h.kdf = settings),
            forged(|h| h.kdf = bigger),
        ] {
            assert_eq!(tampered.open_data_key(&[7; 32]).err(), Some(Error::WrongMaster), "{tampered:?}");
        }
    }

    #[test]
    fn damage_is_told_apart_from_a_wrong_password() {
        let good = serde_json::to_string(&header(7)).unwrap();
        let at = good.find("\"ct\":\"").unwrap() + 6;
        let swapped = if &good[at..=at] == "A" { "B" } else { "A" };
        let flipped = format!("{}{swapped}{}", &good[..at], &good[at + 1..]);
        assert_eq!(Header::parse(&flipped), Err(Error::DamagedHeader));
        assert_eq!(Header::parse(&good[..good.len() - 2]), Err(Error::NotAVaultFile));
        assert_eq!(Header::parse(&good.replace("\"version\":4", "\"version\":5")), Err(Error::UnsupportedVersion));
        assert_eq!(Header::parse(&good.replace("kmac-1", "kmac-9")), Err(Error::DamagedHeader));
        let old = r#"{"format":"passcloud-vault","version":4,"vaultId":"a","check":{"iv":"","ct":""}}"#;
        assert_eq!(Header::parse(old), Err(Error::Prerelease));
    }

    #[test]
    fn an_item_opens_only_where_it_belongs() {
        let item = Item::kept("Wi-Fi", "", Secret::new("hunter2"));
        let file = data_key(7, 1).seal_item(&item);
        assert_eq!(data_key(7, 1).open_item(&item.id, &file), Ok(item.clone()));
        let other = Id::random();
        assert_eq!(data_key(7, 1).open_item(&other, &file), Err(Error::DamagedItem(other)));
        for wrong in [data_key(7, 2), data_key(8, 1)] {
            assert!(wrong.open_item(&item.id, &file).is_err());
        }
        let flip = |text: &str, at: usize| {
            let mut bytes = BASE64_STANDARD.decode(text).unwrap();
            bytes[at] ^= 1;
            BASE64_STANDARD.encode(bytes)
        };
        let cut = |text: &str| BASE64_STANDARD.encode(&BASE64_STANDARD.decode(text).unwrap()[..8]);
        for broken in [
            ItemFile { salt: flip(&file.salt, 0), ..file.clone() },
            ItemFile { salt: cut(&file.salt), ..file.clone() },
            ItemFile { sealed: SealedFields { iv: flip(&file.sealed.iv, 0), ..file.sealed.clone() }, ..file.clone() },
            ItemFile { sealed: SealedFields { iv: cut(&file.sealed.iv), ..file.sealed.clone() }, ..file.clone() },
            ItemFile { sealed: SealedFields { ct: flip(&file.sealed.ct, 9), ..file.sealed.clone() }, ..file.clone() },
            ItemFile { sealed: SealedFields { ct: cut(&file.sealed.ct), ..file.sealed.clone() }, ..file.clone() },
            ItemFile { sealed: SealedFields { ct: "not base64!".into(), ..file.sealed.clone() }, ..file.clone() },
            ItemFile { v: 5, ..file.clone() },
        ] {
            assert!(data_key(7, 1).open_item(&item.id, &broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn every_write_has_its_own_key_and_sizes_are_rounded() {
        let item = Item::derived(SiteRecipe::new(Id::random(), SiteConfig::new("x.com", "me")));
        let (a, b) = (data_key(7, 1).seal_item(&item), data_key(7, 1).seal_item(&item));
        assert!(a.salt != b.salt && a.sealed.iv != b.sealed.iv && a.sealed.ct != b.sealed.ct);
        assert_eq!((BASE64_STANDARD.decode(a.sealed.ct).unwrap().len() - 16) % PAD, 0);
    }
}
