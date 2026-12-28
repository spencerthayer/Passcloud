//! Random values for fields that are stored, as opposed to the derived passwords of `generate`. Every
//! choice comes from the operating system and is uniform.

use std::fmt::{self, Write};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use zeroize::Zeroizing;

use crate::{encode::base32, words::WORDS};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*_-=+`~()[]{};:'\",.<>?/\\|";
/// No `0`, `1`, `i`, `l` or `o`: recovery codes are copied by hand.
const CODE: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";

const PASSWORD: (usize, usize) = (4, 512);
const PASSPHRASE: (usize, usize) = (3, 64);
const SEPARATOR: (usize, usize) = (0, 8);
const PIN: (usize, usize) = (3, 64);
const BITS: (usize, usize) = (8, 4096);
const CODES: (usize, usize) = (1, 100);
const CODE_LENGTH: (usize, usize) = (8, 64);
/// Characters of a recovery code between dashes.
const GROUP: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RandomError {
    /// A length or count outside what is allowed.
    Length { min: usize, max: usize },
    /// No set is chosen, or every character of a chosen set is excluded.
    NoCharacters,
}

impl fmt::Display for RandomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length { min, max } => write!(f, "Choose a number from {min} to {max}."),
            Self::NoCharacters => f.write_str("Choose at least one kind of character, and do not exclude all of it."),
        }
    }
}

impl std::error::Error for RandomError {}

/// The character sets of a password. A password holds at least one of each chosen set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Characters {
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    /// Characters never to use, such as `Il1O0`.
    pub exclude: String,
}

impl Default for Characters {
    fn default() -> Self {
        Self { lowercase: true, uppercase: true, digits: true, symbols: true, exclude: String::new() }
    }
}

/// How the random bytes of a token are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// Lowercase.
    Hex,
    /// RFC 4648, lowercase, no padding.
    Base32,
    /// URL-safe, no padding.
    Base64Url,
}

fn within(value: usize, (min, max): (usize, usize)) -> Result<(), RandomError> {
    if (min..=max).contains(&value) { Ok(()) } else { Err(RandomError::Length { min, max }) }
}

fn fill(bytes: &mut [u8]) {
    getrandom::fill(bytes).expect("the system has random numbers");
}

/// Unbiased number in `0..n`, by rejection sampling. `n` is from 1 to `u32::MAX`.
fn below(n: usize) -> usize {
    let n = u32::try_from(n).expect("a small range");
    let limit = u32::MAX - u32::MAX % n;
    loop {
        let x = getrandom::u32().expect("the system has random numbers");
        if x < limit {
            return (x % n) as usize;
        }
    }
}

fn pick(pool: &[u8]) -> char {
    char::from(pool[below(pool.len())])
}

/// A password drawn evenly from all strings of `length` that hold every chosen set: a candidate that
/// lacks one is drawn again, so no position is reserved.
pub fn password(length: usize, characters: &Characters) -> Result<Zeroizing<String>, RandomError> {
    within(length, PASSWORD)?;
    let mut pool = Vec::new();
    let mut sets = Vec::new();
    for (on, set) in [
        (characters.lowercase, LOWER),
        (characters.uppercase, UPPER),
        (characters.digits, DIGITS),
        (characters.symbols, SYMBOLS),
    ] {
        if on {
            let start = pool.len();
            pool.extend(set.bytes().filter(|b| !characters.exclude.contains(char::from(*b))));
            if pool.len() == start {
                return Err(RandomError::NoCharacters);
            }
            sets.push(start..pool.len());
        }
    }
    if sets.is_empty() {
        return Err(RandomError::NoCharacters);
    }
    let mut draw = Zeroizing::new(String::with_capacity(length));
    loop {
        draw.clear();
        draw.extend((0..length).map(|_| pick(&pool)));
        if sets.iter().all(|set| draw.bytes().any(|b| pool[set.clone()].contains(&b))) {
            return Ok(draw);
        }
    }
}

/// Diceware words from the EFF large list, about 12.9 bits each.
pub fn passphrase(words: usize, separator: &str, capitalize: bool) -> Result<Zeroizing<String>, RandomError> {
    within(words, PASSPHRASE)?;
    within(separator.chars().count(), SEPARATOR)?;
    // The longest word has nine letters. Sized once, so that growing leaves no copy behind.
    let mut text = Zeroizing::new(String::with_capacity(words * (9 + separator.len())));
    for i in 0..words {
        if i > 0 {
            text.push_str(separator);
        }
        let start = text.len();
        text.push_str(WORDS[below(WORDS.len())]);
        if capitalize {
            text[start..start + 1].make_ascii_uppercase();
        }
    }
    Ok(text)
}

/// Decimal digits, leading zeros included.
pub fn pin(length: usize) -> Result<Zeroizing<String>, RandomError> {
    within(length, PIN)?;
    let mut text = Zeroizing::new(String::with_capacity(length));
    text.extend((0..length).map(|_| pick(DIGITS.as_bytes())));
    Ok(text)
}

/// A key or token of `bits` random bits, rounded up to whole bytes.
pub fn token(bits: usize, encoding: Encoding) -> Result<Zeroizing<String>, RandomError> {
    within(bits, BITS)?;
    let mut bytes = Zeroizing::new(vec![0; bits.div_ceil(8)]);
    fill(&mut bytes);
    Ok(Zeroizing::new(match encoding {
        Encoding::Hex => {
            let mut text = String::with_capacity(bytes.len() * 2);
            for b in bytes.iter() {
                let _ = write!(text, "{b:02x}");
            }
            text
        }
        Encoding::Base32 => base32(&bytes),
        Encoding::Base64Url => BASE64_URL_SAFE_NO_PAD.encode(&*bytes),
    }))
}

/// A set of single-use recovery codes: `count` codes of `length` characters, in groups of five.
pub fn recovery_codes(count: usize, length: usize) -> Result<Vec<Zeroizing<String>>, RandomError> {
    within(count, CODES)?;
    within(length, CODE_LENGTH)?;
    let code = || {
        let mut text = Zeroizing::new(String::with_capacity(length + length / GROUP));
        for i in 0..length {
            if i > 0 && i % GROUP == 0 {
                text.push('-');
            }
            text.push(pick(CODE));
        }
        text
    };
    Ok((0..count).map(|_| code()).collect())
}

/// A version 4 UUID.
pub fn uuid() -> String {
    let mut bytes = [0; 16];
    fill(&mut bytes);
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let mut text = String::with_capacity(36);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        let _ = write!(text, "{b:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn length<T>(min: usize, max: usize) -> Result<T, RandomError> {
        Err(RandomError::Length { min, max })
    }

    #[test]
    fn every_number_below_the_bound_comes_up() {
        assert_eq!(below(1), 0);
        let mut seen = [false; 7];
        for _ in 0..500 {
            seen[below(7)] = true;
        }
        assert_eq!(seen, [true; 7]);
    }

    #[test]
    fn a_password_holds_every_chosen_set_and_nothing_excluded() {
        let all = Characters::default();
        for _ in 0..50 {
            let text = password(4, &all).unwrap();
            for set in [LOWER, UPPER, DIGITS, SYMBOLS] {
                assert!(text.chars().any(|c| set.contains(c)), "{}", *text);
            }
        }
        let narrow =
            Characters { uppercase: false, symbols: false, exclude: "abc012é".into(), ..Characters::default() };
        let text = password(512, &narrow).unwrap();
        assert_eq!(text.len(), 512);
        assert!(text.bytes().all(|b| (b'd'..=b'z').contains(&b) || (b'3'..=b'9').contains(&b)), "{}", *text);
    }

    #[test]
    fn a_password_that_cannot_be_made_is_refused() {
        let all = Characters::default();
        assert_eq!(password(3, &all), length(4, 512));
        assert_eq!(password(513, &all), length(4, 512));
        let none = Characters { lowercase: false, uppercase: false, digits: false, symbols: false, ..all.clone() };
        assert_eq!(password(8, &none), Err(RandomError::NoCharacters));
        let no_digits = Characters { exclude: DIGITS.into(), ..all };
        assert_eq!(password(8, &no_digits), Err(RandomError::NoCharacters));
    }

    #[test]
    fn passphrases_are_listed_words() {
        let text = passphrase(64, " / ", false).unwrap();
        let words: Vec<&str> = text.split(" / ").collect();
        assert_eq!(words.len(), 64);
        assert!(words.iter().all(|w| WORDS.contains(w)), "{}", *text);
        let capital = passphrase(3, ".", true).unwrap();
        for word in capital.split('.') {
            assert!(word.starts_with(|c: char| c.is_ascii_uppercase()), "{word}");
            assert!(WORDS.contains(&word.to_ascii_lowercase().as_str()), "{word}");
        }
        assert_eq!(passphrase(2, " ", false), length(3, 64));
        assert_eq!(passphrase(65, " ", false), length(3, 64));
        assert_eq!(passphrase(4, "123456789", false), length(0, 8));
    }

    #[test]
    fn pins_are_digits() {
        let text = pin(64).unwrap();
        assert!(text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit()), "{}", *text);
        assert_eq!(pin(2), length(3, 64));
        assert_eq!(pin(65), length(3, 64));
    }

    #[test]
    fn tokens_carry_the_asked_bits() {
        for (encoding, size, extra) in
            [(Encoding::Hex, 64, ""), (Encoding::Base32, 52, ""), (Encoding::Base64Url, 43, "-_")]
        {
            let text = token(256, encoding).unwrap();
            assert_eq!(text.len(), size, "{encoding:?}");
            assert!(text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c)), "{}", *text);
            assert_ne!(text, token(256, encoding).unwrap());
        }
        assert_eq!(token(9, Encoding::Hex).unwrap().len(), 4);
        assert_eq!(token(7, Encoding::Hex), length(8, 4096));
        assert_eq!(token(usize::MAX, Encoding::Hex), length(8, 4096));
    }

    #[test]
    fn recovery_codes_are_grouped_and_distinct() {
        let codes = recovery_codes(10, 12).unwrap();
        assert_eq!(codes.len(), 10);
        for (i, code) in codes.iter().enumerate() {
            let groups: Vec<usize> = code.split('-').map(str::len).collect();
            assert_eq!(groups, [5, 5, 2], "{}", **code);
            assert!(code.bytes().all(|b| b == b'-' || CODE.contains(&b)), "{}", **code);
            assert!(!codes[..i].contains(code));
        }
        assert_eq!(recovery_codes(0, 10), length(1, 100));
        assert_eq!(recovery_codes(101, 10), length(1, 100));
        assert_eq!(recovery_codes(1, 7), length(8, 64));
    }

    #[test]
    fn uuids_are_version_4() {
        for _ in 0..32 {
            let text = uuid();
            let parts: Vec<usize> = text.split('-').map(str::len).collect();
            assert_eq!(parts, [8, 4, 4, 4, 12], "{text}");
            assert!(text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-')), "{text}");
            assert!(&text[14..15] == "4" && "89ab".contains(&text[19..20]), "{text}");
        }
    }
}
