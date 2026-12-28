use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Error, Header, Id, Item, Keys, ProfileFile, RecoverySecret, Result, Session, Template, VaultFile,
    keys::secret_for,
    seal::{DataKey, ItemFile, VERSION},
    session::json,
};

const FORMAT: &str = "passcloud-archive";
pub(crate) const MAX_ARCHIVE: usize = 64 * 1024 * 1024;

/// `.passcloud`: a whole vault in one file, encrypted the same way.
#[derive(Serialize, Deserialize)]
struct Archive {
    format: String,
    version: u32,
    header: Header,
    items: BTreeMap<Id, ItemFile>,
}

/// What a new device can be set up from.
pub enum Source {
    /// A profile file: the same passwords, and no accounts yet.
    Profile(ProfileFile),
    /// A `.passcloud` backup: the same passwords and the accounts in it.
    Backup(Backup),
}

pub struct Backup(Archive);

/// The open vault's own master password, to open a backup whose vault key settings differ.
pub struct Credentials<'a> {
    pub master: &'a str,
    pub secret: Option<&'a RecoverySecret>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
}

fn parse(text: &str) -> Result<serde_json::Value> {
    if text.len() > MAX_ARCHIVE {
        return Err(Error::NotABackup);
    }
    serde_json::from_str(text).map_err(|_| Error::NotABackup)
}

fn archive(value: serde_json::Value) -> Result<Archive> {
    match value["format"].as_str() {
        Some(FORMAT) if value["version"] == VERSION => {
            let archive: Archive = serde_json::from_value(value).map_err(|_| Error::NotABackup)?;
            archive.header.validate()?;
            Ok(archive)
        }
        Some("passcloud-vault") if value["version"] == 3 => Err(Error::V3Backup),
        Some(FORMAT) => Err(Error::UnsupportedVersion),
        _ => Err(Error::NotABackup),
    }
}

impl Source {
    pub fn parse(text: &str) -> Result<Self> {
        let value = parse(text)?;
        if value["format"] == "passcloud-profile" {
            ProfileFile::parse(text).map(Self::Profile)
        } else {
            archive(value).map(|a| Self::Backup(Backup(a)))
        }
    }

    /// What [`Keys::derive`] needs.
    pub fn setup(&self) -> ProfileFile {
        match self {
            Self::Profile(setup) => setup.clone(),
            Self::Backup(Backup(archive)) => archive.header.setup(),
        }
    }
}

impl Session {
    /// The vault a profile file or backup describes, with keys derived for [`Source::setup`].
    pub fn restore(source: Source, keys: Keys) -> Result<Self> {
        match source {
            Source::Profile(setup) => Self::create_with(keys, &setup),
            Source::Backup(Backup(archive)) => {
                let mut session = Self::unlock(archive.header, keys)?;
                for (id, file) in &archive.items {
                    let item = session.data.open_item(id, file)?;
                    session.merge_in(item);
                }
                Ok(session)
            }
        }
    }

    /// Everything not deleted, settings included, as one encrypted file.
    pub fn export(&self) -> String {
        json(&Archive {
            format: FORMAT.into(),
            version: VERSION,
            header: self.header.clone(),
            items: self
                .items
                .iter()
                .filter(|(_, item)| !item.deleted)
                .map(|(id, item)| (id.clone(), self.data.seal_item(item)))
                .collect(),
        })
    }

    /// Merges a `.passcloud` backup of this profile. Fails before changing anything.
    ///
    /// A backup whose vault key settings are this vault's opens as it is. Otherwise it takes the master
    /// password again, and without `credentials` this returns [`Error::NeedsPassword`]. A backup locked with
    /// another master password is refused: its recipes would make other passwords here.
    pub fn import(
        &mut self,
        text: &str,
        now_ms: u64,
        credentials: Option<Credentials>,
    ) -> Result<(ImportReport, Vec<VaultFile>)> {
        let archive = archive(parse(text)?)?;
        // Another profile makes other passwords from the same recipes.
        if archive.header.profile != self.header.profile {
            return Err(Error::OtherProfile);
        }
        let key = if archive.header.kdf == self.header.kdf {
            // The same salt and settings give the same key exactly when the secrets are the same.
            archive.header.open_data_key(&self.keys.kek).map_err(|_| Error::OtherMaster)?
        } else {
            let Credentials { master, secret } = credentials.ok_or(Error::NeedsPassword)?;
            let secret = secret_for(archive.header.profile.security_mode, secret)?;
            let theirs = Keys::derive(master, secret, &archive.header.setup())?;
            let key = archive.header.open_data_key(&theirs.kek)?;
            if theirs.root.key != self.keys.root.key {
                return Err(Error::OtherMaster);
            }
            key
        };
        let data = DataKey { key, vault_id: archive.header.vault_id.clone() };
        let items: Vec<Item> =
            archive.items.iter().map(|(id, file)| data.open_item(id, file)).collect::<Result<_>>()?;

        // A file that does not open may be newer than this program. Nothing is written over it.
        if let Some(item) = items.iter().find(|item| self.unreadable().contains(&item.id)) {
            return Err(Error::DamagedItem(item.id.clone()));
        }

        let mut report = ImportReport::default();
        let mut files = Vec::new();
        for item in items {
            let id = item.id.clone();
            // Settings merge like an account, but are not one to report.
            if item.template == Template::Settings {
                let known = self.items.get(&id).cloned();
                self.merge_in(item);
                if known.as_ref() != self.items.get(&id) {
                    files.push(self.file(&id));
                }
                continue;
            }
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
}
