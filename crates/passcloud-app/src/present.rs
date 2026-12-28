//! How a record's fields read: what is shown, what is concealed, and what copying one gives. Every painter
//! shows the same lines.

use passcloud_core::{
    Algorithm, Attachment, Display, Factor, FieldDef, FieldValue, Item, Otp, Sensitivity, Session, Storage,
    check_value, day, decode_secret,
};
use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{
    attach::{FileView, about},
    shape::{self, Shape},
};

/// Always the same length, so a hidden value does not show how long it is.
pub const MASK: &str = "••••••••";

/// One field of the open record, ready to paint. A concealed value is only in it while revealed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    pub id: String,
    pub label: String,
    /// The heading it is under, empty for none.
    pub section: String,
    pub lines: Vec<String>,
    /// ``, `dim`, `badge`, `ok`, `warn` or `bad`.
    pub tone: &'static str,
    /// Keeps line breaks and spacing: code, certificates, notes.
    pub block: bool,
    /// A color to paint beside the value.
    pub swatch: Option<String>,
    /// Where the value leads: only `http`, `https`, `mailto` and `tel`.
    pub href: Option<String>,
    /// The records it points at.
    pub links: Vec<Linked>,
    pub copy: bool,
    /// For a concealed value: whether it is on show.
    pub reveal: Option<bool>,
    pub problem: Option<String>,
    /// The line the keys act on.
    pub live: bool,
    /// Attached files, when on show.
    pub files: Vec<FileView>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Linked {
    pub id: String,
    pub title: String,
    /// What else says which record it is: its collection, or the field that points.
    pub side: String,
}

/// Only addresses a system opens without running anything.
pub fn safe_href(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    ["http://", "https://", "mailto:", "tel:"].iter().any(|scheme| lower.starts_with(scheme))
        && !href.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Whether a field is hidden until asked for.
pub fn concealed(def: &FieldDef) -> bool {
    def.sensitivity() >= Sensitivity::Confidential || def.display() == Display::Concealed
}

/// The value of a stored field.
pub fn stored<'a>(item: &'a Item, field: &str) -> Option<&'a Value> {
    match item.value(field)? {
        FieldValue::Stored { value } => Some(value.reveal()),
        _ => None,
    }
}

fn file_summary(value: &Value) -> String {
    let part = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default();
    let size = value.get("size").and_then(Value::as_u64).map(|bytes| match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{} MB", bytes / 1_048_576),
    });
    let all = [part("name").to_owned(), part("type").to_owned(), size.unwrap_or_default()];
    let all: Vec<String> = all.into_iter().filter(|s| !s.is_empty()).collect();
    if all.is_empty() { "A file".into() } else { all.join(" · ") }
}

fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(on) => if *on { "yes" } else { "no" }.into(),
        other => other.to_string(),
    }
}

/// A value in a line, for a control that only shows it.
pub fn readable(value: &Value) -> String {
    match value {
        Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join(", "),
        one => plain(one),
    }
}

/// The day a date, date and time, or month ends on.
fn day_of(text: &str) -> Option<i64> {
    if text.len() == 7 {
        let (year, month) = text.split_once('-')?;
        let (mut year, mut month): (i64, i64) = (year.parse().ok()?, month.parse().ok()?);
        month += 1;
        if month > 12 {
            (year, month) = (year + 1, 1);
        }
        return day(&format!("{year:04}-{month:02}-01")).map(|first| first - 1);
    }
    day(text.get(..10)?)
}

fn relative(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        n if n > 0 => format!("in {n} days"),
        n => format!("{} days ago", -n),
    }
}

/// `██████░░░░`.
fn bar(part: f64) -> String {
    let full = (part.clamp(0.0, 1.0) * 10.0).round() as usize;
    "█".repeat(full) + &"░".repeat(10 - full)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

/// The lines of one value, as its display says.
fn show(def: &FieldDef, value: &Value, today: i64, view: &mut FieldView) {
    let display = def.display();
    let text = plain(value);
    let unit = def.options.unit.as_deref();
    let max = def.options.max;
    let min = def.options.min.unwrap_or(0.0);
    let one = match display {
        Display::Rating => number(value).map(|n| {
            let max = max.unwrap_or(5.0);
            if max <= 10.0 && n.fract() == 0.0 && (0.0..=max).contains(&n) {
                "★".repeat(n as usize) + &"☆".repeat((max - n) as usize)
            } else {
                format!("{n} of {max}")
            }
        }),
        Display::Progress | Display::Gauge => number(value).map(|n| {
            let max = max.unwrap_or(100.0);
            let after = if max == 100.0 { format!("{n}%") } else { format!("{n} of {max}") };
            format!("{} {after}", bar((n - min) / (max - min)))
        }),
        Display::Percentage => number(value).map(|_| format!("{text}%")),
        Display::Currency if value.is_object() => {
            let part = |name: &str| value.get(name).map(plain).unwrap_or_default();
            let every = part("interval");
            let every = if every.is_empty() { every } else { format!(" every {every}") };
            Some(format!("{} {}{every}", part("amount"), part("currency")))
        }
        Display::RelativeDate | Display::Countdown | Display::Expiry => match value.as_str().and_then(day_of) {
            Some(at) => {
                let days = at - today;
                if display == Display::Expiry {
                    view.tone = match days {
                        ..0 => "bad",
                        0..=30 => "warn",
                        _ => "ok",
                    };
                    let word = if days < 0 { "expired" } else { "expires" };
                    Some(format!("{text} · {word} {}", relative(days)))
                } else if display == Display::Countdown {
                    Some(format!("{} · {text}", relative(days)))
                } else {
                    Some(format!("{text} · {}", relative(days)))
                }
            }
            None => value.as_i64().map(relative),
        },
        Display::Badge => {
            view.tone = "badge";
            Some(text.clone())
        }
        Display::Tags => value.as_array().map(|all| all.iter().map(plain).collect::<Vec<_>>().join(" · ")),
        Display::Swatch => {
            let color = FieldDef::new("color", "", "color");
            if check_value(&color, value, today).is_empty() {
                view.swatch = Some(text.clone());
            }
            Some(text.clone())
        }
        Display::Map => {
            let at = |value: &Value| {
                let part = |name: &str| value.get(name).map(plain).unwrap_or_default();
                format!("{}, {}", part("latitude"), part("longitude"))
            };
            view.lines = match value {
                Value::Array(all) => all.iter().map(at).collect(),
                one => vec![at(one)],
            };
            view.lines.push("There is no map here.".into());
            return;
        }
        Display::Thumbnail | Display::Gallery | Display::Avatar => {
            view.lines = match value {
                Value::Array(all) => all.iter().map(file_summary).collect(),
                one => vec![file_summary(one)],
            };
            return;
        }
        Display::QrCode | Display::Barcode => {
            view.lines = vec![text, "The code can't be drawn here.".into()];
            return;
        }
        Display::JsonTree => {
            view.block = true;
            let tree = match value {
                Value::String(typed) => serde_json::from_str::<Value>(typed).unwrap_or_else(|_| value.clone()),
                other => other.clone(),
            };
            let pretty = serde_json::to_string_pretty(&tree).unwrap_or_default();
            view.lines = pretty.lines().map(str::to_owned).collect();
            return;
        }
        Display::CodeBlock | Display::Certificate | Display::LargeType => {
            view.block = true;
            None
        }
        Display::Link | Display::Email | Display::Telephone => {
            // A repeated field: a line each, and the link leads to the first.
            let entries = match value {
                Value::Array(all) => all.iter().map(plain).collect(),
                _ => vec![text.clone()],
            };
            let first = entries.first().map_or("", String::as_str);
            let href = match (display, def.field_type().id) {
                (Display::Email, _) => format!("mailto:{first}"),
                (Display::Telephone, _) => format!("tel:{}", first.replace([' ', '(', ')', '.'], "")),
                (_, "domain") => format!("https://{first}"),
                _ => first.to_owned(),
            };
            if safe_href(&href) {
                view.href = Some(href);
            }
            view.lines = entries;
            return;
        }
        _ => None,
    };
    if let Some(line) = one {
        view.lines = vec![line];
        return;
    }
    if def.storage() == Storage::Duration
        && let Some(seconds) = value.as_u64()
    {
        view.lines = vec![shape::format_duration(seconds)];
        return;
    }
    view.lines = lines(value);
    if let (Some(unit), Some(first)) = (unit, view.lines.first_mut())
        && number(value).is_some()
    {
        first.push(' ');
        first.push_str(unit);
    }
    view.block |= view.lines.len() > 1;
}

/// A value of no particular display, a line for each entry or part.
fn lines(value: &Value) -> Vec<String> {
    match value {
        Value::Array(all) => all.iter().map(plain).collect(),
        Value::Object(object) if object.contains_key("start") || object.contains_key("end") => {
            let part = |name: &str| object.get(name).map(plain).unwrap_or_default();
            vec![format!("{} – {}", part("start"), part("end"))]
        }
        Value::Object(object) => object.iter().map(|(name, v)| format!("{name}: {}", plain(v))).collect(),
        other => plain(other).split('\n').map(str::to_owned).collect(),
    }
}

/// Parts and entries, each secret part concealed on its own.
fn show_parts(parts: &[FieldDef], value: &Value, all_hidden: bool, revealed: bool, view: &mut FieldView) {
    let parts = shape::all_parts(parts, value);
    let entries: Vec<&Value> = match value {
        Value::Array(all) => all.iter().collect(),
        one => vec![one],
    };
    for (at, entry) in entries.iter().enumerate() {
        if at > 0 {
            view.lines.push(String::new());
        }
        for part in &parts {
            let Some(held) = entry.get(&part.id).filter(|v| !v.is_null()) else { continue };
            let hidden = all_hidden || concealed(part) || part.is_secret();
            if hidden {
                view.reveal = Some(revealed);
            }
            let shown = match Attachment::from_value(held) {
                _ if hidden && !revealed => MASK.to_owned(),
                Some(file) => about(&file),
                None => plain(held),
            };
            view.lines.push(format!("{}: {shown}", part.label));
        }
    }
    view.block = true;
}

/// The end of a value that is only partly hidden, such as a card number.
fn partly(value: &Value) -> String {
    let text = plain(value);
    let count = text.chars().count();
    if !value.is_string() || count < 8 {
        return MASK.into();
    }
    let end: String = text.chars().skip(count - 4).collect();
    format!("•••• {end}")
}

/// What one value of a record and a one-time code recipe around it make.
pub fn otp(item: &Item, def: &FieldDef) -> Option<Otp> {
    let text = stored(item, &def.id)?.as_str()?;
    if text.trim_start().to_ascii_lowercase().starts_with("otpauth:") {
        return Otp::parse_uri(text).ok();
    }
    let setting = |name: &str| stored(item, name).filter(|v| !v.is_null()).map(plain);
    let algorithm = match setting("algorithm").as_deref() {
        Some("SHA256") => Algorithm::Sha256,
        Some("SHA512") => Algorithm::Sha512,
        _ => Algorithm::Sha1,
    };
    let digits = setting("digits").and_then(|d| d.parse().ok()).unwrap_or(6);
    let factor = if def.kind == "hotp-secret" {
        Factor::Hotp { counter: setting("counter").and_then(|c| c.parse().ok()).unwrap_or(0) }
    } else {
        Factor::Totp { period: setting("period").and_then(|p| p.parse().ok()).unwrap_or(30) }
    };
    Otp::new(decode_secret(text).ok()?, algorithm, digits, factor).ok()
}

pub(crate) fn group_digits(code: &str) -> String {
    let half = code.len().div_ceil(2);
    format!("{} {}", &code[..half], &code[half..])
}

pub(crate) struct Ctx<'a> {
    pub session: &'a Session,
    pub item: &'a Item,
    pub today: i64,
    pub now_ms: u64,
    pub this_year: i32,
}

/// The records a field points at.
pub(crate) fn linked(session: &Session, item: &Item, field: &str) -> Vec<Linked> {
    let Some(FieldValue::Reference { to }) = item.value(field) else { return Vec::new() };
    to.iter()
        .map(|link| match session.get(&link.item) {
            Some(other) => Linked {
                id: other.id.to_string(),
                title: other.title.clone(),
                side: match (&link.field, other.trashed.is_some()) {
                    (_, true) => "in the trash".into(),
                    (Some(field), false) => field.clone(),
                    (None, false) => session.schema(&other.schema).map(|s| s.name.clone()).unwrap_or_default(),
                },
            },
            None => Linked { id: String::new(), title: "A record that is gone".into(), side: String::new() },
        })
        .collect()
}

/// Whether there is anything to show: a value, or something worked out.
pub(crate) fn has_value(item: &Item, def: &FieldDef) -> bool {
    match item.value(&def.id) {
        Some(FieldValue::Stored { value }) => !value.is_blank(),
        Some(FieldValue::Reference { to }) => !to.is_empty(),
        Some(FieldValue::Derived { .. }) => true,
        None => def.formula.is_some(),
    }
}

/// A field of the record, concealed unless `revealed`.
pub(crate) fn field_view(ctx: &Ctx, def: &FieldDef, revealed: bool) -> FieldView {
    let Ctx { session, item, today, .. } = *ctx;
    let mut view =
        FieldView { id: def.id.clone(), label: def.label.clone(), copy: def.copyable(), ..FieldView::default() };
    let hidden = concealed(def);
    let shape = shape::shape(def);
    if shape == Shape::Computed {
        match def.formula.as_deref() {
            Some(formula) => match session.compute(item, formula, today) {
                Ok(Value::Null) => (view.lines, view.tone) = (vec!["Nothing to work out yet.".into()], "dim"),
                Ok(value) => show(def, &value, today, &mut view),
                Err(e) => (view.lines, view.tone) = (vec![format!("Can't be worked out: {e}")], "bad"),
            },
            None => (view.lines, view.tone) = (vec!["No formula to work it out.".into()], "dim"),
        }
        if hidden {
            view.reveal = Some(revealed);
            if !revealed {
                view.lines = vec![MASK.into()];
                view.swatch = None;
                view.href = None;
            }
        }
        return view;
    }
    match item.value(&def.id) {
        None => view.copy = false,
        Some(FieldValue::Reference { .. }) => {
            if hidden {
                view.reveal = Some(revealed);
            }
            if hidden && !revealed {
                view.lines = vec![MASK.into()];
            } else {
                view.links = linked(session, item, &def.id);
                view.lines = view.links.iter().map(|link| link.title.clone()).collect();
            }
        }
        Some(value @ FieldValue::Derived { .. }) => {
            view.reveal = Some(revealed);
            view.lines = vec![match value.resolve(session.root(), ctx.this_year) {
                Ok(secret) if revealed => secret.to_string(),
                Ok(_) => MASK.into(),
                Err(e) => e.to_string(),
            }];
        }
        Some(FieldValue::Stored { value }) if value.is_blank() => view.copy = false,
        Some(FieldValue::Stored { .. }) if def.display() == Display::Otp => {
            view.reveal = Some(revealed);
            match otp(item, def) {
                Some(otp) => {
                    let code = otp.code(ctx.now_ms / 1000);
                    let left = code.seconds_left.map_or_else(|| "one use".into(), |s| format!("{s}s left"));
                    let shown = if revealed { group_digits(&code.digits) } else { "••• •••".into() };
                    view.lines = vec![format!("{shown} · {left}")];
                }
                None => (view.lines, view.tone) = (vec!["Not a valid one-time code secret.".into()], "bad"),
            }
        }
        Some(FieldValue::Stored { value }) => {
            let value = value.reveal();
            match &shape {
                Shape::Parts(parts) | Shape::Entries(parts) => show_parts(parts, value, hidden, revealed, &mut view),
                _ if hidden && !revealed => {
                    view.reveal = Some(false);
                    view.lines =
                        vec![if def.sensitivity() == Sensitivity::Confidential { partly(value) } else { MASK.into() }];
                }
                shape => {
                    if hidden {
                        view.reveal = Some(true);
                    }
                    match shape {
                        Shape::Checklist => {
                            let draft = shape::to_draft(shape, value);
                            view.lines = draft
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|entry| {
                                    let done = entry["done"].as_bool().unwrap_or(false);
                                    format!("{} {}", if done { "☒" } else { "☐" }, plain(&entry["text"]))
                                })
                                .collect();
                            view.block = true;
                        }
                        Shape::Flag | Shape::Tristate => view.lines = vec![plain(value)],
                        Shape::Pairs { list: true } => {
                            view.lines = value
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|p| format!("{}: {}", plain(&p["name"]), plain(&p["value"])))
                                .collect();
                            view.block = true;
                        }
                        _ => show(def, value, today, &mut view),
                    }
                }
            }
        }
    }
    // A link to a concealed value must not be followed from the page without asking.
    if view.reveal == Some(false) {
        view.href = None;
        view.swatch = None;
    }
    view
}

/// What copying a field puts on the clipboard.
pub(crate) fn copy_value(ctx: &Ctx, def: &FieldDef) -> Result<Zeroizing<String>, String> {
    let Ctx { session, item, today, this_year, .. } = *ctx;
    let empty = || format!("{} is empty.", def.label);
    if def.formula.is_some() {
        return match session.value_of(item, &def.id, this_year, today) {
            Some(Ok(text)) if !text.is_empty() => Ok(Zeroizing::new(text)),
            Some(Err(e)) => Err(e.to_string()),
            _ => Err(empty()),
        };
    }
    if matches!(shape::shape(def), Shape::Files { .. }) {
        return Err("Save a copy of the file instead.".into());
    }
    let value = match item.value(&def.id) {
        None => return Err(empty()),
        Some(value @ FieldValue::Derived { .. }) => {
            return value.resolve(session.root(), this_year).map_err(|e| e.to_string());
        }
        Some(FieldValue::Reference { to }) => {
            let all: Vec<String> = to
                .iter()
                .filter_map(|link| {
                    let other = session.get(&link.item)?;
                    match &link.field {
                        Some(field) => session.value_of(other, field, this_year, today)?.ok(),
                        None => Some(other.title.clone()),
                    }
                })
                .collect();
            return if all.is_empty() { Err(empty()) } else { Ok(Zeroizing::new(all.join("\n"))) };
        }
        Some(FieldValue::Stored { value }) if value.is_blank() => return Err(empty()),
        Some(FieldValue::Stored { value }) => value,
    };
    if def.display() == Display::Otp {
        let otp = otp(item, def).ok_or("Not a valid one-time code secret.")?;
        return Ok(otp.code(ctx.now_ms / 1000).digits);
    }
    let text = match (shape::shape(def), value.reveal()) {
        (Shape::Checklist, held) => shape::to_draft(&Shape::Checklist, held)
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| !entry["done"].as_bool().unwrap_or(false))
            .map(|entry| plain(&entry["text"]))
            .collect::<Vec<_>>()
            .join("\n"),
        (Shape::Pairs { list: false }, Value::Object(object)) => {
            object.iter().map(|(name, v)| format!("{name}={}", plain(v))).collect::<Vec<_>>().join("\n")
        }
        (_, Value::Array(all)) if all.iter().all(Value::is_string) => {
            all.iter().map(plain).collect::<Vec<_>>().join("\n")
        }
        _ => value.text().to_string(),
    };
    if text.is_empty() { Err(empty()) } else { Ok(Zeroizing::new(text)) }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn view(kind: &str, value: Value) -> Vec<String> {
        let mut def = FieldDef::new("f", "F", kind);
        def.options.unit = (kind == "weight").then(|| "kg".into());
        let mut out = FieldView::default();
        show(&def, &value, day("2027-01-01").unwrap(), &mut out);
        out.lines
    }

    #[test]
    fn every_display_reads_as_text() {
        assert_eq!(view("rating", json!(3)), ["★★★☆☆"]);
        assert_eq!(view("progress", json!(60)), ["██████░░░░ 60%"]);
        assert_eq!(view("expiration-date", json!("2027-01-11")), ["2027-01-11 · expires in 10 days"]);
        assert_eq!(view("card-expiration", json!("2026-12")), ["2026-12 · expired yesterday"]);
        assert_eq!(view("renewal-date", json!("2027-01-01")), ["today · 2027-01-01"]);
        assert_eq!(view("weight", json!("4.5")), ["4.5 kg"]);
        assert_eq!(view("duration", json!(172_800)), ["2d"]);
        assert_eq!(view("tags", json!(["a", "b"])), ["a · b"]);
        assert_eq!(view("url", json!(["https://a.com", "https://b.com"])), ["https://a.com", "https://b.com"]);
        assert_eq!(view("coordinates", json!({"latitude": "1", "longitude": "2"}))[0], "1, 2");
    }

    #[test]
    fn only_safe_addresses_are_followed() {
        assert!(safe_href("https://a.com") && safe_href("mailto:a@b.co"));
        assert!(!safe_href("javascript:alert(1)") && !safe_href("file:///etc") && !safe_href("https://a.com/ x"));
    }
}
