//! JSON exports: Bitwarden, Proton Pass, Enpass, and any other through a mapping.

use serde_json::{Map, Value};

use super::record::{Record, normal};
use super::table::{record, schema_of};
use super::{Builder, Format, ImportError, Mapping, Result, Zip, invalid};

/// Keys of one flattened object.
const MAX_KEYS: usize = 1000;

type Object = Map<String, Value>;

pub(super) fn parse(bytes: &[u8]) -> Result<Value> {
    let bytes = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes);
    // serde_json's own message can quote a value, so only the place is reported.
    serde_json::from_slice(bytes).map_err(|e| invalid(format!("Not valid JSON, at line {}.", e.line())))
}

fn object(value: Value) -> Object {
    match value {
        Value::Object(all) => all,
        _ => Object::new(),
    }
}

fn list(value: Option<Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(all)) => all,
        _ => Vec::new(),
    }
}

/// Removes a key and gives its text, empty when it is not text.
fn take(object: &mut Object, key: &str) -> String {
    match object.remove(key) {
        Some(Value::String(text)) => text,
        Some(Value::Number(number)) => number.to_string(),
        Some(other) => {
            object.insert(key.to_owned(), other);
            String::new()
        }
        None => String::new(),
    }
}

fn drop_keys(object: &mut Object, keys: &[&str]) {
    for key in keys {
        object.remove(*key);
    }
}

pub(super) fn detect(text: &str) -> Format {
    let Ok(value) = serde_json::from_str::<Value>(text) else { return Format::Json };
    let first = |key: &str| value.get(key).and_then(Value::as_array).and_then(|a| a.first());
    let item = first("items");
    if super::onepux::is_item(&value) {
        Format::OnePasswordJson
    } else if value.get("encrypted").is_some() && value.get("vaults").is_some_and(Value::is_object) {
        Format::ProtonJson
    } else if value.get("encrypted").is_some() || item.is_some_and(|i| i["type"].is_u64() && i.get("name").is_some()) {
        Format::Bitwarden
    } else if item
        .is_some_and(|i| i.get("template_type").is_some() || (i["fields"].is_array() && i["title"].is_string()))
    {
        Format::Enpass
    } else {
        Format::Json
    }
}

pub(super) fn bitwarden(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let mut root = object(parse(bytes)?);
    if root.get("encrypted") == Some(&Value::Bool(true)) {
        return Err(ImportError::Unsupported("Export from Bitwarden as unencrypted JSON. This file is encrypted."));
    }
    if !root.get("items").is_some_and(Value::is_array) {
        return Err(invalid("Not a Bitwarden export."));
    }
    let names: Vec<(String, String)> = ["folders", "collections"]
        .iter()
        .flat_map(|key| list(root.remove(*key)))
        .map(object)
        .map(|mut f| (take(&mut f, "id"), take(&mut f, "name")))
        .collect();
    let folder_name = |id: &str| names.iter().find(|(i, _)| i == id).map(|(_, n)| n.as_str());

    for item in list(root.remove("items")) {
        let mut item = object(item);
        let kind = item.remove("type").and_then(|v| v.as_u64()).unwrap_or(0);
        let schema = match kind {
            2 => "secure-note",
            3 => "credit-card",
            4 => "identity",
            5 => "ssh-key",
            _ => "login",
        };
        let mut r = Record::new(schema, &take(&mut item, "name"));
        let mut folder = take(&mut item, "folderId");
        let collections = list(item.remove("collectionIds"));
        if folder.is_empty() {
            folder = collections.first().and_then(Value::as_str).unwrap_or_default().to_owned();
        }
        if let Some(path) = folder_name(&folder) {
            r.item.folder = out.folder(path.split('/'))?;
        }
        r.note(&take(&mut item, "notes"));
        r.item.favorite = item.remove("favorite") == Some(Value::Bool(true));
        if item.remove("deletedDate").is_some_and(|v| !v.is_null()) {
            r.item.archived = true;
            out.warn("Records from the Bitwarden trash were imported as archived.");
        }

        if let Some(login) = item.remove("login") {
            let mut login = object(login);
            r.put("username", &take(&mut login, "username"));
            r.put("password", &take(&mut login, "password"));
            r.put("totp", &take(&mut login, "totp"));
            for uri in list(login.remove("uris")) {
                r.put("websites", uri["uri"].as_str().unwrap_or_default());
            }
            if let Some(passkeys) =
                login.remove("fido2Credentials").filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
            {
                r.json("Passkey data", &passkeys);
                out.warn("Passkeys cannot be moved through this file. Their data was kept, but make new ones.");
            }
            drop_keys(&mut login, &["passwordRevisionDate"]);
            r.rest("", &login);
        }
        if let Some(card) = item.remove("card") {
            let mut card = object(card);
            r.put("cardholder", &take(&mut card, "cardholderName"));
            r.put("number", &take(&mut card, "number"));
            r.put("verification-code", &take(&mut card, "code"));
            let (month, year) = (take(&mut card, "expMonth"), take(&mut card, "expYear"));
            if !month.is_empty() || !year.is_empty() {
                r.put("expiration", &format!("{month}/{year}"));
            }
            r.rest("", &card);
        }
        if let Some(identity) = item.remove("identity") {
            let mut identity = object(identity);
            for key in ["title", "firstName", "middleName", "lastName", "email", "phone"] {
                r.put(key, &take(&mut identity, key));
            }
            r.rest("", &identity);
        }
        if let Some(key) = item.remove("sshKey") {
            let mut key = object(key);
            r.put("private-key", &take(&mut key, "privateKey"));
            r.put("public-key", &take(&mut key, "publicKey"));
            r.put("fingerprint", &take(&mut key, "keyFingerprint"));
            r.rest("", &key);
        }
        for field in list(item.remove("fields")) {
            let name = field["name"].as_str().unwrap_or("Field");
            match field["value"].as_str() {
                // Bitwarden's hidden kind.
                Some(value) if field["type"] == 1 => r.put_secret(&[name], value),
                _ => r.json(name, &field["value"]),
            }
        }
        let history = list(item.remove("passwordHistory"));
        r.old_passwords(&history.iter().filter_map(|h| h["password"].as_str()).collect::<Vec<_>>());
        item.remove("secureNote");
        drop_keys(&mut item, &["id", "organizationId", "reprompt", "creationDate", "revisionDate", "key"]);
        r.rest("", &item);
        out.push(r)?;
    }
    Ok(())
}

pub(super) fn proton(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let unzipped;
    let bytes = if bytes.starts_with(b"PK") {
        unzipped =
            Zip::open(bytes)?.read("Proton Pass/data.json")?.ok_or_else(|| invalid("Not a Proton Pass export."))?;
        &unzipped
    } else {
        bytes
    };
    let mut root = object(parse(bytes)?);
    if root.get("encrypted") == Some(&Value::Bool(true)) {
        return Err(ImportError::Unsupported("Export from Proton Pass without encryption."));
    }
    let Some(Value::Object(vaults)) = root.remove("vaults") else {
        return Err(invalid("Not a Proton Pass export."));
    };
    for (_, vault) in vaults {
        let mut vault = object(vault);
        let folder = take(&mut vault, "name");
        for item in list(vault.remove("items")) {
            let mut item = object(item);
            let mut data = object(item.remove("data").unwrap_or_default());
            let mut metadata = object(data.remove("metadata").unwrap_or_default());
            let kind = take(&mut data, "type");
            let mut content = object(data.remove("content").unwrap_or_default());
            let schema = schema_of(&kind).unwrap_or("login");
            let mut r = Record::new(schema, &take(&mut metadata, "name"));
            r.item.folder = out.folder([folder.as_str()])?;
            r.note(&take(&mut metadata, "note"));
            let alias = take(&mut item, "aliasEmail");
            if kind == "alias" {
                r.put("username", &alias);
                r.item.aliases.push(alias);
            } else if !alias.is_empty() {
                r.hidden("Alias", &alias);
            }
            r.item.pinned = item.remove("pinned") == Some(Value::Bool(true));
            if item.remove("state") == Some(Value::from(2)) {
                r.item.archived = true;
                out.warn("Records from the Proton Pass trash were imported as archived.");
            }

            let username = take(&mut content, "itemUsername");
            let email = take(&mut content, "itemEmail");
            r.put("username", &username);
            if !email.is_empty() {
                r.put("email", &email);
            }
            r.put("password", &take(&mut content, "password"));
            r.put("totp", &take(&mut content, "totpUri"));
            for url in list(content.remove("urls")) {
                r.put("websites", url.as_str().unwrap_or_default());
            }
            if content.get("passkeys").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                out.warn("Passkeys cannot be moved through this file. Their data was kept, but make new ones.");
            }
            if schema == "credit-card" {
                r.put("cardholder", &take(&mut content, "cardholderName"));
                r.put("number", &take(&mut content, "number"));
                r.put("expiration", &take(&mut content, "expirationDate"));
                r.put("verification-code", &take(&mut content, "verificationNumber"));
                r.put("pin", &take(&mut content, "pin"));
                content.remove("cardType");
            }
            r.rest("", &content);
            for field in list(data.remove("extraFields")) {
                let label = field["fieldName"].as_str().unwrap_or("Field");
                let value = &field["data"];
                match value["totpUri"].as_str() {
                    Some(uri) => r.put_named(&["totp", label], uri),
                    None => match value["content"].as_str() {
                        Some(content) if field["type"] == "hidden" => r.put_secret(&[label], content),
                        _ => r.json(label, &value["content"]),
                    },
                }
            }
            r.rest("", &data);
            drop_keys(&mut item, &["itemId", "shareId", "createTime", "modifyTime", "contentFormatVersion", "files"]);
            r.rest("", &item);
            out.push(r)?;
        }
    }
    Ok(())
}

pub(super) fn enpass(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let mut root = object(parse(bytes)?);
    if !root.get("items").is_some_and(Value::is_array) {
        return Err(invalid("Not an Enpass export."));
    }
    let folders: Vec<(String, String, String)> = list(root.remove("folders"))
        .into_iter()
        .map(object)
        .map(|mut f| (take(&mut f, "uuid"), take(&mut f, "title"), take(&mut f, "parent_uuid")))
        .collect();
    let path = |id: &str| {
        let mut path = Vec::new();
        let mut next = id;
        // A folder cannot be its own ancestor more often than there are folders, and no deeper than this.
        while let Some((_, title, parent)) = folders.iter().find(|(i, _, _)| i == next).filter(|_| path.len() < 32) {
            path.push(title.as_str());
            next = parent;
        }
        path.reverse();
        path
    };
    for item in list(root.remove("items")) {
        let mut item = object(item);
        let category = take(&mut item, "category");
        let fields = list(item.remove("fields"));
        let schema = match category.as_str() {
            "creditcard" => "credit-card",
            "note" => "secure-note",
            "password" => "password",
            "identity" => "identity",
            "computer" => "server",
            "license" => "software-license",
            "finance" => "bank-account",
            _ => "login",
        };
        let mut r = Record::new(schema, &take(&mut item, "title"));
        if let Some(Value::Array(ids)) = item.remove("folders") {
            r.item.folder = out.folder(ids.first().and_then(Value::as_str).map(path).unwrap_or_default())?;
            for id in ids.iter().skip(1).filter_map(Value::as_str) {
                r.tags(&path(id).join("/"));
            }
        }
        r.note(&take(&mut item, "note"));
        r.item.favorite = item.remove("favorite").and_then(|v| v.as_u64()) == Some(1);
        let archived = item.remove("archived").and_then(|v| v.as_u64()) == Some(1);
        let trashed = item.remove("trashed").and_then(|v| v.as_u64()) == Some(1);
        r.item.archived = archived || trashed;
        if trashed {
            out.warn("Records from the Enpass trash were imported as archived.");
        }
        let mut old = Vec::new();
        for field in &fields {
            let text = |key: &str| field[key].as_str().unwrap_or_default();
            let (label, kind, value) = (text("label"), text("type"), text("value"));
            if kind == "section" || field["deleted"].as_u64() == Some(1) {
                continue;
            }
            old.extend(field["history"].as_array().into_iter().flatten().filter_map(|h| h["value"].as_str()));
            let target = match kind {
                "username" => "username",
                "password" => "password",
                "url" => "websites",
                "totp" => "totp",
                "email" => "email",
                "ccName" => "cardholder",
                "ccNumber" => "number",
                "ccCvc" => "verification-code",
                "ccExpiry" => "expiration",
                "ccPin" => "pin",
                _ => "",
            };
            let first_of_kind = !target.is_empty() && !r.has(target);
            if field["sensitive"].as_u64() == Some(1) {
                r.put_secret(&[if first_of_kind { target } else { "" }, label], value);
            } else if first_of_kind || target == "websites" {
                r.put_named(&[target, label], value);
            } else {
                r.put(label, value);
            }
        }
        r.old_passwords(&old);
        for file in list(item.remove("attachments")) {
            use base64::{Engine, prelude::BASE64_STANDARD};
            let name = file["name"].as_str().unwrap_or("Attachment");
            match file["data"].as_str().and_then(|d| BASE64_STANDARD.decode(d).ok()) {
                Some(bytes) => out.attach(&mut r, name, &bytes),
                None => out.warn("Some attachments could not be read and were not imported."),
            }
        }
        drop_keys(
            &mut item,
            &[
                "uuid",
                "createdAt",
                "updated_at",
                "updatedAt",
                "template_type",
                "icon",
                "subtitle",
                "auto_submit",
                "category_name",
            ],
        );
        r.rest("", &item);
        out.push(r)?;
    }
    Ok(())
}

/// Nested objects become dotted keys; a list of plain values repeats its key.
fn flatten(prefix: &str, value: &Value, into: &mut Vec<(String, String)>) -> Result<()> {
    if into.len() >= MAX_KEYS {
        return Err(ImportError::TooLarge("a record with too many values"));
    }
    match value {
        Value::Null => {}
        Value::String(text) => into.push((prefix.to_owned(), text.clone())),
        Value::Bool(_) | Value::Number(_) => into.push((prefix.to_owned(), value.to_string())),
        Value::Object(all) => {
            for (key, value) in all {
                // Each child gets a copy of the joined name.
                if prefix.len() + key.len() > 1024 {
                    return Err(ImportError::TooLarge("a field name"));
                }
                let key = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                flatten(&key, value, into)?;
            }
        }
        Value::Array(all) if all.iter().all(|v| !v.is_object() && !v.is_array()) => {
            for value in all {
                flatten(prefix, value, into)?;
            }
        }
        Value::Array(_) => into.push((prefix.to_owned(), value.to_string())),
    }
    Ok(())
}

/// The list of records of a generic file: at `pointer`, or else the only list of objects at the top, or
/// the file itself.
fn entries<'a>(root: &'a Value, pointer: &str) -> Result<&'a [Value]> {
    let items = if !pointer.is_empty() {
        root.pointer(pointer)
    } else if root.is_array() {
        Some(root)
    } else {
        let mut lists = root
            .as_object()
            .into_iter()
            .flat_map(Map::values)
            .filter(|v| v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_object)));
        match (lists.next(), lists.next()) {
            (Some(only), None) => Some(only),
            _ => Some(root),
        }
    };
    match items {
        Some(Value::Array(all)) => Ok(all),
        Some(one @ Value::Object(_)) => Ok(std::slice::from_ref(one)),
        _ => Err(invalid("There is no list of records at that place in the JSON.")),
    }
}

/// Every dotted key the records have, in the order first seen.
pub(super) fn keys(bytes: &[u8], pointer: &str) -> Result<Vec<String>> {
    let root = parse(bytes)?;
    let mut all: Vec<String> = Vec::new();
    let mut pairs = Vec::new();
    for item in entries(&root, pointer)? {
        pairs.clear();
        flatten("", item, &mut pairs)?;
        for (key, _) in pairs.drain(..) {
            if all.len() < MAX_KEYS && !key.is_empty() && !all.contains(&key) {
                all.push(key);
            }
        }
    }
    Ok(all)
}

pub(super) fn generic(out: &mut Builder, bytes: &[u8], mapping: Option<&Mapping>) -> Result<()> {
    let root = parse(bytes)?;
    for item in entries(&root, mapping.map_or("", |m| m.items.as_str()))? {
        if !item.is_object() {
            return Err(invalid("The records in the JSON must be objects."));
        }
        let mut pairs = Vec::new();
        flatten("", item, &mut pairs)?;
        // `login.password` is read as `password` when nothing maps it and the last part is free.
        let mapped = |key: &str| mapping.is_some_and(|m| m.fields.iter().any(|(from, _)| from == key));
        let lasts: Vec<String> = pairs.iter().map(|(k, _)| normal(k.rsplit('.').next().unwrap_or(k))).collect();
        let pairs: Vec<(String, &str)> = pairs
            .iter()
            .enumerate()
            .map(|(at, (key, value))| {
                let last = key.rsplit('.').next().unwrap_or(key);
                let taken = pairs.iter().enumerate().any(|(i, (k, _))| i != at && k != key && lasts[i] == lasts[at]);
                (if mapped(key) || taken { key.clone() } else { last.to_owned() }, value.as_str())
            })
            .collect();
        record(out, &pairs, mapping)?;
    }
    Ok(())
}
