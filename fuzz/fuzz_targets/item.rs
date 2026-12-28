#![no_main]
use libfuzzer_sys::fuzz_target;
use passcloud_core::{Id, Item, Keys, Memory, ProfileFile, SecurityMode, Session};

fuzz_target!(|text: &str| {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
    let mut session = Session::create_with(keys, &setup).expect("a valid setup");
    // The encrypted file, and the JSON that is inside one once it opens.
    assert!(session.absorb(Id::random(), text).is_err());
    let _ = serde_json::from_str::<Item>(text);
});
