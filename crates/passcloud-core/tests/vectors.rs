//! `vectors.json` is the suite, frozen: keys, fingerprints, normalization, recipes, passwords and a whole
//! vault. Every input is synthetic. `scripts/verify-vectors.ts` reproduces it from `docs/cryptography.md`
//! without any of this code.
//!
//! `cargo test -p passcloud-core --test vectors -- --ignored` rewrites it. Only for a new suite or format:
//! anything else that changes it changes people's passwords.

use std::collections::BTreeMap;

use passcloud_core::{
    Argon2Settings, Header, Id, Item, Keys, Memory, PassType, Profile, ProfileFile, RecoverySecret, RootKey, Salt,
    Secret, SecurityMode, Session, SiteConfig, generate, normalize_login, normalize_site,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors.json");
const NOW: u64 = 1_766_500_000_000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vectors {
    format: String,
    version: u32,
    kdf: Vec<Kdf>,
    normalize: Normalize,
    generate: Vec<Generate>,
    vault: Vault,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kdf {
    master: String,
    recovery_secret: Option<String>,
    setup: Value,
    root: String,
    kek: String,
    fingerprint: String,
}

#[derive(Serialize, Deserialize)]
struct Normalize {
    site: Vec<Pair>,
    login: Vec<Pair>,
}

#[derive(Serialize, Deserialize)]
struct Pair {
    r#in: String,
    out: String,
}

#[derive(Serialize, Deserialize)]
struct Generate {
    root: String,
    config: SiteConfig,
    year: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    out: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vault {
    root: String,
    kek: String,
    header: Value,
    /// File contents by item ID.
    files: BTreeMap<String, Value>,
    /// What each file holds.
    items: BTreeMap<String, Value>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> [u8; N] {
    assert_eq!(text.len(), 2 * N);
    std::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
}

fn profile_id(byte: u8) -> Id {
    serde_json::from_value(Value::from(format!("{:a<26}", char::from(b'b' + byte)))).unwrap()
}

/// The vectors' root keys are given, so that checking thousands of passwords runs no Argon2id.
fn root(hex: &str) -> RootKey {
    RootKey::from_bytes(profile_id(0), unhex(hex))
}

/// Re-derives the keys of one KDF vector with Argon2id. The root and vault keys are only visible through
/// what they do, so they are checked by the fingerprint and by opening the vault made with them.
fn derive(vector: &Kdf) -> Keys {
    let setup = ProfileFile::parse(&vector.setup.to_string()).unwrap();
    let secret = vector.recovery_secret.as_deref().map(|text| RecoverySecret::parse(text).unwrap());
    Keys::derive(&vector.master, secret.as_ref(), &setup).unwrap()
}

fn load() -> Vectors {
    serde_json::from_str(&std::fs::read_to_string(PATH).unwrap()).unwrap()
}

#[test]
fn keys_from_passwords_match() {
    for vector in load().kdf {
        let keys = derive(&vector);
        assert_eq!(keys.fingerprint(), vector.fingerprint, "{}", vector.master);
        let setup = ProfileFile::parse(&vector.setup.to_string()).unwrap();
        let given = Keys::from_bytes(setup.profile.profile_id.clone(), unhex(&vector.root), unhex(&vector.kek));
        let config = SiteConfig::new("example.com", "me");
        assert_eq!(generate(keys.root(), &config, 2026), generate(given.root(), &config, 2026));
        // A vault locked with the derived vault key opens with the recorded one.
        let session = Session::create_with(keys, &setup).unwrap();
        assert!(Session::unlock(session.header().clone(), given).is_ok());
    }
}

#[test]
fn normalization_matches() {
    let normalize = load().normalize;
    for Pair { r#in, out } in normalize.site {
        assert_eq!(normalize_site(&r#in), out, "site {in:?}");
    }
    for Pair { r#in, out } in normalize.login {
        assert_eq!(normalize_login(&r#in), out, "login {in:?}");
    }
}

#[test]
fn passwords_match() {
    let all = load().generate;
    assert!(all.len() > 1000);
    for vector in all {
        let got = generate(&root(&vector.root), &vector.config, vector.year);
        match (got, &vector.out) {
            (Ok(text), Some(out)) => assert_eq!(*text, *out, "{:?}", vector.config),
            (Err(e), None) => assert_eq!(Some(e.to_string()), vector.error),
            (got, _) => panic!("{:?} gives {got:?}", vector.config),
        }
    }
}

/// The recorded vault opens. If it stops opening, people's vaults do too.
#[test]
fn the_vault_format_stays_readable() {
    let vault = load().vault;
    let keys = Keys::from_bytes(profile_id(0), unhex(&vault.root), unhex(&vault.kek));
    let header = Header::parse(&vault.header.to_string()).unwrap();
    let mut session = Session::unlock(header, keys).unwrap();
    for (id, file) in &vault.files {
        session.absorb(id.parse().unwrap(), &file.to_string()).unwrap();
    }
    assert_eq!(session.items().len(), vault.items.len());
    for item in session.items() {
        assert_eq!(serde_json::to_value(item).unwrap(), vault.items[item.id.as_str()]);
    }
}

#[test]
#[ignore = "rewrites the frozen vectors"]
fn write_vectors() {
    // Only the normalization inputs are kept from the file: they are the awkward cases.
    let inputs: Value = serde_json::from_str(&std::fs::read_to_string(PATH).unwrap()).unwrap();
    let pairs = |kind: &str, apply: fn(&str) -> String| -> Vec<Pair> {
        let all = inputs["normalize"][kind].as_array().unwrap().iter().map(|p| p["in"].as_str().unwrap().to_owned());
        all.map(|r#in| Pair { out: apply(&r#in), r#in }).collect()
    };
    let normalize = Normalize { site: pairs("site", normalize_site), login: pairs("login", normalize_login) };

    let secret = RecoverySecret::from_bytes(std::array::from_fn(|i| 0x20 + i as u8));
    let setup = |id: u8, mode, memory| {
        let settings = |salt| Argon2Settings::with_salt(memory, Salt([salt; 16]));
        ProfileFile::from_parts(Profile::new(profile_id(id), mode, settings(0x11 + id)), settings(0x91 + id))
    };
    let kdf = [
        ("correct horse battery staple", SecurityMode::Standard, Memory::Mib64),
        ("correct horse battery staple", SecurityMode::HighSecurity, Memory::Mib64),
        ("Jose\u{301} \u{212b} \u{fb01} 日本語 👍🏽", SecurityMode::Standard, Memory::Mib64),
        (" a ", SecurityMode::Standard, Memory::Mib128),
        ("a", SecurityMode::HighSecurity, Memory::Mib256),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (master, mode, memory))| {
        let setup = setup(i as u8, mode, memory);
        let secret = (mode == SecurityMode::HighSecurity).then_some(&secret);
        let keys = Keys::derive(master, secret, &setup).unwrap();
        // The library keeps keys private, so the recorded ones come from Argon2id and KMAC directly.
        let (root, kek) = reference_keys(master, secret, &setup);
        Kdf {
            master: master.to_owned(),
            recovery_secret: secret.map(|s| s.reveal().to_string()),
            setup: serde_json::from_str(&setup.to_json()).unwrap(),
            root: hex(&root),
            kek: hex(&kek),
            fingerprint: keys.fingerprint(),
        }
    })
    .collect();

    // Small and seeded, only to choose inputs.
    let mut state = 3u64;
    let mut random = move |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((state >> 33) % n as u64) as usize
    };
    let sites = [
        "github.com",
        "https://www.GitHub.com:443/login?x",
        "www.example.com",
        "My Bank",
        "münchen.de",
        "ΟΔΟΣ",
        "日本",
        "x.com",
    ];
    let logins = ["", "spencer", "  Spencer ", "Jose\u{301}", "ΑΣ.", "a\"b\\c", "👍🏽"];
    let roots = [hex(&[7; 64]), hex(&[0; 64]), hex(&std::array::from_fn::<u8, 64, _>(|i| i as u8))];
    let generate_vectors = (0..1500)
        .map(|i| {
            let kind = if i % 2 == 0 { PassType::Password } else { PassType::ALL[(i / 2) % PassType::ALL.len()] };
            let bit = |n: usize| (i >> (n + 1)) & 1 == 1;
            let lengths = kind.lengths();
            let config = SiteConfig {
                site: if i == 1499 { " ".into() } else { sites[random(sites.len())].into() },
                login: logins[random(logins.len())].into(),
                counter: [1, 1, 2, 1000, 1 << 32, (1 << 53) - 1, if i % 97 == 0 { 0 } else { 3 }][random(7)],
                kind,
                length: if lengths.is_empty() { [0, 16][random(2)] } else { lengths[(i >> 7) % lengths.len()] },
                yearly: random(3) == 0,
                unique: bit(0),
                alpha: bit(1),
                numeric: bit(2),
                separate_lookalikes: bit(3),
                special: bit(4),
                extended: bit(5),
                keep_www: random(4) == 0,
                exact_login: random(4) == 0,
            };
            let year = 1999 + random(102) as i32;
            let root_hex = roots[random(roots.len())].clone();
            let (out, error) = match generate(&root(&root_hex), &config, year) {
                Ok(text) => (Some(text.to_string()), None),
                Err(e) => (None, Some(e.to_string())),
            };
            Generate { root: root_hex, config, year, out, error }
        })
        .collect();

    let keys = Keys::from_bytes(profile_id(0), [9; 64], [8; 32]);
    let mut session = Session::create_with(keys, &setup(0, SecurityMode::Standard, Memory::Mib64)).unwrap();
    let mut files = BTreeMap::new();
    let mut items = BTreeMap::new();
    let recipe = session.recipe(SiteConfig { counter: 3, ..SiteConfig::new("github.com", "spencer") });
    for item in [Item::derived(recipe), Item::kept("Wi-Fi", "", Secret::new("hunter2"))] {
        let id = item.id.to_string();
        let file = session.put(item, NOW).unwrap();
        files.insert(id.clone(), serde_json::from_str(&file.text).unwrap());
        items.insert(id.clone(), serde_json::to_value(session.get(&id.parse().unwrap()).unwrap()).unwrap());
    }
    let vault = Vault {
        root: hex(&[9; 64]),
        kek: hex(&[8; 32]),
        header: serde_json::from_str(&session.header_file().text).unwrap(),
        files,
        items,
    };

    let vectors =
        Vectors { format: "passcloud-vectors".into(), version: 1, kdf, normalize, generate: generate_vectors, vault };
    std::fs::write(PATH, serde_json::to_string_pretty(&vectors).unwrap() + "\n").unwrap();
}

/// The key schedule written out again from the primitives, for the recorded root and vault keys.
fn reference_keys(master: &str, secret: Option<&RecoverySecret>, setup: &ProfileFile) -> ([u8; 64], [u8; 32]) {
    use argon2::{Algorithm, Argon2, Params, Version};
    use cshake::{
        CShake256,
        digest::{ExtendableOutput, Update, XofReader},
    };
    use unicode_normalization::UnicodeNormalization;

    let password: String = master.nfc().collect();
    let secret_bytes: [u8; 32] = std::array::from_fn(|i| 0x20 + i as u8);
    let argon2 = |settings: &Argon2Settings| {
        let memory = serde_json::to_value(settings).unwrap()["memoryKiB"].as_u64().unwrap() as u32;
        let params = Params::new(memory, 3, 4, Some(64)).unwrap();
        let context = match secret {
            Some(_) => Argon2::new_with_secret(&secret_bytes, Algorithm::Argon2id, Version::V0x13, params).unwrap(),
            None => Argon2::new(Algorithm::Argon2id, Version::V0x13, params),
        };
        let mut out = [0; 64];
        context.hash_password_into(password.as_bytes(), &settings.salt.0, &mut out).unwrap();
        out
    };
    let root = argon2(&setup.profile.argon2);
    // KMAC256(argon2 output, "", 256, "passcloud.kmac.v1.vault-kek"), spelled out as in SP 800-185.
    let custom = b"passcloud.kmac.v1.vault-kek";
    let mut hasher = CShake256::new_with_function_name(b"KMAC", custom);
    hasher.update(&[1, 136, 2, 2, 0]);
    hasher.update(&argon2(&setup.vault_kdf));
    hasher.update(&[0; 136 - 5 - 64]);
    hasher.update(&[1, 0, 2]);
    let mut kek = [0; 32];
    hasher.finalize_xof().read(&mut kek);
    (root, kek)
}
