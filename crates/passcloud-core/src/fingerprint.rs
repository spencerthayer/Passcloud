use crate::{
    MasterKey,
    stream::{Stream, subkey},
    words::WORDS,
};

/// Two words that identify a master key, so a mistyped master password is easy to spot.
pub fn fingerprint(key: &MasterKey) -> String {
    let mut s = Stream::new(subkey(key.as_bytes(), "passcloud-v3/fingerprint"));
    let first = s.pick(&WORDS);
    format!("{first} {}", s.pick(&WORDS))
}
