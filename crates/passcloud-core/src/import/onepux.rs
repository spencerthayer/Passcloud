//! 1Password 1PUX: a ZIP with `export.data` (JSON) and attached files under `files/`.

use serde_json::{Map, Value};

use super::record::Record;
use super::{Builder, Result, Zip, invalid};
use crate::date::civil;

fn schema(category: &str) -> &'static str {
    match category {
        "001" => "login",
        "002" => "credit-card",
        "003" => "secure-note",
        "004" => "identity",
        "005" => "password",
        "006" => "document",
        "100" => "software-license",
        "101" => "bank-account",
        "102" => "database",
        "103" => "driver-license",
        "104" => "outdoor-license",
        "105" => "membership",
        "106" => "passport",
        "107" => "reward-program",
        "108" => "social-security-record",
        "109" => "wireless-network",
        "110" => "server",
        "111" => "email-account",
        "112" => "api-credential",
        "113" => "medical-record",
        "114" => "ssh-key",
        "115" => "cryptocurrency-wallet",
        _ => "custom",
    }
}

fn all(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub(super) fn read(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let mut zip = Zip::open(bytes)?;
    let data = zip.read("export.data")?.ok_or_else(|| invalid("Not a 1PUX file: it has no export.data."))?;
    let root: Value = serde_json::from_slice(&data)
        .map_err(|e| invalid(format!("export.data is not valid JSON, at line {}.", e.line())))?;
    let files = zip.names();
    for account in all(&root["accounts"]) {
        for vault in all(&account["vaults"]) {
            let vault_name = text(&vault["attrs"]["name"]);
            for item in all(&vault["items"]) {
                // Some versions wrap each entry.
                let item = item.get("item").unwrap_or(item);
                one(out, &mut zip, &files, vault_name, item)?;
            }
        }
    }
    Ok(())
}

fn attachment(out: &mut Builder, zip: &mut Zip, files: &[String], record: &mut Record, value: &Value) -> Result<()> {
    let (document, name) = (text(&value["documentId"]), text(&value["fileName"]));
    let prefix = format!("files/{document}");
    let found = files.iter().find(|f| !document.is_empty() && f.starts_with(&prefix));
    match found.map(|f| zip.read(f)).transpose()?.flatten() {
        Some(bytes) => out.attach(record, if name.is_empty() { "Attachment" } else { name }, &bytes),
        None => out.warn("Some attachments named by the export are not in it."),
    }
    Ok(())
}

fn one(out: &mut Builder, zip: &mut Zip, files: &[String], vault: &str, item: &Value) -> Result<()> {
    let overview = &item["overview"];
    let details = &item["details"];
    let category = text(&item["categoryUuid"]);
    let mut r = Record::new(schema(category), text(&overview["title"]));
    r.item.folder = out.folder([vault])?;
    r.item.favorite = item["favIndex"].as_u64().is_some_and(|n| n > 0);
    r.item.archived = matches!(text(&item["state"]), "archived" | "deleted");
    for tag in all(&overview["tags"]) {
        r.tags(text(tag));
    }

    for field in all(&details["loginFields"]) {
        let value = text(&field["value"]);
        match text(&field["designation"]) {
            "username" => r.put("username", value),
            "password" => r.put("password", value),
            // Other form fields of the saved page, buttons and checkboxes among them.
            _ if !matches!(text(&field["fieldType"]), "B" | "I" | "C") => r.hidden(text(&field["name"]), value),
            _ => {}
        }
    }
    r.put("password", text(&details["password"]));
    let urls = all(&overview["urls"]).iter().map(|u| text(&u["url"]));
    for url in std::iter::once(text(&overview["url"])).chain(urls) {
        if !url.is_empty() {
            r.put("url", url);
        }
    }
    r.note(text(&details["notesPlain"]));

    for section in all(&details["sections"]) {
        let heading = text(&section["title"]);
        for field in all(&section["fields"]) {
            let (id, title) = (text(&field["id"]), text(&field["title"]));
            let label = match (heading.is_empty(), title.is_empty()) {
                (true, true) => id.to_owned(),
                (true, false) => title.to_owned(),
                (false, true) => format!("{heading}: {id}"),
                (false, false) => format!("{heading}: {title}"),
            };
            let Some((kind, value)) = field["value"].as_object().and_then(|o: &Map<_, _>| o.iter().next()) else {
                continue;
            };
            // 1Password gives its own fields fixed IDs; a user's have random ones and only a title.
            let names = [id, title, label.as_str()];
            match kind.as_str() {
                "totp" => r.put_named(&["totp", id, title, label.as_str()], text(value)),
                "email" => r.put_named(&names, value["email_address"].as_str().unwrap_or(text(value))),
                "date" => {
                    if let Some(seconds) = value.as_i64() {
                        let (y, m, d) = civil(seconds.div_euclid(86_400));
                        r.put_named(&names, &format!("{y:04}-{m:02}-{d:02}"));
                    }
                }
                "monthYear" => {
                    if let Some(n) = value.as_u64().filter(|n| *n > 0) {
                        r.put_named(&names, &format!("{n:06}"));
                    }
                }
                "url" | "phone" => r.put_named(&names, text(value)),
                "address" => {
                    if value.as_object().is_some_and(|a| a.values().any(|v| !text(v).is_empty())) {
                        r.json(&label, value);
                    }
                }
                "file" => attachment(out, zip, files, &mut r, value)?,
                "sshKey" => {
                    r.put("private-key", text(&value["privateKey"]));
                    r.put("public-key", text(&value["metadata"]["publicKey"]));
                    r.put("fingerprint", text(&value["metadata"]["fingerprint"]));
                    r.put("algorithm", text(&value["metadata"]["keyType"]));
                }
                _ => match value {
                    Value::String(value) => r.put_named(&names, value),
                    other => r.json(&label, other),
                },
            }
        }
    }
    if details["documentAttributes"].is_object() {
        attachment(out, zip, files, &mut r, &details["documentAttributes"])?;
    }
    let history: Vec<&str> = all(&details["passwordHistory"]).iter().map(|h| text(&h["value"])).collect();
    r.old_passwords(&history);
    out.push(r)
}
