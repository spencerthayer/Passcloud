//! Plain copies of a vault for other programs, and the emergency kit. Everything here holds secrets in the
//! clear: the caller asks the user first.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use base64::{Engine, prelude::BASE64_STANDARD};
use keepass::{
    Database, DatabaseKey,
    config::KdfConfig,
    db::{GroupId, Value as KdbxValue, fields as kdbx},
};
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    Algorithm, Attachment, FieldDef, FieldValue, Id, Item, ItemKind, Otp, ProfileFile, RecoverySecret, Schema,
    SecurityMode, Session, decode_secret, otp::Factor,
};

/// The text of one field of a record, when it can be worked out.
pub type Resolve<'a> = Box<dyn Fn(&Item, &str) -> Option<Zeroizing<String>> + 'a>;

/// The content of an attachment, when it can be read.
pub type Content<'a> = Box<dyn Fn(&Attachment) -> Option<Zeroizing<Vec<u8>>> + 'a>;

/// What to export. Derived passwords and references are read through `resolve`.
pub struct Export<'a> {
    pub records: Vec<&'a Item>,
    pub folders: Vec<&'a Item>,
    pub schemas: Vec<&'a Schema>,
    pub resolve: Resolve<'a>,
    pub content: Content<'a>,
}

/// A file and what could not go into it.
pub struct Exported {
    pub bytes: Zeroizing<Vec<u8>>,
    pub warnings: Vec<String>,
}

fn done(bytes: Vec<u8>, warnings: Vec<String>) -> Exported {
    Exported { bytes: Zeroizing::new(bytes), warnings }
}

fn warn(warnings: &mut Vec<String>, warning: &str) {
    if !warnings.iter().any(|w| w == warning) {
        warnings.push(warning.to_owned());
    }
}

const UNRESOLVED: &str = "Some passwords are made by another profile and could not be worked out.";
const NOT_ATTACHED: &str = "Attached files are not in this export. A .passcloud backup holds them.";
const UNREADABLE: &str = "Some attached files are missing or damaged and were left out.";

impl<'a> Export<'a> {
    /// Every record that is not deleted or in the trash.
    pub fn of(session: &'a Session, this_year: i32, today: i64) -> Self {
        Self {
            records: session
                .items()
                .into_iter()
                .filter(|i| i.kind == ItemKind::Record && i.trashed.is_none())
                .collect(),
            folders: session.folders(),
            schemas: session.schemas(),
            resolve: Box::new(move |item, field| {
                session.value_of(item, field, this_year, today)?.ok().map(Zeroizing::new)
            }),
            content: Box::new(move |attachment| session.read_attachment(attachment).ok()),
        }
    }

    fn defs(&self, item: &Item) -> Vec<FieldDef> {
        let schema = self.schemas.iter().find(|s| s.id == item.schema);
        let mut all: Vec<FieldDef> = schema.map(|s| s.fields.clone()).unwrap_or_default();
        all.extend(item.custom.iter().filter(|d| schema.is_none_or(|s| s.field(&d.id).is_none())).cloned());
        for field in &item.fields {
            if !all.iter().any(|d| d.id == field.id) {
                all.push(FieldDef::new(&field.id, &field.id, "unknown"));
            }
        }
        all
    }

    /// The values of a record that may leave, in template order. `None` when one cannot be worked out.
    fn values(&self, item: &Item, warnings: &mut Vec<String>) -> Vec<(FieldDef, Value)> {
        let mut all = Vec::new();
        for def in self.defs(item) {
            let value = match item.value(&def.id) {
                None => continue,
                Some(_) if def.exportable == Some(false) => {
                    warn(warnings, "Fields marked as not exportable were left out.");
                    continue;
                }
                Some(FieldValue::Stored { value }) => value.reveal().clone(),
                Some(_) => match (self.resolve)(item, &def.id) {
                    Some(text) => Value::from(text.as_str()),
                    None => {
                        warn(warnings, UNRESOLVED);
                        continue;
                    }
                },
            };
            all.push((def, value));
        }
        all
    }

    /// The titles of the folders around a record, outermost first.
    fn path(&self, item: &Item) -> Vec<&'a str> {
        let mut path = Vec::new();
        let mut next = item.folder.as_ref();
        let mut seen = HashSet::new();
        while let Some(folder) = next.and_then(|id| self.folders.iter().find(|f| f.id == *id)) {
            if !seen.insert(&folder.id) {
                break;
            }
            path.push(folder.title.as_str());
            next = folder.folder.as_ref();
        }
        path.reverse();
        path
    }

    /// Records, folders and the schemas the records use. Derived passwords are written out.
    pub fn json(&self) -> Exported {
        let mut warnings = Vec::new();
        let records: Vec<Value> = self
            .records
            .iter()
            .map(|item| {
                let mut copy = (*item).clone();
                copy.history.clear();
                let defs = self.defs(item);
                copy.fields.retain(|f| {
                    let keep = !defs.iter().any(|d| d.id == f.id && d.exportable == Some(false));
                    if !keep {
                        warn(&mut warnings, "Fields marked as not exportable were left out.");
                    }
                    keep
                });
                for field in &mut copy.fields {
                    if let FieldValue::Stored { value } = &field.value
                        && !Attachment::all_in(value.reveal()).is_empty()
                    {
                        warn(&mut warnings, NOT_ATTACHED);
                    }
                    if matches!(field.value, FieldValue::Derived { .. }) {
                        match (self.resolve)(item, &field.id) {
                            Some(text) => field.value = FieldValue::stored(text.as_str()),
                            None => warn(&mut warnings, UNRESOLVED),
                        }
                    }
                }
                serde_json::to_value(&copy).unwrap_or_default()
            })
            .collect();
        let used: Vec<&&Schema> =
            self.schemas.iter().filter(|s| self.records.iter().any(|r| r.schema == s.id)).collect();
        let document = json!({
            "format": "passcloud-export",
            "version": 1,
            "schemas": used,
            "folders": self.folders,
            "items": records,
        });
        done(serde_json::to_vec_pretty(&document).unwrap_or_default(), warnings)
    }

    /// One row per record. What has no column of its own goes into `fields` as JSON.
    ///
    /// Cells are written as they are: a spreadsheet may read one that starts with `=` as a formula, and
    /// changing it would change the password.
    pub fn csv(&self) -> Exported {
        const COLUMNS: [&str; 6] = ["username", "password", "websites", "totp", "notes", "content"];
        let mut warnings = Vec::new();
        let mut writer = csv::Writer::from_writer(Vec::new());
        // Writing to memory cannot fail.
        let _ = writer.write_record([
            "title", "url", "username", "password", "totp", "notes", "folder", "tags", "type", "fields",
        ]);
        for item in &self.records {
            let values = self.values(item, &mut warnings);
            if values.iter().any(|(_, v)| !Attachment::all_in(v).is_empty()) {
                warn(&mut warnings, NOT_ATTACHED);
            }
            let get = |id: &str| values.iter().find(|(d, _)| d.id == id).map_or_else(String::new, |(_, v)| plain(v));
            let url = values
                .iter()
                .find(|(d, _)| d.id == "websites")
                .map_or_else(String::new, |(_, v)| plain(v.get(0).unwrap_or(v)));
            let more_urls = values.iter().any(|(d, v)| d.id == "websites" && v.as_array().is_some_and(|a| a.len() > 1));
            let rest: serde_json::Map<String, Value> = values
                .iter()
                .filter(|(d, _)| !COLUMNS.contains(&d.id.as_str()) || (d.id == "websites" && more_urls))
                .map(|(d, v)| (d.label.clone(), v.clone()))
                .collect();
            let rest = if rest.is_empty() { String::new() } else { Value::Object(rest).to_string() };
            let notes = if item.schema == "secure-note" { get("content") } else { get("notes") };
            let _ = writer.write_record([
                &item.title,
                &url,
                &get("username"),
                &get("password"),
                &get("totp"),
                &notes,
                &self.path(item).join("/"),
                &item.tags.join(","),
                &item.schema,
                &rest,
            ]);
        }
        done(writer.into_inner().unwrap_or_default(), warnings)
    }

    /// A KeePass KDBX 4 database locked with `password`: groups, entries, custom strings and attachments.
    /// Schemas, links and history have no place in it.
    pub fn kdbx(&self, password: &str) -> Result<Exported, &'static str> {
        if password.is_empty() {
            return Err("Type a password for the database.");
        }
        let mut warnings = vec!["KeePass holds no schemas, links or history.".to_owned()];
        let mut db = Database::new();
        // The crate's default is Argon2d; KeePass and KeePassXC both read Argon2id.
        if let KdfConfig::Argon2 { version, .. } = db.config.kdf_config {
            db.config.kdf_config =
                KdfConfig::Argon2id { iterations: 3, memory: 64 * 1024 * 1024, parallelism: 2, version };
        }
        let root = db.root().id();
        let mut groups: HashMap<Id, GroupId> = HashMap::new();
        for folder in &self.folders {
            self.group(&mut db, &mut groups, root, folder);
        }
        for item in &self.records {
            let values = self.values(item, &mut warnings);
            let group = item.folder.as_ref().and_then(|f| groups.get(f)).copied().unwrap_or(root);
            let Some(mut group) = db.group_mut(group) else { continue };
            let mut entry = group.add_entry();
            entry.set_unprotected(kdbx::TITLE, item.title.as_str());
            entry.tags = item.tags.clone();
            let mut names = HashSet::new();
            for (def, value) in &values {
                let attached = Attachment::all_in(value);
                if !attached.is_empty() {
                    for attachment in &attached {
                        let Some(bytes) = (self.content)(attachment) else {
                            warn(&mut warnings, UNREADABLE);
                            continue;
                        };
                        // An entry holds one file of each name.
                        let mut name = attachment.file_name();
                        for n in 2.. {
                            if names.insert(name.clone()) {
                                break;
                            }
                            name = format!("{n} {}", attachment.file_name());
                        }
                        entry.add_attachment(name, KdbxValue::protected(bytes.to_vec()));
                    }
                    continue;
                }
                if def.field_type().id == "file"
                    && let Some(bytes) = value["data"].as_str().and_then(|d| BASE64_STANDARD.decode(d).ok())
                {
                    let name = value["name"].as_str().unwrap_or(&def.label);
                    entry.add_attachment(name, KdbxValue::protected(bytes));
                    continue;
                }
                let mut text = plain(value);
                let key = match def.id.as_str() {
                    "username" => kdbx::USERNAME,
                    "password" => kdbx::PASSWORD,
                    "notes" | "content" => kdbx::NOTES,
                    "totp" => kdbx::OTP,
                    "websites" => {
                        let urls: Vec<&str> =
                            value.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                        text = urls.first().map_or(text.clone(), |u| (*u).to_owned());
                        for (at, url) in urls.iter().enumerate().skip(1) {
                            entry.set_unprotected(format!("KP2A_URL_{at}"), *url);
                        }
                        kdbx::URL
                    }
                    _ => &def.label,
                };
                // Two fields may share a label.
                let mut name = key.to_owned();
                let mut n = 1;
                while entry.fields.contains_key(&name) {
                    n += 1;
                    name = format!("{key} {n}");
                }
                if def.is_secret() {
                    entry.set_protected(name, text.as_str());
                } else {
                    entry.set_unprotected(name, text.as_str());
                }
                text.zeroize();
            }
        }
        let mut bytes = Vec::new();
        db.save(&mut bytes, DatabaseKey::new().with_password(password))
            .map_err(|_| "The database could not be written.")?;
        Ok(done(bytes, warnings))
    }

    fn group(&self, db: &mut Database, groups: &mut HashMap<Id, GroupId>, root: GroupId, folder: &Item) {
        // Outermost first. A folder moved into itself on two devices ends the walk.
        let mut chain = vec![folder];
        while let Some(parent) = chain
            .last()
            .and_then(|f| f.folder.as_ref())
            .and_then(|id| self.folders.iter().find(|f| f.id == *id))
            .filter(|p| !chain.iter().any(|c| c.id == p.id))
        {
            chain.push(parent);
        }
        let mut at = root;
        for folder in chain.into_iter().rev() {
            at = match groups.get(&folder.id) {
                Some(group) => *group,
                None => {
                    let Some(mut parent) = db.group_mut(at) else { return };
                    let mut group = parent.add_group();
                    group.name = folder.title.clone();
                    let id = group.id();
                    groups.insert(folder.id.clone(), id);
                    id
                }
            };
        }
    }

    /// The variables of one record as a `.env` file.
    pub fn env(&self, item: &Item) -> Exported {
        let mut warnings = Vec::new();
        let mut out = String::new();
        for (def, value) in self.values(item, &mut warnings) {
            if !matches!(def.kind.as_str(), "environment-variable-set" | "environment-variable" | "key-value-pairs") {
                continue;
            }
            for (key, value) in value.as_object().into_iter().flatten() {
                let named = key.bytes().next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
                if !named {
                    warn(&mut warnings, "Variables whose names a shell cannot use were left out.");
                    continue;
                }
                let _ = writeln!(out, "{key}={}", quote(&plain(value)));
            }
        }
        done(out.into_bytes(), warnings)
    }

    /// `Host` blocks for every SSH connection record.
    pub fn ssh_config(&self) -> Exported {
        let mut warnings = Vec::new();
        let connections: Vec<&Item> = self.records.iter().copied().filter(|i| i.schema == "ssh-connection").collect();
        let mut used = HashSet::new();
        let aliases: HashMap<&Id, String> = connections
            .iter()
            .map(|item| {
                let base: String = item
                    .title
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || "._@-".contains(c) { c } else { '-' })
                    .collect();
                let base = base.trim_matches('-');
                let base = if base.is_empty() { "host" } else { base };
                let mut alias = base.to_owned();
                let mut n = 1;
                while !used.insert(alias.clone()) {
                    n += 1;
                    alias = format!("{base}-{n}");
                }
                (&item.id, alias)
            })
            .collect();
        let mut out = String::new();
        for item in &connections {
            let text = |field: &str| match item.value(field) {
                Some(FieldValue::Stored { value }) => value.text().to_string(),
                _ => String::new(),
            };
            // A space or a line break in a value would add another directive.
            let safe = |v: &str| {
                !v.is_empty() && !v.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'#".contains(c))
            };
            let host = text("host");
            if !safe(&host) {
                warn(&mut warnings, "Connections without a usable host were left out.");
                continue;
            }
            let _ = writeln!(out, "Host {}\n  HostName {host}", aliases[&item.id]);
            for (field, directive) in [("username", "User"), ("port", "Port")] {
                let value = text(field);
                if safe(&value) {
                    let _ = writeln!(out, "  {directive} {value}");
                } else if !value.is_empty() {
                    warn(&mut warnings, "Values with spaces or quotes were left out.");
                }
            }
            if let Some(FieldValue::Reference { to }) = item.value("jump-host")
                && let Some(alias) = to.first().and_then(|l| aliases.get(&l.item))
            {
                let _ = writeln!(out, "  ProxyJump {alias}");
            }
            if item.value("key").is_some() {
                warn(&mut warnings, "Keys are not written to files. Add an IdentityFile line or use an agent.");
            }
            out.push('\n');
        }
        done(out.into_bytes(), warnings)
    }

    /// One `otpauth://` address per line, for every one-time password.
    pub fn otp_uris(&self) -> Exported {
        let mut warnings = Vec::new();
        let mut out = Zeroizing::new(String::new());
        for item in &self.records {
            let values = self.values(item, &mut warnings);
            let get = |id: &str| values.iter().find(|(d, _)| d.id == id).map(|(_, v)| plain(v));
            let second = item.schema == "two-factor-authentication";
            let found =
                if second { get("uri").or_else(|| get("secret")).or_else(|| get("hotp-secret")) } else { get("totp") };
            let Some(found) = found.map(Zeroizing::new).filter(|f| !f.is_empty()) else { continue };
            let otp = if found.starts_with("otpauth://") {
                Otp::parse_uri(&found)
            } else {
                let number = |id: &str| get(id).and_then(|v| v.parse::<u64>().ok());
                let algorithm = get("algorithm")
                    .and_then(|name| {
                        [Algorithm::Sha1, Algorithm::Sha256, Algorithm::Sha512].into_iter().find(|a| a.name() == name)
                    })
                    .unwrap_or(Algorithm::Sha1);
                let digits = number("digits").and_then(|n| u8::try_from(n).ok()).unwrap_or(6);
                let factor = if get("type").as_deref() == Some("HOTP") {
                    Factor::Hotp { counter: number("counter").unwrap_or(0) }
                } else {
                    Factor::Totp { period: number("period").and_then(|n| u32::try_from(n).ok()).unwrap_or(30) }
                };
                decode_secret(&found).and_then(|secret| Otp::new(secret, algorithm, digits, factor)).map(|mut otp| {
                    otp.issuer = get("issuer").unwrap_or_else(|| item.title.clone());
                    otp.account = get("account").or_else(|| get("username")).unwrap_or_default();
                    otp
                })
            };
            match otp {
                Ok(otp) => {
                    out.push_str(&otp.to_uri());
                    out.push('\n');
                }
                Err(_) => warn(&mut warnings, "Some one-time password secrets are not valid and were left out."),
            }
        }
        done(out.as_bytes().to_vec(), warnings)
    }
}

/// A value as one string.
fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(all) if all.iter().all(Value::is_string) => {
            all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")
        }
        other => other.to_string(),
    }
}

/// Quoted so that a shell and a `.env` reader both get the value back.
fn quote(value: &str) -> String {
    if value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_./:@-".contains(&b)) {
        value.to_owned()
    } else if !value.contains(['\n', '\r']) {
        format!("'{}'", value.replace('\'', "'\\''"))
    } else {
        let mut out = String::from("\"");
        for c in value.chars() {
            match c {
                '\n' => out.push_str("\\n"),
                '\r' => {}
                '"' | '\\' | '$' | '`' => out.extend(['\\', c]),
                c => out.push(c),
            }
        }
        out + "\""
    }
}

/// A page to print and keep somewhere safe: what another device needs besides the master password.
pub fn emergency_kit(
    setup: &ProfileFile,
    fingerprint: &str,
    recovery: Option<&RecoverySecret>,
    date: &str,
) -> Zeroizing<String> {
    let high = setup.profile.security_mode == SecurityMode::HighSecurity;
    let mut out = Zeroizing::new(String::with_capacity(4096));
    let _ = write!(
        *out,
        "PASSCLOUD EMERGENCY KIT\nPrinted {date}\n\nKeep this on paper, somewhere safe. Never send or photograph it.\n\n\
         Master password (write it by hand):\n\n    ______________________________________________\n\n"
    );
    if high {
        let secret = recovery.map(RecoverySecret::reveal);
        let secret = secret.as_ref().map_or("______________________________________________", |s| s.as_str());
        let _ = write!(*out, "Recovery secret (needed with the master password):\n\n    {secret}\n\n");
    }
    let _ = write!(
        *out,
        "Vault fingerprint: {fingerprint}\nProfile:           {}\nSecurity:          {}\n\n\
         TO GET YOUR PASSWORDS BACK\n\
         1. Install Passcloud.\n\
         2. Choose to restore, and give it your latest .passcloud backup. Without one, save the text below as\n   \
            passcloud-profile.json and restore from that: it makes the same generated passwords, but holds none of\n   \
            the ones you stored.\n\
         3. Type the master password{}.\n\
         4. Check that the fingerprint matches.\n\n{}\n",
        setup.profile.profile_id,
        if high { "High security" } else { "Standard" },
        if high { " and the recovery secret" } else { "" },
        setup.to_json(),
    );
    out
}

#[cfg(test)]
mod tests;
