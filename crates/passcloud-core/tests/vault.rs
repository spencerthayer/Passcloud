use std::{fs, path::Path};

use passcloud_core::{
    ColorMode, ColorTheme, Credentials, Error, FieldValue, Folder, Header, Id, Item, Keys, Memory, ProfileFile,
    RecoverySecret, Secret, SecurityMode, Session, Settings, SiteConfig, SiteRecipe, Source, VaultStore,
};

const NOW: u64 = 1_766_500_000_000;
const MASTER: &str = "correct horse battery staple";

/// One profile for every test that does not care how the keys were made.
fn setup() -> ProfileFile {
    let mut value: serde_json::Value =
        serde_json::from_str(&ProfileFile::new(SecurityMode::Standard, Memory::Mib64).to_json()).unwrap();
    value["profile"]["profileId"] = "a".repeat(26).into();
    value["profile"]["argon2"]["salt"] = "AAAAAAAAAAAAAAAAAAAAAA==".into();
    value["vaultKdf"]["salt"] = "AQEBAQEBAQEBAQEBAQEBAQ==".into();
    ProfileFile::parse(&value.to_string()).unwrap()
}

/// Given keys, so these tests run no Argon2id.
fn keys(byte: u8) -> Keys {
    Keys::from_bytes(setup().profile.profile_id, [byte; 64], [byte; 32])
}

fn new_vault(dir: &VaultStore, byte: u8) -> Session {
    let mut session = Session::create_with(keys(byte), &setup()).unwrap();
    dir.create(&mut session).unwrap();
    session
}

fn github(session: &Session) -> Item {
    Item::derived(session.recipe(SiteConfig::new("github.com", "spencer")))
}

fn wifi() -> Item {
    Item::kept("Wi-Fi", "", Secret::new("hunter2"))
}

fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = [dir.to_owned(), dir.join("items")]
        .iter()
        .flat_map(|d| fs::read_dir(d).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| (path.display().to_string(), fs::read(path).unwrap()))
        .collect();
    files.sort();
    files
}

fn titles(session: &Session) -> Vec<&str> {
    session.items().iter().map(|item| item.title.as_str()).collect()
}

fn item_path(dir: &VaultStore, id: &Id) -> std::path::PathBuf {
    Path::new(&dir.location()).join(format!("items/{id}.pc"))
}

#[test]
fn opening_writes_nothing_and_creating_never_replaces() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path().join("vault"));
    assert_eq!(dir.open(keys(7)).err(), Some(Error::NoVault));
    assert!(!Path::new(&dir.location()).exists());

    let mut session = new_vault(&dir, 7);
    let item = github(&session);
    dir.save(&mut session, item, NOW).unwrap();
    dir.save(&mut session, wifi(), NOW).unwrap();
    let again = dir.open(keys(7)).unwrap();
    assert_eq!(again.items(), session.items());
    assert_eq!(titles(&again), ["github.com", "Wi-Fi"]);
    for (name, bytes) in contents(Path::new(&dir.location())) {
        let text = format!("{name}{}", String::from_utf8_lossy(&bytes));
        assert!(!text.contains("github") && !text.contains("Wi-Fi") && !text.contains("hunter2"));
    }

    let before = contents(Path::new(&dir.location()));
    let mut other = Session::create_with(keys(8), &setup()).unwrap();
    assert_eq!(dir.create(&mut other), Err(Error::VaultExists));
    assert_eq!(contents(Path::new(&dir.location())), before);
}

/// A sync tool that loses `vault.json` must not lead to a second vault over the first one's accounts.
#[test]
fn accounts_without_their_header_are_not_built_over() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let item = github(&session);
    dir.save(&mut session, item, NOW).unwrap();
    let header = fs::read(tmp.path().join("vault.json")).unwrap();
    fs::remove_file(tmp.path().join("vault.json")).unwrap();

    assert_eq!(dir.create(&mut Session::create_with(keys(7), &setup()).unwrap()), Err(Error::OrphanedItems));
    assert_eq!(dir.save(&mut session, wifi(), NOW), Err(Error::Replaced));
    assert_eq!(dir.reload(&mut session), Err(Error::Replaced));
    fs::write(tmp.path().join("vault.json"), header).unwrap();
    assert_eq!(titles(&dir.open(keys(7)).unwrap()), ["github.com"]);
}

#[test]
fn an_interrupted_restore_can_be_finished() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one, two) = (VaultStore::folder(one.path()), VaultStore::folder(Path::new(&two.path())));
    let mut session = new_vault(&one, 7);
    let item = github(&session);
    one.save(&mut session, item, NOW).unwrap();
    one.save(&mut session, wifi(), NOW).unwrap();
    let backup = session.export();

    let mut restored = Session::restore(Source::parse(&backup).unwrap(), keys(7)).unwrap();
    // Cut off after one account file, before the header, and with a temporary file left over.
    fs::create_dir_all(Path::new(&two.location()).join("items")).unwrap();
    let first = &restored.files()[0];
    fs::write(Path::new(&two.location()).join(&first.path), &first.text).unwrap();
    fs::write(Path::new(&two.location()).join("items/junk.tmp-x"), "half a file").unwrap();
    assert!(!two.exists());
    two.create(&mut restored).unwrap();
    assert_eq!(two.open(keys(7)).unwrap().items(), session.items());
}

#[test]
fn another_master_password_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let session = new_vault(&dir, 7);
    let mut session = session;
    let item = github(&session);
    dir.save(&mut session, item, NOW).unwrap();
    let before = contents(tmp.path());
    assert_eq!(dir.open(keys(8)).err(), Some(Error::WrongMaster));
    assert_eq!(contents(tmp.path()), before);
}

/// The header is lost and an older backup is restored over the folder: nothing newer may be lost.
#[test]
fn restoring_over_a_lost_header_keeps_newer_accounts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let item = wifi();
    dir.save(&mut session, item.clone(), NOW).unwrap();
    let backup = session.export();
    let mut changed = session.get(&item.id).unwrap().clone();
    changed.title = "New router".into();
    dir.save(&mut session, changed, NOW + 1).unwrap();
    fs::remove_file(tmp.path().join("vault.json")).unwrap();

    let mut restored = Session::restore(Source::parse(&backup).unwrap(), keys(7)).unwrap();
    dir.create(&mut restored).unwrap();
    let again = dir.open(keys(7)).unwrap();
    assert_eq!(titles(&again), ["New router"]);
    assert_eq!(again.items()[0].history[0].title, "Wi-Fi");
}

#[cfg(unix)]
#[test]
fn what_could_not_be_written_is_not_kept_in_memory() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let item = wifi();
    dir.save(&mut session, item.clone(), NOW).unwrap();
    let mut other = new_vault(&VaultStore::folder(tmp.path().join("other")), 7);
    let alarm = Item::kept("Alarm", "", Secret::new("1"));
    other.put(alarm, NOW).unwrap();
    // Same profile and vault key settings, so the backup can be imported here.
    let backup = other.export();
    let before = session.items().into_iter().cloned().collect::<Vec<_>>();

    let items = tmp.path().join("items");
    fs::set_permissions(&items, fs::Permissions::from_mode(0o500)).unwrap();
    let mut changed = session.get(&item.id).unwrap().clone();
    changed.title = "Changed".into();
    assert!(matches!(dir.save(&mut session, changed, NOW + 1), Err(Error::Io(_))));
    assert!(matches!(dir.remove(&mut session, &item.id, NOW + 1), Err(Error::Io(_))));
    assert!(matches!(dir.import(&mut session, &backup, NOW + 1, None), Err(Error::Io(_))));
    assert_eq!(session.items().into_iter().cloned().collect::<Vec<_>>(), before);
    fs::set_permissions(&items, fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(dir.import(&mut session, &backup, NOW + 2, None).unwrap().added, 1);
    assert_eq!(dir.open(keys(7)).unwrap().items().len(), 2);
}

#[test]
fn import_never_writes_over_a_file_that_does_not_open() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let item = wifi();
    dir.save(&mut session, item.clone(), NOW).unwrap();
    let backup = session.export();
    let newer = fs::read_to_string(item_path(&dir, &item.id)).unwrap().replace("\"v\":4", "\"v\":5");
    fs::write(item_path(&dir, &item.id), &newer).unwrap();
    let mut session = dir.open(keys(7)).unwrap();
    assert_eq!(dir.import(&mut session, &backup, NOW + 1, None), Err(Error::DamagedItem(item.id.clone())));
    assert_eq!(fs::read_to_string(item_path(&dir, &item.id)).unwrap(), newer);
}

/// Two vaults of one profile with different master passwords: importing would change passwords.
#[test]
fn a_backup_of_another_master_password_is_refused() {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let mut resalted = setup.clone();
    resalted.vault_kdf = ProfileFile::new(SecurityMode::Standard, Memory::Mib64).vault_kdf;
    let mut mine = Session::create(MASTER, None, &setup).unwrap();
    // With the same vault key settings, and with others.
    for theirs in [&setup, &resalted] {
        let mut other = Session::create("another password", None, theirs).unwrap();
        let item = github(&other);
        other.put(item, NOW).unwrap();
        let credentials = Some(Credentials { master: "another password", secret: None });
        assert_eq!(mine.import(&other.export(), NOW, credentials).err(), Some(Error::OtherMaster));
        assert!(mine.items().is_empty());
    }
}

/// A sync tool can keep the time of a machine whose clock is ahead.
#[test]
fn a_header_from_the_future_does_not_hide_new_accounts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let header = fs::File::options().write(true).open(tmp.path().join("vault.json")).unwrap();
    header.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(3600)).unwrap();
    let before = dir.stamp();
    std::thread::sleep(std::time::Duration::from_millis(20));
    dir.save(&mut session, wifi(), NOW).unwrap();
    assert_ne!(dir.stamp(), before);
}

/// Open in one program while another replaces the vault: the first must not write into the second.
#[test]
fn a_replaced_vault_is_not_written_into() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut old = new_vault(&dir, 7);
    fs::remove_file(tmp.path().join("vault.json")).unwrap();
    new_vault(&dir, 7);
    let before = contents(tmp.path());
    assert_eq!(dir.save(&mut old, wifi(), NOW), Err(Error::Replaced));
    assert_eq!(contents(tmp.path()), before);
}

#[test]
fn two_programs_can_save_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    new_vault(&dir, 7);
    let (mut a, mut b) = (dir.open(keys(7)).unwrap(), dir.open(keys(7)).unwrap());
    let item = github(&a);
    dir.save(&mut a, item.clone(), NOW).unwrap();
    // B has not seen what A saved, so its older copy is refused rather than written over it.
    let mut stale = item.clone();
    stale.title = "Stale".into();
    assert_eq!(dir.save(&mut b, stale, NOW + 1), Err(Error::ChangedElsewhere));
    let mut edited = b.get(&item.id).unwrap().clone();
    edited.title = "From B".into();
    // B's clock is behind. Its edit still came later, so it wins.
    dir.save(&mut b, edited, NOW - 5000).unwrap();
    let merged = dir.open(keys(7)).unwrap();
    assert_eq!(titles(&merged), ["From B"]);
    assert_eq!(merged.items()[0].history[0].title, "github.com");

    std::thread::scope(|s| {
        for i in 0..8 {
            let dir = &dir;
            s.spawn(move || {
                let item = Item::kept(format!("k{i}"), "", Secret::new("x"));
                dir.save(&mut dir.open(keys(7)).unwrap(), item, NOW).unwrap();
            });
        }
    });
    assert_eq!(dir.open(keys(7)).unwrap().items().len(), 9);
}

#[test]
fn deleting_leaves_no_trace_of_what_it_was() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let item = wifi();
    let id = item.id.clone();
    dir.save(&mut session, item, NOW).unwrap();
    dir.remove(&mut session, &id, NOW).unwrap();
    assert!(session.items().is_empty() && dir.open(keys(7)).unwrap().items().is_empty());
    assert_eq!(dir.remove(&mut session, &id, NOW), Err(Error::NoSuchItem));
}

/// An old copy of an account put back on disk, as a sync conflict or an attacker would, loses to what an
/// open program knows. A program opened afterwards has nothing to compare it with and takes it.
#[test]
fn a_replayed_file_cannot_undo_a_deletion_that_is_known() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let item = wifi();
    let id = item.id.clone();
    dir.save(&mut session, item, NOW).unwrap();
    let old = fs::read(item_path(&dir, &id)).unwrap();
    dir.remove(&mut session, &id, NOW + 1).unwrap();

    fs::write(item_path(&dir, &id), &old).unwrap();
    dir.reload(&mut session).unwrap();
    assert!(session.items().is_empty());
    assert_eq!(dir.open(keys(7)).unwrap().items().len(), 1);
}

#[test]
fn damaged_and_swapped_files_are_reported_and_left_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut session = new_vault(&dir, 7);
    let (one, two, three) = (github(&session), wifi(), Item::kept("Alarm", "", Secret::new("1")));
    for item in [&one, &two, &three] {
        dir.save(&mut session, item.clone(), NOW).unwrap();
    }
    fs::write(item_path(&dir, &one.id), [0xff, 0xfe]).unwrap();
    // Each is a genuine file of this vault, under the other's name.
    let (two_path, three_path) = (item_path(&dir, &two.id), item_path(&dir, &three.id));
    let (two_text, three_text) = (fs::read(&two_path).unwrap(), fs::read(&three_path).unwrap());
    fs::write(&two_path, &three_text).unwrap();
    fs::write(&three_path, &two_text).unwrap();

    let mut session = dir.open(keys(7)).unwrap();
    assert!(session.items().is_empty());
    assert_eq!(session.unreadable().len(), 3);
    assert_eq!(dir.save(&mut session, one.clone(), NOW), Err(Error::DamagedItem(one.id.clone())));
    assert_eq!(fs::read(item_path(&dir, &one.id)).unwrap(), [0xff, 0xfe]);

    fs::write(item_path(&dir, &two.id), " ".repeat(17 * 1024 * 1024)).unwrap();
    assert!(dir.open(keys(7)).unwrap().unreadable().contains(&two.id));
}

/// A file from another vault of the same owner and master password still does not open here.
#[test]
fn a_file_from_another_vault_does_not_open() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one, two) = (VaultStore::folder(one.path()), VaultStore::folder(two.path()));
    let mut a = new_vault(&one, 7);
    new_vault(&two, 7);
    let item = wifi();
    one.save(&mut a, item.clone(), NOW).unwrap();
    fs::copy(item_path(&one, &item.id), item_path(&two, &item.id)).unwrap();
    assert_eq!(two.open(keys(7)).unwrap().unreadable(), [item.id]);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_a_vault() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path().join("vault"));
    let mut session = new_vault(&dir, 7);
    let item = github(&session);
    dir.save(&mut session, item, NOW).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(Path::new(&dir.location())), mode(&Path::new(&dir.location()).join("items"))), (0o700, 0o700));
    for (path, _) in contents(Path::new(&dir.location())) {
        assert_eq!(mode(Path::new(&path)), 0o600, "{path}");
    }
}

#[test]
fn an_archive_restores_everything() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one, two) = (VaultStore::folder(one.path()), VaultStore::folder(two.path()));
    let mut a = new_vault(&one, 7);
    let item = github(&a);
    one.save(&mut a, item.clone(), NOW).unwrap();
    one.save(&mut a, wifi(), NOW).unwrap();
    let backup = a.export();
    assert!(!backup.contains("github"));

    let mut b = Session::restore(Source::parse(&backup).unwrap(), keys(7)).unwrap();
    two.create(&mut b).unwrap();
    assert_eq!(two.open(keys(7)).unwrap().items(), a.items());

    // An older backup does not undo a newer edit, but it does bring back a deleted item.
    let mut newer = b.get(&item.id).unwrap().clone();
    newer.title = "Newer".into();
    two.save(&mut b, newer, NOW + 1).unwrap();
    let wifi = b.find("wi-fi", None)[0].id.clone();
    two.remove(&mut b, &wifi, NOW + 1).unwrap();
    let report = two.import(&mut b, &backup, NOW + 2, None).unwrap();
    assert_eq!((report.added, report.updated, report.unchanged), (1, 0, 1));
    assert_eq!(titles(&b), ["Newer", "Wi-Fi"]);
    let kept = b.find("Wi-Fi", None)[0].password().unwrap();
    assert!(matches!(kept, FieldValue::Stored { value } if value.as_str() == Some("hunter2")));

    assert_eq!(Session::restore(Source::parse(&backup).unwrap(), keys(8)).err(), Some(Error::WrongMaster));
    assert_eq!(b.import("[]", NOW, None).err(), Some(Error::NotABackup));
    assert_eq!(b.import("hello", NOW, None).err(), Some(Error::NotABackup));
    let v3 = r#"{"format":"passcloud-vault","version":3,"iv":"","data":""}"#;
    assert_eq!(b.import(v3, NOW, None).err(), Some(Error::V3Backup));
    assert_eq!(
        b.import(&backup.replacen("\"version\":4", "\"version\":9", 1), NOW, None).err(),
        Some(Error::UnsupportedVersion)
    );
    let damaged = backup.replacen("\"ct\":\"", "\"ct\":\"AAAA", 1);
    assert!(b.import(&damaged, NOW, None).is_err());
}

/// Real keys from here on.
fn derive(master: &str, secret: Option<&RecoverySecret>, setup: &ProfileFile) -> Keys {
    Keys::derive(master, secret, setup).unwrap()
}

fn password(session: &Session) -> String {
    let item = session.find("github.com", None)[0];
    item.password().unwrap().resolve(session.root(), 2026).unwrap().to_string()
}

#[test]
fn the_same_master_password_with_another_profile_makes_other_passwords() {
    let make = |setup: &ProfileFile| {
        let session = Session::create(MASTER, None, setup).unwrap();
        session.recipe(SiteConfig::new("github.com", "spencer")).resolve(session.root(), 2026).unwrap().to_string()
    };
    let mine = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let yours = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    assert_eq!(make(&mine), make(&ProfileFile::parse(&mine.to_json()).unwrap()));
    assert_ne!(make(&mine), make(&yours));
    // The vault key's salt plays no part in passwords.
    let mut resalted = mine.clone();
    resalted.vault_kdf = yours.vault_kdf;
    assert_eq!(make(&mine), make(&resalted));
}

#[test]
fn high_security_cannot_be_opened_without_its_secret() {
    let setup = ProfileFile::new(SecurityMode::HighSecurity, Memory::Mib64);
    let secret = RecoverySecret::generate();
    let mut session = Session::create(MASTER, Some(&secret), &setup).unwrap();
    let item = github(&session);
    session.put(item, NOW).unwrap();
    let header = session.header().clone();

    assert_eq!(Keys::derive(MASTER, None, &setup).err(), Some(Error::NeedsRecoverySecret));
    let wrong = derive(MASTER, Some(&RecoverySecret::generate()), &setup);
    assert_eq!(Session::unlock(header.clone(), wrong).err(), Some(Error::WrongMaster));
    let right = derive(MASTER, Some(&secret), &setup);
    assert!(Session::unlock(header.clone(), right).is_ok());

    // Calling it a standard vault does not let the password alone in.
    let downgraded = session.header_file().text.replace("highSecurity", "standard");
    assert_eq!(Header::parse(&downgraded), Err(Error::DamagedHeader));
    let mut standard: serde_json::Value = serde_json::from_str(&setup.to_json()).unwrap();
    standard["profile"]["securityMode"] = "standard".into();
    let standard = ProfileFile::parse(&standard.to_string()).unwrap();
    let password_only = derive(MASTER, None, &standard);
    assert!(Session::unlock(header, password_only).is_err());
    assert_eq!(Keys::derive(MASTER, Some(&secret), &standard).err(), Some(Error::UnexpectedRecoverySecret));

    // Nothing exported holds the secret.
    let (backup, profile) = (session.export(), session.header().setup().to_json());
    let typed = secret.reveal();
    for text in [backup, profile] {
        assert!(!text.contains(typed.as_str()) && !text.contains(&typed[4..].replace('-', "").to_lowercase()));
    }
}

#[test]
fn a_new_vault_key_changes_no_password() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let mut session = Session::create(MASTER, None, &setup).unwrap();
    dir.create(&mut session).unwrap();
    let item = github(&session);
    dir.save(&mut session, item, NOW).unwrap();
    let (before, old_header) = (password(&session), session.header().clone());
    let old_backup = session.export();
    let mut other = dir.open(derive(MASTER, None, &setup)).unwrap();

    assert_eq!(dir.rekey(&mut session, "wrong", None, Memory::Mib128), Err(Error::WrongMaster));
    assert_eq!(dir.header().unwrap().unwrap(), old_header);
    dir.rekey(&mut session, MASTER, None, Memory::Mib128).unwrap();

    let header = dir.header().unwrap().unwrap();
    assert_eq!((header.vault_id.clone(), &header.profile), (old_header.vault_id.clone(), &old_header.profile));
    assert_ne!(header.kdf, old_header.kdf);
    assert_eq!(password(&dir.open(derive(MASTER, None, &header.setup())).unwrap()), before);
    assert_eq!(dir.open(derive(MASTER, None, &setup)).err(), Some(Error::WrongMaster));
    assert_eq!(dir.save(&mut other, wifi(), NOW), Err(Error::Replaced));
    dir.save(&mut session, wifi(), NOW).unwrap();

    // A backup made before needs the password, because its vault key settings differ.
    assert_eq!(dir.import(&mut session, &old_backup, NOW, None).err(), Some(Error::NeedsPassword));
    let wrong = Some(Credentials { master: "wrong", secret: None });
    assert_eq!(dir.import(&mut session, &old_backup, NOW, wrong).err(), Some(Error::WrongMaster));
    let right = Some(Credentials { master: MASTER, secret: None });
    assert_eq!(dir.import(&mut session, &old_backup, NOW, right).unwrap().unchanged, 1);
}

#[test]
fn devices_set_up_from_one_profile_trade_backups() {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let source = || Source::parse(&setup.to_json()).unwrap();
    let mut mac = Session::restore(source(), derive(MASTER, None, &setup)).unwrap();
    let mut phone = Session::restore(source(), derive(MASTER, None, &setup)).unwrap();
    assert_ne!(mac.header().vault_id, phone.header().vault_id);
    let item = github(&mac);
    mac.put(item, NOW).unwrap();
    // Same vault key settings, so no password is asked for again.
    assert_eq!(phone.import(&mac.export(), NOW, None).unwrap().0.added, 1);
    assert_eq!(password(&phone), password(&mac));

    // Another profile's accounts would silently give other passwords, so they are refused.
    let other = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let mut stranger = Session::create(MASTER, None, &other).unwrap();
    let credentials = Some(Credentials { master: MASTER, secret: None });
    assert_eq!(stranger.import(&mac.export(), NOW, credentials).err(), Some(Error::OtherProfile));
    assert!(stranger.items().is_empty());
}

#[test]
fn an_empty_master_password_has_no_key() {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    assert_eq!(Keys::derive("", None, &setup).err(), Some(Error::EmptyMaster));
    assert_eq!(format!("{:?}", keys(7).root()), "RootKey([hidden])");
    let recipe = SiteRecipe::new(Id::random(), SiteConfig::new("x.com", ""));
    assert!(recipe.resolve(keys(7).root(), 2026).is_err());
}

/// A folder and a device-local mirror of it.
fn mirrored(tmp: &Path) -> VaultStore {
    VaultStore::folder(tmp.join("vault")).mirrored(Folder(tmp.join("seen")))
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to.join("items")).unwrap();
    for (path, bytes) in contents(from) {
        let name = Path::new(&path).strip_prefix(from).unwrap();
        fs::write(to.join(name), bytes).unwrap();
    }
}

/// A sync tool puts yesterday's folder back: nothing saved or deleted since is lost.
#[test]
fn an_older_copy_of_the_folder_is_healed_from_the_mirror() {
    let tmp = tempfile::tempdir().unwrap();
    let store = mirrored(tmp.path());
    let mut session = new_vault(&store, 7);
    let (site, other) = (github(&session), wifi());
    store.save(&mut session, site.clone(), NOW).unwrap();
    store.save(&mut session, other.clone(), NOW).unwrap();
    let vault = tmp.path().join("vault");
    copy_folder(&vault, &tmp.path().join("yesterday"));

    let mut changed = session.get(&site.id).unwrap().clone();
    changed.title = "Changed today".into();
    store.save(&mut session, changed, NOW + 10).unwrap();
    store.remove(&mut session, &other.id, NOW + 11).unwrap();
    let added = Item::kept("Added today", "", Secret::new("1"));
    store.save(&mut session, added.clone(), NOW + 12).unwrap();

    fs::remove_dir_all(&vault).unwrap();
    copy_folder(&tmp.path().join("yesterday"), &vault);
    let mut again = store.open(keys(7)).unwrap();
    assert_eq!(titles(&again), ["Added today", "Changed today"]);
    assert_eq!(again.get(&site.id).unwrap().history[0].title, "github.com");
    assert!(again.take_restored() > 0);
    // Written back, so a program without the mirror sees it too, and nothing is reported a second time.
    assert_eq!(titles(&VaultStore::folder(&vault).open(keys(7)).unwrap()), ["Added today", "Changed today"]);
    assert_eq!(store.open(keys(7)).unwrap().take_restored(), 0);
}

#[test]
fn an_older_copy_arriving_while_open_is_healed_too() {
    let tmp = tempfile::tempdir().unwrap();
    let store = mirrored(tmp.path());
    let mut session = new_vault(&store, 7);
    let item = wifi();
    store.save(&mut session, item.clone(), NOW).unwrap();
    let path = tmp.path().join(format!("vault/items/{}.pc", item.id));
    let old = fs::read(&path).unwrap();
    let mut changed = session.get(&item.id).unwrap().clone();
    changed.title = "New router".into();
    store.save(&mut session, changed, NOW + 1).unwrap();
    let new = fs::read(&path).unwrap();
    fs::write(&path, old).unwrap();
    store.reload(&mut session).unwrap();
    assert_eq!(session.take_restored(), 1);
    assert_eq!(titles(&session), ["New router"]);
    assert_eq!(fs::read(&path).unwrap().len(), new.len());
    assert_eq!(titles(&VaultStore::folder(tmp.path().join("vault")).open(keys(7)).unwrap()), ["New router"]);
}

#[test]
fn a_vault_that_went_missing_comes_back_from_the_mirror() {
    let tmp = tempfile::tempdir().unwrap();
    let store = mirrored(tmp.path());
    let mut session = new_vault(&store, 7);
    store.save(&mut session, wifi(), NOW).unwrap();
    assert!(!store.remembered());
    fs::remove_dir_all(tmp.path().join("vault")).unwrap();
    assert!(store.remembered() && !store.exists());
    assert_eq!(store.recover(keys(8)).err(), Some(Error::WrongMaster));
    assert_eq!(titles(&store.recover(keys(7)).unwrap()), ["Wi-Fi"]);
    assert!(store.exists() && !store.remembered());

    store.discard().unwrap();
    assert!(!store.exists() && !store.remembered());
}

/// A new vault where another was is not mixed with the old one.
#[test]
fn a_mirror_of_another_vault_is_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let store = mirrored(tmp.path());
    let mut first = new_vault(&store, 7);
    store.save(&mut first, wifi(), NOW).unwrap();
    fs::remove_dir_all(tmp.path().join("vault")).unwrap();
    let second = new_vault(&store, 8);
    assert!(store.open(keys(8)).unwrap().items().is_empty());
    assert_eq!(store.remembered_header().unwrap().vault_id, second.header().vault_id);
}

#[test]
fn an_older_vault_json_is_replaced_by_the_newer_one() {
    let tmp = tempfile::tempdir().unwrap();
    let store = mirrored(tmp.path());
    let mut session = Session::create(MASTER, None, &setup()).unwrap();
    store.create(&mut session).unwrap();
    let path = tmp.path().join("vault/vault.json");
    let old = fs::read_to_string(&path).unwrap();
    store.rekey(&mut session, MASTER, None, Memory::Mib128).unwrap();
    fs::write(&path, &old).unwrap();
    // Unlocking asks for the newest header, so the keys are made with its settings.
    let header = store.header().unwrap().unwrap();
    assert_eq!((header.revision, header.kdf.memory().unwrap()), (2, Memory::Mib128));
    let again = store.open(Keys::derive(MASTER, None, &header.setup()).unwrap()).unwrap();
    assert_eq!(again.header(), session.header());
    assert_eq!(Header::parse(&fs::read_to_string(&path).unwrap()).unwrap(), *session.header());
}

#[test]
fn settings_travel_with_the_vault_and_never_change_a_saved_password() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path().join("one"));
    let mut session = new_vault(&dir, 7);
    let saved = Item::derived(session.recipe(SiteConfig::new("www.Example.com", "Spencer")));
    dir.save(&mut session, saved.clone(), NOW).unwrap();
    let password = |session: &Session, config: SiteConfig| {
        session.recipe(config).resolve(session.root(), 2026).unwrap().to_string()
    };
    let config = || SiteConfig::new("www.Example.com", "Spencer");
    let loose = password(&session, config());
    assert_eq!(loose, password(&session, SiteConfig::new("example.com", "spencer")));

    let turn_off = |s: &mut Settings| (s.login_ignores_case, s.ignore_www) = (false, false);
    dir.save_settings(&mut session, turn_off, NOW + 1).unwrap();
    let settings = session.settings();
    assert_ne!(password(&session, config()), loose);
    assert_ne!(password(&session, config()), password(&session, SiteConfig::new("www.example.com", "spencer")));
    // The saved account keeps the rule it was saved with, and is not counted twice.
    let kept = session.get(&saved.id).unwrap();
    assert_eq!(*kept.password().unwrap().resolve(session.root(), 2026).unwrap(), loose);
    assert_eq!(session.items().len(), 1);
    assert_eq!(dir.open(keys(7)).unwrap().settings(), settings);

    // A backup and a profile file both carry them; a backup's beat a profile file's older copy.
    let backup = session.export();
    let restored = Session::restore(Source::parse(&backup).unwrap(), keys(7)).unwrap();
    assert_eq!((restored.settings(), restored.items().len()), (settings.clone(), 1));
    let profile = session.profile_file().to_json();
    let mut from_profile = Session::restore(Source::parse(&profile).unwrap(), keys(7)).unwrap();
    assert_eq!(from_profile.settings(), settings);
    assert_eq!(from_profile.recipe(config()).config, session.recipe(config()).config);
    let two = VaultStore::folder(tmp.path().join("two"));
    two.create(&mut from_profile).unwrap();
    dir.save_settings(&mut session, |s| s.ignore_www = true, NOW + 2).unwrap();
    // The profile carried the vault key settings too, so the backup opens without the password again.
    assert_eq!(two.import(&mut from_profile, &session.export(), NOW + 3, None).unwrap().added, 1);
    assert_eq!(two.open(keys(7)).unwrap().settings(), session.settings());
}

/// Two programs, or two devices, each change something: both changes hold, in either order.
#[test]
fn settings_changes_made_apart_both_hold() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut one = new_vault(&dir, 7);
    let mut two = dir.open(keys(7)).unwrap();
    dir.save_settings(&mut one, |s| s.ask_for_secret = true, NOW + 1).unwrap();
    // Two has not seen that, and its change comes later.
    dir.save_settings(&mut two, |s| s.profile_saved = true, NOW + 2).unwrap();
    let after = dir.open(keys(7)).unwrap().settings();
    assert!(after.ask_for_secret && after.profile_saved);

    // As between devices: each made its own change to its own copy, and the files meet.
    let id = Item::settings_id();
    let base = dir.open(keys(7)).unwrap().export();
    let mut here = Session::restore(Source::parse(&base).unwrap(), keys(7)).unwrap();
    let mut there = Session::restore(Source::parse(&base).unwrap(), keys(7)).unwrap();
    let a =
        here.set_settings(Settings { ignore_www: false, auto_lock_minutes: 0, ..here.settings() }, NOW + 10).unwrap();
    let b = there.set_settings(Settings { login_ignores_case: false, ..there.settings() }, NOW + 20).unwrap();
    here.absorb(id.clone(), &b.text).unwrap();
    there.absorb(id, &a.text).unwrap();
    for merged in [here.settings(), there.settings()] {
        assert!(!merged.ignore_www && !merged.login_ignores_case && merged.ask_for_secret);
        assert_eq!(merged.auto_lock_minutes, 0, "the independently changed timeout is preserved");
    }
    assert_eq!(here.settings(), there.settings());
}

#[test]
fn missing_or_newer_appearance_preferences_do_not_block_old_vaults() {
    for json in [r#"{}"#, r#"{"theme":"futureTheme","colorMode":"futureMode"}"#] {
        let settings: Settings = serde_json::from_str(json).unwrap();
        assert_eq!((settings.theme, settings.color_mode), (ColorTheme::Passcloud, ColorMode::System));
    }
}

#[test]
fn changing_the_timer_can_replace_a_legacy_system_only_preset() {
    let setup = setup();
    let mut mac = Session::create_with(keys(7), &setup).unwrap();
    let mut other = Session::restore(Source::parse(&mac.export()).unwrap(), keys(7)).unwrap();
    let system = mac.set_settings(Settings { auto_lock_on_system: true, ..mac.settings() }, NOW + 10).unwrap();
    let timed = other.set_settings(Settings { auto_lock_minutes: 60, ..other.settings() }, NOW + 20).unwrap();
    let id = Item::settings_id();
    mac.absorb(id.clone(), &timed.text).unwrap();
    other.absorb(id, &system.text).unwrap();
    for device in [mac, other] {
        assert!(!device.locks_on_system_event());
        assert_eq!(device.auto_lock_minutes(), 60);
    }
}

#[test]
fn independently_changed_timer_and_device_lock_merge() {
    let mut one = Session::create_with(keys(7), &setup()).unwrap();
    let mut two = Session::restore(Source::parse(&one.export()).unwrap(), keys(7)).unwrap();
    let mut settings = one.settings();
    settings.set_device_lock(true);
    let device = one.set_settings(settings, NOW + 10).unwrap();
    let mut settings = two.settings();
    settings.set_idle_lock(120);
    let timer = two.set_settings(settings, NOW + 20).unwrap();
    let id = Item::settings_id();
    one.absorb(id.clone(), &timer.text).unwrap();
    two.absorb(id, &device.text).unwrap();
    for session in [one, two] {
        assert!(session.locks_on_system_event());
        assert_eq!(session.auto_lock_minutes(), 120);
    }
}

/// A sync tool puts another device's settings file over this one: the choices made here go back into it.
#[test]
fn a_choice_the_folder_lost_is_written_back() {
    let tmp = tempfile::tempdir().unwrap();
    let store = mirrored(tmp.path());
    let mut here = new_vault(&store, 7);
    let vault = tmp.path().join("vault");
    copy_folder(&vault, &tmp.path().join("other"));
    let other = VaultStore::folder(tmp.path().join("other"));
    let mut there = other.open(keys(7)).unwrap();

    store.save_settings(&mut here, |s| s.ask_for_secret = true, NOW + 1).unwrap();
    other.save_settings(&mut there, |s| s.ignore_www = false, NOW + 2).unwrap();
    let name = format!("items/{}.pc", Item::settings_id());
    fs::copy(tmp.path().join("other").join(&name), vault.join(&name)).unwrap();
    store.reload(&mut here).unwrap();
    let held = VaultStore::folder(&vault).open(keys(7)).unwrap().settings();
    assert!(held.ask_for_secret && !held.ignore_www);
    // Written once, not on every look.
    assert!(here.take_restored() > 0);
    store.reload(&mut here).unwrap();
    assert_eq!(here.take_restored(), 0);
}

/// Another device's clock was ahead. What is chosen here afterwards still counts.
#[test]
fn a_choice_stamped_in_the_future_can_still_be_changed() {
    let mut session = Session::create_with(keys(7), &setup()).unwrap();
    let ahead = Settings { ask_for_secret: true, ..Settings::default() };
    session.set_settings(ahead, NOW + 3_600_000).unwrap();
    let profile = session.profile_file().to_json();

    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut restored = Session::restore(Source::parse(&profile).unwrap(), keys(7)).unwrap();
    dir.create(&mut restored).unwrap();
    dir.save_settings(&mut restored, |s| s.ask_for_secret = false, NOW).unwrap();
    assert!(!restored.settings().ask_for_secret);
    assert!(!dir.open(keys(7)).unwrap().settings().ask_for_secret);
}

/// An account spelled as asked wins over one that only matches by ignoring `www.`.
#[test]
fn finding_prefers_the_exact_spelling() {
    let mut session = Session::create_with(keys(7), &setup()).unwrap();
    let item = Item::derived(session.recipe(SiteConfig::new("example.com", "me")));
    session.put(item, NOW).unwrap();
    let settings = Settings { ignore_www: false, ..Settings::default() };
    session.set_settings(settings, NOW).unwrap();
    let item = Item::derived(session.recipe(SiteConfig::new("www.example.com", "me")));
    session.put(item, NOW).unwrap();
    let sites = |name| session.find(name, None).iter().map(|item| item.site.clone().unwrap()).collect::<Vec<_>>();
    assert_eq!(sites("www.example.com"), ["www.example.com"]);
    assert_eq!(sites("example.com"), ["example.com"]);
    assert_eq!(session.find("https://www.example.com/x", Some("ME")).len(), 1);
}
