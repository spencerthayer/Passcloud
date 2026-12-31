//! One vault on two devices: through a bare git repository, and through a folder that keeps conflict copies.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use passcloud_app::sync::{self, Access, Clash, Direction, Error, Report};
use passcloud_core::{
    Appearance, Attachment, ColorMode, ColorTheme, Field, FieldValue, Folder, Id, Item, Keys, Memory, ProfileFile,
    SecurityMode, Session, VaultStore,
};

const NOW: u64 = 1_798_000_000_000;
const MASTER: &str = "correct horse battery staple";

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

struct Device {
    folder: PathBuf,
    store: VaultStore,
    session: Session,
}

/// A store with its mirror beside the vault folder, as the apps keep one.
fn store(folder: &Path) -> VaultStore {
    VaultStore::folder(folder).mirrored(Folder(folder.with_extension("seen")))
}

fn create(folder: &Path) -> Device {
    let store = store(folder);
    let mut session = Session::create_with(keys(), &setup()).unwrap();
    store.create(&mut session).unwrap();
    Device { folder: folder.to_owned(), store, session }
}

fn open(folder: &Path) -> Device {
    let store = store(folder);
    let session = store.open(keys()).unwrap();
    Device { folder: folder.to_owned(), store, session }
}

impl Device {
    fn add(&mut self, title: &str, at: u64) -> Id {
        let mut item = Item::record("login", title);
        item.fields = vec![Field::new("username", FieldValue::stored("spencer"))];
        let id = item.id.clone();
        self.store.save(&mut self.session, item, NOW + at).unwrap();
        id
    }

    fn rename(&mut self, id: &Id, title: &str, at: u64) {
        let mut item = self.session.get(id).unwrap().clone();
        item.title = title.into();
        self.store.save(&mut self.session, item, NOW + at).unwrap();
    }

    fn delete(&mut self, id: &Id, at: u64) {
        self.store.remove(&mut self.session, id, NOW + at).unwrap();
    }

    fn attach(&mut self, title: &str, content: &[u8], at: u64) -> (Id, Attachment) {
        let file = self.store.add_attachment(&mut self.session, content, "scan.pdf", "application/pdf", NOW).unwrap();
        let mut item = Item::record("document", title);
        item.fields = vec![Field::new("file", file.field_value())];
        let id = item.id.clone();
        self.store.save(&mut self.session, item, NOW + at).unwrap();
        (id, file)
    }

    /// Titles of the records, sorted.
    fn titles(&self) -> Vec<String> {
        self.session.items().iter().map(|item| item.title.clone()).collect()
    }

    fn sync(&mut self) -> Report {
        self.try_sync(&Access::default()).unwrap()
    }

    fn try_sync(&mut self, access: &Access) -> Result<Report, Error> {
        sync::sync(&self.store, &mut self.session, &self.folder, access, Direction::Both)
    }

    fn settle(&mut self) -> Report {
        sync::settle(&self.store, &mut self.session, &self.folder, &Access::default()).unwrap()
    }

    fn chunk(&self, file: &Attachment) -> PathBuf {
        self.folder.join(format!("attachments/{}.0.pc", file.id))
    }

    fn item_file(&self, id: &Id) -> PathBuf {
        self.folder.join(format!("items/{id}.pc"))
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid", "-c", "commit.gpgsign=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

/// An empty bare repository.
fn origin(root: &Path) -> String {
    let path = root.join("origin.git");
    fs::create_dir(&path).unwrap();
    git(&path, &["init", "-q", "--bare", "-b", "main"]);
    path.to_str().unwrap().to_owned()
}

fn connect(device: &mut Device, url: &str) -> Result<Report, Error> {
    sync::connect(&device.store, &mut device.session, &device.folder, url, "main", &Access::default())
}

fn clone(url: &str, folder: &Path) -> Device {
    sync::clone(url, folder, false).unwrap();
    open(folder)
}

/// Device `a` with a repository, and `b` cloned from it after `a` did what `first` does.
fn pair<T>(root: &Path, first: impl FnOnce(&mut Device) -> T) -> (Device, Device, T) {
    let url = origin(root);
    let mut a = create(&root.join("a"));
    let made = first(&mut a);
    assert!(connect(&mut a, &url).unwrap().sent);
    let b = clone(&url, &root.join("b"));
    (a, b, made)
}

#[test]
fn appearance_syncs_across_two_clones() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, mut b, ()) = pair(tmp.path(), |_| ());
    assert_eq!(a.session.appearance(), Appearance::default());

    a.store.save_settings(&mut a.session, |s| s.theme = ColorTheme::C64, NOW + 1).unwrap();
    b.store
        .save_settings(
            &mut b.session,
            |s| {
                s.color_mode = ColorMode::Light;
                s.header = passcloud_core::HeaderStyle::Compact;
            },
            NOW + 2,
        )
        .unwrap();
    a.sync();
    b.sync();
    a.sync();
    let chosen = Appearance {
        theme: ColorTheme::C64,
        mode: ColorMode::Light,
        header: passcloud_core::HeaderStyle::Compact,
        ..Default::default()
    };
    assert_eq!(a.session.appearance(), chosen);
    assert_eq!(open(&b.folder).session.appearance(), chosen);

    // A reset must sync just as a non-default choice does.
    b.store.save_settings(&mut b.session, |s| s.theme = ColorTheme::Passcloud, NOW + 3).unwrap();
    b.sync();
    a.sync();
    assert_eq!(a.session.appearance(), Appearance { theme: ColorTheme::Passcloud, ..chosen });
}

#[test]
fn two_clones_keep_each_others_records_and_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, mut b, (both, one)) = pair(tmp.path(), |a| (a.add("Bank", 0), a.add("Mail", 1)));
    assert_eq!(b.titles(), ["Bank", "Mail"]);

    a.add("From A", 10);
    b.add("From B", 11);
    a.rename(&both, "Bank of A", 20);
    b.rename(&both, "Bank of B", 30);
    b.rename(&one, "Mail of B", 31);
    assert!(a.sync().conflicts.is_empty());
    let merged = b.sync();
    assert_eq!(merged.conflicts.iter().map(|c| (&c.id, c.what)).collect::<Vec<_>>(), [(&both, Clash::BothEdited)]);
    assert!(merged.sent && merged.waiting.is_empty(), "{merged:?}");
    let taken = a.sync();
    assert_eq!((taken.changed, taken.sent, taken.conflicts.len()), (3, false, 0), "{taken:?}");

    for device in [&mut a, &mut b] {
        assert_eq!(device.titles(), ["Bank of B", "From A", "From B", "Mail of B"]);
        // The older edit is not lost.
        assert!(device.session.get(&both).unwrap().history.iter().any(|r| r.title == "Bank of A"));
        assert_eq!(device.sync(), Report::default());
        assert_eq!(git(&device.folder, &["status", "--porcelain"]), "");
    }
    assert_eq!(open(&a.folder).titles(), b.titles());

    // Nothing in the repository names a record.
    let log = git(&a.folder, &["log", "--all", "--format=%an %ae %cn %s %b"]);
    assert!(log.lines().filter(|l| !l.is_empty()).all(|l| l.starts_with("Passcloud sync@passcloud.invalid")), "{log}");
    let files = git(&a.folder, &["ls-files"]);
    assert!(files.lines().all(|f| f == ".gitignore" || f == "vault.json" || f.starts_with("items/")), "{files}");
}

#[test]
fn a_deletion_and_an_edit_keep_whichever_was_later() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, mut b, (gone, kept)) = pair(tmp.path(), |a| (a.add("Gone", 0), a.add("Kept", 1)));
    let mut stale = clone(&tmp.path().join("origin.git").to_string_lossy(), &tmp.path().join("c"));

    b.rename(&gone, "Gone, edited", 10);
    a.delete(&gone, 20);
    a.delete(&kept, 30);
    b.rename(&kept, "Kept, edited", 40);
    a.sync();
    let report = b.sync();
    let mut what: Vec<_> = report.conflicts.iter().map(|c| (c.title.as_str(), c.what)).collect();
    what.sort_by_key(|(title, _)| *title);
    assert_eq!(what, [("Gone, edited", Clash::DeletionKept), ("Kept, edited", Clash::EditKept)]);
    a.sync();
    // A device that saw neither change takes the deletion, rather than bringing the record back.
    stale.sync();
    for device in [&a, &b, &stale] {
        assert_eq!(device.titles(), ["Kept, edited"]);
        assert!(device.session.held(&gone).unwrap().deleted);
    }
    let mut fresh = clone(&tmp.path().join("origin.git").to_string_lossy(), &tmp.path().join("d"));
    assert_eq!(fresh.titles(), ["Kept, edited"]);
    assert_eq!(fresh.sync(), Report::default());
}

#[test]
fn attached_files_travel_and_removed_ones_stay_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, mut b, (passport, scan)) = pair(tmp.path(), |a| a.attach("Passport", b"first scan", 0));
    assert_eq!(*b.session.read_attachment(&scan).unwrap(), b"first scan");

    // One device deletes a record with its file while the other attaches one.
    a.delete(&passport, 10);
    assert!(!a.chunk(&scan).exists());
    let (_, lease) = b.attach("Lease", &vec![5; 3 << 20], 11);
    a.sync();
    let report = b.sync();
    assert!(report.waiting.is_empty(), "{report:?}");
    a.sync();
    for device in [&a, &b] {
        assert_eq!(device.titles(), ["Lease"]);
        assert!(!device.chunk(&scan).exists());
        assert_eq!(device.session.read_attachment(&lease).unwrap().len(), 3 << 20);
    }
    assert!(!git(&a.folder, &["ls-files"]).contains(scan.id.as_str()));

    // A chunk lost or cut on a device is restored, not committed as gone.
    let chunk = a.chunk(&lease);
    let whole = fs::read(&chunk).unwrap();
    fs::write(&chunk, &whole[..whole.len() / 2]).unwrap();
    fs::remove_file(a.folder.join(format!("attachments/{}.1.pc", lease.id))).unwrap();
    fs::remove_file(a.folder.with_extension("seen").join(format!("attachments/{}.1.pc", lease.id))).unwrap();
    let report = a.sync();
    assert!(report.waiting.is_empty() && !report.sent, "{report:?}");
    assert_eq!(fs::read(&chunk).unwrap(), whole);
}

#[test]
fn an_older_state_pushed_over_the_repository_is_put_right() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, mut b, id) = pair(tmp.path(), |a| a.add("Old", 0));
    let old = git(&a.folder, &["rev-parse", "HEAD"]);
    a.rename(&id, "New", 10);
    a.add("Later", 11);
    a.sync();
    b.sync();
    git(&a.folder, &["push", "-q", "--force", "origin", &format!("{}:main", old.trim())]);
    assert!(b.sync().sent);
    a.sync();
    assert_eq!((a.titles(), b.titles()), (vec!["Later".to_owned(), "New".into()], a.titles()));
}

#[test]
fn another_vault_or_a_file_that_does_not_open_stops_the_sync() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut b, id) = pair(tmp.path(), |a| a.add("Mine", 0));
    let url = tmp.path().join("origin.git").to_string_lossy().into_owned();

    let mut other = create(&tmp.path().join("other"));
    other.add("Theirs", 0);
    let refused = connect(&mut other, &url).unwrap_err();
    assert!(refused.to_string().contains("another vault"), "{refused}");
    assert_eq!(other.titles(), ["Theirs"]);

    // Someone with write access commits a file the vault cannot open.
    let junk = Id::random();
    fs::write(a.folder.join(format!("items/{junk}.pc")), "{}").unwrap();
    git(&a.folder, &["add", "-f", "items"]);
    git(&a.folder, &["commit", "-qm", "x"]);
    git(&a.folder, &["push", "-q", "origin", "HEAD:main"]);
    b.rename(&id, "Mine, edited", 10);
    let refused = b.try_sync(&Access::default()).unwrap_err();
    assert!(refused.to_string().contains("does not open"), "{refused}");
    assert!(!b.item_file(&junk).exists());
    assert_eq!(b.titles(), ["Mine, edited"]);

    // A file cut short here is not sent over the good one.
    let whole = fs::read(a.item_file(&id)).unwrap();
    fs::write(a.item_file(&id), &whole[..20]).unwrap();
    let mut reopened = open(&a.folder);
    assert!(reopened.session.unreadable().contains(&id));
    let refused = reopened.try_sync(&Access::default()).unwrap_err();
    assert!(refused.to_string().contains("does not open"), "{refused}");

    assert!(sync::clone(&origin_of_nothing(tmp.path()), &tmp.path().join("none"), false).is_err());
    assert!(!tmp.path().join("none").exists());
}

/// A repository without a vault in it.
fn origin_of_nothing(root: &Path) -> String {
    let path = root.join("empty.git");
    fs::create_dir(&path).unwrap();
    git(&path, &["init", "-q", "--bare", "-b", "main"]);
    path.to_str().unwrap().to_owned()
}

#[test]
fn a_repository_that_is_not_as_expected_loses_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    // A bare repository whose HEAD names a branch nothing is pushed to, with a README in it already.
    let url = tmp.path().join("origin.git").to_string_lossy().into_owned();
    fs::create_dir(&url).unwrap();
    git(Path::new(&url), &["init", "-q", "--bare", "-b", "unused"]);
    let seed = tmp.path().join("seed");
    git(tmp.path(), &["clone", "-q", &url, "seed"]);
    fs::write(seed.join("README.md"), "Our vault").unwrap();
    git(&seed, &["add", "README.md"]);
    git(&seed, &["commit", "-qm", "Read me"]);
    git(&seed, &["push", "-q", "origin", "HEAD:main"]);

    let mut a = create(&tmp.path().join("a"));
    let id = a.add("Bank", 0);
    assert!(connect(&mut a, &url).unwrap().sent);
    assert_eq!(fs::read_to_string(a.folder.join("README.md")).unwrap(), "Our vault");
    let b = clone(&url, &tmp.path().join("b"));
    assert_eq!(b.titles(), ["Bank"]);

    // The record's file and vault.json are deleted in the repository: a device that has them puts them back.
    git(&b.folder, &["rm", "-q", "vault.json", &format!("items/{id}.pc")]);
    git(&b.folder, &["commit", "-qm", "Delete"]);
    git(&b.folder, &["push", "-q", "origin", "HEAD:main"]);
    assert!(a.sync().sent);
    assert_eq!(a.titles(), ["Bank"]);
    assert_eq!(clone(&url, &tmp.path().join("c")).titles(), ["Bank"]);
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn conflict_copies_are_merged_and_bring_nothing_back() {
    let tmp = tempfile::tempdir().unwrap();
    let mut a = create(&tmp.path().join("a"));
    let ids: Vec<Id> = (0..5).map(|i| a.add(&format!("Record {i}"), i)).collect();
    let gone = a.add("Deleted", 5);
    let back = a.add("Deleted elsewhere", 6);
    copy_folder(&a.folder, &tmp.path().join("b"));
    let mut b = open(&tmp.path().join("b"));

    for (i, id) in ids.iter().enumerate() {
        a.rename(id, &format!("{i} of A"), 20);
        b.rename(id, &format!("{i} of B"), 30);
    }
    // The copy of one is an edit made before the record was deleted here; of the other, the deletion.
    b.rename(&gone, "Edited before the deletion", 40);
    a.rename(&back, "Edited before it was deleted elsewhere", 40);
    a.delete(&gone, 50);
    b.delete(&back, 50);

    let names = [
        "items/{} 2.pc",
        "items/{} (Spencer's conflicted copy 2026-12-28).pc",
        "items/{} (1).pc",
        "items/{}.sync-conflict-20261228-101010-ABCDEFG.pc",
        "items 2/{}.pc",
    ];
    let copies: Vec<PathBuf> = ids
        .iter()
        .zip(names)
        .chain([(&gone, "items/{} 2.pc"), (&back, "items/{} 2.pc")])
        .map(|(id, name)| {
            let copy = a.folder.join(name.replace("{}", id.as_str()));
            fs::create_dir_all(copy.parent().unwrap()).unwrap();
            fs::copy(b.item_file(id), &copy).unwrap();
            copy
        })
        .collect();

    let report = a.settle();
    assert_eq!((report.copies, report.changed, report.conflicts.len()), (7, 6, 7), "{report:?}");
    assert!(copies.iter().all(|copy| !copy.exists()));
    assert_eq!(a.titles(), ["0 of B", "1 of B", "2 of B", "3 of B", "4 of B"]);
    for (i, id) in ids.iter().enumerate() {
        assert!(a.session.get(id).unwrap().history.iter().any(|r| r.title == format!("{i} of A")));
    }
    assert_eq!(open(&a.folder).titles(), a.titles());
    assert_eq!(a.settle(), Report::default());
}

#[test]
fn files_still_arriving_are_left_until_they_are_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let mut a = create(&tmp.path().join("a"));
    let (id, scan) = a.attach("Passport", &vec![9; 1000], 0);
    copy_folder(&a.folder, &tmp.path().join("b"));
    let mut b = open(&tmp.path().join("b"));
    b.rename(&id, "Passport of B", 10);

    let copy = a.folder.join(format!("items/{id} 2.pc"));
    let whole = fs::read(b.item_file(&id)).unwrap();
    fs::write(&copy, &whole[..whole.len() / 2]).unwrap();
    fs::write(a.folder.join(format!("items/.{}.pc.icloud", Id::random())), "").unwrap();
    // The chunk is cut, and the whole one is the conflict copy.
    let chunk = fs::read(a.chunk(&scan)).unwrap();
    let chunk_copy = a.folder.join(format!("attachments/{}.0 2.pc", scan.id));
    fs::write(a.chunk(&scan), &chunk[..10]).unwrap();
    fs::remove_file(a.folder.with_extension("seen").join(format!("attachments/{}.0.pc", scan.id))).unwrap();

    let report = a.settle();
    assert_eq!((report.copies, report.changed), (0, 0), "{report:?}");
    assert_eq!(report.waiting.len(), 2, "{report:?}");
    assert!(copy.exists());
    let mut checked = report.clone();
    checked.check_attachments(&a.session);
    assert!(checked.waiting.iter().any(|line| line.contains("scan.pdf")), "{checked:?}");

    fs::write(&copy, &whole).unwrap();
    fs::write(&chunk_copy, &chunk).unwrap();
    let report = a.settle();
    assert_eq!((report.copies, report.changed), (2, 1), "{report:?}");
    assert!(!copy.exists() && !chunk_copy.exists());
    assert_eq!(a.titles(), ["Passport of B"]);
    assert_eq!(a.session.read_attachment(&scan).unwrap().len(), 1000);
}

/// A vault whose keys come from [`MASTER`], so that its `vault.json` can be checked.
fn create_with_master(folder: &Path) -> Device {
    let store = store(folder);
    let mut session = Session::create(MASTER, None, &setup()).unwrap();
    store.create(&mut session).unwrap();
    Device { folder: folder.to_owned(), store, session }
}

fn open_with_master(folder: &Path) -> Device {
    let store = store(folder);
    let header = store.header().unwrap().unwrap();
    let session = store.open(Keys::derive(MASTER, None, &header.setup()).unwrap()).unwrap();
    Device { folder: folder.to_owned(), store, session }
}

#[test]
fn a_changed_vault_json_is_taken_only_with_the_master_password() {
    let tmp = tempfile::tempdir().unwrap();
    let url = origin(tmp.path());
    let mut a = create_with_master(&tmp.path().join("a"));
    connect(&mut a, &url).unwrap();
    sync::clone(&url, &tmp.path().join("b"), false).unwrap();
    let mut b = open_with_master(&tmp.path().join("b"));
    copy_folder(&a.folder, &tmp.path().join("c"));
    let mut c = open_with_master(&tmp.path().join("c"));

    a.store.rekey(&mut a.session, MASTER, None, Memory::Mib64).unwrap();
    a.sync();
    let new = fs::read_to_string(a.folder.join("vault.json")).unwrap();
    let old = fs::read_to_string(b.folder.join("vault.json")).unwrap();
    let master = Access { master: Some((MASTER, None)), prompt: false };

    // Through git.
    assert_eq!(b.try_sync(&Access::default()).unwrap_err(), Error::NeedsMaster);
    assert_eq!(fs::read_to_string(b.folder.join("vault.json")).unwrap(), old);
    assert!(b.try_sync(&master).unwrap().rekeyed);
    assert_eq!(fs::read_to_string(b.folder.join("vault.json")).unwrap(), new);
    open_with_master(&b.folder);

    // As a conflict copy.
    let copy = c.folder.join("vault 2.json");
    fs::write(&copy, &new).unwrap();
    let asked = sync::settle(&c.store, &mut c.session, &c.folder, &Access::default());
    assert_eq!(asked.unwrap_err(), Error::NeedsMaster);
    let report = sync::settle(&c.store, &mut c.session, &c.folder, &master).unwrap();
    assert!(report.rekeyed && !copy.exists(), "{report:?}");
    assert_eq!(fs::read_to_string(c.folder.join("vault.json")).unwrap(), new);

    // Renamed away altogether.
    fs::rename(c.folder.join("vault.json"), &copy).unwrap();
    assert!(sync::missing_header(&c.folder).is_some());
    assert!(sync::repair_header(&c.folder, "wrong", None).is_err());
    assert!(sync::repair_header(&c.folder, MASTER, None).unwrap());
    open_with_master(&c.folder);
}

/// Someone who can write to the repository cannot reach vault files through a name git reads as a pattern,
/// or one a case-blind disk takes for a vault file.
#[test]
fn files_added_to_the_repository_cannot_replace_the_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, b, id) = pair(tmp.path(), |a| a.add("Bank", 0));
    a.sync();
    let header = std::fs::read(a.folder.join("vault.json")).unwrap();
    let item = std::fs::read(a.item_file(&id)).unwrap();

    // Windows has no file named `*`; `[v]ault.json` is read by git as a pattern for `vault.json` there too.
    let pattern = if cfg!(windows) { "[v]ault.json" } else { "*" };
    let literal = format!(":(literal){pattern}");
    std::fs::write(b.folder.join(pattern), "evil").unwrap();
    std::fs::write(b.folder.join("Vault.JSON.bak"), "note").unwrap();
    git(&b.folder, &["add", "-f", "--", &literal, "Vault.JSON.bak"]);
    git(&b.folder, &["commit", "-q", "-m", "plant"]);
    git(&b.folder, &["push", "-q", "origin", "HEAD"]);
    a.sync();
    assert_eq!(std::fs::read(a.folder.join("vault.json")).unwrap(), header);
    assert_eq!(std::fs::read(a.item_file(&id)).unwrap(), item);

    git(&b.folder, &["rm", "-q", "--", &literal]);
    git(&b.folder, &["commit", "-q", "-m", "unplant"]);
    git(&b.folder, &["push", "-q", "origin", "HEAD"]);
    a.sync();
    assert_eq!(std::fs::read(a.folder.join("vault.json")).unwrap(), header);
    assert_eq!(std::fs::read(a.item_file(&id)).unwrap(), item);
    assert_eq!(a.titles(), ["Bank"]);
}
