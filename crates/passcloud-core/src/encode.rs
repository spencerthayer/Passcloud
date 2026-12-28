//! The one way Passcloud turns several values into bytes, and its base32.

/// Length-prefixed fields: each is its length as a big-endian `u32`, then its bytes. No two lists of
/// fields give the same bytes.
pub(crate) struct Fields(Vec<u8>);

impl Fields {
    /// Every encoding starts with a name that says what it is.
    pub fn new(name: &str) -> Self {
        // Room for every encoding here, so that one holding a secret leaves no copy behind by growing.
        Self(Vec::with_capacity(512)).str(name)
    }

    pub fn bytes(mut self, value: &[u8]) -> Self {
        let length = u32::try_from(value.len()).expect("a field under 4 GB");
        self.0.extend_from_slice(&length.to_be_bytes());
        self.0.extend_from_slice(value);
        self
    }

    pub fn str(self, value: &str) -> Self {
        self.bytes(value.as_bytes())
    }

    pub fn u32(self, value: u32) -> Self {
        self.bytes(&value.to_be_bytes())
    }

    pub fn u64(self, value: u64) -> Self {
        self.bytes(&value.to_be_bytes())
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// RFC 4648 base32 in lowercase, without padding.
pub(crate) fn base32(bytes: &[u8]) -> String {
    let count = (bytes.len() * 8).div_ceil(5);
    (0..count)
        .map(|i| {
            let at = i * 5 / 8;
            let pair = u16::from_be_bytes([bytes[at], bytes.get(at + 1).copied().unwrap_or(0)]);
            char::from(ALPHABET[usize::from((pair >> (11 - i * 5 % 8)) & 31)])
        })
        .collect()
}

/// The reverse, into exactly `out.len()` bytes. `None` for anything [`base32`] would not have written.
pub(crate) fn unbase32(text: &str, out: &mut [u8]) -> Option<()> {
    if text.len() != (out.len() * 8).div_ceil(5) {
        return None;
    }
    let (mut bits, mut have, mut at) = (0u32, 0, 0);
    for c in text.bytes() {
        let value = ALPHABET.iter().position(|a| *a == c)?;
        bits = (bits << 5) | value as u32;
        have += 5;
        if have >= 8 {
            have -= 8;
            out[at] = (bits >> have) as u8;
            at += 1;
        }
    }
    (bits & ((1 << have) - 1) == 0).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_boundaries_are_part_of_the_bytes() {
        let encode = |a: &str, b: &str| Fields::new("t").str(a).str(b).finish();
        assert_ne!(encode("ab", "c"), encode("a", "bc"));
        assert_eq!(encode("a", ""), [0, 0, 0, 1, b't', 0, 0, 0, 1, b'a', 0, 0, 0, 0]);
    }

    #[test]
    fn base32_round_trips_and_refuses_other_spellings() {
        // RFC 4648 section 10.
        assert_eq!(base32(b"foobar"), "mzxw6ytboi");
        let mut out = [0; 6];
        assert_eq!((unbase32("mzxw6ytboi", &mut out), &out), (Some(()), b"foobar"));
        for bad in ["mzxw6ytboj", "mzxw6ytbo", "MZXW6YTBOI", "mzxw6ytbo1"] {
            assert_eq!(unbase32(bad, &mut out), None, "{bad}");
        }
    }
}
