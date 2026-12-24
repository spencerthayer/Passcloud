use std::{collections::HashSet, fmt};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{
    MasterKey, normalize_login, normalize_site,
    stream::{Stream, subkey},
    words::WORDS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PassType {
    Password,
    Pin,
    Username,
    Phrase,
    /// Shown to people as "pronounceable".
    Noun,
    Diceware,
}

impl PassType {
    pub const ALL: [Self; 6] = [Self::Password, Self::Pin, Self::Username, Self::Phrase, Self::Noun, Self::Diceware];

    /// Lengths to offer, in characters, digits or words. Empty when the type has no length setting.
    pub fn lengths(self) -> &'static [u32] {
        match self {
            Self::Password => &[8, 12, 16, 24, 32, 64],
            Self::Pin => &[4, 6, 8],
            Self::Diceware => &[4, 5, 6, 7, 8],
            Self::Username | Self::Phrase | Self::Noun => &[],
        }
    }

    pub fn default_length(self) -> u32 {
        match self {
            Self::Pin => 4,
            Self::Diceware => 6,
            _ => 16,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Pin => "pin",
            Self::Username => "username",
            Self::Phrase => "phrase",
            Self::Noun => "noun",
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
    /// No two look-alike characters side by side. Absent in early v3 data, where the app read it as off.
    #[serde(default)]
    pub separate_lookalikes: bool,
    pub special: bool,
    pub extended: bool,
}

impl SiteConfig {
    /// The default recipe: 16 characters from letters, digits and symbols.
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

/// JavaScript's largest exact integer, and so v3's largest counter.
const MAX_COUNTER: u64 = (1 << 53) - 1;

/// A recipe that cannot make a password. Each message is shown to the user as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerateError {
    NoSite,
    BadCounter,
    NoLength,
    NoCharacters,
    TooShort { classes: usize },
    TooFewCharacters { available: usize },
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSite => f.write_str("Enter a site."),
            Self::BadCounter => f.write_str("Counter must be a whole number ≥ 1."),
            Self::NoLength => f.write_str("Pick a length."),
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

/// The v3 password for one site. `year` matters only when the config is yearly.
///
/// The site key is HMAC-SHA256(master key, JSON context), and every random choice comes from that key's
/// stream. Only settings that affect a type are in its context, so a symbol setting never changes a PIN.
pub fn generate(key: &MasterKey, config: &SiteConfig, year: i32) -> Result<Zeroizing<String>, GenerateError> {
    let site = normalize_site(&config.site);
    if site.is_empty() {
        return Err(GenerateError::NoSite);
    }
    if !(1..=MAX_COUNTER).contains(&config.counter) {
        return Err(GenerateError::BadCounter);
    }
    let mut context: Vec<Value> = vec![
        "passcloud-v3".into(),
        config.kind.id().into(),
        site.into(),
        normalize_login(&config.login).into(),
        config.counter.into(),
        if config.yearly { json!(year) } else { Value::Null },
    ];
    if !config.kind.lengths().is_empty() {
        if config.length == 0 {
            return Err(GenerateError::NoLength);
        }
        context.push(config.length.into());
    }
    if config.kind == PassType::Password {
        context.extend(
            [config.unique, config.alpha, config.numeric, config.separate_lookalikes, config.special, config.extended]
                .map(Value::from),
        );
    }

    let mut s = Stream::new(subkey(key.as_bytes(), &Value::from(context).to_string()));
    let length = config.length as usize;
    let text = match config.kind {
        PassType::Password => password(&mut s, length, config)?,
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
        PassType::Noun => {
            // One 15-letter word would be unpronounceable, so split the letters 5–10 and the rest.
            let first = 5 + s.below(6);
            let one = capitalize(&word(&mut s, first));
            format!("{one} {}", capitalize(&word(&mut s, PRONOUNCEABLE_LENGTH - 1 - first)))
        }
        PassType::Diceware => (0..length).map(|_| s.pick(&WORDS)).collect::<Vec<_>>().join(" "),
    };
    Ok(Zeroizing::new(text))
}

/// One character from every enabled set, the rest from all of them, shuffled.
///
/// With `separate_lookalikes`, at most half are look-alikes, and each goes into its own gap between
/// the other characters, so no two touch.
fn password(s: &mut Stream, length: usize, config: &SiteConfig) -> Result<String, GenerateError> {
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
    let max_lookalikes = if config.separate_lookalikes { length.div_ceil(2) } else { length };
    let mut lookalikes = 0;
    let mut used = HashSet::new();
    let mut out = Vec::with_capacity(length);
    for i in 0..length {
        let options: Vec<char> = sets
            .get(i)
            .unwrap_or(&pool)
            .iter()
            .copied()
            .filter(|c| !(config.unique && used.contains(c)))
            .filter(|c| lookalikes < max_lookalikes || !is_lookalike(c))
            .collect();
        if options.is_empty() {
            return Err(GenerateError::TooFewCharacters { available: pool.len() });
        }
        let c = s.pick(&options);
        lookalikes += usize::from(is_lookalike(&c));
        used.insert(c);
        out.push(c);
    }
    s.shuffle(&mut out);
    if !config.separate_lookalikes {
        return Ok(out.into_iter().collect());
    }

    let (alikes, others): (Vec<char>, Vec<char>) = out.into_iter().partition(is_lookalike);
    let mut gaps: Vec<usize> = (0..=others.len()).collect();
    s.shuffle(&mut gaps);
    gaps.truncate(alikes.len());
    gaps.sort_unstable();
    let mut alikes = gaps.into_iter().zip(alikes).peekable();
    let mut text = String::with_capacity(length * 2);
    for i in 0..=others.len() {
        text.extend(alikes.next_if(|(gap, _)| *gap == i).map(|(_, c)| c));
        text.extend(others.get(i));
    }
    Ok(text)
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
