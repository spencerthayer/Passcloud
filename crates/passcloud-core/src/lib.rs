//! Derives Passcloud passwords and reads and writes Passcloud vaults.
//!
//! `docs/cryptography.md` specifies every byte. `tests/vectors.json` pins it: a difference there changes
//! people's passwords, which needs a new suite, not a fix.
//!
//! Nothing here reads the clock or the network. Callers pass the time and the year.

mod archive;
mod encode;
mod error;
mod files;
mod generate;
mod hlc;
mod item;
mod keys;
mod kmac;
mod merge;
mod profile;
mod seal;
mod session;
mod settings;
mod site;
mod store;
mod stream;
mod words;

pub use archive::{Backup, Credentials, ImportReport, Source};
pub use error::{Error, Result};
pub use files::{Files, Folder, Stamp, read_backup, write_private};
pub use generate::{GenerateError, PassType, SiteConfig, generate};
pub use hlc::Hlc;
pub use item::{Field, FieldKind, FieldValue, Id, Item, Recipe, Revision, Secret, SiteRecipe, Template};
pub use keys::{Keys, RootKey};
pub use profile::{Argon2Settings, Memory, Profile, ProfileFile, RecoverySecret, Salt, SecurityMode, Suite};
pub use seal::Header;
pub use session::{Session, VaultFile, Version};
pub use settings::Settings;
pub use site::{is_site_like, login_name, normalize_login, normalize_site, site_name};
pub use store::VaultStore;
