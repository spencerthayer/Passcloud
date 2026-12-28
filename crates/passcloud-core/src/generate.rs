use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{RootKey, Suite, encode::Fields, login_name, site_name, stream::Stream, words::WORDS};

const SITE_KEY: &str = "passcloud.kmac.v1.site";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PassType {
    Password,
    Pin,
    Username,
    Phrase,
    Pronounceable,
    Diceware,
}

impl PassType {
    pub const ALL: [Self; 6] =
        [Self::Password, Self::Pin, Self::Username, Self::Phrase, Self::Pronounceable, Self::Diceware];

    /// Lengths to offer, in characters, digits or words. Empty when the type has no length setting.
    pub fn lengths(self) -> &'static [u32] {
        match self {
            Self::Password => &[8, 12, 16, 24, 32, 64],
            Self::Pin => &[4, 6, 8],
            Self::Diceware => &[4, 5, 6, 7, 8],
            Self::Username | Self::Phrase | Self::Pronounceable => &[],
        }
    }

    pub fn default_length(self) -> u32 {
        match self {
            Self::Pin => 4,
            Self::Diceware => 6,
            _ => 16,
        }
    }

    /// The name in files and in the derivation.
    fn id(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Pin => "pin",
            Self::Username => "username",
            Self::Phrase => "phrase",
            Self::Pronounceable => "pronounceable",
            Self::Diceware => "diceware",
        }
    }
}

/// Everything that determines a password except the master key and, for yearly ones, the year.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteConfig {
    pub site: String,
    pub login: String,
    pub counter: u64,
    #[serde(rename = "type")]
    pub kind: PassType,
    pub length: u32,
    pub yearly: bool,
    pub unique: bool,
    pub alpha: bool,
    pub numeric: bool,
    /// No two look-alike characters side by side.
    pub separate_lookalikes: bool,
    pub special: bool,
    pub extended: bool,
    /// `www.` is part of the site.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_www: bool,
    /// Capitals in the login count.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact_login: bool,
}

impl SiteConfig {
    /// The default recipe: 16 characters from letters, digits and symbols.
    /// The site as this recipe reads it, and as it is shown.
    pub fn site_name(&self) -> String {
        site_name(&self.site, self.keep_www)
    }

    pub fn new(site: impl Into<String>, login: impl Into<String>) -> Self {
        Self {
            site: site.into(),
            login: login.into(),
            counter: 1,
            kind: PassType::Password,
            length: 16,
            yearly: false,
            unique: true,
            alpha: true,
            numeric: true,
            separate_lookalikes: true,
            special: true,
            extended: false,
            keep_www: false,
            exact_login: false,
        }
    }
}

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SPECIAL: &str = "!@#$%^&*_-=+`~()[]{};:'\",.<>?/\\|";
const EXTENDED: &str = "¡¢£¤¥¦§¨™©®ª°±µ¿×÷";
const LOOKALIKES: &str = "_iIlL1|oO0";

/// Pronounceable words alternate these two. The order is part of the spec.
const VOWEL_UNITS: &[&str] = &["a", "e", "i", "o", "u", "ai", "ea", "ee", "oo", "ou", "io"];
const CONSONANT_UNITS: &[&str] = &[
    "b", "c", "d", "f", "g", "h", "j", "k", "l", "m", "n", "p", "r", "s", "t", "v", "w", "z", "ch", "sh", "th", "ph",
    "st",
];
/// These only sound right before a vowel, so they never end a word.
const ONSET_CLUSTERS: &[&str] = &["br", "cr", "dr", "fr", "gr", "pr", "tr", "bl", "cl", "fl", "pl", "sl"];
const PRONOUNCEABLE_LENGTH: usize = 16;

/// JavaScript's largest exact integer, since the web app holds the counter in a number.
const MAX_COUNTER: u64 = (1 << 53) - 1;

/// A recipe that cannot make a password. Each message is shown to the user as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerateError {
    NoSite,
    BadCounter,
    NoLength,
    NoCharacters,
    TooShort {
        classes: usize,
    },
    TooFewCharacters {
        available: usize,
    },
    BadYear,
    OtherProfile,
    /// The value is another record's.
    Reference,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSite => f.write_str("Enter a site."),
            Self::BadCounter => f.write_str("Counter must be a whole number ≥ 1."),
            Self::NoLength => f.write_str("Pick a length."),
            Self::BadYear => f.write_str("Year must be between 1 and 9999."),
            Self::Reference => f.write_str("This value belongs to another record."),
            Self::OtherProfile => f.write_str("This password was made with another derivation profile."),
            Self::NoCharacters => f.write_str("Enable at least one character set."),
            Self::TooShort { classes } => {
                write!(f, "Length must be at least {classes} for the enabled character sets.")
            }
            Self::TooFewCharacters { available } => write!(
                f,
                "Only {available} distinct characters are enabled; turn off \"No repeats\" or enable more sets."
            ),
        }
    }
}

impl std::error::Error for GenerateError {}

/// The canonical bytes of one recipe: every input that changes the password, and no other.
fn encode(config: &SiteConfig, site: &str, year: i32) -> Result<Vec<u8>, GenerateError> {
    let lengths = config.kind.lengths();
    if !lengths.is_empty() && !lengths.contains(&config.length) {
        return Err(GenerateError::NoLength);
    }
    let year = match config.yearly {
        false => Vec::new(),
        true => u32::try_from(year)
            .ok()
            .filter(|y| (1..=9999).contains(y))
            .ok_or(GenerateError::BadYear)?
            .to_be_bytes()
            .into(),
    };
    let length = if lengths.is_empty() { Vec::new() } else { config.length.to_be_bytes().into() };
    let options = match config.kind {
        PassType::Password => {
            let bits = [
                config.unique,
                config.alpha,
                config.numeric,
                config.separate_lookalikes,
                config.special,
                config.extended,
            ];
            vec![bits.iter().enumerate().fold(0, |all, (i, on)| all | (u8::from(*on) << i))]
        }
        _ => Vec::new(),
    };
    Ok(Fields::new("passcloud.recipe.1")
        .str(Suite::Kmac1.id())
        .str(config.kind.id())
        .str(site)
        .str(&login_name(&config.login, config.exact_login))
        .u64(config.counter)
        .bytes(&year)
        .bytes(&length)
        .bytes(&options)
        .finish())
}

/// The password for one site. `year` matters only when the config is yearly.
///
/// The site key is `KMAC256(root, recipe)`, and every random choice comes from that key's KMACXOF256
/// stream. Only settings that affect a type are in its recipe, so a symbol setting never changes a PIN.
pub fn generate(root: &RootKey, config: &SiteConfig, year: i32) -> Result<Zeroizing<String>, GenerateError> {
    let site = site_name(&config.site, config.keep_www);
    if site.is_empty() {
        return Err(GenerateError::NoSite);
    }
    if !(1..=MAX_COUNTER).contains(&config.counter) {
        return Err(GenerateError::BadCounter);
    }
    let recipe = encode(config, &site, year)?;
    let stream_domain = format!("passcloud.kmac.v1.stream.{}", config.kind.id());
    let mut s = Stream::derive(&*root.key, &recipe, SITE_KEY, &stream_domain);
    let length = config.length as usize;
    let text = match config.kind {
        PassType::Password => return password(&mut s, length, config),
        PassType::Pin => {
            let digits: Vec<char> = DIGITS.chars().collect();
            (0..length).map(|_| s.pick(&digits)).collect()
        }
        PassType::Username => {
            let letters: Vec<char> = LOWER.chars().collect();
            let any: Vec<char> = LOWER.chars().chain(DIGITS.chars()).collect();
            let mut name = String::from(s.pick(&letters));
            let rest = 11 + s.below(5);
            name.extend((0..rest).map(|_| s.pick(&any)));
            name
        }
        PassType::Phrase => {
            let count = 4 + s.below(5);
            let words: Vec<String> = (0..count)
                .map(|_| {
                    let length = 3 + s.below(6);
                    word(&mut s, length)
                })
                .collect();
            format!("{}.", capitalize(&words.join(" ")))
        }
        PassType::Pronounceable => {
            // One 15-letter word would be unpronounceable, so split the letters 5–10 and the rest.
            let first = 5 + s.below(6);
            let one = capitalize(&word(&mut s, first));
            format!("{one} {}", capitalize(&word(&mut s, PRONOUNCEABLE_LENGTH - 1 - first)))
        }
        PassType::Diceware => (0..length).map(|_| s.pick(&WORDS)).collect::<Vec<_>>().join(" "),
    };
    Ok(Zeroizing::new(text))
}

/// A password drawn evenly from all the strings that satisfy the settings: draw a whole candidate, and
/// draw again if it lacks an enabled set or has two look-alikes side by side.
///
/// No position is reserved for any set, so no accepted string is likelier than another. For every offered
/// length and combination of settings, at least one candidate in twenty passes.
fn password(s: &mut Stream, length: usize, config: &SiteConfig) -> Result<Zeroizing<String>, GenerateError> {
    let sets: Vec<Vec<char>> = [
        (config.alpha, LOWER),
        (config.alpha, UPPER),
        (config.numeric, DIGITS),
        (config.special, SPECIAL),
        (config.extended, EXTENDED),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, set)| set.chars().collect())
    .collect();
    if sets.is_empty() {
        return Err(GenerateError::NoCharacters);
    }
    if length < sets.len() {
        return Err(GenerateError::TooShort { classes: sets.len() });
    }
    let pool = sets.concat();
    if config.unique && length > pool.len() {
        return Err(GenerateError::TooFewCharacters { available: pool.len() });
    }
    let is_lookalike = |c: &char| LOOKALIKES.contains(*c);

    let mut draw = Zeroizing::new(Vec::with_capacity(pool.len().max(length)));
    loop {
        draw.clear();
        if config.unique {
            // The first `length` places of a shuffle of the pool.
            draw.extend_from_slice(&pool);
            for i in 0..length {
                let j = i + s.below(pool.len() - i);
                draw.swap(i, j);
            }
            draw.truncate(length);
        } else {
            draw.extend((0..length).map(|_| s.pick(&pool)));
        }
        let complete = sets.iter().all(|set| draw.iter().any(|c| set.contains(c)));
        let apart = !config.separate_lookalikes || !draw.windows(2).any(|w| is_lookalike(&w[0]) && is_lookalike(&w[1]));
        if complete && apart {
            return Ok(Zeroizing::new(draw.iter().collect()));
        }
    }
}

/// A made-up lowercase word of exactly `length` letters that can be said aloud.
fn word(s: &mut Stream, length: usize) -> String {
    let mut word = String::with_capacity(length);
    let mut vowel = s.below(2) == 0;
    while word.len() < length {
        let room = length - word.len();
        let clusters = if !vowel && room > 2 { ONSET_CLUSTERS } else { &[] };
        let units: Vec<&str> = if vowel { VOWEL_UNITS } else { CONSONANT_UNITS }
            .iter()
            .chain(clusters)
            .copied()
            .filter(|unit| unit.len() <= room)
            .collect();
        word.push_str(s.pick(&units));
        vowel = !vowel;
    }
    word
}

/// Uppercases the first letter of ASCII text.
fn capitalize(text: &str) -> String {
    text[..1].to_ascii_uppercase() + &text[1..]
}
