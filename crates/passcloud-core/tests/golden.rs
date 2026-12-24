mod corpus;

use corpus::{compare, unhex};
use passcloud_core::{PassType, SiteConfig, derive_master_key, fingerprint, generate, normalize_site};

#[test]
fn matches_the_typescript_core() {
    let (count, differences) = compare(include_str!("golden.jsonl"));
    assert!(count > 5000);
    let shown: Vec<_> = differences.iter().take(10).map(String::as_str).collect();
    assert!(differences.is_empty(), "{} of {count} differ:\n{}", differences.len(), shown.join("\n"));
}

/// The vectors in `test/core.test.ts`, copied by hand so they do not depend on the recorder.
#[test]
fn v3_spec_vectors() {
    let key = derive_master_key("correct horse battery staple").unwrap();
    assert_eq!(key.as_bytes(), unhex("fd82a0c35e11cf0870ea3d99251ddbcefbec8a609445ac8bbf03df21fc5eaa40").as_bytes());
    assert_eq!(fingerprint(&key), "maroon outsmart");
    let make = |kind, length| {
        let config = SiteConfig { kind, length, ..SiteConfig::new("github.com", "spencer") };
        generate(&key, &config, 2026).unwrap().to_string()
    };
    assert_eq!(make(PassType::Password, 16), "|7[0!n>V6&/MD9u8");
    assert_eq!(make(PassType::Pin, 6), "889855");
    assert_eq!(make(PassType::Username, 16), "o25dp5862hrk6q");
    assert_eq!(make(PassType::Phrase, 16), "Cros eepu pledrar iora.");
    assert_eq!(make(PassType::Noun, 16), "Stoustee Roozose");
    assert_eq!(make(PassType::Diceware, 6), "verdict humble egging drench tiptoeing pleading");
    let yearly = SiteConfig { yearly: true, ..SiteConfig::new("github.com", "") };
    assert_eq!(*generate(&key, &yearly, 2026).unwrap(), "$6CBpnY;Uk_TFzsG");
}

#[test]
fn an_empty_master_password_has_no_key() {
    assert!(derive_master_key("").is_none());
}

#[test]
fn keys_are_not_printed() {
    assert_eq!(format!("{:?}", unhex(&"07".repeat(32))), "MasterKey([hidden])");
}

/// Chrome 159 ignores this character in a host, as Unicode 16 and later say; Node 22 rejects the host.
/// v3 passwords were made in browsers, so the browser's answer is the one to keep.
#[test]
fn mongolian_vowel_separator_follows_the_browser() {
    assert_eq!(normalize_site("\u{180e}x.com"), "x.com");
}
