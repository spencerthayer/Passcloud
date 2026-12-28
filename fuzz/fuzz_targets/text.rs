#![no_main]
use libfuzzer_sys::fuzz_target;
use passcloud_core::{Id, RecoverySecret, RootKey, SiteConfig, generate, normalize_login, normalize_site};

fuzz_target!(|input: (&str, &str, u64, i32)| {
    let (site, login, counter, year) = input;
    let _ = RecoverySecret::parse(site);
    normalize_site(site);
    normalize_login(login);
    let root = RootKey::from_bytes(Id::random(), [1; 64]);
    let _ = generate(&root, &SiteConfig { counter, yearly: true, ..SiteConfig::new(site, login) }, year);
});
