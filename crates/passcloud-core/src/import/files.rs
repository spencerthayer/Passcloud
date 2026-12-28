//! Single files: OTP addresses, SSH keys, PEM and PKCS#12, environment files and `pass` entries.

use base64::{
    Engine,
    prelude::{BASE64_STANDARD, BASE64_STANDARD_NO_PAD},
};
use p12_keystore::{KeyStore, KeyStoreEntry, Pkcs12ImportPolicy};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::record::Record;
use super::{Builder, ImportError, Imported, Options, Result, invalid};
use crate::{FieldValue, Otp};

const MAX_TEXT: usize = 1024 * 1024;

fn text(bytes: &[u8]) -> Result<&str> {
    if bytes.len() > MAX_TEXT * 4 {
        return Err(ImportError::TooLarge("more than 4 MiB of text"));
    }
    std::str::from_utf8(bytes)
        .map(|t| t.trim_start_matches('\u{feff}'))
        .map_err(|_| invalid("The file is not text. An encrypted file must be decrypted first."))
}

/// The file's name without its folders.
fn base(filename: &str) -> &str {
    filename.rsplit(['/', '\\']).next().unwrap_or_default()
}

fn stem(filename: &str) -> &str {
    let name = base(filename);
    name.rsplit_once('.').map_or(name, |(stem, _)| if stem.is_empty() { name } else { stem })
}

fn otp_record(otp: &Otp) -> Record {
    let title = match (otp.issuer.is_empty(), otp.account.is_empty()) {
        (false, false) => format!("{} ({})", otp.issuer, otp.account),
        (false, true) => otp.issuer.clone(),
        _ => otp.account.clone(),
    };
    let mut r = Record::new("two-factor-authentication", &title);
    let uri = otp.to_uri();
    let param = |name: &str| {
        uri.split(['?', '&']).find_map(|p| p.strip_prefix(name).and_then(|p| p.strip_prefix('='))).unwrap_or_default()
    };
    r.put("account", &otp.account);
    r.put("issuer", &otp.issuer);
    let hotp = matches!(otp.factor(), crate::Factor::Hotp { .. });
    r.put("type", if hotp { "HOTP" } else { "TOTP" });
    r.put(if hotp { "hotp-secret" } else { "secret" }, param("secret"));
    r.put("algorithm", otp.algorithm().name());
    r.put("digits", &otp.digits().to_string());
    match otp.factor() {
        crate::Factor::Totp { period } => r.put("period", &period.to_string()),
        crate::Factor::Hotp { counter } => r.put("counter", &counter.to_string()),
    }
    r.put("uri", &uri);
    r
}

pub(super) fn otpauth(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let mut found = false;
    for (number, line) in text(bytes)?.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("otpauth-migration:") {
            out.warn("Google Authenticator transfer codes cannot be read. Export each account as otpauth://.");
            continue;
        }
        let otp = Otp::parse_uri(line).map_err(|e| invalid(format!("Line {}: {e}", number + 1)))?;
        out.push(otp_record(&otp))?;
        found = true;
    }
    if found { Ok(()) } else { Err(invalid("There is no otpauth:// address in this file.")) }
}

/// The algorithm, `SHA256:…` fingerprint and type of an SSH public key blob.
fn describe(blob: &[u8]) -> Option<(&'static str, String)> {
    let kind = ssh_string(blob, &mut 0)?;
    let algorithm = match kind {
        b"ssh-ed25519" => "Ed25519",
        b"ssh-rsa" => "RSA",
        b"ssh-dss" => "DSA",
        b"sk-ssh-ed25519@openssh.com" => "Ed25519-SK",
        b"sk-ecdsa-sha2-nistp256@openssh.com" => "ECDSA-SK",
        _ if kind.starts_with(b"ecdsa-sha2-") => "ECDSA",
        _ => return None,
    };
    Some((algorithm, format!("SHA256:{}", BASE64_STANDARD_NO_PAD.encode(Sha256::digest(blob)))))
}

fn ssh_string<'a>(data: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let length = u32::from_be_bytes(data.get(*at..*at + 4)?.try_into().ok()?) as usize;
    let end = at.checked_add(4)?.checked_add(length)?;
    let value = data.get(*at + 4..end)?;
    *at = end;
    Some(value)
}

/// The public key an OpenSSH private key file carries in the clear, encrypted or not.
fn public_blob(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).map(str::trim).collect();
    let data = BASE64_STANDARD.decode(body).ok()?;
    let rest = data.strip_prefix(b"openssh-key-v1\0")?;
    let mut at = 0;
    for _ in 0..3 {
        ssh_string(rest, &mut at)?;
    }
    at += 4;
    ssh_string(rest, &mut at).map(<[u8]>::to_vec)
}

pub(super) fn ssh(out: &mut Builder, bytes: &[u8], filename: &str) -> Result<()> {
    let text = text(bytes)?.trim();
    let mut r;
    let blob;
    if text.starts_with("-----BEGIN ") {
        if !text.lines().next().is_some_and(|l| l.contains("PRIVATE KEY")) {
            return Err(invalid("This is not an SSH key."));
        }
        r = Record::new("ssh-key", stem(filename));
        r.put("private-key", &format!("{text}\n"));
        blob = public_blob(text);
    } else {
        let mut parts = text.splitn(3, ' ');
        let (kind, key) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        let comment = parts.next().unwrap_or_default().trim();
        let decoded = BASE64_STANDARD.decode(key).ok().filter(|b| ssh_string(b, &mut 0) == Some(kind.as_bytes()));
        let Some(decoded) = decoded.filter(|_| !comment.contains('\n')) else {
            return Err(invalid("This is not an SSH key."));
        };
        r = Record::new("ssh-key", if comment.is_empty() { stem(filename) } else { comment });
        r.put("comment", comment);
        r.put("public-key", text);
        blob = Some(decoded);
    }
    if let Some((algorithm, fingerprint)) = blob.as_deref().and_then(describe) {
        r.put("algorithm", algorithm);
        r.put("fingerprint", &fingerprint);
    }
    out.push(r)
}

/// The PEM blocks of a file as `(label, block)`.
fn blocks(text: &str) -> Result<Vec<(&str, &str)>> {
    let mut all = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("-----BEGIN ") {
        rest = &rest[start..];
        let damaged = || invalid("A PEM block has no end.");
        let label = rest[11..].split_once("-----").ok_or_else(damaged)?.0;
        let end = format!("-----END {label}-----");
        let length = rest.find(&end).ok_or_else(damaged)? + end.len();
        all.push((label, &rest[..length]));
        rest = &rest[length..];
        if all.len() > 100 {
            return Err(ImportError::TooLarge("too many PEM blocks"));
        }
    }
    Ok(all)
}

fn certificate(out: &mut Builder, title: &str, certificates: &[String], key: Option<&str>) -> Result<()> {
    let mut r = Record::new("ssl-tls-certificate", title);
    if let Some((leaf, chain)) = certificates.split_first() {
        r.put("certificate", leaf);
        if !chain.is_empty() {
            r.item.set_value("chain", Some(FieldValue::stored(chain.to_vec())));
        }
    }
    if let Some(key) = key {
        r.put("private-key", key);
    }
    out.push(r)
}

pub(super) fn pem(out: &mut Builder, bytes: &[u8], filename: &str) -> Result<()> {
    let text = text(bytes)?;
    let mut certificates = Vec::new();
    let mut keys = Vec::new();
    let mut pgp = (None, None);
    let mut other = Vec::new();
    for (label, block) in blocks(text)? {
        let block = format!("{block}\n");
        match label {
            "CERTIFICATE" | "TRUSTED CERTIFICATE" | "X509 CERTIFICATE" => certificates.push(block),
            "PGP PUBLIC KEY BLOCK" => pgp.0 = Some(block),
            "PGP PRIVATE KEY BLOCK" => pgp.1 = Some(block),
            "PGP MESSAGE" => return Err(ImportError::Unsupported("Decrypt this file first.")),
            label if label.ends_with("PRIVATE KEY") => keys.push(block),
            _ => other.push((label.to_owned(), block)),
        }
    }
    let title = stem(filename);
    if pgp.0.is_some() || pgp.1.is_some() {
        let mut r = Record::new("gpg-pgp-key", title);
        r.put("public-key", pgp.0.as_deref().unwrap_or_default());
        r.put("private-key", pgp.1.as_deref().unwrap_or_default());
        out.push(r)?;
    }
    if !certificates.is_empty() {
        certificate(out, title, &certificates, keys.first().map(String::as_str))?;
    }
    let used = usize::from(!certificates.is_empty());
    for key in keys.iter().skip(used) {
        if key.contains("OPENSSH PRIVATE KEY") {
            ssh(out, key.as_bytes(), filename)?;
        } else {
            certificate(out, title, &[], Some(key))?;
        }
    }
    if !other.is_empty() {
        let mut r = Record::new("custom", title);
        for (label, block) in &other {
            r.hidden(label, block);
        }
        out.push(r)?;
    }
    if blocks(text)?.is_empty() { Err(invalid("There is no PEM block in this file.")) } else { Ok(()) }
}

fn to_pem(label: &str, der: &[u8]) -> String {
    let body = BASE64_STANDARD.encode(der);
    let mut pem = format!("-----BEGIN {label}-----\n");
    for line in body.as_bytes().chunks(64) {
        pem.extend(line.iter().map(|b| char::from(*b)));
        pem.push('\n');
    }
    pem + "-----END " + label + "-----\n"
}

pub(super) fn pkcs12(out: &mut Builder, bytes: &[u8], options: &Options) -> Result<()> {
    if bytes.len() > MAX_TEXT {
        return Err(ImportError::TooLarge("more than 1 MiB, too much for a PKCS#12 container"));
    }
    let password = options.password.ok_or(ImportError::NeedsPassword)?;
    // The crate bounds the key derivation work by default.
    let store = KeyStore::from_pkcs12(bytes, password, Pkcs12ImportPolicy::Relaxed)
        .map_err(|_| invalid("The container cannot be opened: wrong password, or it is damaged."))?;
    let title = stem(options.filename);
    let mut trusted = Vec::new();
    let mut found = false;
    for (alias, entry) in store.entries() {
        match entry {
            KeyStoreEntry::PrivateKeyChain(chain) => {
                let certificates: Vec<String> =
                    chain.certs().iter().map(|c| to_pem("CERTIFICATE", c.as_der())).collect();
                let key = to_pem("PRIVATE KEY", chain.key().as_der());
                certificate(out, if title.is_empty() { alias } else { title }, &certificates, Some(&key))?;
                found = true;
            }
            KeyStoreEntry::Certificate(c) => trusted.push(to_pem("CERTIFICATE", c.as_der())),
            KeyStoreEntry::Secret(_) => out.warn("Secret keys in the container were not imported."),
        }
    }
    if !trusted.is_empty() {
        certificate(out, title, &trusted, None)?;
        found = true;
    }
    if found { Ok(()) } else { Err(invalid("The container has no certificate or key.")) }
}

/// The value of one line: quotes removed, and escapes read inside double quotes.
fn unquote(value: &str, lines: &mut std::str::Lines) -> Result<String> {
    let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        let end = value.find(" #").unwrap_or(value.len());
        return Ok(value[..end].trim_end().to_owned());
    };
    let mut out = String::new();
    let mut rest = &value[1..];
    loop {
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            if c == quote {
                // `'a'\''b'` is how a shell writes a quote within single quotes.
                match chars.as_str().strip_prefix("\\''").filter(|_| quote == '\'') {
                    Some(more) => {
                        out.push('\'');
                        chars = more.chars();
                        continue;
                    }
                    None => return Ok(out),
                }
            }
            if c == '\\' && quote == '"' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some(c @ ('"' | '\\' | '$' | '`')) => out.push(c),
                    Some(c) => out.extend(['\\', c]),
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out.push('\n');
        rest = lines.next().ok_or_else(|| invalid("A quoted value has no closing quote."))?;
        if out.len() > MAX_TEXT {
            return Err(ImportError::TooLarge("a value that is too long"));
        }
    }
}

pub(super) fn env(out: &mut Builder, bytes: &[u8], filename: &str) -> Result<()> {
    let mut lines = text(bytes)?.lines();
    let mut variables = Map::new();
    let mut unread = 0;
    while let Some(line) = lines.next() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let pair = line.split_once('=').map(|(k, v)| (k.trim(), v.trim_start()));
        let Some((key, value)) = pair.filter(|(k, _)| !k.is_empty() && !k.contains(char::is_whitespace)) else {
            unread += 1;
            continue;
        };
        if variables.len() >= 1000 {
            return Err(ImportError::TooLarge("too many variables"));
        }
        variables.insert(key.to_owned(), unquote(value, &mut lines)?.into());
    }
    if variables.is_empty() {
        return Err(invalid("There is no variable in this file."));
    }
    let name = base(filename);
    let environment = name.strip_prefix(".env.").unwrap_or_else(|| name.strip_suffix(".env").unwrap_or_default());
    let title = if name.is_empty() { "Environment" } else { name };
    let mut r = Record::new("environment-configuration", title);
    r.put("environment", environment);
    r.item.set_value("variables", Some(FieldValue::stored(Value::Object(variables))));
    if unread > 0 {
        r.hidden("Original file", text(bytes)?);
        out.warn("Some lines are not variables. The whole file was kept as a hidden field.");
    }
    out.push(r)
}

/// One decrypted `pass` or `gopass` entry. `path` is its path within the store, such as `web/github.com.gpg`.
pub(super) fn pass(out: &mut Builder, bytes: &[u8], path: &str) -> Result<()> {
    if bytes.starts_with(b"-----BEGIN PGP MESSAGE") || bytes.starts_with(b"age-encryption.org") {
        return Err(ImportError::Unsupported("This entry is still encrypted. Decrypt it first."));
    }
    let text = text(bytes)?;
    let mut lines = text.lines().peekable();
    let gopass = lines.next_if_eq(&"GOPASS-SECRET-1.0").is_some();
    // A gopass secret has its keys first and its body after; `pass` puts the password on the first line.
    let password = if gopass { "" } else { lines.next().unwrap_or_default() };

    let mut folders: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != "..").collect();
    let file = folders.pop().unwrap_or_default();
    let title = [".gpg", ".age", ".asc", ".txt"].iter().find_map(|e| file.strip_suffix(e)).unwrap_or(file);
    let mut r = Record::new("login", title);
    let mut notes = String::new();
    if password.starts_with("otpauth://") {
        r.put("totp", password);
    } else {
        r.put("password", password);
    }
    for line in lines {
        if line.starts_with("otpauth://") {
            r.put("totp", line);
            continue;
        }
        let pair = line.split_once(':').map(|(k, v)| (k.trim(), v.trim()));
        match pair {
            Some((key, value))
                if !key.is_empty() && key.len() <= 40 && !value.is_empty() && !value.starts_with("//") =>
            {
                match key.to_ascii_lowercase().as_str() {
                    "user" | "username" | "login" => r.put("username", value),
                    "password" => r.put("password", value),
                    _ => r.put(key, value),
                }
            }
            _ => {
                notes.push_str(line);
                notes.push('\n');
            }
        }
    }
    r.note(notes.trim_end());
    // `web/github.com/spencer` is how many stores name the site and then the login.
    if !r.has("websites") {
        let site = [title].into_iter().chain(folders.last().copied()).find(|p| p.contains('.') && !p.contains(' '));
        if let Some(site) = site {
            if site != title && !r.has("username") {
                r.put("username", title);
            }
            r.put("url", site);
        }
    }
    r.item.folder = out.folder(folders)?;
    out.push(r)
}

/// A whole password store, already decrypted, as `(path in the store, text)`.
pub fn pass_entries<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Imported> {
    let mut out = Builder::default();
    for (path, text) in entries {
        pass(&mut out, text.as_bytes(), path)?;
    }
    out.finish()
}
