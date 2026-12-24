use std::{fs, path::Path};

use passcloud_core::{
    Error, FieldValue, Item, MasterKey, Secret, Session, SiteConfig, V3Recipe, VaultDir, derive_master_key, generate,
    open_v3_backup,
};

const NOW: u64 = 1_766_500_000_000;
const BACKUP: &str = include_str!("v3-backup.json");

fn key(byte: u8) -> MasterKey {
    MasterKey::from_bytes([byte; 32])
}

fn github() -> Item {
    Item::derived(V3Recipe::new(SiteConfig::new("github.com", "spencer")))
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

#[test]
fn nothing_is_written_until_the_first_save() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path().join("vault"));
    let mut session = dir.open(key(7)).unwrap();
    assert!(session.items().is_empty() && !dir.path().exists());

    dir.save(&mut session, github(), NOW).unwrap();
    dir.save(&mut session, Item::kept("Wi-Fi", "", Secret::new("hunter2")), NOW).unwrap();
    let again = dir.open(key(7)).unwrap();
    assert_eq!(again.items(), session.items());
    assert_eq!(titles(&again), ["github.com", "Wi-Fi"]);
    for (name, bytes) in contents(dir.path()) {
        let text = format!("{name}{}", String::from_utf8_lossy(&bytes));
        assert!(!text.contains("github") && !text.contains("Wi-Fi") && !text.contains("hunter2"));
    }
}

#[test]
fn another_master_password_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path());
    let mut late = dir.open(key(8)).unwrap();
    dir.save(&mut dir.open(key(7)).unwrap(), github(), NOW).unwrap();
    let before = contents(tmp.path());
    assert_eq!(dir.open(key(8)).err(), Some(Error::WrongMaster));
    // Opened before the vault existed, so only the save can notice.
    assert_eq!(dir.save(&mut late, github(), NOW), Err(Error::WrongMaster));
    assert_eq!(contents(tmp.path()), before);
}

#[test]
fn two_programs_can_save_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path());
    let (mut a, mut b) = (dir.open(key(7)).unwrap(), dir.open(key(7)).unwrap());
    let item = github();
    dir.save(&mut a, item.clone(), NOW).unwrap();
    let mut edited = item.clone();
    edited.title = "From B".into();
    // B's clock is behind. Its edit still came later, so it wins.
    dir.save(&mut b, edited, NOW - 5000).unwrap();
    let merged = dir.open(key(7)).unwrap();
    assert_eq!(titles(&merged), ["From B"]);
    assert_eq!(merged.items()[0].history[0].title, "github.com");

    std::thread::scope(|s| {
        for i in 0..8 {
            let dir = &dir;
            s.spawn(move || {
                let item = Item::kept(format!("k{i}"), "", Secret::new("x"));
                dir.save(&mut dir.open(key(7)).unwrap(), item, NOW).unwrap();
            });
        }
    });
    assert_eq!(dir.open(key(7)).unwrap().items().len(), 9);
}

#[test]
fn deleting_leaves_no_trace_of_what_it_was() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path());
    let mut session = dir.open(key(7)).unwrap();
    let item = Item::kept("Wi-Fi", "", Secret::new("hunter2"));
    let id = item.id.clone();
    dir.save(&mut session, item, NOW).unwrap();
    dir.remove(&mut session, &id, NOW).unwrap();
    assert!(session.items().is_empty() && dir.open(key(7)).unwrap().items().is_empty());
    assert_eq!(dir.remove(&mut session, &id, NOW), Err(Error::NoSuchItem));
}

#[test]
fn a_damaged_file_is_reported_and_left_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path());
    let mut session = dir.open(key(7)).unwrap();
    let item = github();
    dir.save(&mut session, item.clone(), NOW).unwrap();
    dir.save(&mut session, Item::kept("Wi-Fi", "", Secret::new("x")), NOW).unwrap();
    let path = tmp.path().join(format!("items/{}.pc", item.id));
    fs::write(&path, [0xff, 0xfe]).unwrap();
    let mut session = dir.open(key(7)).unwrap();
    assert_eq!((titles(&session), session.unreadable()), (vec!["Wi-Fi"], &[item.id.clone()][..]));
    assert_eq!(dir.save(&mut session, item.clone(), NOW), Err(Error::DamagedItem(item.id)));
    assert_eq!(fs::read(&path).unwrap(), [0xff, 0xfe]);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_a_vault() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path().join("vault"));
    dir.save(&mut dir.open(key(7)).unwrap(), github(), NOW).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(dir.path()), mode(&dir.path().join("items"))), (0o700, 0o700));
    for (path, _) in contents(dir.path()) {
        assert_eq!(mode(Path::new(&path)), 0o600, "{path}");
    }
}

#[test]
fn every_v3_site_keeps_its_password() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultDir::new(tmp.path());
    let master = || derive_master_key("correct horse battery staple").unwrap();
    let sites = open_v3_backup(&master(), BACKUP).unwrap();
    let mut session = dir.open(master()).unwrap();
    let report = dir.import(&mut session, BACKUP, NOW).unwrap();
    assert_eq!((report.added, report.unchanged, report.skipped.len()), (sites.len(), 0, 0));
    for config in &sites {
        let found = session.find(&config.site, Some(&config.login));
        assert_eq!(found.len(), 1, "{}", config.site);
        let made = found[0].password().unwrap().resolve(&master(), 2026).unwrap();
        assert_eq!(made, generate(&master(), config, 2026).unwrap());
    }
    assert_eq!(dir.import(&mut session, BACKUP, NOW).unwrap().unchanged, sites.len());

    // A recipe changed here is not quietly changed back.
    let mut item = session.find("my bank", None)[0].clone();
    let mut recipe = item.recipe().unwrap().clone();
    recipe.config.counter = 2;
    item.set_recipe(recipe.clone());
    dir.save(&mut session, item, NOW).unwrap();
    let report = dir.import(&mut session, BACKUP, NOW).unwrap();
    assert_eq!((report.unchanged, report.skipped), (sites.len() - 1, vec!["my bank".to_owned()]));
    assert_eq!(session.find("my bank", None)[0].recipe(), Some(&recipe));
}

#[test]
fn an_archive_restores_everything() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one, two) = (VaultDir::new(one.path()), VaultDir::new(two.path()));
    let mut a = one.open(key(7)).unwrap();
    let item = github();
    one.save(&mut a, item.clone(), NOW).unwrap();
    one.save(&mut a, Item::kept("Wi-Fi", "", Secret::new("hunter2")), NOW).unwrap();
    let archive = a.export();
    assert!(!archive.contains("github"));

    let mut b = two.open(key(7)).unwrap();
    assert_eq!(two.import(&mut b, &archive, NOW).unwrap().added, 2);
    assert_eq!(two.open(key(7)).unwrap().items(), a.items());

    // An older archive does not undo a newer edit, but it does bring back a deleted item.
    let mut newer = item.clone();
    newer.title = "Newer".into();
    two.save(&mut b, newer, NOW + 1).unwrap();
    let wifi = b.find("wi-fi", None)[0].id.clone();
    two.remove(&mut b, &wifi, NOW + 1).unwrap();
    let report = two.import(&mut b, &archive, NOW + 2).unwrap();
    assert_eq!((report.added, report.updated, report.unchanged), (1, 0, 1));
    assert_eq!(titles(&b), ["Newer", "Wi-Fi"]);
    let kept = b.find("Wi-Fi", None)[0].password().unwrap();
    assert!(matches!(kept, FieldValue::Stored { text, secret: true } if text.reveal() == "hunter2"));

    let mut other = Session::create(key(8));
    assert_eq!(other.import(&archive, NOW).err(), Some(Error::WrongMaster));
    assert_eq!(other.import("[]", NOW).err(), Some(Error::NotABackup));
    assert_eq!(other.import("hello", NOW).err(), Some(Error::NotABackup));
}

/// These files were written once by this version. If they stop opening, people's vaults do too.
#[test]
fn the_v4_format_stays_readable() {
    let session = VaultDir::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/v4-vault")).open(key(7)).unwrap();
    assert_eq!(titles(&session), ["github.com", "Wi-Fi"]);
    assert_eq!(session.items()[0].recipe().unwrap().config.counter, 3);
    assert!(session.unreadable().is_empty());
}

/// `cargo test -p passcloud-core --test vault -- --ignored` writes that vault. Only for a new format version.
#[test]
#[ignore = "writes the fixture"]
fn write_v4_fixture() {
    let dir = VaultDir::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/v4-vault"));
    assert!(!dir.exists());
    let mut session = dir.open(key(7)).unwrap();
    let config = SiteConfig { counter: 3, ..SiteConfig::new("github.com", "spencer") };
    dir.save(&mut session, Item::derived(V3Recipe::new(config)), NOW).unwrap();
    dir.save(&mut session, Item::kept("Wi-Fi", "", Secret::new("hunter2")), NOW).unwrap();
}
