use std::fmt;

use crate::{FormulaError, GenerateError, Id};

pub type Result<T> = std::result::Result<T, Error>;

/// Problems with keys and vault data. Each message is shown to the user as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotAVaultFile,
    DamagedHeader,
    NotABackup,
    NotAProfile,
    V3Backup,
    Prerelease,
    UnsupportedVersion,
    UnsupportedSettings,
    EmptyMaster,
    WrongMaster,
    NeedsRecoverySecret,
    UnexpectedRecoverySecret,
    BadRecoverySecret,
    NeedsPassword,
    OtherMaster,
    ChangedElsewhere,
    OtherProfile,
    OutOfMemory,
    NoVault,
    VaultExists,
    OrphanedItems,
    Replaced,
    /// An item file that does not open. It is left alone.
    DamagedItem(Id),
    NoSuchItem,
    AttachmentTooLarge,
    AttachmentsFull,
    MissingAttachment,
    DamagedAttachment,
    Io(String),
    Generate(GenerateError),
    Formula(FormulaError),
    /// A computed field would have shown a secret.
    SecretInFormula,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotAVaultFile => "Not a Passcloud vault file.",
            Self::DamagedHeader => "The vault file is damaged, or from a newer version of Passcloud.",
            Self::NotABackup => "Not a Passcloud backup.",
            Self::NotAProfile => "Not a Passcloud profile file.",
            Self::V3Backup => "Passcloud 4 cannot read version 3 backups. Its passwords are made differently.",
            Self::Prerelease => {
                "This vault is from a pre-release of Passcloud 4, which made other passwords. Move the folder away."
            }
            Self::UnsupportedVersion => "This was made by a newer version of Passcloud.",
            Self::UnsupportedSettings => "This asks for key settings that Passcloud does not accept.",
            Self::EmptyMaster => "Type your master password.",
            Self::WrongMaster => "Wrong master password or recovery secret, or the vault file was changed.",
            Self::NeedsRecoverySecret => "This vault also needs its recovery secret.",
            Self::UnexpectedRecoverySecret => "This vault has no recovery secret.",
            Self::BadRecoverySecret => "That is not a recovery secret, or a character of it is wrong.",
            Self::NeedsPassword => "Type your master password again to open this backup.",
            Self::OtherMaster => {
                "This backup is locked with another master password or recovery secret, so its passwords differ."
            }
            Self::ChangedElsewhere => "Another program changed this account. Look at it and save again.",
            Self::OtherProfile => "This was made with another derivation profile, so its passwords differ.",
            Self::OutOfMemory => "There is not enough memory to make the key.",
            Self::NoVault => "There is no vault here yet.",
            Self::VaultExists => "There is already a vault in this folder.",
            Self::OrphanedItems => "This folder has account files but no vault.json. Put it back, or move them.",
            Self::Replaced => "The vault was changed or removed by another program. Lock and unlock again.",
            Self::DamagedItem(id) => return write!(f, "The file {id}.pc is damaged or from a newer version."),
            Self::NoSuchItem => "That account is no longer in the vault.",
            Self::AttachmentTooLarge => "That file is too large: an attachment holds at most 32 MB.",
            Self::AttachmentsFull => "The vault has no room for more attachments: they hold at most 256 MB.",
            Self::MissingAttachment => "An attached file is not here. It may not have synced yet.",
            Self::DamagedAttachment => "An attached file is damaged or was changed.",
            Self::Io(message) => message,
            Self::Generate(e) => return e.fmt(f),
            Self::Formula(e) => return e.fmt(f),
            Self::SecretInFormula => "A computed field cannot use a secret one.",
        })
    }
}

impl std::error::Error for Error {}

impl From<GenerateError> for Error {
    fn from(e: GenerateError) -> Self {
        Self::Generate(e)
    }
}

impl From<FormulaError> for Error {
    fn from(e: FormulaError) -> Self {
        Self::Formula(e)
    }
}
