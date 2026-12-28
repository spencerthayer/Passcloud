//! KeePass: KDBX 4 databases through the `keepass` crate, and KeePass 2 XML exports.

use std::rc::Rc;

use std::io::Read;

use base64::{Engine, prelude::BASE64_STANDARD};
use keepass::{Database, DatabaseKey, db::GroupRef};
use quick_xml::{Reader, events::Event};
use zeroize::Zeroizing;

use super::record::{MAX_ATTACHED, Record};
use super::{Builder, ImportError, Options, Result, invalid};

const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 1_000_000;
/// A database is compressed inside its encryption, which the crate unpacks without a limit, so the file
/// itself is kept small.
const MAX_KDBX: usize = 16 * 1024 * 1024;
const MAX_BINARY: usize = 16 * 1024 * 1024;
const MAX_MEMORY: u64 = 1024 * 1024 * 1024;

#[derive(Default)]
struct Entry {
    strings: Vec<(String, Zeroizing<String>)>,
    tags: String,
    /// Shared, so that naming one file many times does not copy it.
    files: Vec<(String, Rc<[u8]>)>,
    expires: String,
    old_passwords: Vec<Zeroizing<String>>,
}

fn entry(out: &mut Builder, path: &[String], trashed: bool, mut e: Entry) -> Result<()> {
    e.strings.sort_by(|a, b| a.0.cmp(&b.0));
    let get = |key: &str| e.strings.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str());
    let bare = ["UserName", "Password", "URL", "otp"].iter().all(|k| get(k).is_empty());
    let schema = if bare && !get("Notes").is_empty() { "secure-note" } else { "login" };
    let mut r = Record::new(schema, get("Title"));
    for (key, value) in &e.strings {
        match key.as_str() {
            "Title" => {}
            // Extra addresses, after the first.
            extra if extra.starts_with("KP2A_URL") => {}
            "UserName" => r.put("username", value),
            "Password" => r.put("password", value),
            "URL" => r.put("url", value),
            "Notes" => r.note(value),
            "otp" => r.put("totp", value),
            _ => r.put(key, value),
        }
    }
    for (_, url) in e.strings.iter().filter(|(k, _)| k.starts_with("KP2A_URL")) {
        r.put("url", url);
    }
    r.tags(&e.tags);
    if !e.expires.is_empty() {
        r.plain("Expires", "expiration-date", &e.expires);
    }
    r.old_passwords(&e.old_passwords.iter().map(|p| p.as_str()).collect::<Vec<_>>());
    for (name, bytes) in &e.files {
        out.attach(&mut r, name, bytes);
    }
    r.item.folder = out.folder(path.iter().map(String::as_str))?;
    if trashed {
        r.item.archived = true;
        out.warn("Entries from the KeePass recycle bin were imported as archived.");
    }
    out.push(r)
}

// ---- KDBX

/// Refuses a header that would make the crate panic or use absurd memory or time.
fn check_header(data: &[u8]) -> Result<()> {
    let damaged = || invalid("The database header is damaged.");
    if data.len() < 12 || data[..8] != [0x03, 0xd9, 0xa2, 0x9a, 0x67, 0xfb, 0x4b, 0xb5] {
        return Err(invalid("Not a KeePass 2 database."));
    }
    if u16::from_le_bytes([data[10], data[11]]) != 4 {
        return Err(ImportError::Unsupported(
            "Only KDBX 4 databases can be read. Save the database as KDBX 4 in KeePass first.",
        ));
    }
    let mut at = 12;
    let (mut chacha, mut iv) = (false, 0);
    loop {
        let kind = *data.get(at).ok_or_else(damaged)?;
        let length = data.get(at + 1..at + 5).ok_or_else(damaged)?;
        let length = u32::from_le_bytes(length.try_into().map_err(|_| damaged())?) as usize;
        let end = (at + 5).checked_add(length).ok_or_else(damaged)?;
        let value = data.get(at + 5..end).ok_or_else(damaged)?;
        at = end;
        let fits = match kind {
            0 => break,
            2 => {
                chacha = value.starts_with(&[0xd6, 0x03, 0x8a, 0x2b]);
                length == 16
            }
            3 => length == 4,
            4 => length == 32,
            7 => {
                iv = length;
                true
            }
            11 | 12 => {
                check_dictionary(value, kind == 11)?;
                true
            }
            _ => true,
        };
        if !fits {
            return Err(damaged());
        }
    }
    if iv != if chacha { 12 } else { 16 } {
        return Err(damaged());
    }
    Ok(())
}

/// The key settings: every number as long as its type says, and no more work than a person would ask for.
fn check_dictionary(data: &[u8], kdf: bool) -> Result<()> {
    let damaged = || invalid("The database header is damaged.");
    let take = |at: &mut usize, n: usize| {
        let end = at.checked_add(n).ok_or_else(damaged)?;
        let part = data.get(*at..end).ok_or_else(damaged)?;
        *at = end;
        Ok::<_, ImportError>(part)
    };
    let length = |at: &mut usize| {
        Ok::<_, ImportError>(u32::from_le_bytes(take(at, 4)?.try_into().map_err(|_| damaged())?) as usize)
    };
    let mut at = 2;
    let (mut memory, mut iterations, mut lanes, mut rounds) = (0, 0, 0, 0);
    while let Some(&kind) = data.get(at).filter(|k| **k != 0) {
        at += 1;
        let n = length(&mut at)?;
        let key = take(&mut at, n)?;
        let n = length(&mut at)?;
        let value = take(&mut at, n)?;
        let wanted = match kind {
            0x04 | 0x0c => Some(4),
            0x05 | 0x0d => Some(8),
            _ => None,
        };
        if wanted.is_some_and(|w| w != value.len()) {
            return Err(damaged());
        }
        let mut number = [0; 8];
        number[..value.len().min(8)].copy_from_slice(&value[..value.len().min(8)]);
        let number = u64::from_le_bytes(number);
        match key {
            b"M" => memory = number,
            b"I" => iterations = number,
            b"P" => lanes = number,
            b"R" => rounds = number,
            _ => {}
        }
    }
    let heavy = memory > MAX_MEMORY
        || iterations.saturating_mul(memory.max(1)) > 32 * MAX_MEMORY
        || lanes > 64
        || rounds > 200_000_000;
    if kdf && heavy {
        return Err(ImportError::TooLarge("key settings that need too much memory or time"));
    }
    Ok(())
}

pub(super) fn kdbx(out: &mut Builder, data: &[u8], options: &Options) -> Result<()> {
    if data.len() > MAX_KDBX {
        return Err(ImportError::TooLarge("more than 16 MiB, too much for a KeePass database"));
    }
    check_header(data)?;
    let mut key = DatabaseKey::new();
    if let Some(password) = options.password {
        key = key.with_password(password);
    }
    if let Some(mut file) = options.keyfile {
        key = key.with_keyfile(&mut file).map_err(|_| invalid("The key file cannot be read."))?;
    }
    if key.is_empty() {
        return Err(ImportError::NeedsPassword);
    }
    let db = Database::parse(data, key).map_err(|e| match e {
        keepass::error::DatabaseOpenError::Key(_) => ImportError::WrongPassword,
        _ => invalid("The database is damaged or uses something this version cannot read."),
    })?;
    let recycle = db.meta.recyclebin_uuid;
    group(out, db.root(), &mut Vec::new(), recycle.map(|id| id.to_string()).as_deref(), false, 0)
}

fn group(
    out: &mut Builder,
    at: GroupRef<'_>,
    path: &mut Vec<String>,
    recycle: Option<&str>,
    trashed: bool,
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(ImportError::TooLarge("groups nested too deeply"));
    }
    let trashed = trashed || recycle.is_some_and(|r| at.id().uuid().to_string() == r);
    for e in at.entries() {
        let mut taken = Entry {
            strings: e.fields.iter().map(|(k, v)| (k.clone(), Zeroizing::new(v.get().clone()))).collect(),
            tags: e.tags.join(","),
            files: Vec::new(),
            ..Entry::default()
        };
        let mut held = 0;
        for (name, attachment) in e.attachments_named() {
            let bytes = attachment.data.get();
            held += bytes.len();
            if held > MAX_ATTACHED {
                out.warn("Some attachments are too large to keep in a record and were not imported.");
                break;
            }
            taken.files.push((name.to_owned(), bytes.as_slice().into()));
        }
        if e.times.expires == Some(true) {
            taken.expires = e.times.expiry.date().to_string();
        }
        for old in e.history.iter().flat_map(|h| h.get_entries()) {
            taken.old_passwords.extend(old.get_password().map(|p| Zeroizing::new(p.to_owned())));
        }
        entry(out, path, trashed, taken)?;
    }
    for child in at.groups() {
        path.push(child.name.clone());
        group(out, child, path, recycle, trashed, depth + 1)?;
        path.pop();
    }
    Ok(())
}

// ---- XML

#[derive(Default)]
struct Node {
    name: String,
    attributes: Vec<(String, String)>,
    text: Zeroizing<String>,
    children: Vec<Node>,
}

impl Node {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }

    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    fn text_of(&self, name: &str) -> &str {
        self.child(name).map_or("", |c| c.text.as_str())
    }

    fn attribute(&self, name: &str) -> &str {
        self.attributes.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }
}

/// A small tree. No DTD is read, so no entity can expand.
fn tree(bytes: &[u8]) -> Result<Node> {
    let damaged = || invalid("The XML is damaged.");
    let text = std::str::from_utf8(bytes).map_err(|_| damaged())?;
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut open = vec![Node::default()];
    let mut nodes = 0;
    loop {
        let event = reader.read_event().map_err(|_| damaged())?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(start) | Event::Empty(start) => {
                nodes += 1;
                if nodes > MAX_NODES || open.len() > MAX_DEPTH * 2 {
                    return Err(ImportError::TooLarge("XML that is too large or too deep"));
                }
                let attributes = start
                    .attributes()
                    .take(16)
                    .map(|a| a.map(|a| (a.key.as_ref().to_string(), a.value.into_owned())))
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|_| damaged())?;
                let node = Node { name: start.name().as_ref().to_string(), attributes, ..Node::default() };
                if empty {
                    open.last_mut().ok_or_else(damaged)?.children.push(node);
                } else {
                    open.push(node);
                }
            }
            Event::End(_) => {
                let node = open.pop().ok_or_else(damaged)?;
                open.last_mut().ok_or_else(damaged)?.children.push(node);
            }
            Event::Text(t) => {
                open.last_mut().ok_or_else(damaged)?.text.push_str(&t);
            }
            Event::CData(t) => open.last_mut().ok_or_else(damaged)?.text.push_str(&t),
            Event::GeneralRef(reference) => {
                let c = match reference.resolve_char_ref().map_err(|_| damaged())? {
                    Some(c) => c,
                    None => match &*reference {
                        "lt" => '<',
                        "gt" => '>',
                        "amp" => '&',
                        "apos" => '\'',
                        "quot" => '"',
                        _ => return Err(damaged()),
                    },
                };
                open.last_mut().ok_or_else(damaged)?.text.push(c);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    match open.pop() {
        Some(root) if open.is_empty() => Ok(root),
        _ => Err(damaged()),
    }
}

struct Xml<'a> {
    /// `(ID, contents)` of the files entries point at.
    binaries: Vec<(&'a str, Rc<[u8]>)>,
    recycle: &'a str,
}

fn binary(out: &mut Builder, node: &Node) -> Option<Vec<u8>> {
    let bytes = BASE64_STANDARD.decode(node.text.trim()).ok()?;
    if !node.attribute("Compressed").eq_ignore_ascii_case("true") {
        return Some(bytes);
    }
    let mut unpacked = Vec::new();
    flate2::read::GzDecoder::new(bytes.as_slice()).take(MAX_BINARY as u64 + 1).read_to_end(&mut unpacked).ok()?;
    if unpacked.len() > MAX_BINARY {
        out.warn("Some attachments are too large to keep in a record and were not imported.");
        return None;
    }
    Some(unpacked)
}

pub(super) fn xml(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let root = tree(bytes)?;
    let file = root.child("KeePassFile").ok_or_else(|| invalid("Not a KeePass XML export."))?;
    let meta = file.child("Meta");
    let mut xml = Xml { binaries: Vec::new(), recycle: meta.map_or("", |m| m.text_of("RecycleBinUUID")) };
    let mut unpacked = 0;
    for node in meta.and_then(|m| m.child("Binaries")).into_iter().flat_map(|b| b.all("Binary")) {
        if let Some(bytes) = binary(out, node) {
            unpacked += bytes.len();
            if unpacked > super::MAX_UNPACKED {
                return Err(ImportError::TooLarge("too much data inside"));
            }
            xml.binaries.push((node.attribute("ID"), bytes.into()));
        }
    }
    let top = file.child("Root").and_then(|r| r.child("Group")).ok_or_else(|| invalid("The XML has no groups."))?;
    xml_group(out, &xml, top, &mut Vec::new(), false)
}

fn xml_entry(out: &mut Builder, xml: &Xml, node: &Node) -> Result<Entry> {
    let mut entry = Entry { tags: node.text_of("Tags").replace(';', ","), ..Entry::default() };
    for string in node.all("String") {
        let Some(value) = string.child("Value") else { continue };
        if value.attribute("Protected").eq_ignore_ascii_case("true") {
            return Err(ImportError::Unsupported(
                "This XML still has encrypted values. Use KeePass's “Export” to KeePass XML.",
            ));
        }
        entry.strings.push((string.text_of("Key").to_owned(), value.text.clone()));
    }
    for file in node.all("Binary") {
        let reference = file.child("Value").map_or("", |v| v.attribute("Ref"));
        match xml.binaries.iter().find(|(id, _)| *id == reference) {
            Some((_, bytes)) => entry.files.push((file.text_of("Key").to_owned(), bytes.clone())),
            None => out.warn("Some attachments named by the export are not in it."),
        }
    }
    if let Some(times) = node.child("Times").filter(|t| t.text_of("Expires").eq_ignore_ascii_case("true")) {
        entry.expires = times.text_of("ExpiryTime").split('T').next().unwrap_or_default().to_owned();
    }
    for old in node.child("History").into_iter().flat_map(|h| h.all("Entry")) {
        for string in old.all("String").filter(|s| s.text_of("Key") == "Password") {
            entry.old_passwords.push(Zeroizing::new(string.text_of("Value").to_owned()));
        }
    }
    Ok(entry)
}

/// The tree is at most `MAX_DEPTH * 2` deep, which bounds this recursion.
fn xml_group(out: &mut Builder, xml: &Xml, node: &Node, path: &mut Vec<String>, trashed: bool) -> Result<()> {
    let trashed = trashed || (!xml.recycle.is_empty() && node.text_of("UUID") == xml.recycle);
    for child in node.all("Entry") {
        let parsed = xml_entry(out, xml, child)?;
        entry(out, path, trashed, parsed)?;
    }
    for child in node.all("Group") {
        path.push(child.text_of("Name").to_owned());
        xml_group(out, xml, child, path, trashed)?;
        path.pop();
    }
    Ok(())
}
