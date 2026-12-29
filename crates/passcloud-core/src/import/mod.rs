//! Reads other programs' exports into items of the built-in templates.
//!
//! Input is untrusted: sizes, counts and depths are bounded, and no message repeats a value. A value with no
//! matching field is kept as a hidden field of its record. Source passwords are always stored as given.
//!
//! The caller saves the result: folders first, then items, each with [`crate::Session::put`].

mod dashlane;
mod files;
mod json;
mod kee;
mod onepux;
mod record;
mod table;

use std::fmt;
use std::io::{Cursor, Read};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::Item;
pub use files::pass_entries;
use record::Builder;

/// Bytes of a file to import.
const MAX_INPUT: usize = 64 * 1024 * 1024;
/// Bytes one archive may unpack to, all entries together.
const MAX_UNPACKED: usize = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;

/// What a file held, ready to be saved.
#[derive(Debug, Default)]
pub struct Imported {
    pub items: Vec<Item>,
    /// Folder items the records point at, parents before children.
    pub folders: Vec<Item>,
    /// What the user should know. Never holds a value.
    pub warnings: Vec<String>,
}

/// Which columns or keys of a generic CSV or JSON file go where.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mapping {
    /// The template of the records. `login` when empty.
    pub schema: String,
    /// JSON only: a JSON pointer to the list of records. Found on its own when empty.
    pub items: String,
    /// Column or dotted key, then `title`, `folder`, `tags`, `notes` or a field ID. What is not listed is
    /// matched by name, or kept as a hidden field.
    pub fields: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    /// The file's name, or a pass entry's path within the store. Used for titles.
    pub filename: &'a str,
    /// For KDBX and PKCS#12.
    pub password: Option<&'a str>,
    /// A KeePass key file.
    pub keyfile: Option<&'a [u8]>,
    pub mapping: Option<&'a Mapping>,
}

macro_rules! formats {
    ($($variant:ident => $label:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Format { $($variant),* }

        impl Format {
            pub const ALL: &[Self] = &[$(Self::$variant),*];

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),* }
            }
        }
    };
}

formats! {
    OnePux => "1Password 1PUX",
    OnePasswordJson => "1Password item JSON",
    OnePasswordCsv => "1Password CSV",
    LastPass => "LastPass CSV",
    Codebook => "Codebook CSV",
    Bitwarden => "Bitwarden JSON",
    Kdbx => "KeePass KDBX 4",
    KeepassXml => "KeePass XML",
    Apple => "Apple Passwords CSV",
    Chrome => "Chrome or Google Password Manager CSV",
    Firefox => "Firefox CSV",
    Dashlane => "Dashlane CSV or ZIP",
    ProtonJson => "Proton Pass JSON or ZIP",
    ProtonCsv => "Proton Pass CSV",
    Enpass => "Enpass JSON",
    Csv => "Other CSV",
    Json => "Other JSON",
    Otpauth => "One-time password addresses",
    SshKey => "SSH key",
    Pem => "PEM certificate or key",
    Pkcs12 => "PKCS#12 certificate",
    Env => "Environment file",
    Pass => "pass or gopass entry",
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    UnknownFormat,
    TooLarge(&'static str),
    /// Why the file cannot be read. Never holds a value.
    Invalid(String),
    NeedsPassword,
    WrongPassword,
    Unsupported(&'static str),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => f.write_str("This is not a file Passcloud knows how to import."),
            Self::TooLarge(what) => write!(f, "The file has {what}."),
            Self::Invalid(why) => f.write_str(why),
            Self::NeedsPassword => f.write_str("This file needs its password."),
            Self::WrongPassword => f.write_str("Wrong password or key file."),
            Self::Unsupported(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for ImportError {}

pub(crate) type Result<T, E = ImportError> = std::result::Result<T, E>;

pub(crate) fn invalid(why: impl Into<String>) -> ImportError {
    ImportError::Invalid(why.into())
}

/// Reads a file of a known format.
pub fn import(format: Format, bytes: &[u8], options: &Options) -> Result<Imported> {
    if bytes.len() > MAX_INPUT {
        return Err(ImportError::TooLarge("more than 64 MiB"));
    }
    let mut out = Builder::default();
    match format {
        Format::OnePux => onepux::read(&mut out, bytes)?,
        Format::OnePasswordJson => onepux::read_item(&mut out, bytes)?,
        Format::Kdbx => kee::kdbx(&mut out, bytes, options)?,
        Format::KeepassXml => kee::xml(&mut out, bytes)?,
        Format::Bitwarden => json::bitwarden(&mut out, bytes)?,
        Format::ProtonJson => json::proton(&mut out, bytes)?,
        Format::Enpass => json::enpass(&mut out, bytes)?,
        Format::Json => json::generic(&mut out, bytes, options.mapping)?,
        Format::OnePasswordCsv
        | Format::Codebook
        | Format::Apple
        | Format::Chrome
        | Format::Firefox
        | Format::ProtonCsv => table::read(&mut out, bytes, None)?,
        Format::Csv => table::read(&mut out, bytes, options.mapping)?,
        Format::LastPass => table::lastpass(&mut out, bytes)?,
        Format::Dashlane => dashlane::read(&mut out, bytes, options.filename)?,
        Format::Otpauth => files::otpauth(&mut out, bytes)?,
        Format::SshKey => files::ssh(&mut out, bytes, options.filename)?,
        Format::Pem => files::pem(&mut out, bytes, options.filename)?,
        Format::Pkcs12 => files::pkcs12(&mut out, bytes, options)?,
        Format::Env => files::env(&mut out, bytes, options.filename)?,
        Format::Pass => files::pass(&mut out, bytes, options.filename)?,
    }
    out.finish()
}

/// The format of a file, from its contents and its name.
pub fn detect(bytes: &[u8], filename: &str) -> Option<Format> {
    if bytes.len() > MAX_INPUT {
        return None;
    }
    let name = filename.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
    if bytes.starts_with(&[0x03, 0xd9, 0xa2, 0x9a]) {
        return Some(Format::Kdbx);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let zip = Zip::open(bytes).ok()?;
        return if zip.has("export.data") {
            Some(Format::OnePux)
        } else if zip.has("credentials.csv") {
            Some(Format::Dashlane)
        } else if zip.has("Proton Pass/data.json") {
            Some(Format::ProtonJson)
        } else {
            None
        };
    }
    if matches!(extension, "p12" | "pfx") && bytes.first() == Some(&0x30) {
        return Some(Format::Pkcs12);
    }
    let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim_start();
    if name == ".env" || name.starts_with(".env.") || extension == "env" {
        return Some(Format::Env);
    }
    if text.starts_with("-----BEGIN ") {
        let ssh = ["OPENSSH", "RSA", "EC", "DSA"].iter().any(|k| text[11..].starts_with(&format!("{k} PRIVATE KEY")));
        return Some(if ssh { Format::SshKey } else { Format::Pem });
    }
    if ["ssh-ed25519 ", "ssh-rsa ", "ssh-dss ", "ecdsa-sha2-", "sk-ssh-", "sk-ecdsa-"]
        .iter()
        .any(|p| text.starts_with(p))
    {
        return Some(Format::SshKey);
    }
    if text.starts_with("otpauth://") {
        return Some(Format::Otpauth);
    }
    if text.starts_with('<') {
        return text.contains("<KeePassFile").then_some(Format::KeepassXml);
    }
    if text.starts_with("GOPASS-SECRET-1.0") || matches!(extension, "gpg" | "age" | "asc") {
        return Some(Format::Pass);
    }
    if text.starts_with(['{', '[']) {
        return Some(json::detect(text));
    }
    table::detect(text, &name)
}

/// The columns of a generic CSV file, or the dotted keys of the records of a generic JSON file (found at the
/// pointer `items`, or on its own), named as a [`Mapping`] refers to them.
pub fn columns(format: Format, bytes: &[u8], items: &str) -> Result<Vec<String>> {
    if bytes.len() > MAX_INPUT {
        return Err(ImportError::TooLarge("more than 64 MiB"));
    }
    match format {
        Format::Csv => {
            let table = table::parse(bytes)?;
            let widest = table.rows.iter().map(Vec::len).max().unwrap_or(0).max(table.headers.len());
            let blank = vec![String::new(); widest];
            Ok(table.pairs(&blank).map(|(name, _)| name).collect())
        }
        Format::Json => json::keys(bytes, items),
        _ => Ok(Vec::new()),
    }
}

/// A zip that unpacks to no more than [`MAX_UNPACKED`], whatever its directory claims.
pub(crate) struct Zip<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    left: usize,
}

impl<'a> Zip<'a> {
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self> {
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid("The ZIP file is damaged."))?;
        if archive.len() > MAX_ENTRIES {
            return Err(ImportError::TooLarge("too many files inside"));
        }
        Ok(Self { archive, left: MAX_UNPACKED })
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.archive.index_for_name(name).is_some()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.archive.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect()
    }

    pub(crate) fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        if !self.has(name) {
            return Ok(None);
        }
        let damaged = || invalid("A file in the ZIP is damaged, encrypted or compressed in an unknown way.");
        let entry = self.archive.by_name(name).map_err(|_| damaged())?;
        let mut bytes = Vec::new();
        entry.take(self.left as u64 + 1).read_to_end(&mut bytes).map_err(|_| damaged())?;
        self.left = self.left.checked_sub(bytes.len()).ok_or(ImportError::TooLarge("too much data inside"))?;
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests;
