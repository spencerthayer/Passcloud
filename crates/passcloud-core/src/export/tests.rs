use serde_json::{Value, json};

use super::*;
use crate::{Argon2Settings, Memory, Profile, SiteConfig, SiteRecipe, builtins, import};

fn record(schema: &str, title: &str, values: &[(&str, Value)]) -> Item {
    let mut item = Item::record(schema, title);
    for (field, value) in values {
        item.set_value(field, Some(FieldValue::stored(value.clone())));
    }
    item
}

struct Vault {
    records: Vec<Item>,
    folders: Vec<Item>,
}

impl Vault {
    fn new() -> Self {
        let outer = Item::of_kind(ItemKind::Folder, "Work");
        let mut inner = Item::of_kind(ItemKind::Folder, "Web");
        inner.folder = Some(outer.id.clone());

        let mut login = record(
            "login",
            "Site",
            &[
                ("username", json!("me")),
                ("password", json!("p,\"w")),
                ("websites", json!(["https://s.example", "https://t.example"])),
                ("totp", json!("JBSWY3DPEHPK3PXP")),
                ("notes", json!("a\nb")),
            ],
        );
        login.folder = Some(inner.id.clone());
        let mut hidden = FieldDef::new("x-pin", "PIN code", "short-text");
        hidden.sensitivity = Some(crate::Sensitivity::Secret);
        login.custom.push(hidden);
        login.set_value("x-pin", Some(FieldValue::stored("0042")));

        let mut derived = record("login", "Made", &[("username", json!("me"))]);
        let recipe = SiteRecipe::new(Id::random(), SiteConfig::new("m.example", "me"));
        derived.set_value("password", Some(FieldValue::Derived { recipe: crate::Recipe::Site(recipe) }));

        let jump = record("ssh-connection", "Jump box", &[("host", json!("jump.example"))]);
        let mut inner_host = record(
            "ssh-connection",
            "db",
            &[("host", json!("10.0.0.1")), ("username", json!("root")), ("port", json!(2222))],
        );
        inner_host.set_value(
            "jump-host",
            Some(FieldValue::Reference { to: vec![crate::Link { item: jump.id.clone(), field: None }] }),
        );
        let evil = record("ssh-connection", "evil\nHost *", &[("host", json!("x\n  ProxyCommand rm"))]);

        let variables = record(
            "environment-configuration",
            "prod",
            &[("variables", json!({"A": "plain", "B": "it's $HOME", "C": "two\nlines \"q\"", "bad name": "x"}))],
        );
        let second = record(
            "two-factor-authentication",
            "Acme",
            &[
                ("secret", json!("JBSWY3DPEHPK3PXP")),
                ("digits", json!(8)),
                ("issuer", json!("Acme")),
                ("account", json!("a")),
            ],
        );
        Self { records: vec![login, derived, jump, inner_host, evil, variables, second], folders: vec![outer, inner] }
    }

    fn export(&self) -> Export<'_> {
        Export {
            content: Box::new(|_| None),
            records: self.records.iter().collect(),
            folders: self.folders.iter().collect(),
            schemas: builtins().iter().collect(),
            resolve: Box::new(|_, field| (field == "password").then(|| Zeroizing::new("made-password".to_owned()))),
        }
    }
}

fn text(out: &Exported) -> &str {
    std::str::from_utf8(&out.bytes).unwrap()
}

#[test]
fn json_holds_schemas_and_resolved_passwords() {
    let vault = Vault::new();
    let value: Value = serde_json::from_slice(&vault.export().json().bytes).unwrap();
    assert_eq!(value["format"], "passcloud-export");
    assert_eq!(value["schemas"].as_array().unwrap().len(), 4);
    assert_eq!(value["folders"].as_array().unwrap().len(), 2);
    assert_eq!(value["items"][1]["fields"][1]["value"], json!({"mode": "stored", "value": "made-password"}));
}

#[test]
fn csv_reads_back() {
    let vault = Vault::new();
    let out = vault.export().csv();
    let back = import::import(import::Format::Csv, &out.bytes, &import::Options::default()).unwrap();
    let site = back.items.iter().find(|i| i.title == "Site").unwrap();
    assert_eq!(site.login(), "me");
    assert_eq!(site.value("password"), Some(&FieldValue::stored("p,\"w")));
    assert!(text(&out).contains("Work/Web") && text(&out).contains("0042") && text(&out).contains("t.example"));
    assert!(text(&out).contains("made-password"));
}

#[test]
fn kdbx_reads_back() {
    let vault = Vault::new();
    assert!(vault.export().kdbx("").is_err());
    let out = vault.export().kdbx("open").unwrap();
    let options = import::Options { password: Some("open"), ..Default::default() };
    let back = import::import(import::Format::Kdbx, &out.bytes, &options).unwrap();
    let site = back.items.iter().find(|i| i.title == "Site").unwrap();
    assert_eq!(site.value("password"), Some(&FieldValue::stored("p,\"w")));
    assert_eq!(site.value("websites"), Some(&FieldValue::stored(json!(["https://s.example", "https://t.example"]))));
    assert_eq!(site.value("totp"), Some(&FieldValue::stored("JBSWY3DPEHPK3PXP")));
    let folder = back.folders.iter().find(|f| Some(&f.id) == site.folder.as_ref()).unwrap();
    assert_eq!((folder.title.as_str(), back.folders.len()), ("Web", 2));
    assert!(site.custom.iter().any(|d| d.label == "PIN code"));
}

#[test]
fn env_reads_back_and_is_quoted() {
    let vault = Vault::new();
    let out = vault.export().env(&vault.records[5]);
    assert_eq!(out.warnings.len(), 1);
    let back = import::import(import::Format::Env, &out.bytes, &import::Options::default()).unwrap();
    assert_eq!(
        back.items[0].value("variables"),
        Some(&FieldValue::stored(json!({"A": "plain", "B": "it's $HOME", "C": "two\nlines \"q\""})))
    );
}

#[test]
fn ssh_config_cannot_be_injected() {
    let vault = Vault::new();
    let out = vault.export().ssh_config();
    assert_eq!(
        text(&out),
        "Host Jump-box\n  HostName jump.example\n\nHost db\n  HostName 10.0.0.1\n  User root\n  Port 2222\n  \
         ProxyJump Jump-box\n\n"
    );
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn otp_uris() {
    let vault = Vault::new();
    let out = vault.export().otp_uris();
    let all: Vec<Otp> = text(&out).lines().map(|l| Otp::parse_uri(l).unwrap()).collect();
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].issuer.as_str(), all[0].account.as_str(), all[0].digits()), ("Site", "me", 6));
    assert_eq!((all[1].issuer.as_str(), all[1].digits()), ("Acme", 8));
}

#[test]
fn emergency_kit_says_how_to_get_back() {
    let settings = Argon2Settings::new(Memory::Mib64);
    let profile = Profile::new(Id::random(), SecurityMode::HighSecurity, settings);
    let setup = ProfileFile::from_parts(profile, settings);
    let secret = RecoverySecret::from_bytes([3; 32]);
    let kit = emergency_kit(&setup, "apple-pear", Some(&secret), "2027-01-02");
    for part in ["apple-pear", "2027-01-02", secret.reveal().as_str(), setup.profile.profile_id.as_str()] {
        assert!(kit.contains(part), "{part}");
    }
    assert!(kit.contains("\"format\""));
}
