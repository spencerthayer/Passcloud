//! Compares the port with what the TypeScript core recorded. Shared by the test and `examples/compare.rs`.

use passcloud_core::{
    MasterKey, SiteConfig, derive_master_key, fingerprint, generate, normalize_login, normalize_site,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Record {
    Kdf { r#in: String, key: String, fingerprint: String },
    Site { r#in: String, out: String },
    Login { r#in: String, out: String },
    Generate { key: String, config: SiteConfig, year: i32, out: Option<String>, error: Option<String> },
}

pub fn unhex(text: &str) -> MasterKey {
    let bytes: Vec<u8> = (0..64).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect();
    MasterKey::from_bytes(bytes.try_into().unwrap())
}

/// Returns the number of records and a description of each difference.
pub fn compare(jsonl: &str) -> (usize, Vec<String>) {
    let mut differences = Vec::new();
    let mut count = 0;
    for line in jsonl.lines() {
        count += 1;
        let (got, want) = match serde_json::from_str(line).expect("a corpus record") {
            Record::Kdf { r#in, key, fingerprint: words } => {
                let derived = derive_master_key(&r#in).unwrap();
                let hex: String = derived.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
                (format!("{hex} {}", fingerprint(&derived)), format!("{key} {words}"))
            }
            Record::Site { r#in, out } => (normalize_site(&r#in), out),
            Record::Login { r#in, out } => (normalize_login(&r#in), out),
            Record::Generate { key, config, year, out, error } => {
                let got = match generate(&unhex(&key), &config, year) {
                    Ok(text) => text.to_string(),
                    Err(e) => format!("error: {e}"),
                };
                (got, out.unwrap_or_else(|| format!("error: {}", error.unwrap())))
            }
        };
        if got != want {
            differences.push(format!("{line}\n  Rust gives {got:?}"));
        }
    }
    (count, differences)
}
