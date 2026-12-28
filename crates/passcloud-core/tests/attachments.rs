use std::{
    any::Any,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use passcloud_core::{
    Attachment, Error, Field, FieldValue, Files, Id, Item, Keys, MAX_ATTACHMENT, Memory, ProfileFile, Result,
    SWEEP_GRACE_MS, SecurityMode, Session, Source, Stamp, VaultStore,
};

const NOW: u64 = 1_766_500_000_000;
const MIB: usize = 1 << 20;

fn setup() -> ProfileFile {
    let mut value: serde_json::Value =
        serde_json::from_str(&ProfileFile::new(SecurityMode::Standard, Memory::Mib64).to_json()).unwrap();
    value["profile"]["profileId"] = "a".repeat(26).into();
    value["profile"]["argon2"]["salt"] = "AAAAAAAAAAAAAAAAAAAAAA==".into();
    value["vaultKdf"]["salt"] = "AQEBAQEBAQEBAQEBAQEBAQ==".into();
    ProfileFile::parse(&value.to_string()).unwrap()
}

/// Given keys, so these tests run no Argon2id.
fn keys() -> Keys {
    Keys::from_bytes(setup().profile.profile_id, [7; 64], [7; 32])
}

fn new_vault(store: &VaultStore) -> Session {
    let mut session = Session::create_with(keys(), &setup()).unwrap();
    store.create(&mut session).unwrap();
    session
}

/// Bytes that differ from chunk to chunk.
fn content(length: usize) -> Vec<u8> {
    (0..length).map(|i| (i * 31 + i / MIB) as u8).collect()
}

fn record(title: &str, attachment: &Attachment) -> Item {
    let mut item = Item::record("document", title);
    item.fields = vec![Field::new("file", attachment.field_value())];
    item
}

/// Adds a file and saves a record holding it.
fn attach(store: &VaultStore, session: &mut Session, title: &str, bytes: &[u8]) -> (Id, Attachment) {
    let attachment = store.add_attachment(session, bytes, "scan.pdf", "application/pdf", NOW).unwrap();
    let item = record(title, &attachment);
    let id = item.id.clone();
    store.save(session, item, NOW).unwrap();
    (id, attachment)
}

fn chunk(dir: &Path, attachment: &Attachment, index: u32) -> PathBuf {
    dir.join(format!("attachments/{}.{index}.pc", attachment.id))
}

fn stored(dir: &Path) -> usize {
    fs::read_dir(dir.join("attachments")).map_or(0, |entries| entries.count())
}

#[test]
fn files_come_back_as_they_were_and_nothing_readable_is_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let store = VaultStore::folder(tmp.path());
    let mut session = new_vault(&store);
    for length in [0, 1, MIB, 2 * MIB + 5] {
        let bytes = content(length);
        let (_, attachment) = attach(&store, &mut session, "Passport", &bytes);
        assert_eq!(attachment.size, length as u64);
        assert_eq!(*store.open(keys()).unwrap().read_attachment(&attachment).unwrap(), bytes);
    }
    assert_eq!(stored(tmp.path()), 1 + 1 + 1 + 3);

    let added = store.add_attachment(&mut session, b"top secret text", "../../etc/passwd", "nonsense", NOW).unwrap();
    assert_eq!((added.name.as_str(), added.media_type.as_str()), ("passwd", "application/octet-stream"));
    for entry in fs::read_dir(tmp.path().join("attachments")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.contains("secret") && !text.contains("passwd") && !text.contains("scan.pdf"));
    }
}

#[test]
fn chunks_cannot_be_changed_cut_reordered_or_borrowed() {
    let tmp = tempfile::tempdir().unwrap();
    let store = VaultStore::folder(tmp.path());
    let mut session = new_vault(&store);
    let (_, a) = attach(&store, &mut session, "A", &content(2 * MIB + 5));
    let (_, b) = attach(&store, &mut session, "B", &content(2 * MIB + 5));
    let originals: Vec<String> = (0..3).map(|i| fs::read_to_string(chunk(tmp.path(), &a, i)).unwrap()).collect();
    let read = |attachment: &Attachment| session.read_attachment(attachment).map(drop);
    let restore = || {
        (0..3).for_each(|i| fs::write(chunk(tmp.path(), &a, i), &originals[i as usize]).unwrap());
    };

    // One bit of one chunk.
    let at = originals[1].find("\"ct\":\"").unwrap() + 100;
    let mut tampered = originals[1].clone().into_bytes();
    tampered[at] = if tampered[at] == b'A' { b'B' } else { b'A' };
    fs::write(chunk(tmp.path(), &a, 1), tampered).unwrap();
    assert_eq!(read(&a), Err(Error::DamagedAttachment));
    restore();

    // Two chunks swapped.
    fs::write(chunk(tmp.path(), &a, 0), &originals[1]).unwrap();
    fs::write(chunk(tmp.path(), &a, 1), &originals[0]).unwrap();
    assert_eq!(read(&a), Err(Error::DamagedAttachment));
    restore();

    // The same place of another attachment of the same shape.
    fs::copy(chunk(tmp.path(), &b, 0), chunk(tmp.path(), &a, 0)).unwrap();
    assert_eq!(read(&a), Err(Error::DamagedAttachment));
    restore();

    // The last chunk gone, and a record claiming there never was one.
    fs::remove_file(chunk(tmp.path(), &a, 2)).unwrap();
    assert_eq!(read(&a), Err(Error::MissingAttachment));
    assert_eq!(read(&Attachment { size: 2 * MIB as u64, ..a.clone() }), Err(Error::DamagedAttachment));
    assert_eq!(session.missing_attachments().iter().map(|m| &m.attachment).collect::<Vec<_>>(), [&a]);
    restore();
    assert_eq!(read(&a), Ok(()));
    assert!(session.missing_attachments().is_empty());
}

#[test]
fn another_vault_cannot_open_them() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let first = VaultStore::folder(one.path());
    let mut session = new_vault(&first);
    let (_, attachment) = attach(&first, &mut session, "A", b"contents");

    // The same master password and profile, but another vault.
    let second = VaultStore::folder(two.path());
    let other = new_vault(&second);
    fs::create_dir_all(two.path().join("attachments")).unwrap();
    fs::copy(chunk(one.path(), &attachment, 0), chunk(two.path(), &attachment, 0)).unwrap();
    assert_eq!(other.read_attachment(&attachment).map(drop), Err(Error::DamagedAttachment));
}

#[test]
fn a_backup_restores_and_imports_with_its_files() {
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let stores: Vec<_> = dirs.iter().map(|d| VaultStore::folder(d.path())).collect();
    let mut session = new_vault(&stores[0]);
    let bytes = content(MIB + 9);
    let (item, attachment) = attach(&stores[0], &mut session, "Passport", &bytes);
    let backup = session.export();

    let mut restored = Session::restore(Source::parse(&backup).unwrap(), keys()).unwrap();
    // Whole before anything is written, and after.
    assert_eq!(*restored.read_attachment(&attachment).unwrap(), bytes);
    stores[1].create(&mut restored).unwrap();
    assert_eq!(*stores[1].open(keys()).unwrap().read_attachment(&attachment).unwrap(), bytes);

    // Into another vault, whose key the chunks have to be sealed again with.
    let mut other = new_vault(&stores[2]);
    stores[2].import(&mut other, &backup, NOW, None).unwrap();
    let reopened = stores[2].open(keys()).unwrap();
    assert_eq!(*reopened.read_attachment(&attachment).unwrap(), bytes);
    assert_eq!(reopened.attachments()[0].item, item);

    // A backup brings back a lost chunk, and then nothing is left to do.
    fs::remove_file(chunk(dirs[2].path(), &attachment, 1)).unwrap();
    stores[2].import(&mut other, &backup, NOW, None).unwrap();
    assert_eq!(*other.read_attachment(&attachment).unwrap(), bytes);
    let before = fs::read(chunk(dirs[2].path(), &attachment, 0)).unwrap();
    stores[2].import(&mut other, &backup, NOW, None).unwrap();
    assert_eq!(fs::read(chunk(dirs[2].path(), &attachment, 0)).unwrap(), before);
}

#[test]
fn a_backup_with_a_broken_file_changes_nothing() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let first = VaultStore::folder(one.path());
    let mut session = new_vault(&first);
    let (_, attachment) = attach(&first, &mut session, "A", &content(2 * MIB));
    let backup: serde_json::Value = serde_json::from_str(&session.export()).unwrap();

    let second = VaultStore::folder(two.path());
    let mut other = new_vault(&second);
    let id = attachment.id.to_string();
    let broken = |change: fn(&mut Vec<serde_json::Value>)| {
        let mut copy = backup.clone();
        change(copy["attachments"][&id].as_array_mut().unwrap());
        copy.to_string()
    };
    for text in [
        broken(|chunks| chunks.truncate(1)),
        broken(|chunks| chunks.swap(0, 1)),
        broken(|chunks| chunks.push(chunks[0].clone())),
        broken(|chunks| chunks[0]["added"] = 0.into()),
    ] {
        assert_eq!(second.import(&mut other, &text, NOW, None), Err(Error::DamagedAttachment));
        let restored = Session::restore(Source::parse(&text).unwrap(), keys());
        assert_eq!(restored.err(), Some(Error::DamagedAttachment));
    }
    assert!(other.items().is_empty());
    assert_eq!(stored(two.path()), 0);
}

#[test]
fn content_goes_when_the_last_reference_does() {
    let tmp = tempfile::tempdir().unwrap();
    let store = VaultStore::folder(tmp.path());
    let mut session = new_vault(&store);
    let (first, attachment) = attach(&store, &mut session, "A", b"shared");
    let second = record("B", &attachment);
    let second_id = second.id.clone();
    store.save(&mut session, second, NOW).unwrap();

    store.remove(&mut session, &first, NOW).unwrap();
    assert_eq!(stored(tmp.path()), 1);
    assert!(!store.remove_attachment(&mut session, &attachment).unwrap());

    // A record in the trash still holds its files.
    store.trash(&mut session, &second_id, NOW).unwrap();
    assert_eq!(store.sweep_attachments(&mut session, NOW + SWEEP_GRACE_MS), Ok(0));
    store.remove(&mut session, &second_id, NOW).unwrap();
    assert_eq!(stored(tmp.path()), 0);
}

#[test]
fn a_replaced_file_keeps_its_revisions() {
    let tmp = tempfile::tempdir().unwrap();
    let store = VaultStore::folder(tmp.path());
    let mut session = new_vault(&store);
    let (id, old) = attach(&store, &mut session, "A", b"first");
    let new = store.add_attachment(&mut session, b"second", "scan.pdf", "application/pdf", NOW).unwrap().revising(&old);
    let mut item = session.get(&id).unwrap().clone();
    item.fields = vec![Field::new("file", new.field_value())];
    store.save(&mut session, item, NOW).unwrap();

    assert_eq!(session.attachment_revisions(&id, &old.series), [new.clone(), old.clone()]);
    assert_eq!(session.read_attachment(&old).unwrap().as_slice(), b"first");
    // History refers to the old content, so it stays.
    assert_eq!(store.sweep_attachments(&mut session, NOW + SWEEP_GRACE_MS), Ok(0));
    let restored = Session::restore(Source::parse(&session.export()).unwrap(), keys()).unwrap();
    assert_eq!(restored.read_attachment(&old).unwrap().as_slice(), b"first");
}

#[test]
fn sweeping_takes_only_old_orphans_and_only_when_every_record_opens() {
    let tmp = tempfile::tempdir().unwrap();
    let store = VaultStore::folder(tmp.path());
    let mut session = new_vault(&store);
    let (_, kept) = attach(&store, &mut session, "A", b"kept");
    store.add_attachment(&mut session, b"never saved", "x", "text/plain", NOW).unwrap();

    assert_eq!(store.sweep_attachments(&mut session, NOW + SWEEP_GRACE_MS - 1), Ok(0));
    let stranger = Id::random();
    fs::write(tmp.path().join(format!("items/{stranger}.pc")), "from a newer version").unwrap();
    assert_eq!(store.sweep_attachments(&mut session, NOW + SWEEP_GRACE_MS), Err(Error::DamagedItem(stranger.clone())));
    assert_eq!(stored(tmp.path()), 2);

    // With the unknown file gone, everything opens again.
    fs::remove_file(tmp.path().join(format!("items/{stranger}.pc"))).unwrap();
    let mut session = store.open(keys()).unwrap();
    assert_eq!(store.sweep_attachments(&mut session, NOW + SWEEP_GRACE_MS), Ok(1));
    assert_eq!(session.read_attachment(&kept).unwrap().as_slice(), b"kept");
    assert_eq!(stored(tmp.path()), 1);
}

#[test]
fn a_file_that_cannot_be_added_leaves_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = VaultStore::folder(tmp.path());
    let mut session = new_vault(&store);
    let add = |session: &mut Session, bytes: &[u8], size: u64| {
        store.add_attachment_from(session, &mut &bytes[..], size, "a", "text/plain", NOW).map(drop)
    };
    assert_eq!(add(&mut session, b"", MAX_ATTACHMENT + 1), Err(Error::AttachmentTooLarge));
    // Shorter than said, and longer than said.
    assert!(matches!(add(&mut session, &content(MIB), MIB as u64 + 1), Err(Error::Io(_))));
    assert!(matches!(add(&mut session, &content(MIB + 1), MIB as u64), Err(Error::Io(_))));
    assert_eq!(stored(tmp.path()), 0);

    // Nine files of the largest size are more than a vault holds, however they got into a record.
    let one = store.add_attachment(&mut session, b"x", "a", "text/plain", NOW).unwrap();
    let largest = |_| Attachment { id: Id::random(), size: MAX_ATTACHMENT, ..one.clone() }.value();
    let mut item = Item::record("document", "A");
    item.fields = vec![Field::new("file", FieldValue::stored((0..9).map(largest).collect::<Vec<_>>()))];
    assert_eq!(store.save(&mut session, item, NOW), Err(Error::AttachmentsFull));
}

#[test]
fn a_mirror_gives_back_what_the_folder_lost() {
    let (folder, mirror) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = VaultStore::folder(folder.path()).mirrored(passcloud_core::Folder(mirror.path().to_owned()));
    let mut session = new_vault(&store);
    let bytes = content(MIB + 1);
    let (_, attachment) = attach(&store, &mut session, "A", &bytes);

    fs::remove_file(chunk(folder.path(), &attachment, 0)).unwrap();
    assert_eq!(*session.read_attachment(&attachment).unwrap(), bytes);
    store.open(keys()).unwrap();
    assert_eq!(stored(folder.path()), 2);

    fs::remove_dir_all(folder.path()).unwrap();
    let session = store.recover(keys()).unwrap();
    assert_eq!(*session.read_attachment(&attachment).unwrap(), bytes);
    assert_eq!(stored(folder.path()), 2);

    store.discard().unwrap();
    assert_eq!((stored(folder.path()), stored(mirror.path())), (0, 0));
}

/// What a browser offers: names and texts, with no folder behind them.
#[derive(Clone, Default)]
struct InMemory(Arc<Mutex<BTreeMap<String, String>>>);

impl Files for InMemory {
    fn read(&self, path: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(path).cloned())
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
        self.0.lock().unwrap().insert(path.into(), text.into());
        Ok(())
    }

    fn item_ids(&self) -> Result<Vec<Id>> {
        let files = self.0.lock().unwrap();
        Ok(files.keys().filter_map(|key| key.strip_prefix("items/")?.strip_suffix(".pc")?.parse().ok()).collect())
    }

    fn blob_names(&self) -> Result<Vec<String>> {
        let files = self.0.lock().unwrap();
        Ok(files.keys().filter_map(|key| key.strip_prefix("attachments/").map(str::to_owned)).collect())
    }

    fn remove(&self, path: &str) -> Result<()> {
        self.0.lock().unwrap().remove(path);
        Ok(())
    }

    fn lock(&self) -> Result<Box<dyn Any>> {
        Ok(Box::new(()))
    }

    fn stamp(&self) -> Stamp {
        [0, 0]
    }

    fn clear(&self) -> Result<()> {
        self.0.lock().unwrap().clear();
        Ok(())
    }

    fn location(&self) -> String {
        "memory".into()
    }
}

#[test]
fn a_vault_with_no_folder_holds_files_too() {
    let files = InMemory::default();
    let store = VaultStore::new(files.clone());
    let mut session = new_vault(&store);
    let bytes = content(MIB + 1);
    let (id, attachment) = attach(&store, &mut session, "A", &bytes);
    assert_eq!(*store.open(keys()).unwrap().read_attachment(&attachment).unwrap(), bytes);
    store.remove(&mut session, &id, NOW).unwrap();
    assert!(files.blob_names().unwrap().is_empty());
}
