//! Bringing records in from other programs, and writing them out: the import sheet, and every export with its
//! warning.

use passcloud_core::{
    Attachment, FieldDef, Id, Item, Sensitivity, Source, builtin, builtins,
    export::{Export as Plain, emergency_kit},
    export_schema,
    import::{self, Format, ImportError, Imported, Mapping},
    is_share,
};
use zeroize::Zeroizing;

use crate::{
    Action, App,
    dialogs::Dialog,
    organize::date_of,
    present::has_value,
    records::Pending,
    sheet::{Body, Control, Failed, Kind, Sheet},
};

/// What an export writes.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Export {
    /// Everything, encrypted with the master password.
    Backup,
    Profile,
    /// The definition of one collection, without records.
    Schema(String),
    Kit,
    Json,
    Csv,
    /// A KeePass database locked with this password.
    Kdbx(Zeroizing<String>),
    SshConfig,
    OtpUris,
    /// The variables of one record.
    Env(Id),
    /// A share of chosen fields, already encrypted.
    Share(Zeroizing<String>),
    /// A copy of an attached file, and whether it asks for the master password first.
    Attachment(Box<Attachment>, bool),
}

/// A file no import reads is bigger.
const LARGEST: usize = 64 * 1024 * 1024;

/// The bytes of a file someone chose.
pub(crate) fn read_bytes(path: &std::path::Path) -> Result<Zeroizing<Vec<u8>>, String> {
    use std::io::Read;
    let mut bytes = Zeroizing::new(Vec::new());
    std::fs::File::open(path)
        .and_then(|file| file.take(LARGEST as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if bytes.len() > LARGEST {
        return Err("The file is larger than 64 MiB.".into());
    }
    Ok(bytes)
}

impl App {
    /// Starts an export, asking first where it needs a password or a warning.
    pub(crate) fn begin_export(&mut self, what: Export) {
        match what {
            Export::Backup => self.act(Action::Export),
            Export::Profile => self.act(Action::ExportProfile),
            Export::Schema(_) => {
                self.export = Some(what);
                self.act(Action::ExportSchema);
            }
            Export::Kdbx(_) => self.dialog = Some(Dialog::kdbx_password()),
            Export::Attachment(..) => self.confirmed_export(what),
            _ => self.dialog = Some(Dialog::in_the_clear(what)),
        }
    }

    /// Goes on with an export that has had its warning or password. One that would show a restricted value,
    /// or the recovery secret, asks for the master password first.
    pub(crate) fn confirmed_export(&mut self, what: Export) {
        if self.gives_away(&what) {
            self.ask_again(Pending::Export(what));
        } else {
            self.deliver(what);
        }
    }

    fn gives_away(&self, what: &Export) -> bool {
        let Some(session) = &self.session else { return false };
        let restricted = |item: &Item| {
            let held = |def: &FieldDef| def.highest() >= Sensitivity::Restricted && has_value(item, def);
            session.defs(item).iter().any(held)
        };
        match what {
            Export::Kit => self.kept_secret().is_some(),
            Export::Attachment(_, restricted) => *restricted,
            Export::Env(id) => session.get(id).is_some_and(restricted),
            Export::Json | Export::Csv | Export::Kdbx(_) | Export::OtpUris => {
                session.items().into_iter().any(restricted)
            }
            _ => false,
        }
    }

    /// Writes the export out: by way of the host's file panel, or to a path typed here.
    pub(crate) fn deliver(&mut self, what: Export) {
        self.export = Some(what);
        if self.file_panels {
            self.wants_file = Some(Action::ExportAs);
        } else {
            let name = format!("~/{}", self.export_name());
            // Over what is open, such as the record editor.
            self.below.extend(self.dialog.take());
            self.dialog = Some(Dialog::export_to(&name));
        }
    }

    fn kept_secret(&self) -> Option<passcloud_core::RecoverySecret> {
        let profile = &self.session.as_ref()?.header().profile;
        self.keeper.load(&profile.profile_id)
    }

    /// Identifies the unlocked vault and whether pairing needs to transfer a second factor.
    pub fn pairing_vault(&self) -> Option<(Id, bool)> {
        let profile = &self.session.as_ref()?.header().profile;
        Some((profile.profile_id.clone(), profile.security_mode == passcloud_core::SecurityMode::HighSecurity))
    }

    /// Snapshots the vault after the user approves pairing. Nothing changes on this device.
    pub fn pairing_export(
        &mut self,
        profile: &Id,
        typed: &str,
    ) -> Result<(String, Option<passcloud_core::RecoverySecret>), String> {
        let (current, high) = self.pairing_vault().ok_or("Unlock the vault before pairing.")?;
        if &current != profile {
            return Err("The vault changed. Start pairing again.".into());
        }
        let session = self.session.as_mut().ok_or("Locked.")?;
        self.dir.reload(session).map_err(|e| e.to_string())?;
        let supplied = if high && !typed.is_empty() {
            Some(passcloud_core::RecoverySecret::parse(typed).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let secret = if high {
            let kept = if session.settings().ask_for_secret { None } else { self.kept_secret() };
            Some(supplied.or(kept).ok_or("Enter the recovery secret on this Mac to approve pairing.")?)
        } else {
            None
        };
        let session = self.session.as_ref().ok_or("Locked.")?;
        Ok((session.export(), secret))
    }

    /// The name a file of the export under way is given.
    pub fn export_name(&self) -> String {
        match self.export.as_ref().unwrap_or(&Export::Backup) {
            Export::Backup => "passcloud-backup.passcloud".into(),
            Export::Profile => "passcloud-profile.json".into(),
            Export::Schema(id) => format!("{id}.passcloud-template.json"),
            Export::Kit => "passcloud-emergency-kit.txt".into(),
            Export::Json => "passcloud-export.json".into(),
            Export::Csv => "passcloud-export.csv".into(),
            Export::Kdbx(_) => "passcloud-export.kdbx".into(),
            Export::SshConfig => "ssh-config".into(),
            Export::OtpUris => "passcloud-otp.txt".into(),
            Export::Env(_) => "passcloud.env".into(),
            Export::Share(_) => "shared.passcloud-share".into(),
            Export::Attachment(file, _) => file.file_name(),
        }
    }

    /// The content of the export under way, after making sure the folder still holds the vault that is open:
    /// one locked again elsewhere would give old vault key settings.
    pub fn export_file(&mut self) -> Result<Zeroizing<Vec<u8>>, String> {
        let what = self.export.clone().unwrap_or(Export::Backup);
        let (today, year, now) = (self.today(), self.this_year, self.now_ms());
        let recovery = if what == Export::Kit { self.kept_secret() } else { None };
        let session = self.session.as_mut().ok_or("Locked.")?;
        self.dir.reload(session).map_err(|e| e.to_string())?;
        let text = |text: String| (Zeroizing::new(text.into_bytes()), Vec::new());
        let (bytes, warnings) = match &what {
            Export::Backup => text(session.export()),
            Export::Profile => text(session.profile_file().to_json()),
            Export::Share(share) => text(share.to_string()),
            Export::Schema(id) => text(export_schema(session.schema(id).ok_or("That collection is gone.")?)),
            Export::Attachment(file, _) => (session.read_attachment(file).map_err(|e| e.to_string())?, Vec::new()),
            Export::Kit => {
                let kit =
                    emergency_kit(&session.profile_file(), &session.fingerprint(), recovery.as_ref(), &date_of(now));
                (Zeroizing::new(kit.as_bytes().to_vec()), Vec::new())
            }
            plain => {
                let all = Plain::of(session, year, today);
                let made = match plain {
                    Export::Json => all.json(),
                    Export::Csv => all.csv(),
                    Export::Kdbx(password) => all.kdbx(password)?,
                    Export::SshConfig => all.ssh_config(),
                    Export::OtpUris => all.otp_uris(),
                    Export::Env(id) => all.env(session.get(id).ok_or("That record is gone.")?),
                    _ => return Err("Nothing to write.".into()),
                };
                (made.bytes, made.warnings)
            }
        };
        if !warnings.is_empty() {
            self.dialog = Some(Dialog::notice("Some things were left out", warnings.join(" ")));
        }
        Ok(bytes)
    }

    /// Takes in a file someone chose: a backup of this profile is merged, and anything else another program
    /// wrote is shown first.
    pub(crate) fn import_bytes(&mut self, name: &str, bytes: Zeroizing<Vec<u8>>) -> Result<(), String> {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            if is_share(text) {
                self.close_dialogs();
                self.dialog = Some(Dialog::open_share(text.to_owned()));
                return Ok(());
            }
            match Source::parse(text) {
                Ok(Source::Backup(_)) => return crate::dialogs::import_text(self, text.to_owned(), None),
                Ok(Source::Profile(_)) => {
                    return Err("That is a recovery profile. It holds no records to import.".into());
                }
                Err(_) => {}
            }
        }
        let draft = ImportDraft::new(name, bytes);
        self.close_dialogs();
        self.open_sheet(Body::Import(Box::new(draft)));
        Ok(())
    }

    /// Gives the import under way the key file chosen for it.
    pub(crate) fn use_keyfile(&mut self, name: &str, bytes: Zeroizing<Vec<u8>>) {
        if let Some(Dialog::Sheet(mut sheet)) = self.dialog.take() {
            if let Body::Import(draft) = &mut sheet.body {
                draft.keyfile = Some((name.to_owned(), bytes));
                draft.read = None;
                sheet.touched(self, "keyfile");
            }
            self.dialog = Some(Dialog::Sheet(sheet));
        }
    }
}

const BY_NAME: &str = "match by name";
/// Where a column can go besides a field of the template.
const PLACES: [&str; 4] = ["title", "folder", "tags", "notes"];

/// A file or pasted item from another program, being looked over before it is saved.
pub(crate) struct ImportDraft {
    name: String,
    pasted: bool,
    bytes: Zeroizing<Vec<u8>>,
    format: Option<Format>,
    password: Zeroizing<String>,
    keyfile: Option<(String, Zeroizing<Vec<u8>>)>,
    /// Typed where there is no file panel.
    keyfile_path: String,
    mapping: Mapping,
    /// The columns of a CSV file, or the keys of a JSON file, to map.
    columns: Vec<String>,
    /// What the file holds. `None` until a locked file is opened.
    read: Option<Result<Imported, String>>,
}

/// Formats that open with a password, which is slow to try.
fn locked(format: Option<Format>) -> bool {
    matches!(format, Some(Format::Kdbx | Format::Pkcs12))
}

/// Formats whose columns the user can say the meaning of.
fn mappable(format: Option<Format>) -> bool {
    matches!(format, Some(Format::Csv | Format::Json))
}

impl ImportDraft {
    fn new(name: &str, bytes: Zeroizing<Vec<u8>>) -> Self {
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned();
        let format = import::detect(&bytes, &name);
        let mut draft = Self::source(name, bytes, format, false);
        if !locked(format) {
            draft.read();
        }
        draft
    }

    pub(crate) fn pasted() -> Self {
        Self::source(String::new(), Zeroizing::default(), Some(Format::OnePasswordJson), true)
    }

    fn source(name: String, bytes: Zeroizing<Vec<u8>>, format: Option<Format>, pasted: bool) -> Self {
        Self {
            name,
            pasted,
            bytes,
            format,
            password: Zeroizing::default(),
            keyfile: None,
            keyfile_path: String::new(),
            mapping: Mapping { schema: "login".into(), ..Mapping::default() },
            columns: Vec::new(),
            read: None,
        }
    }

    fn read(&mut self) {
        let Some(format) = self.format else { return };
        if mappable(Some(format)) {
            self.columns = import::columns(format, &self.bytes, &self.mapping.items).unwrap_or_default();
        }
        let options = import::Options {
            filename: &self.name,
            password: Some(self.password.as_str()).filter(|p| !p.is_empty()),
            keyfile: self.keyfile.as_ref().map(|(_, bytes)| bytes.as_slice()),
            mapping: mappable(Some(format)).then_some(&self.mapping),
        };
        self.read = Some(import::import(format, &self.bytes, &options).map_err(|e| match e {
            ImportError::NeedsPassword => "Type the password of this file, then open it.".into(),
            other => other.to_string(),
        }));
    }

    pub(crate) fn heading(&self) -> String {
        if self.pasted { "Import 1Password JSON" } else { "Import" }.into()
    }

    /// The fields a column can go to: what it is called here, and its ID.
    fn targets(&self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = PLACES.map(|p| (p.to_owned(), p.to_owned())).into();
        let fields = builtin(&self.mapping.schema).map(|s| s.fields.as_slice()).unwrap_or_default();
        all.extend(fields.iter().filter(|d| !PLACES.contains(&d.id.as_str())).map(|d| (d.label.clone(), d.id.clone())));
        all
    }

    pub(crate) fn controls(&self, app: &App) -> Vec<Control> {
        let choose = |key: &str, label: &str, value: &str, options: Vec<String>| {
            let mut c = Control::new(key, Kind::Select, label).value(value);
            c.options = options;
            c
        };
        let mut all = if self.pasted {
            let mut json = Control::new("json", Kind::Area, "1Password item JSON")
                .value(std::str::from_utf8(&self.bytes).expect("pasted text is UTF-8"));
            json.secret = true;
            json.hint = "Paste one 1Password item here".into();
            vec![json, Control::new("preview-item", Kind::Button, "Preview record")]
        } else {
            let format = self.format.map_or("", Format::label);
            let formats = Format::ALL.iter().map(|f| f.label().to_owned()).collect();
            vec![
                Control::new("file", Kind::Readonly, "File").value(&*self.name),
                choose("format", "Kind of file", format, formats),
            ]
        };
        if locked(self.format) {
            let mut password = Control::new("password", Kind::Text, "Password").value(self.password.as_str());
            password.secret = true;
            all.push(password);
        }
        if self.format == Some(Format::Kdbx) {
            if !app.file_panels {
                all.push(Control::new("keyfilePath", Kind::Text, "Key file").value(&*self.keyfile_path));
            } else if let Some((name, _)) = &self.keyfile {
                let mut c = Control::new("keyfile", Kind::Readonly, "Key file").value(&**name);
                c.remove = true;
                all.push(c);
            } else {
                all.push(Control::new("keyfile", Kind::Button, "Use a key file"));
            }
        }
        if locked(self.format) {
            all.push(Control::new("open", Kind::Button, "Open the file"));
        }
        if mappable(self.format) {
            let kind = builtin(&self.mapping.schema).map_or("", |s| s.name.as_str());
            let kinds = builtins().iter().map(|s| s.name.clone()).collect();
            all.push(choose("schema", "Records are", kind, kinds));
            if self.format == Some(Format::Json) {
                let mut items = Control::new("items", Kind::Text, "Records at").value(&*self.mapping.items);
                items.hint = "found on its own".into();
                items.help = "A JSON pointer, such as /data/records.".into();
                all.push(items);
            }
            all.push(Control::new("columns", Kind::Heading, "Columns"));
            let targets = self.targets();
            let options: Vec<String> =
                std::iter::once(BY_NAME.to_owned()).chain(targets.iter().map(|(label, _)| label.clone())).collect();
            for (at, column) in self.columns.iter().enumerate() {
                let chosen = self.mapping.fields.iter().find(|(from, _)| from == column);
                let chosen = chosen.and_then(|(_, to)| targets.iter().find(|(_, id)| id == to));
                let value = chosen.map_or(BY_NAME, |(label, _)| label);
                let mut c = choose(&format!("column/{at}"), column, value, options.clone());
                c.depth = 1;
                all.push(c);
            }
        }
        let note = |at: usize, text: String| Control::new(format!("note/{at}"), Kind::Note, text);
        match &self.read {
            None => {}
            Some(Err(problem)) => all.push(note(0, problem.clone())),
            Some(Ok(found)) => {
                all.push(Control::new("preview", Kind::Heading, "What it holds"));
                all.push(note(0, summary(found)));
                if self.pasted
                    && let Some(item) = found.items.first()
                {
                    all.push(Control::new("record-title", Kind::Note, &item.title));
                }
                all.extend(found.warnings.iter().take(10).enumerate().map(|(at, w)| note(at + 1, w.clone())));
                if found.warnings.len() > 10 {
                    all.push(note(11, format!("And {} more warnings.", found.warnings.len() - 10)));
                }
                if !found.items.is_empty() {
                    let what = format!("Import {}", records(found.items.len()));
                    all.push(Control::new("save", Kind::Button, what));
                }
            }
        }
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match key {
            "json" if self.pasted => {
                self.bytes = Zeroizing::new(value.as_bytes().to_vec());
                self.read = None;
                return;
            }
            "format" => {
                self.format = Format::ALL.iter().copied().find(|f| f.label() == value);
                self.mapping.fields.clear();
                self.columns.clear();
                self.read = None;
            }
            "password" => {
                self.password = Zeroizing::new(value.to_owned());
                self.read = None;
            }
            "keyfilePath" => {
                self.keyfile_path = value.into();
                self.read = None;
            }
            "schema" => {
                if let Some(schema) = builtins().iter().find(|s| s.name == value) {
                    self.mapping.schema.clone_from(&schema.id);
                    self.mapping.fields.clear();
                }
            }
            "items" => {
                self.mapping.items = value.into();
                self.mapping.fields.clear();
            }
            _ => {
                let at = key.strip_prefix("column/").and_then(|at| at.parse::<usize>().ok());
                let Some(column) = at.and_then(|at| self.columns.get(at)).cloned() else { return };
                self.mapping.fields.retain(|(from, _)| *from != column);
                if let Some((_, id)) = self.targets().into_iter().find(|(label, _)| label == value) {
                    self.mapping.fields.push((column, id));
                }
            }
        }
        if !locked(self.format) {
            self.read();
        }
    }

    pub(crate) fn remove(&mut self, key: &str) {
        if key == "keyfile" {
            self.keyfile = None;
            self.read = None;
        }
    }

    pub(crate) fn press(&mut self, app: &mut App, key: &str) {
        match key {
            "preview-item" => self.read(),
            "keyfile" => app.wants_file = Some(Action::ImportKeyfile),
            "open" => {
                if !app.file_panels && !self.keyfile_path.trim().is_empty() {
                    let read = crate::dialogs::expand_home(&self.keyfile_path).and_then(|path| read_bytes(&path));
                    match read {
                        Ok(bytes) => self.keyfile = Some((String::new(), bytes)),
                        Err(problem) => {
                            self.read = Some(Err(problem));
                            return;
                        }
                    }
                }
                self.read();
            }
            _ => {}
        }
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let Some(Ok(found)) = &self.read else {
            return Err(if self.pasted { "Preview the record first." } else { "Open the file first." }.into());
        };
        if found.items.is_empty() {
            return Err("There is nothing in this file to import.".into());
        }
        let total = found.items.len();
        let failed = |app: &App, saved: usize| {
            let why = app.status().map_or("", |s| &s.text);
            format!("Imported {saved} of {total}. {why}")
        };
        // Folders first, so that no record points at one that is not there.
        for folder in &found.folders {
            if !app.store(folder.clone()) {
                return Err(failed(app, 0).into());
            }
        }
        for (saved, item) in found.items.iter().enumerate() {
            let mut item = item.clone();
            if self.pasted {
                item.folder = app.active_folder();
            }
            if !app.store(item) {
                return Err(failed(app, saved).into());
            }
        }
        app.search_changed();
        app.say(format!("Imported {}.", records(total)));
        Ok(())
    }
}

fn records(count: usize) -> String {
    if count == 1 { "1 record".into() } else { format!("{count} records") }
}

/// `3 records: 2 Login, 1 Secure note, in 1 folder.`
fn summary(found: &Imported) -> String {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for item in &found.items {
        let name = builtin(&item.schema).map_or("Record", |s| s.name.as_str());
        match kinds.iter_mut().find(|(known, _)| *known == name) {
            Some((_, count)) => *count += 1,
            None => kinds.push((name, 1)),
        }
    }
    let mut text = records(found.items.len());
    if !kinds.is_empty() {
        let each: Vec<String> = kinds.iter().map(|(name, count)| format!("{count} {name}")).collect();
        text = format!("{text}: {}", each.join(", "));
    }
    match found.folders.len() {
        0 => {}
        1 => text.push_str(", in 1 folder"),
        n => text.push_str(&format!(", in {n} folders")),
    }
    text.push('.');
    text
}

impl Sheet {
    /// Takes what the generator made for one of this sheet's controls.
    pub(crate) fn generated(&mut self, app: &mut App, target: &str, made: &[Zeroizing<String>]) {
        if let Body::Record(draft) = &mut self.body {
            draft.generated(target, made);
        }
        self.touched(app, target);
    }
}
