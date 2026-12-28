#![no_main]
use libfuzzer_sys::fuzz_target;
use passcloud_core::{Keys, Memory, ProfileFile, SecurityMode, Session, Source};

fuzz_target!(|text: &str| {
    let _ = Source::parse(text);
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
    let mut session = Session::create_with(keys, &setup).expect("a valid setup");
    // No credentials: nothing here may run Argon2id.
    assert!(session.import(text, 0, None).is_err());
});
