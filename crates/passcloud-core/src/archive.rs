use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Error, Id, Item, Result, Session, V3Recipe, VaultFile, normalize_login, normalize_site, open_v3_backup,
    seal::{Header, ItemFile, VaultKey},
    session::json,
    stream::subkey,
};

/// `.passcloud`: a whole vault in one file, encrypted the same way.
#[derive(Serialize, Deserialize)]
struct Archive {
    format: String,
    version: u32,
    header: Header,
    items: BTreeMap<Id, ItemFile>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Accounts already here with other settings. Taking the backup's would change a password without asking.
    pub skipped: Vec<String>,
}

impl Session {
    /// Everything not deleted, as one encrypted file.
    pub fn export(&self) -> String {
        json(&Archive {
            format: "passcloud-archive".into(),
            version: 4,
            header: self.header.clone(),
            items: self.items().into_iter().map(|item| (item.id.clone(), self.key.seal_item(item))).collect(),
        })
    }

    /// Reads a `.passcloud` archive or a v3 backup. Fails before changing anything.
    pub fn import(&mut self, text: &str, now_ms: u64) -> Result<(ImportReport, Vec<VaultFile>)> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::NotABackup)?;
        match value["format"].as_str() {
            Some("passcloud-archive") if value["version"] == 4 => {
                let archive = serde_json::from_value(value).map_err(|_| Error::NotABackup)?;
                self.import_archive(archive, now_ms)
            }
            Some("passcloud-vault") if value["version"] == 3 => self.import_v3(text, now_ms),
            Some("passcloud-archive" | "passcloud-vault") => Err(Error::UnsupportedVersion),
            _ => Err(Error::NotABackup),
        }
    }

    fn import_archive(&mut self, archive: Archive, now_ms: u64) -> Result<(ImportReport, Vec<VaultFile>)> {
        let key = VaultKey::unlock(&self.master, &archive.header)?;
        let items: Vec<Item> = archive.items.iter().map(|(id, file)| key.open_item(id, file)).collect::<Result<_>>()?;
        let mut report = ImportReport::default();
        let mut files = Vec::new();
        for item in items {
            let id = item.id.clone();
            match self.items.get(&id).cloned() {
                // Someone restoring a backup wants deleted items back.
                Some(known) if known.deleted => {
                    files.push(self.put(item, now_ms)?);
                    report.added += 1;
                }
                known => {
                    self.merge_in(item);
                    if known.as_ref() == self.items.get(&id) {
                        report.unchanged += 1;
                        continue;
                    }
                    if known.is_some() {
                        report.updated += 1
                    } else {
                        report.added += 1
                    }
                    files.push(self.file(&id));
                }
            }
        }
        Ok((report, files))
    }

    fn import_v3(&mut self, text: &str, now_ms: u64) -> Result<(ImportReport, Vec<VaultFile>)> {
        let sites = open_v3_backup(&self.master, text)?;
        let mut report = ImportReport::default();
        let mut files = Vec::new();
        for config in sites {
            let (site, login) = (normalize_site(&config.site), normalize_login(&config.login));
            let recipe = V3Recipe::new(config);
            let known = self
                .items()
                .into_iter()
                .filter(|item| item.site.as_ref() == Some(&site) && normalize_login(item.login()) == login)
                .map(|item| item.recipe() == Some(&recipe))
                .reduce(|a, b| a || b);
            match known {
                Some(true) => report.unchanged += 1,
                Some(false) if login.is_empty() => report.skipped.push(site),
                Some(false) => report.skipped.push(format!("{site} ({login})")),
                None => {
                    let mut item = Item::derived(recipe);
                    // The same account gets the same ID on every device, so importing on two does not double it.
                    let id = subkey(
                        self.master.as_bytes(),
                        &json(&("passcloud-v4/v3-import", &self.header.vault_id, site, login)),
                    );
                    item.id = Id::from_bytes(*id.first_chunk().expect("16 of 32 bytes"));
                    files.push(self.put(item, now_ms)?);
                    report.added += 1;
                }
            }
        }
        Ok((report, files))
    }
}
