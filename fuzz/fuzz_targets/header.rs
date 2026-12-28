#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = passcloud_core::Header::parse(text);
    let _ = passcloud_core::ProfileFile::parse(text);
});
