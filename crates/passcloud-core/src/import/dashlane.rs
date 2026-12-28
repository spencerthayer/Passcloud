//! Dashlane: a ZIP with one CSV for each kind of record, or one of those CSV files.

use super::record::{Record, normal};
use super::table::{Table, parse};
use super::{Builder, Result, Zip, invalid};

pub(super) fn read(out: &mut Builder, bytes: &[u8], filename: &str) -> Result<()> {
    if !bytes.starts_with(b"PK") {
        return file(out, filename, &parse(bytes)?);
    }
    let mut zip = Zip::open(bytes)?;
    let mut names = zip.names();
    names.sort();
    for name in names {
        if name.to_ascii_lowercase().ends_with(".csv") {
            let inside = zip.read(&name)?.ok_or_else(|| invalid("The ZIP file is damaged."))?;
            file(out, &name, &parse(&inside)?)?;
        } else if !name.ends_with('/') {
            out.warn("Some files in the ZIP are not CSV and were not imported.");
        }
    }
    Ok(())
}

fn file(out: &mut Builder, name: &str, table: &Table) -> Result<()> {
    let name = name.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
    let has = |wanted: &str| table.headers.iter().any(|h| normal(h) == wanted);
    for row in &table.rows {
        let pairs: Vec<_> = table.pairs(row).collect();
        let cell = |wanted: &str| pairs.iter().find(|(h, _)| normal(h) == wanted).map_or("", |(_, v)| v);
        if pairs.iter().all(|(_, v)| v.is_empty()) {
            continue;
        }
        let kind = normal(cell("type"));
        let (schema, title): (&str, &str) = if has("ssid") {
            ("wireless-network", if cell("name").is_empty() { cell("ssid") } else { cell("name") })
        } else if name.contains("securenote") {
            ("secure-note", cell("title"))
        } else if name.contains("payment") || has("ccnumber") || has("routingnumber") {
            let schema = if kind.contains("bank") { "bank-account" } else { "credit-card" };
            (schema, cell("accountname"))
        } else if name.starts_with("ids") {
            let schema = match kind.as_str() {
                "passport" => "passport",
                "license" | "driverlicense" => "driver-license",
                "socialsecurity" => "social-security-record",
                "taxnumber" | "fiscal" => "tax-identifier",
                _ => "national-identity-card",
            };
            (schema, "")
        } else if name.contains("personalinfo") {
            ("identity", cell("itemname"))
        } else {
            ("login", cell("title"))
        };
        let mut r = Record::new(schema, title);
        let mut folder = "";
        for (header, value) in &pairs {
            match normal(header).as_str() {
                "title" | "itemname" | "accountname" | "expirationmonth" | "expirationyear" => {}
                "type" if schema != "identity" => {}
                "category" => folder = value,
                "username" if schema == "login" => r.put("username", value),
                "note" => r.note(value),
                _ => r.put(header, value),
            }
        }
        let (month, year) = (cell("expirationmonth"), cell("expirationyear"));
        if !month.is_empty() || !year.is_empty() {
            r.put("expiration", &format!("{month}/{year}"));
        }
        r.item.folder = out.folder([folder])?;
        out.push(r)?;
    }
    Ok(())
}
