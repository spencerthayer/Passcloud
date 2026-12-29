//! Checks values against their field definitions. Input is untrusted: work is bounded, and no message repeats
//! a value.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value};

use crate::{
    date::parse_date,
    field_types::Format,
    schema::{Check, Condition, FieldDef, Interface, Rule, Storage},
};

/// Nesting of sub-fields and of conditions.
const MAX_DEPTH: usize = 16;
/// Entries of one list.
const MAX_ITEMS: usize = 10_000;
/// Bytes of text given to a format or a pattern.
const MAX_CHECKED: usize = 10_000;
const MAX_PATTERN: usize = 200;
const MAX_COMPILED: usize = 1 << 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// A field ID, or a path into it: `servers[1].port`.
    pub field: String,
    pub message: String,
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

/// The shape, format and rules of one value. Required, sub-fields and cross-field rules are
/// [`validate`]'s. Empty values pass.
pub fn check_value(def: &FieldDef, value: &Value, today: i64) -> Vec<String> {
    let mut out = Vec::new();
    if is_empty(value) || def.formula.is_some() || def.storage() == Storage::Computed {
        return out;
    }
    if def.repeated {
        match value.as_array() {
            Some(items) if items.len() <= MAX_ITEMS => {
                for item in items.iter().filter(|item| !is_empty(item)) {
                    check_one(def, item, today, &mut out);
                }
            }
            Some(_) => out.push("Too many entries.".into()),
            None => out.push("Expected a list.".into()),
        }
    } else {
        check_one(def, value, today, &mut out);
    }
    out.dedup();
    out
}

fn check_one(def: &FieldDef, value: &Value, today: i64, out: &mut Vec<String>) {
    if let Err(message) = shape(def, value).and_then(|()| format(def.field_type().format, value, today)) {
        out.push(message.into());
        return;
    }
    // Choices and limits of the editor.
    let storage = def.storage();
    let choices = &def.options.choices;
    if !choices.is_empty() {
        let selects = match def.interface() {
            Interface::Dropdown
            | Interface::Radio
            | Interface::Checkboxes
            | Interface::Cards
            | Interface::MultiSelect => value.is_string() || (storage == Storage::List && def.fields.is_empty()),
            Interface::Tree => matches!(storage, Storage::Text | Storage::LongText),
            _ => false,
        };
        if selects && !items(value).all(|v| v.as_str().is_some_and(|s| choices.iter().any(|c| c == s))) {
            out.push("Not one of the choices.".into());
        }
    }
    if matches!(storage, Storage::Integer | Storage::Decimal | Storage::Duration)
        && let Some(n) = number(value)
    {
        if def.options.min.is_some_and(|min| n < min) {
            out.push("Too small.".into());
        }
        if def.options.max.is_some_and(|max| n > max) {
            out.push("Too large.".into());
        }
    }
    for check in &def.checks {
        apply(def, check, value, out);
    }
}

/// The entries of a list, or the value itself.
fn items(value: &Value) -> impl Iterator<Item = &Value> {
    match value {
        Value::Array(a) => a.as_slice(),
        other => std::slice::from_ref(other),
    }
    .iter()
}

fn shape(def: &FieldDef, value: &Value) -> Result<(), &'static str> {
    let text = |ok: fn(&str) -> bool, message| value.as_str().filter(|s| ok(s)).map(drop).ok_or(message);
    let require = |ok: bool, message| if ok { Ok(()) } else { Err(message) };
    match def.storage() {
        Storage::Text | Storage::LongText => require(value.is_string(), "Expected text."),
        Storage::Integer => require(value.is_i64() || value.is_u64(), "Expected a whole number."),
        Storage::Decimal => require(value.is_number() || value.as_str().is_some_and(is_decimal), "Expected a number."),
        Storage::Boolean => require(value.is_boolean(), "Expected yes or no."),
        Storage::TriState => require(value.is_boolean() || value == "unknown", "Expected yes, no or unknown."),
        Storage::Date => text(|s| calendar_date(s).is_some(), "Enter a date as YYYY-MM-DD."),
        Storage::Time => text(|s| time(s).is_some(), "Enter a time as HH:MM."),
        Storage::DateTime => text(|s| date_time(s).is_some(), "Enter a date and time with a time zone."),
        Storage::Month => text(|s| month(s).is_some(), "Enter a month as YYYY-MM."),
        Storage::Duration => require(value.is_u64(), "Expected a number of seconds."),
        Storage::Json | Storage::Computed => Ok(()),
        Storage::List => match value.as_array() {
            Some(a) if a.len() > MAX_ITEMS => Err("Too many entries."),
            Some(a) => require(def.fields.is_empty() || a.iter().all(Value::is_object), "Expected a list of entries."),
            None => Err("Expected a list."),
        },
        Storage::Object => require(value.is_object(), "Expected named values."),
        Storage::Binary => require(value.as_str().is_some_and(|s| STANDARD.decode(s).is_ok()), "Expected Base64 data."),
        Storage::Reference => {
            let id = |v: &Value| v.as_str().is_some_and(|s| !s.is_empty());
            let many = def.relation.as_ref().map(|r| r.many);
            let ok = match value.as_array() {
                Some(a) => many != Some(false) && a.len() <= MAX_ITEMS && a.iter().all(id),
                None => many != Some(true) && id(value),
            };
            require(ok, "Expected a link to a record.")
        }
    }
}

fn format(format: Format, value: &Value, today: i64) -> Result<(), &'static str> {
    use Format as F;
    let ranged = |range: std::ops::RangeInclusive<u64>| value.as_u64().is_some_and(|n| range.contains(&n));
    match format {
        F::Any => return Ok(()),
        F::Null => return Err("Must be empty."),
        F::Port if !value.is_string() => {
            return if ranged(1..=65_535) { Ok(()) } else { Err("Enter a port from 1 to 65535.") };
        }
        F::Year if !value.is_string() => return if ranged(1..=9999) { Ok(()) } else { Err("Enter a year.") },
        F::DateRange => {
            return range(value, calendar_date, true).ok_or("Enter valid dates with the end on or after the start.");
        }
        F::TimeRange => return range(value, time, false).ok_or("Enter a start time and an end time."),
        _ => {}
    }
    // Other formats describe text. A definition that stores something else has already been shape-checked.
    let Some(s) = value.as_str() else { return Ok(()) };
    if format == F::Json {
        return serde_json::from_str::<serde::de::IgnoredAny>(s).map(drop).map_err(|_| "Not valid JSON.");
    }
    if s.len() > MAX_CHECKED {
        return Err("Too long.");
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (ok, message) = match format {
        F::BigInteger => (digits(s.strip_prefix('-').unwrap_or(s)), "Expected a whole number."),
        F::Digits => (digits(s), "Use digits only."),
        F::Uuid => (is_uuid(s), "Not a valid UUID."),
        F::Email => (is_email(s), "Not a valid email address."),
        F::Otpauth => (s.starts_with("otpauth://"), "Expected an otpauth:// address."),
        F::Url => (parse_url(s).is_some_and(|u| u.has_host()), "Enter a full address, such as https://example.com."),
        F::Uri => (parse_url(s).is_some(), "Not a valid URI."),
        F::Domain => (is_host(s, true), "Not a valid domain."),
        F::Hostname => (is_host(s, false) || s.parse::<IpAddr>().is_ok(), "Not a valid hostname."),
        F::Ipv4 => (s.parse::<Ipv4Addr>().is_ok(), "Not a valid IPv4 address."),
        F::Ipv6 => (s.parse::<Ipv6Addr>().is_ok(), "Not a valid IPv6 address."),
        F::Cidr => (is_cidr(s), "Not a valid address range."),
        F::Mac => (is_mac(s), "Not a valid MAC address."),
        F::Port => (digits(s) && s.parse::<u16>().is_ok_and(|p| p > 0), "Enter a port from 1 to 65535."),
        F::Year => (s.len() == 4 && digits(s) && s != "0000", "Enter a year."),
        F::PastDate => {
            let day = calendar_date(s).ok_or("Enter a date as YYYY-MM-DD.")?;
            (day <= today, "Cannot be in the future.")
        }
        F::Timezone => (is_timezone(s), "Enter a time zone such as Europe/Paris."),
        F::Currency => {
            (s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()), "Enter a three-letter currency code.")
        }
        F::Card => (is_card(s), "Not a valid card number."),
        F::Iban => (is_iban(s), "Not a valid IBAN."),
        F::Swift => (is_swift(s), "Not a valid SWIFT/BIC code."),
        F::Color => (is_color(s), "Not a valid color."),
        F::Any | F::Null | F::Json | F::DateRange | F::TimeRange => (true, ""),
    };
    if ok { Ok(()) } else { Err(message) }
}

fn calendar_date(s: &str) -> Option<i64> {
    (s.len() == 10).then(|| parse_date(s)).flatten()
}

/// `{start, end}`, either of which may be missing.
fn range(value: &Value, parse: fn(&str) -> Option<i64>, ordered: bool) -> Option<()> {
    let object = value.as_object()?;
    let end = |key| match object.get(key) {
        Some(v) if !is_empty(v) => v.as_str().and_then(parse).map(Some),
        _ => Some(None),
    };
    match (end("start")?, end("end")?) {
        (Some(a), Some(b)) if ordered && b < a => None,
        _ => Some(()),
    }
}

fn is_decimal(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let (whole, part) = s.split_once('.').unwrap_or((s, "0"));
    s.len() <= 100 && [whole, part].iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Seconds since midnight of `HH:MM` or `HH:MM:SS`.
fn time(s: &str) -> Option<i64> {
    let mut parts = s.split(':');
    let mut next = |max| {
        let p = parts.next()?;
        (p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<i64>().ok())?.filter(|n| *n <= max)
    };
    let (hour, minute) = (next(23)?, next(59)?);
    let second = if s.len() > 5 { next(59)? } else { 0 };
    parts.next().is_none().then_some(hour * 3600 + minute * 60 + second)
}

/// Seconds since 1970 of `2027-03-01T13:45:00Z`, with fractions ignored.
fn date_time(s: &str) -> Option<i64> {
    let (day, rest) = s.split_once('T')?;
    let (clock, offset) = match rest.strip_suffix('Z') {
        Some(clock) => (clock, 0),
        None => {
            let at = rest.rfind(['+', '-'])?;
            let (clock, zone) = rest.split_at(at);
            let seconds = time(&zone[1..]).filter(|_| zone.len() == 6)?;
            (clock, if zone.starts_with('-') { -seconds } else { seconds })
        }
    };
    let clock = match clock.split_once('.') {
        Some((clock, f)) => {
            (clock.len() == 8 && !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit())).then_some(clock)?
        }
        None => clock,
    };
    Some(parse_date(day)? * 86_400 + time(clock)? - offset)
}

/// The day number of the first of `YYYY-MM`.
fn month(s: &str) -> Option<i64> {
    (s.len() == 7).then(|| parse_date(&format!("{s}-01")))?
}

fn parse_url(s: &str) -> Option<url::Url> {
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    url::Url::parse(s).ok()
}

/// A DNS name, international ones included. A domain also needs a dot.
fn is_host(s: &str, domain: bool) -> bool {
    if s.len() > 253 || s.contains('%') {
        return false;
    }
    let Ok(url::Host::Domain(name)) = url::Host::parse(s) else { return false };
    let name = name.strip_suffix('.').unwrap_or(&name);
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    name.split('.').all(label)
        && (!domain || name.rsplit_once('.').is_some_and(|(_, top)| top.bytes().any(|b| b.is_ascii_alphabetic())))
}

fn is_email(s: &str) -> bool {
    s.rsplit_once('@').is_some_and(|(local, domain)| {
        (1..=64).contains(&local.len())
            && !local.starts_with('.')
            && !local.ends_with('.')
            && !local.contains("..")
            && !local.chars().any(|c| c.is_whitespace() || c.is_control() || "@<>()[],;:\\\"".contains(c))
            && is_host(domain, true)
    })
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes()
            .enumerate()
            .all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn is_cidr(s: &str) -> bool {
    s.split_once('/').is_some_and(|(address, bits)| {
        let max = match address.parse::<IpAddr>() {
            Ok(IpAddr::V4(_)) => 32,
            Ok(IpAddr::V6(_)) => 128,
            Err(_) => return false,
        };
        bits.bytes().all(|b| b.is_ascii_digit()) && bits.parse::<u8>().is_ok_and(|n| n <= max)
    })
}

/// `aa:bb:cc:dd:ee:ff`, with `-`, or `aabb.ccdd.eeff`.
fn is_mac(s: &str) -> bool {
    [(':', 6, 2), ('-', 6, 2), ('.', 3, 4)].iter().any(|&(separator, groups, width)| {
        s.split(separator).count() == groups
            && s.split(separator).all(|g| g.len() == width && g.bytes().all(|b| b.is_ascii_hexdigit()))
    })
}

fn is_timezone(s: &str) -> bool {
    s == "UTC"
        || (s.len() <= 64
            && s.contains('/')
            && s.split('/').all(|part| {
                part.starts_with(|c: char| c.is_ascii_uppercase())
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
            }))
}

fn is_card(s: &str) -> bool {
    let mut sum = 0;
    let mut count = 0;
    for b in s.bytes().rev().filter(|b| !matches!(b, b' ' | b'-')) {
        if !b.is_ascii_digit() || count == 19 {
            return false;
        }
        let digit = u32::from(b - b'0') * (1 + count % 2);
        sum += if digit > 9 { digit - 9 } else { digit };
        count += 1;
    }
    count >= 12 && sum % 10 == 0
}

fn is_iban(s: &str) -> bool {
    let text: Vec<u8> = s.bytes().filter(|b| *b != b' ').map(|b| b.to_ascii_uppercase()).collect();
    if !(15..=34).contains(&text.len())
        || !text.iter().all(u8::is_ascii_alphanumeric)
        || !text[..2].iter().all(u8::is_ascii_uppercase)
        || !text[2..4].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let remainder = text[4..].iter().chain(&text[..4]).fold(0u32, |sum, &b| {
        if b.is_ascii_digit() {
            (sum * 10 + u32::from(b - b'0')) % 97
        } else {
            (sum * 100 + u32::from(b - b'A') + 10) % 97
        }
    });
    remainder == 1
}

fn is_swift(s: &str) -> bool {
    matches!(s.len(), 8 | 11)
        && s.bytes().enumerate().all(|(i, b)| b.is_ascii_uppercase() || (i >= 6 && b.is_ascii_digit()))
}

/// `#rgb`, `#rrggbb` with or without alpha, `rgb()`, `rgba()`, `hsl()` and `hsla()`.
fn is_color(s: &str) -> bool {
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    let Some((name, rest)) = s.split_once('(') else { return false };
    let parts = match name {
        "rgb" | "hsl" => 3,
        "rgba" | "hsla" => 4,
        _ => return false,
    };
    rest.strip_suffix(')').is_some_and(|inner| {
        inner.split(',').count() == parts
            && inner.split(',').all(|p| {
                let p = p.trim();
                p.strip_suffix('%').unwrap_or(p).parse::<f64>().is_ok_and(|n| (0.0..=360.0).contains(&n))
            })
    })
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str().filter(|s| is_decimal(s))?.parse().ok())
}

/// Digits after the point.
fn precision(value: &Value) -> usize {
    let text = match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((&text, "0"));
    let digits = mantissa.split_once('.').map_or(0, |(_, part)| part.trim_end_matches('0').len());
    let shift: i64 = exponent.parse().unwrap_or(0);
    usize::try_from(digits as i64 - shift).unwrap_or(0)
}

/// The words of one entry for text rules.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn apply(def: &FieldDef, check: &Check, value: &Value, out: &mut Vec<String>) {
    let length = || match value {
        Value::String(s) => Some(s.chars().count()),
        Value::Array(a) => Some(a.len()),
        _ => None,
    };
    let each = |ok: &dyn Fn(&str) -> bool| items(value).all(|item| text_of(item).is_none_or(|s| ok(&s)));
    // A file is `{name, type, size}`; binary values are their own bytes.
    let size = |file: &Value| match file {
        Value::String(s) if def.storage() == Storage::Binary => STANDARD.decode(s).ok().map(|b| b.len() as u64),
        other => other.get("size").and_then(Value::as_u64),
    };
    let message: Option<String> = match &check.rule {
        Rule::MinLength { value: min } => {
            length().filter(|n| *n < *min as usize).map(|_| format!("Too short: at least {min}."))
        }
        Rule::MaxLength { value: max } => {
            length().filter(|n| *n > *max as usize).map(|_| format!("Too long: at most {max}."))
        }
        Rule::Min { value: min } => number(value).filter(|n| n < min).map(|_| format!("Must be at least {min}.")),
        Rule::Max { value: max } => number(value).filter(|n| n > max).map(|_| format!("Must be at most {max}.")),
        Rule::Precision { digits } => (number(value).is_some() && precision(value) > usize::from(*digits))
            .then(|| format!("At most {digits} decimal places.")),
        Rule::Pattern { pattern } => match compile(pattern) {
            Some(regex) => (!each(&|s| s.len() <= MAX_CHECKED && regex.is_match(s)))
                .then(|| "Does not match the required format.".into()),
            // A broken rule is reported as such, whatever words the check carries.
            None => return out.push("The field's pattern is not valid.".into()),
        },
        Rule::OneOf { values } => (!each(&|s| values.iter().any(|v| v == s))).then(|| "Not an allowed value.".into()),
        Rule::NoneOf { values } => {
            (!each(&|s| values.iter().all(|v| v != s))).then(|| "This value is not allowed.".into())
        }
        Rule::MaxSize { bytes } => {
            (!items(value).all(|f| size(f).is_some_and(|n| n <= *bytes))).then(|| "The file is too large.".into())
        }
        Rule::Accept { types } => (def.storage() != Storage::Binary && !items(value).all(|f| accepted(f, types)))
            .then(|| "This kind of file is not accepted.".into()),
        Rule::After { .. } | Rule::Before { .. } | Rule::Equals { .. } => None,
    };
    if let Some(message) = message {
        out.push(if check.message.is_empty() { message } else { check.message.clone() });
    }
}

/// The whole value must match, as with an HTML `pattern`.
fn compile(pattern: &str) -> Option<regex_lite::Regex> {
    if pattern.len() > MAX_PATTERN {
        return None;
    }
    regex_lite::RegexBuilder::new(&format!("^(?:{pattern})$")).size_limit(MAX_COMPILED).build().ok()
}

fn accepted(file: &Value, types: &[String]) -> bool {
    let Some(kind) = file.get("type").and_then(Value::as_str) else { return false };
    types.iter().any(|allowed| match allowed.strip_suffix('*') {
        Some(prefix) => kind.get(..prefix.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefix)),
        None => kind.eq_ignore_ascii_case(allowed),
    })
}

/// Whether a condition is met. One nested too deeply is not.
pub fn holds(condition: &Condition, lookup: &dyn Fn(&str) -> Option<Value>) -> bool {
    holds_within(condition, lookup, MAX_DEPTH)
}

fn same(a: &Value, b: &Value) -> bool {
    if let (Value::Number(a), Value::Number(b)) = (a, b)
        && a.is_f64() != b.is_f64()
    {
        // Compare 443 and 443.0 alike without rounding large integers onto their neighbors.
        let (float, whole) = if a.is_f64() { (a, b) } else { (b, a) };
        let Some(float) = float.as_f64() else { return false };
        return float.fract() == 0.0
            && if let Some(n) = whole.as_u64() {
                (0.0..u64::MAX as f64).contains(&float) && float as u64 == n
            } else {
                float >= i64::MIN as f64 && whole.as_i64() == Some(float as i64)
            };
    }
    a == b
}

fn holds_within(condition: &Condition, lookup: &dyn Fn(&str) -> Option<Value>, depth: usize) -> bool {
    let Some(depth) = depth.checked_sub(1) else { return false };
    let get = |field: &str| lookup(field).unwrap_or(Value::Null);
    match condition {
        Condition::Equals { field, value } => same(&get(field), value),
        Condition::NotEquals { field, value } => !same(&get(field), value),
        Condition::In { field, values } => {
            let found = get(field);
            values.iter().any(|v| same(&found, v))
        }
        Condition::Filled { field } => !is_empty(&get(field)),
        Condition::Blank { field } => is_empty(&get(field)),
        Condition::Greater { field, value } => number(&get(field)).is_some_and(|n| n > *value),
        Condition::Less { field, value } => number(&get(field)).is_some_and(|n| n < *value),
        Condition::All { of } => of.iter().all(|c| holds_within(c, lookup, depth)),
        Condition::Any { of } => of.iter().any(|c| holds_within(c, lookup, depth)),
    }
}

/// Where a value sits on a number line, a calendar or a clock. Only the same kind compares.
fn ordinal(value: &Value) -> Option<(u8, f64)> {
    if let Some(n) = number(value) {
        return Some((0, n));
    }
    let s = value.as_str()?;
    if let Some(seconds) = date_time(s) {
        return Some((1, seconds as f64));
    }
    if let Some(day) = calendar_date(s).or_else(|| month(s)) {
        return Some((1, day as f64 * 86_400.0));
    }
    time(s).map(|seconds| (2, seconds as f64))
}

/// The message of a cross-field rule that fails. It passes while the other field is empty.
fn compare(check: &Check, value: &Value, repeated: bool, lookup: &dyn Fn(&str) -> Option<Value>) -> Option<String> {
    let (field, words) = match &check.rule {
        Rule::After { field } => (field, "Must be after"),
        Rule::Before { field } => (field, "Must be before"),
        Rule::Equals { field } => (field, "Does not match"),
        _ => return None,
    };
    let other = lookup(field).filter(|v| !is_empty(v))?;
    let other_ordinal = ordinal(&other);
    let pair = |value| ordinal(value).zip(other_ordinal).filter(|(a, b)| a.0 == b.0);
    let ok = match &check.rule {
        // Confirmed text such as a password compares exactly, so that `007` is not `7`.
        Rule::Equals { .. } if (value.is_string() && other.is_string()) || (value.is_number() && other.is_number()) => {
            same(value, &other)
        }
        Rule::Equals { .. } => pair(value).map_or_else(|| same(value, &other), |(a, b)| a.1 == b.1),
        _ => {
            let ordered = |value| {
                pair(value).is_none_or(
                    |(a, b)| {
                        if matches!(check.rule, Rule::After { .. }) { a.1 > b.1 } else { a.1 < b.1 }
                    },
                )
            };
            if repeated {
                value.as_array().filter(|list| list.len() <= MAX_ITEMS).is_none_or(|list| list.iter().all(ordered))
            } else {
                ordered(value)
            }
        }
    };
    (!ok).then(|| if check.message.is_empty() { format!("{words} {field}.") } else { check.message.clone() })
}

/// Every problem of a record's values, given the fields of its schema.
pub fn validate(fields: &[FieldDef], values: &dyn Fn(&str) -> Option<Value>, today: i64) -> Vec<Problem> {
    let mut out = Vec::new();
    validate_within(fields, values, today, "", 0, &mut out);
    out
}

fn validate_within(
    fields: &[FieldDef],
    values: &dyn Fn(&str) -> Option<Value>,
    today: i64,
    path: &str,
    depth: usize,
    out: &mut Vec<Problem>,
) {
    for def in fields {
        if def.formula.is_some()
            || def.storage() == Storage::Computed
            || def.visible_when.as_ref().is_some_and(|c| !holds(c, values))
        {
            continue;
        }
        let name = format!("{path}{}", def.id);
        let mut problem = |field: &str, message: String| out.push(Problem { field: field.into(), message });
        let value = values(&def.id).filter(|v| {
            !is_empty(v)
                && !(def.repeated && v.as_array().is_some_and(|a| a.len() <= MAX_ITEMS && a.iter().all(is_empty)))
        });
        let Some(value) = value else {
            let required = def.required || def.required_when.as_ref().is_some_and(|c| holds(c, values));
            if required && !def.deprecated {
                problem(&name, "Required.".into());
            }
            continue;
        };
        for message in check_value(def, &value, today) {
            problem(&name, message);
        }
        for message in def.checks.iter().filter_map(|c| compare(c, &value, def.repeated, values)) {
            problem(&name, message);
        }
        if def.fields.is_empty() {
            continue;
        }
        if depth >= MAX_DEPTH {
            problem(&name, "Nested too deeply.".into());
            continue;
        }
        let mut entry = |object: &Map<String, Value>, path: String| {
            // A declared sibling shadows the outer field even when its value is absent.
            let lookup = |id: &str| match object.get(id) {
                None if !def.fields.iter().any(|sibling| sibling.id == id) => values(id),
                value => value.cloned(),
            };
            validate_within(&def.fields, &lookup, today, &path, depth + 1, out);
        };
        let mut children = |value: &Value, path: &str| match (def.storage(), value) {
            (Storage::Object | Storage::Json, Value::Object(object)) => entry(object, format!("{path}.")),
            (Storage::List, Value::Array(list)) if list.len() <= MAX_ITEMS => {
                for (i, item) in list.iter().enumerate() {
                    if let Value::Object(object) = item {
                        entry(object, format!("{path}[{i}]."));
                    }
                }
            }
            _ => {}
        };
        if def.repeated {
            if let Some(list) = value.as_array().filter(|list| list.len() <= MAX_ITEMS) {
                for (i, item) in list.iter().enumerate() {
                    children(item, &format!("{name}[{i}]"));
                }
            }
        } else {
            children(&value, &name);
        }
    }
}

#[cfg(test)]
mod catalog_tests;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{date::days, schema::Relation};

    fn def(kind: &str) -> FieldDef {
        FieldDef::new("f", "F", kind)
    }

    fn ruled(kind: &str, rule: Rule) -> FieldDef {
        FieldDef { checks: vec![rule.into()], ..def(kind) }
    }

    fn ok(def: &FieldDef, value: Value) -> bool {
        check_value(def, &value, days(2027, 1, 1)).is_empty()
    }

    fn cases(kind: &str, good: &[Value], bad: &[Value]) {
        for value in good {
            assert!(ok(&def(kind), value.clone()), "{kind} refused {value}");
        }
        for value in bad {
            assert!(!ok(&def(kind), value.clone()), "{kind} accepted {value}");
        }
    }

    #[test]
    fn reference_cardinality_comes_from_the_definition() {
        let mut link = def("one-to-many");
        link.relation = Some(Relation::default());
        assert!(ok(&link, json!("contact-1")) && !ok(&link, json!(["contact-1"])));
        link.relation.as_mut().unwrap().many = true;
        assert!(!ok(&link, json!("contact-1")) && ok(&link, json!(["contact-1"])));
    }

    #[test]
    fn unknown_types_accept_only_text() {
        cases("from-the-future", &[json!("x")], &[json!(1), json!({"a": 1})]);
    }

    #[test]
    fn rules() {
        let length = ruled("short-text", Rule::MinLength { value: 3 });
        assert!(ok(&length, json!("éée")) && !ok(&length, json!("éé")) && ok(&length, json!("")));
        assert!(!ok(&ruled("short-text", Rule::MaxLength { value: 1 }), json!("ab")));
        assert!(!ok(&ruled("integer", Rule::Min { value: 1.0 }), json!(0)));
        assert!(!ok(&ruled("decimal", Rule::Max { value: 1.0 }), json!("1.01")));
        let precise = ruled("decimal", Rule::Precision { digits: 2 });
        assert!(ok(&precise, json!("1.250")) && !ok(&precise, json!(1.255)) && !ok(&precise, json!(1e-7)));
        let key = ruled("short-text", Rule::Pattern { pattern: "[A-Z]{3}|x".into() });
        assert!(ok(&key, json!("ABC")) && !ok(&key, json!("ABCD")) && !ok(&key, json!("ax")));
        let one = ruled("tags", Rule::OneOf { values: vec!["a".into()] });
        assert!(ok(&one, json!(["a"])) && !ok(&one, json!(["a", "b"])));
        assert!(!ok(&ruled("password", Rule::NoneOf { values: vec!["123".into()] }), json!("123")));
        let file = FieldDef {
            checks: vec![Rule::MaxSize { bytes: 10 }.into(), Rule::Accept { types: vec!["image/*".into()] }.into()],
            ..def("file")
        };
        assert!(ok(&file, json!({"type": "IMAGE/PNG", "size": 10})));
        assert!(!ok(&file, json!({"type": "image/png", "size": 11})));
        assert!(!ok(&file, json!({"type": "text/plain", "size": 1})));
        assert!(!ok(&file, json!({"name": "x"})));
        let mut rating = def("rating");
        rating.options.min = Some(1.0);
        rating.options.max = Some(5.0);
        rating.options.step = Some(2.0);
        assert!(ok(&rating, json!(2)) && !ok(&rating, json!(0)) && !ok(&rating, json!(6)));
    }

    #[test]
    fn configured_choices_constrain_only_the_selectors() {
        for kind in [
            "single-choice",
            "radio-selection",
            "hierarchical-selection",
            "single-choice-cards",
            "status",
            "priority",
            "severity",
            "risk-level",
            "sign-in-method",
            "wi-fi-authentication",
        ] {
            let mut field = def(kind);
            field.options.choices = vec!["Manual".into()];
            assert!(ok(&field, json!("Manual")), "{kind}");
            assert!(!ok(&field, json!("manual")), "{kind}");
        }
        for kind in ["multiple-choice", "checkbox-selection", "multiple-choice-cards"] {
            let mut field = def(kind);
            field.options.choices = vec!["Manual".into(), "Automatic".into()];
            assert!(ok(&field, json!(["Manual", "Automatic"])), "{kind}");
            for entry in [json!("Other"), json!(42), json!(null), json!(["Manual"]), json!({"value": "Manual"})] {
                assert!(!ok(&field, json!(["Manual", entry])), "{kind} accepted {entry}");
            }
            field.repeated = true;
            assert!(ok(&field, json!([["Manual"], ["Automatic"]])) && !ok(&field, json!(["Manual"])));
            assert!(!ok(&field, json!([["Manual"], ["Other"]])));
        }
        let mut suggestions = def("category");
        suggestions.options.choices = vec!["Manual".into()];
        assert!(ok(&suggestions, json!("Automatic")));
    }

    #[test]
    fn storage_overrides_preserve_applicable_format_checks() {
        let birth_date = FieldDef { storage: Some(Storage::Text), ..def("birth-date") };
        assert!(ok(&birth_date, json!("2027-01-01")));
        assert!(!ok(&birth_date, json!("2027-01-02")));
        assert!(!ok(&birth_date, json!("2027-02-29")));
        let year = FieldDef { storage: Some(Storage::Text), ..def("year") };
        assert!(ok(&year, json!("0001")) && !ok(&year, json!("0000")));
    }

    #[test]
    fn a_configured_formula_has_no_input_to_validate() {
        let field = FieldDef { required: true, formula: Some("2 + 3".into()), ..def("integer") };
        assert!(ok(&field, json!("old stored value")));
        assert!(validate(&[field], &|_| None, 0).is_empty());
    }

    #[test]
    fn bad_patterns_are_problems() {
        for pattern in ["(".into(), "a".repeat(201), "(a{1000}){1000}".into()] {
            let mut field = ruled("short-text", Rule::Pattern { pattern });
            field.checks[0].message = "custom".into();
            assert_eq!(check_value(&field, &json!("a"), 0), ["The field's pattern is not valid."]);
        }
    }

    #[test]
    fn messages_never_repeat_the_value() {
        let mut field = ruled("password", Rule::MaxLength { value: 2 });
        field.checks.push(Rule::Pattern { pattern: "x".into() }.into());
        for kind in ["password", "credit-card-number", "integer"] {
            field.kind = kind.into();
            assert!(check_value(&field, &json!("hunter2"), 0).iter().all(|m| !m.contains("hunter2")));
        }
    }

    #[test]
    fn conditions() {
        let lookup = |id: &str| match id {
            "tls" => Some(json!(true)),
            "port" => Some(json!(443)),
            "empty" => Some(json!("")),
            _ => None,
        };
        let yes = |c: Condition| holds(&c, &lookup);
        let equals = |field: &str, value| Condition::Equals { field: field.into(), value };
        assert!(yes(equals("port", json!(443.0))) && !yes(equals("missing", json!(1))));
        let large = |_: &str| Some(json!(9_007_199_254_740_993_u64));
        assert!(holds(&equals("large", json!(9_007_199_254_740_993_u64)), &large));
        assert!(!holds(&equals("large", json!(9_007_199_254_740_992_u64)), &large));
        assert!(!holds(&equals("large", json!(9_007_199_254_740_992.0)), &large));
        assert!(yes(Condition::NotEquals { field: "missing".into(), value: json!(1) }));
        assert!(yes(Condition::In { field: "port".into(), values: vec![json!(80), json!(443)] }));
        assert!(yes(Condition::Filled { field: "tls".into() }) && yes(Condition::Blank { field: "empty".into() }));
        assert!(yes(Condition::Greater { field: "port".into(), value: 442.0 }));
        assert!(!yes(Condition::Less { field: "port".into(), value: 443.0 }));
        assert!(!yes(Condition::Less { field: "missing".into(), value: 1.0 }));
        assert!(yes(Condition::All { of: vec![] }) && !yes(Condition::Any { of: vec![] }));
        let mut deep = equals("tls", json!(true));
        for _ in 0..100 {
            deep = Condition::All { of: vec![deep] };
        }
        assert!(!yes(deep));
    }

    #[test]
    fn repeated_fields_check_items_and_cross_field_ordering() {
        let ports = FieldDef { repeated: true, required: true, ..FieldDef::new("ports", "Ports", "port") };
        assert!(ok(&ports, json!([22, 80])) && !ok(&ports, json!([22, 0])) && !ok(&ports, json!(22)));
        let ends = FieldDef {
            repeated: true,
            checks: vec![Rule::After { field: "start".into() }.into()],
            ..FieldDef::new("ends", "Ends", "date")
        };
        let fields = [ports, ends];
        let record = json!({"ports": [null, "", {}], "start": "2027-01-01", "ends": ["2027-01-02", "2027-01-01"]});
        assert_eq!(
            validate(&fields, &|id| record.get(id).cloned(), 0),
            [
                Problem { field: "ports".into(), message: "Required.".into() },
                Problem { field: "ends".into(), message: "Must be after start.".into() },
            ]
        );
        let record = json!({"ports": [null, 22], "start": "2027-01-01", "ends": ["2027-01-02", "2027-01-03"]});
        assert!(validate(&fields, &|id| record.get(id).cloned(), 0).is_empty());
    }

    #[test]
    fn repeated_lists_validate_inner_parts_in_their_own_scope() {
        let named = |id: &str, kind: &str| FieldDef::new(id, id, kind);
        let tls = Condition::Equals { field: "tls".into(), value: json!(true) };
        let cert = FieldDef {
            required_when: Some(Condition::Filled { field: "name".into() }),
            visible_when: Some(tls),
            ..named("certificate", "short-text")
        };
        let port = FieldDef { required: true, ..named("port", "port") };
        let servers = FieldDef {
            repeated: true,
            fields: vec![named("tls", "boolean"), port, cert],
            ..named("servers", "repeater")
        };
        let peer = FieldDef {
            repeated: true,
            fields: vec![FieldDef { required: true, ..named("name", "short-text") }],
            ..named("peers", "field-group")
        };
        let fields = [named("tls", "boolean"), named("port", "port"), named("name", "short-text"), servers, peer];
        let record = json!({
            "tls": true,
            "port": 443,
            "name": "Mailbox",
            "servers": [
                [{"tls": true, "port": 443}, {"port": 80, "certificate": 42}],
                [{"tls": false, "certificate": 42}, {"tls": true, "port": 65536, "certificate": "server.crt"}]
            ],
            "peers": [{"name": "Printer"}, {}]
        });
        let paths: Vec<_> = validate(&fields, &|id| record.get(id).cloned(), 0).into_iter().map(|p| p.field).collect();
        assert_eq!(paths, ["servers[0][0].certificate", "servers[1][0].port", "servers[1][1].port", "peers[1].name"]);
    }

    #[test]
    fn records() {
        let named = |id: &str, kind: &str| FieldDef::new(id, id, kind);
        let tls = named("tls", "boolean");
        let mut cert = named("cert", "short-text");
        cert.required_when = Some(Condition::Equals { field: "tls".into(), value: json!(true) });
        let mut hidden = named("hidden", "short-text");
        hidden.required = true;
        hidden.visible_when = Some(Condition::Blank { field: "tls".into() });
        let issued = named("issued", "date");
        let mut expires = named("expires", "date");
        expires.checks = vec![Rule::After { field: "issued".into() }.into()];
        let mut start = named("start", "integer");
        start.checks = vec![Rule::Before { field: "end".into() }.into()];
        let end = named("end", "integer");
        let mut confirm = named("confirm", "password");
        confirm.checks = vec![Rule::Equals { field: "password".into() }.into()];
        let mut server = named("servers", "repeater");
        let mut host = named("host", "hostname");
        host.required = true;
        let mut pin = named("pin", "pin");
        pin.required_when = cert.required_when.clone();
        server.fields = vec![host, pin];
        let mut emails = named("emails", "email-address");
        emails.repeated = true;
        let fields = [tls, cert, hidden, issued, expires, start, end, confirm, server, emails];

        let record = json!({
            "tls": true,
            "issued": "2027-02-01",
            "expires": "2027-01-01",
            "start": 5,
            "end": 5,
            "password": "007",
            "confirm": "7",
            "servers": [{"host": "a", "pin": "1"}, {"pin": ""}],
            "emails": ["a@b.co", "nope"],
        });
        let problems = validate(&fields, &|id| record.get(id).cloned(), 0);
        let found: Vec<_> = problems.iter().map(|p| p.field.as_str()).collect();
        assert_eq!(found, ["cert", "expires", "start", "confirm", "servers[1].host", "servers[1].pin", "emails"]);

        let record = json!({"hidden": "x", "expires": "2027-01-01", "confirm": "a"});
        assert!(validate(&fields, &|id| record.get(id).cloned(), 0).is_empty());
    }
}
