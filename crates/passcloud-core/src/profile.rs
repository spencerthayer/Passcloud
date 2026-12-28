//! What a person needs besides the master password: the derivation profile, and in High Security mode a
//! recovery secret.
//!
//! A profile is public and never changes once a password has been made with it. Anything that would change
//! its passwords makes a new profile.

use std::fmt;

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha3::{Digest, Sha3_256};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    Error, Id, Result, Settings,
    encode::{Fields, base32, unbase32},
};

/// A derivation suite: every algorithm and constant between the master password and a password.
/// The name is part of the protocol and never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Suite {
    #[serde(rename = "passcloud-kmac-1")]
    Kmac1,
}

impl Suite {
    pub fn id(self) -> &'static str {
        match self {
            Self::Kmac1 => "passcloud-kmac-1",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecurityMode {
    /// Master password and profile.
    Standard,
    /// Master password, profile and recovery secret.
    HighSecurity,
}

impl SecurityMode {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::HighSecurity => "highSecurity",
        }
    }
}

/// The Argon2id memory sizes this version accepts. All use 3 passes over 4 lanes (RFC 9106, section 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Memory {
    /// RFC 9106's second recommended option. Fits every platform.
    #[default]
    Mib64,
    Mib128,
    Mib256,
}

impl Memory {
    pub const ALL: [Self; 3] = [Self::Mib64, Self::Mib128, Self::Mib256];

    pub fn mib(self) -> u32 {
        match self {
            Self::Mib64 => 64,
            Self::Mib128 => 128,
            Self::Mib256 => 256,
        }
    }

    pub fn from_mib(mib: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|memory| memory.mib() == mib)
    }
}

pub(crate) const ITERATIONS: u32 = 3;
pub(crate) const PARALLELISM: u32 = 4;
const ARGON2_VERSION: u32 = 19;
const OUTPUT: u32 = 64;

/// 128 random bits. Not secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Salt(pub [u8; 16]);

impl Serialize for Salt {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&BASE64_STANDARD.encode(self.0))
    }
}

impl<'de> Deserialize<'de> for Salt {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let bytes = BASE64_STANDARD.decode(text).map_err(serde::de::Error::custom)?;
        bytes.try_into().map(Self).map_err(|_| serde::de::Error::custom("a salt is 16 bytes"))
    }
}

/// One use of Argon2id, written out in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Argon2Settings {
    version: u32,
    #[serde(rename = "memoryKiB")]
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
    output_bytes: u32,
    pub salt: Salt,
}

impl Argon2Settings {
    /// With a new random salt.
    pub fn new(memory: Memory) -> Self {
        let mut salt = [0; 16];
        getrandom::fill(&mut salt).expect("the system has random numbers");
        Self::with_salt(memory, Salt(salt))
    }

    pub fn with_salt(memory: Memory, salt: Salt) -> Self {
        Self {
            version: ARGON2_VERSION,
            memory_kib: memory.mib() * 1024,
            iterations: ITERATIONS,
            parallelism: PARALLELISM,
            output_bytes: OUTPUT,
            salt,
        }
    }

    /// Refuses anything but the supported sizes, before any memory is set aside. A file cannot ask for
    /// terabytes, and cannot quietly make guessing cheap.
    pub fn memory(&self) -> Result<Memory> {
        Memory::ALL
            .into_iter()
            .find(|memory| *self == Self::with_salt(*memory, self.salt))
            .ok_or(Error::UnsupportedSettings)
    }

    pub(crate) fn encode(&self, fields: Fields) -> Fields {
        fields
            .u32(self.version)
            .u32(self.memory_kib)
            .u32(self.iterations)
            .u32(self.parallelism)
            .u32(self.output_bytes)
            .bytes(&self.salt.0)
    }
}

const PROFILE_VERSION: u32 = 1;

/// Everything that decides the passwords, besides the secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    version: u32,
    pub profile_id: Id,
    pub suite: Suite,
    pub security_mode: SecurityMode,
    pub argon2: Argon2Settings,
}

impl Profile {
    pub fn new(profile_id: Id, security_mode: SecurityMode, argon2: Argon2Settings) -> Self {
        Self { version: PROFILE_VERSION, profile_id, suite: Suite::Kmac1, security_mode, argon2 }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.version != PROFILE_VERSION {
            return Err(Error::UnsupportedVersion);
        }
        self.argon2.memory().map(drop)
    }

    pub fn memory(&self) -> Memory {
        self.argon2.memory().unwrap_or_default()
    }

    pub(crate) fn encode(&self, fields: Fields) -> Fields {
        let fields =
            fields.u32(self.version).str(self.profile_id.as_str()).str(self.suite.id()).str(self.security_mode.id());
        self.argon2.encode(fields)
    }
}

const PROFILE_FORMAT: &str = "passcloud-profile";

/// A profile with the vault key settings, as exported to set up another device. Holds no secret and
/// nothing a guessed password could be tested against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileFile {
    format: String,
    pub profile: Profile,
    /// A second, independent Argon2id for the key that locks the vault. It can change without changing
    /// any password.
    pub vault_kdf: Argon2Settings,
    /// So that a device set up from this file alone reads names as this one does.
    #[serde(default)]
    pub settings: Settings,
}

impl ProfileFile {
    pub fn from_parts(profile: Profile, vault_kdf: Argon2Settings) -> Self {
        Self { format: PROFILE_FORMAT.into(), profile, vault_kdf, settings: Settings::default() }
    }

    /// A new profile with random salts.
    pub fn new(mode: SecurityMode, memory: Memory) -> Self {
        let profile = Profile::new(Id::random(), mode, Argon2Settings::new(memory));
        Self::from_parts(profile, Argon2Settings::new(memory))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::NotAProfile)?;
        if value["format"] != PROFILE_FORMAT {
            return Err(Error::NotAProfile);
        }
        let file: Self = serde_json::from_value(value).map_err(|_| Error::UnsupportedVersion)?;
        file.validate()?;
        Ok(file)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.profile.validate()?;
        self.vault_kdf.memory().map(drop)
    }

    pub fn to_json(&self) -> String {
        crate::session::json(self)
    }
}

const RECOVERY_PREFIX: &str = "PC1";

/// 256 random bits that High Security mode needs besides the master password. Never saved by Passcloud.
/// Wiped when dropped, and never printed by accident.
pub struct RecoverySecret(Zeroizing<[u8; 32]>);

impl RecoverySecret {
    pub fn generate() -> Self {
        let mut bytes = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *bytes).expect("the system has random numbers");
        Self(bytes)
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub(crate) fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Four characters that catch a mistyped one.
    fn check(bytes: &[u8; 32]) -> String {
        let input = Zeroizing::new(Fields::new("passcloud.recovery-secret").bytes(bytes).finish());
        let hash = Sha3_256::digest(&*input);
        base32(&hash[..5])[..4].to_owned()
    }

    /// The text to write down: `PC1-XXXX-…`, 14 groups of four.
    pub fn reveal(&self) -> Zeroizing<String> {
        let mut body = Zeroizing::new(base32(&*self.0));
        body.push_str(&Self::check(&self.0));
        body.make_ascii_uppercase();
        let mut text = Zeroizing::new(String::from(RECOVERY_PREFIX));
        for (i, c) in body.chars().enumerate() {
            if i % 4 == 0 {
                text.push('-');
            }
            text.push(c);
        }
        text
    }

    /// Accepts what [`RecoverySecret::reveal`] writes, in any case, with or without spaces and dashes.
    pub fn parse(text: &str) -> Result<Self> {
        let mut plain: Zeroizing<String> =
            Zeroizing::new(text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect());
        plain.make_ascii_lowercase();
        let body = plain.strip_prefix("pc1").ok_or(Error::BadRecoverySecret)?;
        let (data, check) = body.split_at_checked(52).ok_or(Error::BadRecoverySecret)?;
        let mut bytes = Zeroizing::new([0; 32]);
        unbase32(data, &mut *bytes).ok_or(Error::BadRecoverySecret)?;
        if Self::check(&bytes) != check {
            bytes.zeroize();
            return Err(Error::BadRecoverySecret);
        }
        Ok(Self(bytes))
    }
}

impl fmt::Debug for RecoverySecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoverySecret([hidden])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recovery_secret_survives_being_copied_by_hand() {
        let secret = RecoverySecret::from_bytes(std::array::from_fn(|i| i as u8));
        let text = secret.reveal();
        assert_eq!(text.len(), 3 + 14 * 5);
        for typed in [text.to_string(), text.to_lowercase().replace('-', " "), format!("  {}\n", *text)] {
            assert_eq!(RecoverySecret::parse(&typed).unwrap().as_bytes(), secret.as_bytes());
        }
        let mut wrong: Vec<char> = text.chars().collect();
        wrong[5] = if wrong[5] == 'B' { 'C' } else { 'B' };
        for bad in [wrong.iter().collect::<String>(), text[..text.len() - 1].to_owned(), "PC1".into(), "é".repeat(80)]
        {
            assert_eq!(RecoverySecret::parse(&bad).err(), Some(Error::BadRecoverySecret), "{bad}");
        }
        assert_eq!(format!("{secret:?}"), "RecoverySecret([hidden])");
    }

    #[test]
    fn a_profile_file_round_trips_and_salts_are_new_each_time() {
        let file = ProfileFile::new(SecurityMode::HighSecurity, Memory::Mib256);
        assert_eq!(ProfileFile::parse(&file.to_json()), Ok(file.clone()));
        assert_ne!(file.profile.argon2.salt, file.vault_kdf.salt);
        assert_ne!(
            file.profile.argon2.salt,
            ProfileFile::new(SecurityMode::Standard, Memory::Mib64).profile.argon2.salt
        );
    }

    #[test]
    fn unreasonable_or_unknown_settings_are_refused() {
        let good = ProfileFile::new(SecurityMode::Standard, Memory::Mib64).to_json();
        for (from, to, want) in [
            ("\"memoryKiB\":65536", "\"memoryKiB\":4294967295", Error::UnsupportedSettings),
            ("\"memoryKiB\":65536", "\"memoryKiB\":8", Error::UnsupportedSettings),
            ("\"iterations\":3", "\"iterations\":1000000", Error::UnsupportedSettings),
            ("\"parallelism\":4", "\"parallelism\":1", Error::UnsupportedSettings),
            ("\"outputBytes\":64", "\"outputBytes\":32", Error::UnsupportedSettings),
            ("passcloud-kmac-1", "passcloud-kmac-2", Error::UnsupportedVersion),
            ("\"standard\"", "\"legacy\"", Error::UnsupportedVersion),
            ("\"suite\"", "\"pepper\":1,\"suite\"", Error::UnsupportedVersion),
            ("\"version\":1,", "\"version\":2,", Error::UnsupportedVersion),
            ("passcloud-profile", "something", Error::NotAProfile),
        ] {
            let changed = good.replacen(from, to, 1);
            assert_ne!(changed, good, "{from}");
            assert_eq!(ProfileFile::parse(&changed), Err(want), "{to}");
        }
    }
}
