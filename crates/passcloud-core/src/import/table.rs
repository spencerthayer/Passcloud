//! CSV exports. One row is one record; the header names say what the columns are.

use super::record::{Record, normal};
use super::{Builder, Format, ImportError, Mapping, Result, invalid};

const MAX_COLUMNS: usize = 256;
const MAX_ROWS: usize = 20_000;

pub(super) struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// The columns of a row as `(header, cell)`. Cells past the header are numbered.
    pub fn pairs<'a>(&'a self, row: &'a [String]) -> impl Iterator<Item = (String, &'a str)> {
        row.iter().enumerate().map(|(at, cell)| {
            let header = self.headers.get(at).filter(|h| !h.trim().is_empty()).cloned();
            (header.unwrap_or_else(|| format!("Column {}", at + 1)), cell.as_str())
        })
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<Table> {
    let bytes = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let damaged = || invalid("Not a CSV file in UTF-8.");
    let headers: Vec<String> = reader.headers().map_err(|_| damaged())?.iter().map(str::to_owned).collect();
    if headers.len() > MAX_COLUMNS {
        return Err(ImportError::TooLarge("too many columns"));
    }
    let mut rows = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|_| damaged())?;
        if rows.len() >= MAX_ROWS || row.len() > MAX_COLUMNS {
            return Err(ImportError::TooLarge("too many rows or columns"));
        }
        rows.push(row.iter().map(str::to_owned).collect());
    }
    Ok(Table { headers, rows })
}

pub(super) fn detect(text: &str, name: &str) -> Option<Format> {
    let first = text.lines().next()?;
    let headers: Vec<String> = first.split(',').map(normal).collect();
    let all = |wanted: &[&str]| wanted.iter().all(|w| headers.iter().any(|h| h == w));
    let format = if all(&["url", "username", "password", "extra", "grouping"]) {
        Format::LastPass
    } else if all(&["url", "username", "password", "httprealm"]) {
        Format::Firefox
    } else if all(&["type", "name", "url", "password", "vault"]) {
        Format::ProtonCsv
    } else if all(&["title", "url", "username", "password", "favorite"]) {
        Format::OnePasswordCsv
    } else if all(&["title", "url", "username", "password", "otpauth"]) {
        Format::Apple
    } else if all(&["name", "url", "username", "password"]) {
        Format::Chrome
    } else if all(&["username", "title", "password", "category"]) || all(&["ssid", "passphrase"]) {
        Format::Dashlane
    } else if all(&["entry"]) {
        Format::Codebook
    } else if headers.len() > 1 || name.ends_with(".csv") {
        Format::Csv
    } else {
        return None;
    };
    Some(format)
}

/// The template a source's word for a kind of record means.
pub(super) fn schema_of(kind: &str) -> Option<&'static str> {
    Some(match normal(kind).as_str() {
        "login" | "password" | "web" => "login",
        "note" | "securenote" => "secure-note",
        "creditcard" | "card" => "credit-card",
        "identity" => "identity",
        "alias" => "login",
        _ => return None,
    })
}

/// One record from named values, matched by name unless `mapping` says otherwise.
pub(super) fn record(out: &mut Builder, pairs: &[(String, &str)], mapping: Option<&Mapping>) -> Result<()> {
    let mapped = |header: &str| {
        mapping.and_then(|m| m.fields.iter().find(|(from, _)| from == header)).map(|(_, to)| to.as_str())
    };
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| pairs.iter().find(|(h, v)| mapped(h).is_none() && !v.is_empty() && normal(h) == *name))
    };
    let title =
        pairs.iter().find(|(h, _)| mapped(h) == Some("title")).or_else(|| get(&["title", "name", "entry", "itemname"]));
    let kind = get(&["type"]);
    let schema = match mapping {
        Some(m) if !m.schema.is_empty() => m.schema.as_str(),
        _ => match kind.and_then(|(_, v)| schema_of(v)) {
            Some(schema) => schema,
            None => {
                let secrets = ["username", "password", "url", "loginurl", "website", "otpauth", "totp", "email"];
                let noted = get(&["notes", "note"]).is_some();
                if noted && get(&secrets).is_none() { "secure-note" } else { "login" }
            }
        },
    };
    if crate::builtin(schema).is_none() {
        return Err(invalid("The mapping names a template that does not exist."));
    }
    let mut r = Record::new(schema, title.map_or("", |(_, v)| v));
    let mut folder = Vec::new();
    // Usernames before e-mail addresses, so that a username column wins.
    let mut ordered: Vec<_> = pairs.iter().collect();
    ordered.sort_by_key(|(h, _)| normal(h) == "email");
    for pair @ (header, value) in ordered {
        if value.is_empty() || title.is_some_and(|t| std::ptr::eq(t, pair)) {
            continue;
        }
        match mapped(header) {
            Some("folder") => folder.extend(value.split(['/', '\\'])),
            Some(target) => r.put_named(&[target, header], value),
            None => match normal(header).as_str() {
                "folder" | "grouping" | "vault" | "category" | "group" => folder.extend(value.split(['/', '\\'])),
                "favorite" | "fav" => r.favorite(value),
                "archived" => r.item.archived |= matches!(normal(value).as_str(), "1" | "true" | "yes"),
                "type" if schema_of(value).is_some() => {}
                _ => r.put(header, value),
            },
        }
    }
    r.item.folder = out.folder(folder)?;
    out.push(r)
}

pub(super) fn read(out: &mut Builder, bytes: &[u8], mapping: Option<&Mapping>) -> Result<()> {
    let table = parse(bytes)?;
    for row in &table.rows {
        let pairs: Vec<_> = table.pairs(row).collect();
        if pairs.iter().any(|(_, v)| !v.is_empty()) {
            record(out, &pairs, mapping)?;
        }
    }
    Ok(())
}

/// `NoteType:` of a LastPass secure note, its template.
fn note_schema(kind: &str) -> Option<&'static str> {
    Some(match normal(kind).as_str() {
        "address" => "standalone-address",
        "bankaccount" => "bank-account",
        "creditcard" => "credit-card",
        "database" => "database",
        "driverslicense" => "driver-license",
        "emailaccount" => "email-account",
        "healthinsurance" => "health-insurance",
        "instantmessenger" => "instant-messaging-account",
        "insurance" => "insurance-policy",
        "membership" => "membership",
        "passport" => "passport",
        "server" => "server",
        "socialsecurity" => "social-security-record",
        "softwarelicense" => "software-license",
        "sshkey" => "ssh-key",
        "wifipassword" => "wireless-network",
        _ => return None,
    })
}

/// The `Name:value` lines of a LastPass note. `Notes:` takes the rest, and a key block runs to its end line.
fn note_fields(extra: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for line in extra.lines() {
        if let Some((name, value)) = all.last_mut() {
            let in_key = value.starts_with("-----BEGIN ") && !value.contains("-----END ");
            let field = line.split_once(':').filter(|(n, _)| !n.is_empty() && n.len() <= 40);
            if name == "Notes" || in_key || field.is_none() {
                value.push('\n');
                value.push_str(line);
                continue;
            }
        }
        match line.split_once(':') {
            Some((name, value)) => all.push((name.to_owned(), value.to_owned())),
            None => all.push(("Notes".to_owned(), line.to_owned())),
        }
    }
    all
}

pub(super) fn lastpass(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let table = parse(bytes)?;
    for row in &table.rows {
        let pairs: Vec<_> = table.pairs(row).collect();
        let cell = |name: &str| pairs.iter().find(|(h, _)| normal(h) == name).map_or("", |(_, v)| v);
        if cell("url") != "http://sn" {
            let renamed: Vec<_> = pairs
                .iter()
                .map(|(h, v)| (if normal(h) == "extra" { "notes".to_owned() } else { h.clone() }, *v))
                .collect();
            record(out, &renamed, None)?;
            continue;
        }
        let extra = cell("extra");
        let fields = if extra.starts_with("NoteType:") { note_fields(extra) } else { Vec::new() };
        let kind = fields.first().map_or("", |(_, v)| v.as_str());
        let schema = note_schema(kind);
        let mut r = Record::new(schema.unwrap_or("secure-note"), cell("name"));
        if fields.is_empty() {
            r.note(extra);
        }
        for (name, value) in &fields {
            match name.as_str() {
                "NoteType" if schema.is_some() => {}
                // LastPass writes this about itself.
                "Language" => {}
                "Expiration Date" if value.trim() == "," => {}
                _ => r.put(name, value),
            }
        }
        for (header, value) in &pairs {
            match normal(header).as_str() {
                "url" | "extra" | "name" | "grouping" => {}
                "fav" => r.favorite(value),
                _ => r.put(header, value),
            }
        }
        r.item.folder = out.folder(cell("grouping").split('\\'))?;
        out.push(r)?;
    }
    Ok(())
}
