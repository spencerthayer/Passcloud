//! Files on records: choosing one, saving a copy out, showing an image, and saying when one is missing.

use std::io::Read;

use base64::{Engine, prelude::BASE64_STANDARD};
use passcloud_core::{Attachment, FieldDef, Id, Sensitivity, check_value};
use serde::Serialize;
use serde_json::Value;

use crate::{
    Action, App,
    dialogs::Dialog,
    present::stored,
    record::RecordDraft,
    sheet::{Body, Sheet},
    transfer::Export,
};

/// Images above this are not shown, only saved.
const MAX_PREVIEW: u64 = 8 << 20;

/// What a file is, by its name.
pub fn media_type(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension).to_ascii_lowercase();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "tif" | "tiff" => "image/tiff",
        "pdf" => "application/pdf",
        "txt" | "log" | "md" | "conf" | "ini" | "env" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "pem" | "crt" | "cer" => "application/x-pem-file",
        "p12" | "pfx" => "application/x-pkcs12",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "application/octet-stream",
    }
}

/// Whether an app can draw it.
pub(crate) fn is_image(file: &Attachment) -> bool {
    let kind = file.media_type.as_str();
    matches!(kind, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp") && file.size <= MAX_PREVIEW
}

/// `scan.png · image/png · 24 KB`.
pub(crate) fn about(file: &Attachment) -> String {
    let size = match file.size {
        bytes @ 0..1024 => format!("{bytes} B"),
        bytes @ 1024..1_048_576 => format!("{} KB", bytes / 1024),
        bytes => format!("{} MB", bytes / 1_048_576),
    };
    format!("{} · {} · {size}", file.file_name(), file.media_type)
}

/// One attached file of the open record.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FileView {
    pub id: String,
    pub about: String,
    /// Its content is not on this device, or is damaged.
    pub missing: bool,
    /// Whether [`App::preview`] has a picture of it.
    pub image: bool,
}

impl App {
    /// Whether the content of a file is not here. Read once, and kept until the vault changes.
    pub(crate) fn is_missing(&self, file: &Attachment) -> bool {
        let Some(session) = &self.session else { return false };
        *self
            .missing
            .borrow_mut()
            .entry(file.id.clone())
            .or_insert_with(|| session.read_attachment_to(file, &mut std::io::sink()).is_err())
    }

    pub(crate) fn file_view(&self, file: &Attachment) -> FileView {
        let missing = self.is_missing(file);
        FileView { id: file.id.to_string(), about: about(file), missing, image: !missing && is_image(file) }
    }

    /// A file of the open record or sheet that is on show.
    fn shown_file(&self, id: &Id) -> Option<Attachment> {
        let find = |value: &Value| Attachment::all_in(value).into_iter().find(|file| file.id == *id);
        if let Some(Dialog::Sheet(sheet)) = &self.dialog
            && let Body::Record(draft) = &sheet.body
        {
            let wanted = id.to_string();
            let shown = sheet.controls(self).iter().any(|c| c.preview.as_deref() == Some(wanted.as_str()));
            return shown.then(|| draft.values().find_map(find)).flatten();
        }
        let item = self.item()?;
        let shown = self.fields().into_iter().find(|f| f.files.iter().any(|file| file.id == id.as_str()))?;
        stored(item, &shown.id).and_then(find)
    }

    /// A picture as a `data:` address, for an image file that is on show.
    pub fn preview(&self, id: &str) -> Option<String> {
        let id = id.parse().ok()?;
        let file = self.shown_file(&id).or_else(|| self.gallery_file(&id)).filter(is_image)?;
        let content = self.session.as_ref()?.read_attachment(&file).ok()?;
        let mut address = format!("data:{};base64,", file.media_type);
        BASE64_STANDARD.encode_string(&*content, &mut address);
        Some(address)
    }

    /// Writes a copy of a file of the open record out.
    pub fn save_file(&mut self, field: &str, file: Option<&str>) {
        let found = self.item().and_then(|item| {
            let all = Attachment::all_in(stored(item, field)?);
            all.into_iter().find(|f| file.is_none_or(|id| f.id.as_str() == id))
        });
        let (Some(found), Some(session), Some(item)) = (found, &self.session, self.item()) else {
            return self.complain("There is no file here.");
        };
        let restricted = session.defs(item).iter().any(|d| d.id == field && d.sensitivity() >= Sensitivity::Restricted);
        let id = item.id.clone();
        self.used(&id, Some(field), passcloud_core::Action::Export);
        self.save_attachment(found, restricted);
    }

    pub(crate) fn save_attachment(&mut self, file: Attachment, restricted: bool) {
        if self.is_missing(&file) {
            return self.complain(format!("{} is not on this device.", file.file_name()));
        }
        self.begin_export(Export::Attachment(Box::new(file), restricted && !self.is_verified()));
    }

    /// Asks for a file to attach, for the record being edited.
    pub(crate) fn choose_file(&mut self) {
        if self.file_panels {
            self.wants_file = Some(Action::Attach);
        } else {
            self.dialog = Some(Dialog::attach());
        }
    }

    /// The record editor, on top or under a dialog opened over it.
    fn record_sheet(&mut self) -> Option<(&mut Sheet, Option<usize>)> {
        let editor = |d: &Dialog| matches!(d, Dialog::Sheet(sheet) if matches!(sheet.body, Body::Record(_)));
        let at =
            if self.dialog.as_ref().is_some_and(editor) { None } else { Some(self.below.iter().rposition(editor)?) };
        let dialog = match at {
            None => self.dialog.as_mut()?,
            Some(at) => &mut self.below[at],
        };
        match dialog {
            Dialog::Sheet(sheet) => Some((sheet, at)),
            _ => None,
        }
    }

    /// Whether the file being chosen is for a field of pictures.
    pub fn choosing_image(&mut self) -> bool {
        let Some((sheet, _)) = self.record_sheet() else { return false };
        let Body::Record(draft) = &sheet.body else { return false };
        let def = draft.picking();
        def.is_some_and(|d| matches!(d.kind.as_str(), "image" | "image-gallery" | "photograph" | "screenshot"))
    }

    /// Takes the content of the file chosen for the record being edited.
    pub(crate) fn attach(&mut self, name: &str, content: &mut dyn Read, size: u64) -> Result<(), String> {
        let (today, now) = (self.today(), self.now_ms());
        let gone = "The record is no longer being edited.";
        let Some((sheet, _)) = self.record_sheet() else { return Err(gone.into()) };
        let Body::Record(draft) = &sheet.body else { return Err(gone.into()) };
        let def: FieldDef = draft.picking().ok_or(gone)?;
        let session = self.session.as_mut().ok_or("Locked.")?;
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let file = self
            .dir
            .add_attachment_from(session, content, size, name, media_type(name), now)
            .map_err(|e| e.to_string())?;
        // The collection's own rules for size and kind, said now rather than at save.
        let value = if def.repeated || def.storage() == passcloud_core::Storage::List {
            Value::Array(vec![file.value()])
        } else {
            file.value()
        };
        if let Some(problem) = check_value(&def, &value, today).into_iter().next() {
            let _ = self.dir.remove_attachment(session, &file);
            return Err(problem);
        }
        self.missing.borrow_mut().insert(file.id.clone(), false);
        // Taken out to hand the app to it.
        let Some((_, at)) = self.record_sheet() else { return Err(gone.into()) };
        let dialog = match at {
            None => self.dialog.take(),
            Some(at) => Some(self.below.remove(at)),
        };
        let Some(Dialog::Sheet(mut sheet)) = dialog else { return Err(gone.into()) };
        if let Body::Record(draft) = &mut sheet.body {
            let key = draft.put_file(file);
            sheet.attached(self, &key);
        }
        match at {
            None => self.dialog = Some(Dialog::Sheet(sheet)),
            Some(at) => self.below.insert(at, Dialog::Sheet(sheet)),
        }
        Ok(())
    }

    /// [`App::attach`] from a file at a path.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn attach_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let unreadable = |e| format!("Could not read {}: {e}", path.display());
        let file = std::fs::File::open(path).map_err(unreadable)?;
        let size = file.metadata().map_err(unreadable)?.len();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.attach(&name, &mut &file, size)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn attach_path(&mut self, _: &std::path::Path) -> Result<(), String> {
        Err("There are no paths in a browser.".into())
    }

    /// Clears what was read of the vault's files, after it changed.
    pub(crate) fn forget_files(&mut self) {
        self.missing.get_mut().clear();
    }

    /// Drops content that edits left behind, now that every record can be read.
    pub(crate) fn sweep_files(&mut self) {
        let now = self.now_ms();
        if let Some(session) = &mut self.session {
            // A vault with damaged records keeps everything: the core says so, and the unlock already warns.
            let _ = self.dir.sweep_attachments(session, now);
        }
    }
}

impl RecordDraft {
    /// The field a file is being chosen for.
    pub(crate) fn picking(&self) -> Option<FieldDef> {
        let key = self.picking.as_deref()?;
        self.def_at(key.strip_prefix("attach/").unwrap_or(key))
    }
}
