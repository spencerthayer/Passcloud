//! Files attached to records. The record holds what an [`Attachment`] is, encrypted with the rest of it; the
//! content is encrypted apart from it, in `attachments/<id>.<n>.pc` files of up to [`CHUNK`] bytes each.
//!
//! Content is never changed once written: another content is another ID. So copies never conflict, and the
//! versions of a record are the revisions of its attachments.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha3::{Digest, Sha3_256};
use zeroize::Zeroizing;

use crate::{
    Error, FieldValue, Files, Id, Item, Result, Session, VaultFile, VaultStore,
    seal::{ChunkFile, DataKey},
};

/// Bytes of one attachment.
pub const MAX_ATTACHMENT: u64 = 32 << 20;
/// Bytes of all attachments records refer to, their history included. A backup holds them all.
pub const MAX_ATTACHMENT_TOTAL: u64 = 256 << 20;
/// Attachments records refer to, their history included.
pub const MAX_ATTACHMENTS: usize = 10_000;
/// How long [`VaultStore::sweep_attachments`] leaves content no record refers to: it may belong to an edit
/// that is not saved yet, or to a record another device has not delivered yet.
pub const SWEEP_GRACE_MS: u64 = 7 * 24 * 60 * 60 * 1000;

const CHUNK: usize = 1 << 20;
const MAX_NAME: usize = 255;
const MAX_MEDIA_TYPE: usize = 127;
const UNKNOWN_TYPE: &str = "application/octet-stream";

/// One attached file, as the value of a file field: `{id, series, name, type, size, sha3, added}`. A field of
/// several files holds a list of these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// The content. Each chunk of it is authenticated against this ID.
    pub id: Id,
    /// The same for every revision of one attachment.
    pub series: Id,
    pub name: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub size: u64,
    /// SHA3-256 of the content, in base64.
    pub sha3: String,
    /// When this content was added, in milliseconds.
    pub added: u64,
}

/// An attachment and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    pub item: Id,
    pub field: String,
    pub attachment: Attachment,
}

impl Attachment {
    /// The attachment a value is, if it is one.
    pub fn from_value(value: &Value) -> Option<Self> {
        value.as_object().and_then(|_| Self::deserialize(value).ok())
    }

    /// The attachments anywhere in a value: one, a list, or entries with a file among their parts.
    pub fn all_in(value: &Value) -> Vec<Self> {
        let mut found = Vec::new();
        collect(value, &mut found);
        found
    }

    pub fn value(&self) -> Value {
        serde_json::to_value(self).expect("valid JSON")
    }

    /// What a field of one file holds.
    pub fn field_value(&self) -> FieldValue {
        FieldValue::stored(self.value())
    }

    /// Marks this as the next revision of `old`.
    pub fn revising(mut self, old: &Self) -> Self {
        self.series = old.series.clone();
        self
    }

    /// The name, safe to save a file under: the value may have come from anywhere.
    pub fn file_name(&self) -> String {
        clean_name(&self.name)
    }
}

fn collect(value: &Value, found: &mut Vec<Attachment>) {
    if let Some(one) = Attachment::from_value(value) {
        found.push(one);
        return;
    }
    match value {
        Value::Array(all) => all.iter().for_each(|one| collect(one, found)),
        Value::Object(all) => all.values().for_each(|one| collect(one, found)),
        _ => {}
    }
}

/// The attachments of a record, current ones first, with the field each is in.
fn of_item(item: &Item) -> impl Iterator<Item = (&str, Attachment)> {
    let fields = item.fields.iter().chain(item.history.iter().flat_map(|revision| &revision.fields));
    fields.flat_map(|field| {
        let found = match &field.value {
            FieldValue::Stored { value } => Attachment::all_in(value.reveal()),
            _ => Vec::new(),
        };
        found.into_iter().map(|attachment| (field.id.as_str(), attachment))
    })
}

/// Each content any of these records refers to, once.
pub(crate) fn contents<'a>(items: impl IntoIterator<Item = &'a Item>) -> BTreeMap<Id, Attachment> {
    let all = items.into_iter().flat_map(of_item);
    all.map(|(_, attachment)| (attachment.id.clone(), attachment)).collect()
}

/// Fails if contents the records do not refer to yet, by ID and size, would not fit beside those they do.
pub(crate) fn check_room(session: &Session, adding: impl IntoIterator<Item = (Id, u64)>) -> Result<()> {
    let mut adding = adding.into_iter().peekable();
    if adding.peek().is_none() {
        return Ok(());
    }
    let used = contents(session.items.values()).into_iter();
    let mut held: BTreeMap<Id, u64> = used.map(|(id, a)| (id, a.size)).collect();
    let before = held.len();
    held.extend(adding);
    let bytes = held.values().copied().fold(0, u64::saturating_add);
    // What is over already can still be saved.
    if held.len() > before && (held.len() > MAX_ATTACHMENTS || bytes > MAX_ATTACHMENT_TOTAL) {
        Err(Error::AttachmentsFull)
    } else {
        Ok(())
    }
}

fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut clean = String::new();
    for c in base.chars().filter(|c| !c.is_control()) {
        if clean.len() + c.len_utf8() > MAX_NAME {
            break;
        }
        clean.push(c);
    }
    match clean.trim() {
        "" | "." | ".." => "file".into(),
        clean => clean.into(),
    }
}

fn chunk_count(size: u64) -> u32 {
    u32::try_from(size.div_ceil(CHUNK as u64).max(1)).unwrap_or(u32::MAX)
}

/// Bytes of the content in one chunk.
fn chunk_len(size: u64, index: u32) -> usize {
    size.saturating_sub(u64::from(index) * CHUNK as u64).min(CHUNK as u64) as usize
}

fn chunk_path(id: &Id, index: u32) -> String {
    format!("attachments/{id}.{index}.pc")
}

/// The content an attachment file belongs to, by its name.
fn content_of(name: &str) -> Option<Id> {
    let (id, index) = name.strip_suffix(".pc")?.split_once('.')?;
    index.parse::<u32>().ok()?;
    id.parse().ok()
}

/// Opens the chunks in order, gives each piece of the content to `out`, and checks the whole. What `out` got
/// is not to be used if this fails.
fn assemble(
    attachment: &Attachment,
    mut chunk: impl FnMut(u32, u32) -> Result<Zeroizing<Vec<u8>>>,
    mut out: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    if attachment.size > MAX_ATTACHMENT {
        return Err(Error::AttachmentTooLarge);
    }
    let total = chunk_count(attachment.size);
    let mut hash = Sha3_256::new();
    for index in 0..total {
        let plain = chunk(index, total)?;
        let length = chunk_len(attachment.size, index);
        if plain.len() != DataKey::padded(length) {
            return Err(Error::DamagedAttachment);
        }
        hash.update(&plain[..length]);
        out(&plain[..length])?;
    }
    if BASE64_STANDARD.encode(hash.finalize()) == attachment.sha3 { Ok(()) } else { Err(Error::DamagedAttachment) }
}

/// [`assemble`] for the chunks a backup holds, sealed by its vault.
pub(crate) fn check_chunks(data: &DataKey, attachment: &Attachment, chunks: &[ChunkFile]) -> Result<()> {
    assemble(
        attachment,
        |index, total| {
            let file = chunks.get(index as usize).filter(|_| chunks.len() == total as usize);
            file.and_then(|file| data.open_chunk(&attachment.id, index, total, file)).ok_or(Error::DamagedAttachment)
        },
        |_| Ok(()),
    )
}

/// Chunks of a backup, sealed again by another vault, one at a time.
pub(crate) fn reseal(from: &DataKey, to: &DataKey, id: &Id, chunks: &[ChunkFile]) -> Result<Vec<VaultFile>> {
    let total = u32::try_from(chunks.len()).map_err(|_| Error::DamagedAttachment)?;
    (0..total)
        .zip(chunks)
        .map(|(index, file)| {
            let plain = from.open_chunk(id, index, total, file).ok_or(Error::DamagedAttachment)?;
            let file = to.seal_chunk(id, index, total, file.added, &plain);
            Ok(VaultFile { path: chunk_path(id, index), text: crate::session::json(&file) })
        })
        .collect()
}

/// Where a restored session keeps a chunk until the vault is written.
pub(crate) fn staged_file(id: &Id, index: u32, file: &ChunkFile) -> (String, String) {
    (chunk_path(id, index), crate::session::json(file))
}

impl Session {
    /// The attachments records have now, trashed records included.
    pub fn attachments(&self) -> Vec<Attached> {
        let mut all = Vec::new();
        for item in self.items.values().filter(|item| !item.deleted) {
            for field in &item.fields {
                let FieldValue::Stored { value } = &field.value else { continue };
                all.extend(Attachment::all_in(value.reveal()).into_iter().map(|attachment| Attached {
                    item: item.id.clone(),
                    field: field.id.clone(),
                    attachment,
                }));
            }
        }
        all
    }

    /// Every content one attachment of a record has had, the current one first. As far back as the record's
    /// history goes.
    pub fn attachment_revisions(&self, item: &Id, series: &Id) -> Vec<Attachment> {
        let mut seen = BTreeSet::new();
        let Ok(item) = self.live(item) else { return Vec::new() };
        of_item(item)
            .map(|(_, attachment)| attachment)
            .filter(|a| a.series == *series && seen.insert(a.id.clone()))
            .collect()
    }

    /// The content, checked. It is wiped when dropped.
    pub fn read_attachment(&self, attachment: &Attachment) -> Result<Zeroizing<Vec<u8>>> {
        // Sized once, so it never moves and leaves a copy behind.
        let size = attachment.size.min(MAX_ATTACHMENT) as usize;
        let mut content = Zeroizing::new(Vec::with_capacity(size));
        self.read_attachment_to(attachment, &mut *content)?;
        Ok(content)
    }

    /// Writes the content a chunk at a time. If this fails, what was written is incomplete or wrong.
    pub fn read_attachment_to(&self, attachment: &Attachment, out: &mut dyn Write) -> Result<()> {
        assemble(
            attachment,
            |index, total| Ok(self.chunk(&attachment.id, index, total)?.1),
            |piece| out.write_all(piece).map_err(|e| Error::Io(format!("Could not write the file: {e}"))),
        )
    }

    /// Every content a record or its history refers to, by its ID.
    pub fn attachment_contents(&self) -> BTreeMap<Id, Attachment> {
        contents(self.items.values())
    }

    /// Whether `text` is the attachment file of chunk `index` of this content.
    pub fn check_chunk(&self, attachment: &Attachment, index: u32, text: &str) -> bool {
        let total = chunk_count(attachment.size);
        index < total
            && serde_json::from_str::<ChunkFile>(text)
                .is_ok_and(|file| self.data.open_chunk(&attachment.id, index, total, &file).is_some())
    }

    /// Current attachments whose content is not there, or does not check out.
    pub fn missing_attachments(&self) -> Vec<Attached> {
        let mut all = self.attachments();
        all.retain(|one| self.read_attachment_to(&one.attachment, &mut std::io::sink()).is_err());
        all
    }

    /// The first copy of a chunk that opens: what a restore brought, then the vault, then its mirror.
    fn chunk(&self, id: &Id, index: u32, total: u32) -> Result<(ChunkFile, Zeroizing<Vec<u8>>)> {
        let path = chunk_path(id, index);
        let staged = self.staged.get(&path).map(|text| Ok(Some(Cow::Borrowed(text.as_str()))));
        let sources = self.sources.iter().map(|files| Ok(files.read(&path)?.map(Cow::Owned)));
        let mut failure = Error::MissingAttachment;
        for text in staged.into_iter().chain(sources) {
            let text: Option<Cow<str>> = match text {
                Ok(text) => text,
                Err(e) => {
                    failure = e;
                    continue;
                }
            };
            let Some(text) = text else { continue };
            let opened = serde_json::from_str::<ChunkFile>(&text)
                .ok()
                .and_then(|file| self.data.open_chunk(id, index, total, &file).map(|plain| (file, plain)));
            match opened {
                Some(opened) => return Ok(opened),
                None => failure = Error::DamagedAttachment,
            }
        }
        Err(failure)
    }

    /// The chunk files of an attachment, if all of it is here and checks out.
    pub(crate) fn sealed_chunks(&self, attachment: &Attachment) -> Option<Vec<ChunkFile>> {
        let mut files = Vec::new();
        assemble(
            attachment,
            |index, total| {
                let (file, plain) = self.chunk(&attachment.id, index, total)?;
                files.push(file);
                Ok(plain)
            },
            |_| Ok(()),
        )
        .ok()?;
        Some(files)
    }
}

impl VaultStore {
    /// Encrypts a file into the vault. Put the result in a record's field and save the record; content no
    /// record refers to is swept up after [`SWEEP_GRACE_MS`].
    pub fn add_attachment(
        &self,
        session: &mut Session,
        content: &[u8],
        name: &str,
        media_type: &str,
        now_ms: u64,
    ) -> Result<Attachment> {
        self.add_attachment_from(session, &mut &content[..], content.len() as u64, name, media_type, now_ms)
    }

    /// [`VaultStore::add_attachment`] for content read a chunk at a time, `size` bytes of it.
    pub fn add_attachment_from(
        &self,
        session: &mut Session,
        content: &mut dyn Read,
        size: u64,
        name: &str,
        media_type: &str,
        now_ms: u64,
    ) -> Result<Attachment> {
        if size > MAX_ATTACHMENT {
            return Err(Error::AttachmentTooLarge);
        }
        let _lock = self.lock_for(session)?;
        let id = Id::random();
        check_room(session, [(id.clone(), size)])?;
        let total = chunk_count(size);
        let written = (|| {
            let unreadable = |e| Error::Io(format!("Could not read the file to attach: {e}"));
            let mut hash = Sha3_256::new();
            let mut buffer = Zeroizing::new(vec![0; chunk_len(size, 0)]);
            for index in 0..total {
                let piece = &mut buffer[..chunk_len(size, index)];
                content.read_exact(piece).map_err(unreadable)?;
                hash.update(&*piece);
                let file = session.data.seal_chunk(&id, index, total, now_ms, piece);
                let file = VaultFile { path: chunk_path(&id, index), text: crate::session::json(&file) };
                self.write(&file)?;
                self.see(&file);
            }
            if content.read(&mut [0]).map_err(unreadable)? != 0 {
                return Err(Error::Io("The file to attach changed while it was read.".into()));
            }
            Ok(BASE64_STANDARD.encode(hash.finalize()))
        })();
        let sha3 = written.inspect_err(|_| {
            for index in 0..total {
                self.unlink(&chunk_path(&id, index));
            }
        })?;
        let media_type = match media_type {
            t if t.len() <= MAX_MEDIA_TYPE && t.contains('/') && t.bytes().all(|b| b.is_ascii_graphic()) => t,
            _ => UNKNOWN_TYPE,
        };
        Ok(Attachment {
            series: id.clone(),
            id,
            name: clean_name(name),
            media_type: media_type.into(),
            size,
            sha3,
            added: now_ms,
        })
    }

    /// Removes the content of an attachment, unless a record or its history still refers to it: take it out
    /// of the record and save first. Says whether it was removed.
    pub fn remove_attachment(&self, session: &mut Session, attachment: &Attachment) -> Result<bool> {
        Ok(self.remove_unused(session, [attachment.id.clone()].into())? == 1)
    }

    /// Removes whichever of these contents no record refers to, and says how many.
    pub(crate) fn remove_unused(&self, session: &mut Session, mut ids: BTreeSet<Id>) -> Result<usize> {
        let _lock = self.lock_for(session)?;
        let used = self.used_contents(session)?;
        ids.retain(|id| !used.contains_key(id));
        let mut removed = BTreeSet::new();
        for files in self.places() {
            for name in files.blob_names()? {
                if let Some(id) = content_of(&name).filter(|id| ids.contains(id)) {
                    files.remove(&format!("attachments/{name}"))?;
                    removed.insert(id);
                }
            }
        }
        Ok(removed.len())
    }

    /// Removes content that no record or history refers to and that is older than [`SWEEP_GRACE_MS`]: what
    /// cancelled edits and dropped history leave behind. Says how many. Nothing is removed while a record
    /// does not open, since what it refers to is not known.
    pub fn sweep_attachments(&self, session: &mut Session, now_ms: u64) -> Result<usize> {
        let _lock = self.lock_for(session)?;
        let used = self.used_contents(session)?;
        let mut removed = BTreeSet::new();
        for files in self.places() {
            let mut orphans: BTreeMap<Id, Vec<String>> = BTreeMap::new();
            for name in files.blob_names()? {
                if let Some(id) = content_of(&name).filter(|id| !used.contains_key(id)) {
                    orphans.entry(id).or_default().push(format!("attachments/{name}"));
                }
            }
            for (id, paths) in orphans {
                // One that says nothing of its age may be from a newer version, and stays.
                let added = paths.iter().find_map(|path| {
                    serde_json::from_str::<ChunkFile>(&files.read(path).ok()??).ok().map(|file| file.added)
                });
                if added.is_some_and(|added| now_ms.saturating_sub(added) >= SWEEP_GRACE_MS) {
                    paths.iter().try_for_each(|path| files.remove(path))?;
                    removed.insert(id);
                }
            }
        }
        Ok(removed.len())
    }

    /// What the records on disk and in the session refer to. Fails if one of them cannot be read.
    fn used_contents(&self, session: &mut Session) -> Result<BTreeMap<Id, Attachment>> {
        self.load_all(session)?;
        match session.unreadable().first() {
            Some(id) => Err(Error::DamagedItem(id.clone())),
            None => Ok(contents(session.items.values())),
        }
    }

    /// Copies the chunk files of referenced content that `to` lacks and `from` has.
    pub(crate) fn copy_missing(session: &Session, from: &dyn Files, to: &dyn Files) -> Result<()> {
        let used = contents(session.items.values());
        if used.is_empty() {
            return Ok(());
        }
        let have: BTreeSet<String> = to.blob_names()?.into_iter().collect();
        for name in from.blob_names()? {
            if !have.contains(&name) && content_of(&name).is_some_and(|id| used.contains_key(&id)) {
                let path = format!("attachments/{name}");
                if let Some(text) = from.read(&path)? {
                    to.write(&path, &text)?;
                }
            }
        }
        Ok(())
    }
}
