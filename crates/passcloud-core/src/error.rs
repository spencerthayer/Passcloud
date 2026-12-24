use std::fmt;

use crate::Id;

pub type Result<T> = std::result::Result<T, Error>;

/// Problems with vault data. Each message is shown to the user as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotAVaultFile,
    NotAV3VaultFile,
    NotABackup,
    WrongMasterOrDamaged,
    WrongMaster,
    UnsupportedVersion,
    /// An item file that does not open. It is left alone.
    DamagedItem(Id),
    NoSuchItem,
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotAVaultFile => "Not a Passcloud vault file.",
            Self::NotAV3VaultFile => "Not a Passcloud v3 vault file.",
            Self::NotABackup => "Not a Passcloud backup.",
            Self::WrongMasterOrDamaged => {
                "This vault was saved with a different master password, or the file is damaged."
            }
            Self::WrongMaster => "This vault belongs to a different master password.",
            Self::UnsupportedVersion => "This was made by a newer version of Passcloud.",
            Self::DamagedItem(id) => return write!(f, "The file {id}.pc is damaged or from a newer version."),
            Self::NoSuchItem => "That account is no longer in the vault.",
            Self::Io(message) => message,
        })
    }
}

impl std::error::Error for Error {}
