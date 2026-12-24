//! Derives Passcloud passwords and reads and writes Passcloud vaults.
//!
//! The v3 derivation is frozen: `tests/golden.jsonl` records what it produces, and any
//! difference changes people's passwords.

mod error;
mod fingerprint;
mod generate;
mod kdf;
mod site;
mod stream;
mod v3vault;
mod words;

pub use error::{Error, Result};
pub use fingerprint::fingerprint;
pub use generate::{GenerateError, PassType, SiteConfig, generate};
pub use kdf::{MasterKey, derive_master_key};
pub use site::{is_site_like, normalize_login, normalize_site};
pub use v3vault::open_v3_backup;
