//! Derives Passcloud passwords and reads and writes Passcloud vaults.
//!
//! The v3 derivation is frozen: `tests/golden.jsonl` records what it produces, and any
//! difference changes people's passwords.
//!
//! Nothing here reads the clock or the network. Callers pass the time and the year.

mod archive;
#[cfg(not(target_arch = "wasm32"))]
mod dir;
mod error;
mod fingerprint;
mod generate;
mod hlc;
mod item;
mod kdf;
mod merge;
mod seal;
mod session;
mod site;
mod stream;
mod v3vault;
mod words;

pub use archive::ImportReport;
#[cfg(not(target_arch = "wasm32"))]
pub use dir::{VaultDir, write_private};
pub use error::{Error, Result};
pub use fingerprint::fingerprint;
pub use generate::{GenerateError, PassType, SiteConfig, generate};
pub use hlc::Hlc;
pub use item::{Field, FieldKind, FieldValue, Id, Item, Recipe, Revision, Secret, Template, V3Recipe};
pub use kdf::{MasterKey, derive_master_key};
pub use session::{Session, VaultFile};
pub use site::{is_site_like, normalize_login, normalize_site};
pub use v3vault::open_v3_backup;
