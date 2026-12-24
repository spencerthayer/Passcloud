use passcloud_core::{Error, MasterKey, PassType, derive_master_key, open_v3_backup};

const BACKUP: &str = include_str!("v3-backup.json");

fn key() -> MasterKey {
    derive_master_key("correct horse battery staple").unwrap()
}

#[test]
fn opens_a_backup_made_by_v3() {
    let sites = open_v3_backup(&key(), BACKUP).unwrap();
    let names: Vec<_> = sites.iter().map(|s| (s.site.as_str(), s.login.as_str(), s.kind)).collect();
    assert_eq!(
        names,
        [
            ("forum.example.com", "spencer", PassType::Username),
            ("github.com", "spencer", PassType::Password),
            ("github.com", "work", PassType::Password),
            ("mail.example.com", "spencer", PassType::Diceware),
            ("my bank", "", PassType::Pin),
            ("phone.example.com", "spencer", PassType::Phrase),
            ("xn--mnchen-3ya.de", "josé", PassType::Noun),
        ]
    );
    let work = &sites[2];
    assert_eq!((work.counter, work.length, work.extended, work.unique), (7, 64, true, false));
    assert!(sites[3].yearly && !sites[5].separate_lookalikes);
}

#[test]
fn refuses_another_master_password_and_damage() {
    let other = MasterKey::from_bytes([8; 32]);
    assert_eq!(open_v3_backup(&other, BACKUP), Err(Error::WrongMasterOrDamaged));
    let at = BACKUP.find("\"data\":\"").unwrap() + 8;
    let swapped = if &BACKUP[at..=at] == "A" { "B" } else { "A" };
    let damaged = format!("{}{swapped}{}", &BACKUP[..at], &BACKUP[at + 1..]);
    assert_eq!(open_v3_backup(&key(), &damaged), Err(Error::WrongMasterOrDamaged));
}

#[test]
fn refuses_other_files() {
    assert_eq!(open_v3_backup(&key(), "not json"), Err(Error::NotAVaultFile));
    let v2 = r#"{"format":"passcloud-vault","version":2,"iv":"","data":""}"#;
    assert_eq!(open_v3_backup(&key(), v2), Err(Error::NotAV3VaultFile));
    assert_eq!(open_v3_backup(&key(), "[1]"), Err(Error::NotAV3VaultFile));
}
