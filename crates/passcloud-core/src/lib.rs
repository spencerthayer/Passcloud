//! Derives Passcloud passwords and reads and writes Passcloud vaults.
//!
//! `docs/cryptography.md` specifies every byte. `tests/vectors.json` pins it: a difference there changes
//! people's passwords, which needs a new suite, not a fix.
//!
//! Nothing here reads the clock or the network. Callers pass the time and the year.

mod archive;
mod date;
mod encode;
mod error;
mod field_types;
mod files;
mod formula;
mod generate;
mod hlc;
mod item;
mod keys;
mod kmac;
mod library;
mod merge;
mod otp;
mod profile;
mod random;
mod schema;
mod seal;
mod session;
mod settings;
mod site;
mod store;
mod stream;
mod templates;
mod validate;
mod words;

pub use archive::{Backup, Credentials, ImportReport, Source};
pub use error::{Error, Result};
pub use field_types::{FieldType, Format, field_type, field_types};
pub use files::{Files, Folder, Stamp, read_backup, write_private};
pub use formula::{Context, FormulaError, evaluate, references};
pub use generate::{GenerateError, PassType, SiteConfig, generate};
pub use hlc::Hlc;
pub use item::{Data, Field, FieldValue, Id, Item, ItemKind, Link, Recipe, Revision, Secret, SiteRecipe, View};
pub use keys::{Keys, RootKey};
pub use library::day;
pub use otp::{Algorithm, Code, Factor, Otp, OtpError, decode_secret};
pub use profile::{Argon2Settings, Memory, Profile, ProfileFile, RecoverySecret, Salt, SecurityMode, Suite};
pub use random::{Characters, Encoding, RandomError, passphrase, password, pin, recovery_codes, token, uuid};
pub use schema::{
    Check, Condition, Display, FieldDef, Interface, Options, Relation, Rule, Schema, Section, Sensitivity, Storage,
};
pub use seal::Header;
pub use session::{Session, VaultFile, Version};
pub use settings::Settings;
pub use site::{is_site_like, login_name, normalize_login, normalize_site, site_name};
pub use store::VaultStore;
pub use templates::{builtin, builtins, export_schema, parse_schema};
pub use validate::{Problem, check_value, holds, validate};
