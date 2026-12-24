use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Problems with vault data. Each message is shown to the user as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotAVaultFile,
    NotAV3VaultFile,
    WrongMasterOrDamaged,
    UnsupportedVersion,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotAVaultFile => "Not a Passcloud vault file.",
            Self::NotAV3VaultFile => "Not a Passcloud v3 vault file.",
            Self::WrongMasterOrDamaged => {
                "This vault was saved with a different master password, or the file is damaged."
            }
            Self::UnsupportedVersion => "Unsupported vault version.",
        })
    }
}

impl std::error::Error for Error {}
