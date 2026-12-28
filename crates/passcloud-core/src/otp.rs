//! One-time codes: HOTP (RFC 4226), TOTP (RFC 6238) and `otpauth://` URIs. The secret is wiped when
//! dropped and never printed. The core reads no clock: the time is always passed in.

use std::fmt::{self, Write};

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use zeroize::{Zeroize, Zeroizing};

use crate::encode::base32;

/// Bytes of a decoded secret.
const MAX_SECRET: usize = 512;
const MAX_URI: usize = 4096;
/// Characters of an issuer or account name.
const MAX_NAME: usize = 256;
const MAX_PERIOD: u32 = 3600;

/// The hash inside HMAC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Algorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

impl Algorithm {
    const ALL: [Self; 3] = [Self::Sha1, Self::Sha256, Self::Sha512];

    /// The name in `otpauth://` URIs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha512 => "SHA512",
        }
    }
}

/// What moves the code on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Factor {
    /// Time, in steps of `period` seconds since 1970.
    Totp { period: u32 },
    /// A counter that the caller advances and saves after each use.
    Hotp { counter: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpError {
    NotOtpUri,
    Malformed,
    BadSecret,
    BadAlgorithm,
    BadDigits,
    BadPeriod,
    BadCounter,
    BadName,
}

impl fmt::Display for OtpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotOtpUri => "Not a one-time code address (otpauth://totp/… or otpauth://hotp/…).",
            Self::Malformed => "The one-time code address is damaged.",
            Self::BadSecret => "The one-time code secret is missing or is not base32.",
            Self::BadAlgorithm => "The algorithm must be SHA1, SHA256 or SHA512.",
            Self::BadDigits => "A code has 6, 7 or 8 digits.",
            Self::BadPeriod => "The period must be from 1 to 3600 seconds.",
            Self::BadCounter => "The counter is missing or is not a whole number.",
            Self::BadName => "The issuer or account name is too long or holds control characters.",
        })
    }
}

impl std::error::Error for OtpError {}

/// A code to type, and for TOTP how long it stays valid.
pub struct Code {
    pub digits: Zeroizing<String>,
    pub seconds_left: Option<u32>,
}

/// One TOTP or HOTP credential. The names are only labels.
#[derive(Clone, PartialEq, Eq)]
pub struct Otp {
    secret: Zeroizing<Vec<u8>>,
    algorithm: Algorithm,
    digits: u8,
    factor: Factor,
    pub issuer: String,
    pub account: String,
}

impl fmt::Debug for Otp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Otp")
            .field("algorithm", &self.algorithm)
            .field("digits", &self.digits)
            .field("factor", &self.factor)
            .field("issuer", &self.issuer)
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

/// The bytes of a base32 secret as people paste it: any case, with or without spaces and padding.
pub fn decode_secret(text: &str) -> Result<Zeroizing<Vec<u8>>, OtpError> {
    if text.len() > MAX_URI {
        return Err(OtpError::BadSecret);
    }
    // Sized once, so that growing leaves no copy behind.
    let mut bytes = Zeroizing::new(Vec::with_capacity(text.len() * 5 / 8));
    let (mut bits, mut have, mut padded) = (0u32, 0, false);
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        let value = match c {
            'a'..='z' => c as u32 - 'a' as u32,
            'A'..='Z' => c as u32 - 'A' as u32,
            '2'..='7' => c as u32 - '2' as u32 + 26,
            '=' => {
                padded = true;
                continue;
            }
            _ => return Err(OtpError::BadSecret),
        };
        if padded {
            return Err(OtpError::BadSecret);
        }
        bits = (bits << 5) | value;
        have += 5;
        if have >= 8 {
            have -= 8;
            bytes.push((bits >> have) as u8);
        }
    }
    // Left-over bits are dropped, as authenticator apps do.
    if bytes.is_empty() || bytes.len() > MAX_SECRET {
        return Err(OtpError::BadSecret);
    }
    Ok(bytes)
}

/// RFC 4226 section 5.3: 31 bits of the MAC of the counter.
fn truncated<M: Mac + KeyInit>(secret: &[u8], counter: u64) -> u32 {
    let mut mac = <M as KeyInit>::new_from_slice(secret).expect("HMAC takes a key of any length");
    mac.update(&counter.to_be_bytes());
    let mut tag = mac.finalize().into_bytes();
    let at = usize::from(tag[tag.len() - 1] & 15);
    let value = u32::from_be_bytes([tag[at], tag[at + 1], tag[at + 2], tag[at + 3]]) & 0x7fff_ffff;
    tag.as_mut_slice().zeroize();
    value
}

impl Otp {
    pub fn new(secret: Zeroizing<Vec<u8>>, algorithm: Algorithm, digits: u8, factor: Factor) -> Result<Self, OtpError> {
        if secret.is_empty() || secret.len() > MAX_SECRET {
            return Err(OtpError::BadSecret);
        }
        if !(6..=8).contains(&digits) {
            return Err(OtpError::BadDigits);
        }
        if matches!(factor, Factor::Totp { period } if !(1..=MAX_PERIOD).contains(&period)) {
            return Err(OtpError::BadPeriod);
        }
        Ok(Self { secret, algorithm, digits, factor, issuer: String::new(), account: String::new() })
    }

    pub fn algorithm(&self) -> Algorithm {
        self.algorithm
    }

    pub fn digits(&self) -> u8 {
        self.digits
    }

    pub fn factor(&self) -> Factor {
        self.factor
    }

    /// The code at `now_seconds` since 1970. HOTP ignores the time and uses its counter.
    pub fn code(&self, now_seconds: u64) -> Code {
        let (counter, seconds_left) = match self.factor {
            Factor::Totp { period } => {
                let step = u64::from(period);
                (now_seconds / step, Some(period - (now_seconds % step) as u32))
            }
            Factor::Hotp { counter } => (counter, None),
        };
        let value = match self.algorithm {
            Algorithm::Sha1 => truncated::<Hmac<Sha1>>(&self.secret, counter),
            Algorithm::Sha256 => truncated::<Hmac<Sha256>>(&self.secret, counter),
            Algorithm::Sha512 => truncated::<Hmac<Sha512>>(&self.secret, counter),
        };
        let width = usize::from(self.digits);
        let digits = format!("{:0width$}", value % 10u32.pow(self.digits.into()));
        Code { digits: Zeroizing::new(digits), seconds_left }
    }

    /// Moves a HOTP counter past a used code. TOTP is unchanged.
    pub fn advance(&mut self) {
        if let Factor::Hotp { counter } = &mut self.factor {
            *counter = counter.saturating_add(1);
        }
    }

    /// Reads `otpauth://totp/Issuer:account?secret=…`. Unknown parameters are ignored; repeated or
    /// out-of-range ones are refused.
    pub fn parse_uri(uri: &str) -> Result<Self, OtpError> {
        let uri = uri.trim();
        if uri.len() > MAX_URI || uri.contains(|c: char| c.is_control() || c == '#') {
            return Err(OtpError::Malformed);
        }
        let (scheme, rest) = uri.split_once("://").ok_or(OtpError::NotOtpUri)?;
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (kind, label) = path.split_once('/').unwrap_or((path, ""));
        let hotp = kind.eq_ignore_ascii_case("hotp");
        if !scheme.eq_ignore_ascii_case("otpauth") || !(hotp || kind.eq_ignore_ascii_case("totp")) {
            return Err(OtpError::NotOtpUri);
        }

        const KEYS: [&str; 6] = ["secret", "algorithm", "digits", "period", "counter", "issuer"];
        let mut values: [Option<Zeroizing<String>>; 6] = Default::default();
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = decode(key)?;
            if let Some(at) = KEYS.iter().position(|k| k.eq_ignore_ascii_case(&key))
                && values[at].replace(decode(value)?).is_some()
            {
                return Err(OtpError::Malformed);
            }
        }
        let [secret, algorithm, digits, period, counter, issuer] = values;

        let secret = decode_secret(secret.as_deref().ok_or(OtpError::BadSecret)?)?;
        let algorithm = match algorithm {
            Some(name) => Algorithm::ALL
                .into_iter()
                .find(|a| a.name().eq_ignore_ascii_case(&name))
                .ok_or(OtpError::BadAlgorithm)?,
            None => Algorithm::Sha1,
        };
        let digits = match digits {
            Some(text) => number(&text).and_then(|n| u8::try_from(n).ok()).ok_or(OtpError::BadDigits)?,
            None => 6,
        };
        let factor = if hotp {
            Factor::Hotp { counter: counter.and_then(|t| number(&t)).ok_or(OtpError::BadCounter)? }
        } else {
            let period = match period {
                Some(text) => number(&text).and_then(|n| u32::try_from(n).ok()).ok_or(OtpError::BadPeriod)?,
                None => 30,
            };
            Factor::Totp { period }
        };

        let label = decode(label)?;
        let (prefix, account) = label.split_once(':').unwrap_or(("", &label));
        let issuer = issuer.as_deref().map(String::as_str).filter(|i| !i.is_empty()).unwrap_or(prefix);
        let account = account.trim_start();
        if [issuer, account].iter().any(|n| n.chars().count() > MAX_NAME || n.contains(char::is_control)) {
            return Err(OtpError::BadName);
        }
        let mut otp = Self::new(secret, algorithm, digits, factor)?;
        otp.issuer = issuer.to_owned();
        otp.account = account.to_owned();
        Ok(otp)
    }

    /// The URI to show as a QR code or export. It holds the secret.
    pub fn to_uri(&self) -> Zeroizing<String> {
        let mut secret = Zeroizing::new(base32(&self.secret));
        secret.make_ascii_uppercase();
        let size = 128 + secret.len() + 3 * (2 * self.issuer.len() + self.account.len());
        let mut uri = Zeroizing::new(String::with_capacity(size));
        let kind = match self.factor {
            Factor::Totp { .. } => "totp",
            Factor::Hotp { .. } => "hotp",
        };
        uri.extend(["otpauth://", kind, "/"]);
        // The first colon of a label ends the issuer, so an issuer holding one goes in the parameter only,
        // and an account holding one needs an empty issuer in front.
        let prefix = if !self.issuer.is_empty() && !self.issuer.contains(':') {
            Some(self.issuer.as_str())
        } else {
            self.account.contains(':').then_some("")
        };
        if let Some(prefix) = prefix {
            encode(prefix, &mut uri);
            uri.push(':');
        }
        encode(&self.account, &mut uri);
        uri.extend(["?secret=", &secret]);
        if !self.issuer.is_empty() {
            uri.push_str("&issuer=");
            encode(&self.issuer, &mut uri);
        }
        let _ = write!(*uri, "&algorithm={}&digits={}", self.algorithm.name(), self.digits);
        let _ = match self.factor {
            Factor::Totp { period } => write!(*uri, "&period={period}"),
            Factor::Hotp { counter } => write!(*uri, "&counter={counter}"),
        };
        uri
    }
}

/// Decimal digits only: no sign, no spaces.
fn number(text: &str) -> Option<u64> {
    text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse().ok()).flatten()
}

/// Percent-decoding. `+` stays a plus.
fn decode(text: &str) -> Result<Zeroizing<String>, OtpError> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len()));
    let mut bytes = text.bytes();
    let hex = |b: Option<u8>| b.and_then(|b| char::from(b).to_digit(16)).ok_or(OtpError::Malformed);
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' { (hex(bytes.next())? * 16 + hex(bytes.next())?) as u8 } else { b });
    }
    String::from_utf8(std::mem::take(&mut *out)).map(Zeroizing::new).map_err(|_| OtpError::Malformed)
}

fn encode(text: &str, out: &mut String) {
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: &[u8] = b"1234567890123456789012345678901234567890123456789012345678901234";

    fn otp(length: usize, algorithm: Algorithm, digits: u8, factor: Factor) -> Otp {
        Otp::new(Zeroizing::new(SEED[..length].to_vec()), algorithm, digits, factor).unwrap()
    }

    #[test]
    fn rfc4226_appendix_d() {
        let mut hotp = otp(20, Algorithm::Sha1, 6, Factor::Hotp { counter: 0 });
        for expected in
            ["755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871", "520489"]
        {
            let code = hotp.code(12_345);
            assert_eq!((code.digits.as_str(), code.seconds_left), (expected, None));
            hotp.advance();
        }
        assert_eq!(hotp.factor(), Factor::Hotp { counter: 10 });
    }

    #[test]
    fn rfc6238_appendix_b() {
        let table = [
            (59, ["94287082", "46119246", "90693936"]),
            (1_111_111_109, ["07081804", "68084774", "25091201"]),
            (1_111_111_111, ["14050471", "67062674", "99943326"]),
            (1_234_567_890, ["89005924", "91819424", "93441116"]),
            (2_000_000_000, ["69279037", "90698825", "38618901"]),
            (20_000_000_000, ["65353130", "77737706", "47863826"]),
        ];
        for (time, expected) in table {
            for ((length, algorithm), expected) in [20, 32, 64].into_iter().zip(Algorithm::ALL).zip(expected) {
                let totp = otp(length, algorithm, 8, Factor::Totp { period: 30 });
                assert_eq!(totp.code(time).digits.as_str(), expected, "{algorithm:?} at {time}");
            }
        }
    }

    #[test]
    fn seconds_left_counts_down_to_the_next_step() {
        let totp = otp(20, Algorithm::Sha1, 6, Factor::Totp { period: 30 });
        for (now, left) in [(0, 30), (1, 29), (29, 1), (30, 30), (u64::MAX, 15)] {
            assert_eq!(totp.code(now).seconds_left, Some(left), "{now}");
        }
    }

    #[test]
    fn secrets_are_read_as_people_paste_them() {
        for typed in ["MZXW6YTBOI", "mzxw 6ytb oi", " MzXw6yTbOi======\n"] {
            assert_eq!(&**decode_secret(typed).unwrap(), b"foobar", "{typed}");
        }
        let long = "A".repeat(MAX_URI);
        for bad in ["", "  ", "====", "A", "MZXW0", "MZ=XW", "MZXW-6YTB", "é", &long] {
            assert_eq!(decode_secret(bad).err(), Some(OtpError::BadSecret), "{bad}");
        }
    }

    #[test]
    fn a_uri_from_a_provider_is_read() {
        let uri = "otpauth://totp/ACME%20Co:%20john.doe@email.com?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ\
                   &issuer=ACME%20Co&algorithm=SHA256&digits=7&period=60&image=https%3A%2F%2Fx.test%2Fa.png";
        let otp = Otp::parse_uri(uri).unwrap();
        assert_eq!((otp.issuer.as_str(), otp.account.as_str()), ("ACME Co", "john.doe@email.com"));
        assert_eq!((otp.algorithm(), otp.digits()), (Algorithm::Sha256, 7));
        assert_eq!(otp.factor(), Factor::Totp { period: 60 });

        let plain = Otp::parse_uri("OTPAUTH://TOTP/Example%3Aalice?secret=mzxw6ytboi").unwrap();
        assert_eq!((plain.issuer.as_str(), plain.account.as_str()), ("Example", "alice"));
        assert_eq!((plain.algorithm(), plain.digits()), (Algorithm::Sha1, 6));
        assert_eq!(plain.factor(), Factor::Totp { period: 30 });
    }

    #[test]
    fn uris_round_trip() {
        for (issuer, account) in [
            ("", ""),
            ("", "alice@example.com"),
            ("Big Co & Sons", "a b+c?d=e#f/g%h"),
            ("Zürich", "jürg"),
            ("a:b", "c"),
            ("a:b", "c:d"),
            ("", "c:d"),
            ("x", "c:d"),
        ] {
            for factor in [Factor::Totp { period: 45 }, Factor::Hotp { counter: u64::MAX }] {
                let mut before = otp(32, Algorithm::Sha512, 8, factor);
                before.issuer = issuer.into();
                before.account = account.into();
                let uri = before.to_uri();
                assert_eq!(Otp::parse_uri(&uri), Ok(before), "{}", *uri);
            }
        }
    }

    #[test]
    fn bad_uris_are_refused() {
        use OtpError::*;
        let cases = [
            ("https://totp/a?secret=MZXW6", NotOtpUri),
            ("otpauth://motp/a?secret=MZXW6", NotOtpUri),
            ("otpauth:totp/a?secret=MZXW6", NotOtpUri),
            ("otpauth://totp/a", BadSecret),
            ("otpauth://totp/a?secret=", BadSecret),
            ("otpauth://totp/a?secret=18", BadSecret),
            ("otpauth://totp/a?secret=MZXW6&secret=MZXW6", Malformed),
            ("otpauth://totp/a%2?secret=MZXW6", Malformed),
            ("otpauth://totp/a%FF?secret=MZXW6", Malformed),
            ("otpauth://totp/a?secret=MZXW6#x", Malformed),
            ("otpauth://totp/a%00?secret=MZXW6", BadName),
            ("otpauth://totp/a?secret=MZXW6&algorithm=MD5", BadAlgorithm),
            ("otpauth://totp/a?secret=MZXW6&digits=5", BadDigits),
            ("otpauth://totp/a?secret=MZXW6&digits=9", BadDigits),
            ("otpauth://totp/a?secret=MZXW6&digits=262", BadDigits),
            ("otpauth://totp/a?secret=MZXW6&period=0", BadPeriod),
            ("otpauth://totp/a?secret=MZXW6&period=3601", BadPeriod),
            ("otpauth://totp/a?secret=MZXW6&period=+30", BadPeriod),
            ("otpauth://totp/a?secret=MZXW6&period=", BadPeriod),
            ("otpauth://hotp/a?secret=MZXW6", BadCounter),
            ("otpauth://hotp/a?secret=MZXW6&counter=-1", BadCounter),
            ("otpauth://hotp/a?secret=MZXW6&counter=18446744073709551616", BadCounter),
        ];
        for (uri, error) in cases {
            assert_eq!(Otp::parse_uri(uri).err(), Some(error), "{uri}");
        }
        let name = format!("otpauth://totp/{}?secret=MZXW6", "a".repeat(MAX_NAME + 1));
        assert_eq!(Otp::parse_uri(&name).err(), Some(BadName));
        let huge = format!("otpauth://totp/a?secret=MZXW6&x={}", "a".repeat(MAX_URI));
        assert_eq!(Otp::parse_uri(&huge).err(), Some(Malformed));
    }

    #[test]
    fn printing_does_not_show_the_secret() {
        let printed = format!("{:?}", otp(20, Algorithm::Sha1, 6, Factor::Totp { period: 30 }));
        assert!(!printed.contains("secret") && !printed.contains("49, 50"), "{printed}");
    }
}
