//! 1Password item JSON, standalone or inside a 1PUX archive.

use serde_json::Value;

use super::record::Record;
use super::{Builder, Result, Zip, invalid, json};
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
                one(out, vault_name, item, |out, record, value| attachment(out, &mut zip, &files, record, value))?;
            }
        }
    }
    Ok(())
}

pub(super) fn is_item(item: &Value) -> bool {
    (item["templateUuid"].is_string() || item["categoryUuid"].is_string())
        && item["overview"].is_object()
        && item["details"].is_object()
}

pub(super) fn read_item(out: &mut Builder, bytes: &[u8]) -> Result<()> {
    let item = json::parse(bytes)?;
    if !is_item(&item) {
        return Err(invalid("Paste one 1Password item with its overview, details, and template ID."));
    }
    one(out, "", &item, |out, _, _| {
        out.warn("Standalone item JSON does not include attachment files. Use a 1PUX export to import them.");
        Ok(())
    })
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

fn one(
    out: &mut Builder,
    vault: &str,
    item: &Value,
    mut attach: impl FnMut(&mut Builder, &mut Record, &Value) -> Result<()>,
) -> Result<()> {
    let overview = &item["overview"];
    let details = &item["details"];
    let category = item["categoryUuid"].as_str().unwrap_or_else(|| text(&item["templateUuid"]));
    let mut r = Record::new(schema(category), text(&overview["title"]));
    r.item.folder = out.folder([vault])?;
    r.item.favorite = item["favIndex"].as_u64().or_else(|| item["faveIndex"].as_u64()).is_some_and(|n| n > 0);
    r.item.archived = matches!(text(&item["state"]), "archived" | "deleted") || item["trashed"] == "Y";
    for tag in all(&overview["tags"]) {
        r.tags(text(tag));
    }

    for field in all(&details["loginFields"]).iter().chain(all(&details["fields"])) {
        let value = text(&field["value"]);
        let name = text(&field["name"]);
        let kind = field["fieldType"].as_str().unwrap_or_else(|| text(&field["type"]));
        match text(&field["designation"]) {
            "username" => r.put("username", value),
            "password" => r.put("password", value),
            // Other form fields of the saved page, buttons and checkboxes among them.
            _ if !matches!(kind, "B" | "I" | "C") => r.hidden(name, value),
            _ => {}
        }
    }
    r.put("password", text(&details["password"]));
    let urls = all(&overview["urls"])
        .iter()
        .map(|u| text(&u["url"]))
        .chain(all(&overview["URLs"]).iter().map(|u| text(&u["u"])));
    for url in std::iter::once(text(&overview["url"])).chain(urls) {
        if !url.is_empty() {
            r.put("url", url);
        }
    }
    r.note(text(&details["notesPlain"]));

    for section in all(&details["sections"]) {
        let heading = text(&section["title"]);
        for field in all(&section["fields"]) {
            let id = field["id"].as_str().unwrap_or_else(|| text(&field["n"]));
            let title = field["title"].as_str().unwrap_or_else(|| text(&field["t"]));
            let label = match (heading.is_empty(), title.is_empty()) {
                (true, true) => id.to_owned(),
                (true, false) => title.to_owned(),
                (false, true) => format!("{heading}: {id}"),
                (false, false) => format!("{heading}: {title}"),
            };
            let (kind, value) = if let Some((kind, value)) = field["value"].as_object().and_then(|o| o.iter().next()) {
                (kind.as_str(), value)
            } else if let Some(kind) = field["k"].as_str() {
                (kind, &field["v"])
            } else {
                continue;
            };
            // 1Password gives its own fields fixed IDs; a user's have random ones and only a title.
            let names = [id, title, label.as_str()];
            match kind {
                "totp" => r.put_secret(&["totp", &label], text(value)),
                "concealed" if id.starts_with("TOTP_") => r.put_secret(&["totp", &label], text(value)),
                "concealed" => r.put_secret(&names, text(value)),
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
                "file" => attach(out, &mut r, value)?,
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
        attach(out, &mut r, &details["documentAttributes"])?;
    }
    let history: Vec<&str> = all(&details["passwordHistory"]).iter().map(|h| text(&h["value"])).collect();
    r.old_passwords(&history);
    out.push(r)
}
