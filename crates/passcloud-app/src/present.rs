//! How a record's fields read: what is shown, what is concealed, and what copying one gives. Every painter
//! shows the same lines.

use passcloud_core::{
    Algorithm, Attachment, Display, Factor, FieldDef, FieldValue, Item, Otp, Sensitivity, Session, Storage,
    certificate_summaries, check_value, day, decode_secret,
};
use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{
    attach::{FileView, about},
    codes::{Chart, Code, Meter},
    organize::date_of,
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
    /// Checked state for each visible checklist line.
    pub checks: Vec<bool>,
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
    /// A QR code or barcode of the value, which `lines` also draw in block characters.
    pub code: Option<Code>,
    /// The values over time, or of a list, to draw.
    pub chart: Option<Chart>,
    /// How strong a password looks.
    pub meter: Option<Meter>,
    /// Shown big.
    pub large: bool,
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
    // A display of the user's choosing cannot show what the type hides.
    def.sensitivity() >= Sensitivity::Confidential
        || def.display() == Display::Concealed
        || def.field_type().display == Display::Concealed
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
pub(crate) fn day_of(text: &str) -> Option<i64> {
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
            view.code = if display == Display::QrCode { Code::qr(&text) } else { Code::barcode(&text) };
            view.block = true;
            view.lines = match &view.code {
                Some(code) => code.lines(),
                None if display == Display::QrCode => vec![text, "Too long for a QR code.".into()],
                None => vec![text, "A barcode takes up to 64 plain characters.".into()],
            };
            return;
        }
        Display::Fingerprint if text.len() >= 16 && text.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let groups: Vec<&str> = (0..text.len()).step_by(4).map(|at| &text[at..text.len().min(at + 4)]).collect();
            view.block = true;
            Some(groups.join(" "))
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
        Display::Certificate => {
            view.block = true;
            let all: String = match value {
                Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join("\n"),
                _ => text.clone(),
            };
            let summaries = certificate_summaries(&all);
            if !summaries.is_empty() {
                view.lines = Vec::new();
                for (at, c) in summaries.iter().enumerate() {
                    if at > 0 {
                        view.lines.push(String::new());
                    }
                    let left = c.until - today;
                    if at == 0 {
                        view.tone = match left {
                            ..0 => "bad",
                            0..=30 => "warn",
                            _ => "",
                        };
                    }
                    let word = if left < 0 { "expired" } else { "expires" };
                    view.lines.extend([
                        format!("Subject: {}", c.subject),
                        format!("Issuer: {}", c.issuer),
                        format!("Valid: {} – {}, {word} {}", iso(c.from), iso(c.until), relative(left)),
                    ]);
                }
                return;
            }
            None
        }
        Display::CodeBlock => {
            view.block = true;
            None
        }
        Display::LargeType => {
            view.block = true;
            view.large = true;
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

/// `2027-03-01` for a day number.
fn iso(day: i64) -> String {
    jiff::civil::date(1970, 1, 1).saturating_add(jiff::Span::new().days(day.clamp(-700_000, 2_900_000))).to_string()
}

/// Lines that were taken out and put in, with those around them: the longest run of common lines is kept.
pub(crate) fn line_diff(old: &str, new: &str) -> Vec<String> {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    // Past this it is all taken out and all put in, rather than a table of millions.
    if old.len().saturating_mul(new.len()) > 250_000 {
        return old.iter().map(|l| format!("- {l}")).chain(new.iter().map(|l| format!("+ {l}"))).collect();
    }
    let width = new.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j, mut all) = (0, 0, Vec::new());
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            all.push(format!("  {}", old[i]));
            (i, j) = (i + 1, j + 1);
        } else if i < old.len() && (j == new.len() || common[(i + 1) * width + j] >= common[i * width + j + 1]) {
            all.push(format!("- {}", old[i]));
            i += 1;
        } else {
            all.push(format!("+ {}", new[j]));
            j += 1;
        }
    }
    all
}

/// A value as a comparison of versions shows it, a line for each entry or part.
pub(crate) fn text_lines(value: &Value) -> String {
    lines(value).join("\n")
}

/// The numbers of a value over the record's history, or of a list, for a sparkline or a chart.
fn series(ctx: &Ctx, def: &FieldDef, value: &Value) -> Option<Chart> {
    let kind = if def.display() == Display::Sparkline { "sparkline" } else { "chart" };
    let points: Vec<(String, f64)> = match value {
        Value::Array(all) => {
            all.iter().enumerate().filter_map(|(at, v)| Some(((at + 1).to_string(), number(v)?))).collect()
        }
        _ => {
            let held = |fields: &[passcloud_core::Field]| {
                fields.iter().find(|f| f.id == def.id).and_then(|f| match &f.value {
                    FieldValue::Stored { value } => number(value.reveal()),
                    _ => None,
                })
            };
            let mut points: Vec<(String, f64)> =
                ctx.item.history.iter().rev().filter_map(|r| Some((date_of(r.updated.ms), held(&r.fields)?))).collect();
            points.push((date_of(ctx.item.updated.ms), number(value)?));
            // A version that changed something else is no point of its own.
            points.dedup_by(|later, earlier| later.1 == earlier.1);
            points
        }
    };
    (!points.is_empty()).then_some(Chart { kind, points })
}

/// The draws that need more than the value: strength, what changed, and numbers over time.
fn show_derived(ctx: &Ctx, def: &FieldDef, value: &Value, view: &mut FieldView) {
    match def.display() {
        Display::Sparkline | Display::Chart => {
            if let Some(chart) = series(ctx, def, value) {
                view.lines = chart.lines();
                view.block = true;
                view.chart = Some(chart);
            } else {
                show(def, value, ctx.today, view);
            }
        }
        Display::Diff => {
            let now = text_lines(value);
            let before = ctx.item.history.iter().find_map(|r| {
                let held = r.fields.iter().find(|f| f.id == def.id)?;
                let FieldValue::Stored { value } = &held.value else { return None };
                Some(text_lines(value.reveal())).filter(|text| *text != now)
            });
            view.block = true;
            view.lines = match before {
                Some(before) => line_diff(&before, &now),
                None => lines(value),
            };
        }
        _ => show(def, value, ctx.today, view),
    }
}

/// A meter for a password. Said even while it is hidden, but not for one that asks again to be seen.
fn measure(ctx: &Ctx, def: &FieldDef, password: &str, revealed: bool, view: &mut FieldView) {
    if def.display() != Display::Strength || def.highest() >= Sensitivity::Restricted && !revealed {
        return;
    }
    let meter = Meter::of(password, ctx.session.policy().min_password_bits);
    view.lines.push(meter.line());
    view.tone = meter.tone;
    view.block = true;
    view.meter = Some(meter);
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
pub(crate) fn field_view(ctx: &Ctx, def: &FieldDef, revealed: bool, force_mask: bool) -> FieldView {
    let Ctx { session, item, today, .. } = *ctx;
    let mut view =
        FieldView { id: def.id.clone(), label: def.label.clone(), copy: def.copyable(), ..FieldView::default() };
    if def.highest() == Sensitivity::OperationOnly {
        view.lines.push(MASK.into());
        view.copy = false;
        return view;
    }
    let hidden = force_mask || concealed(def);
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
                (view.swatch, view.href, view.code, view.chart, view.large) = (None, None, None, None, false);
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
            } else if def.display() == Display::RelatedCount {
                let count = linked(session, item, &def.id).len();
                view.lines = vec![format!("{count} {}", if count == 1 { "record" } else { "records" })];
            } else {
                view.links = linked(session, item, &def.id);
                view.lines = view.links.iter().map(|link| link.title.clone()).collect();
            }
        }
        Some(value @ FieldValue::Derived { .. }) => {
            view.reveal = Some(revealed);
            match value.resolve(session.root(), ctx.this_year) {
                Ok(secret) => {
                    view.lines = vec![if revealed { secret.to_string() } else { MASK.into() }];
                    measure(ctx, def, &secret, revealed, &mut view);
                }
                Err(e) => view.lines = vec![e.to_string()],
            }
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
                    view.lines = vec![if !force_mask && def.sensitivity() == Sensitivity::Confidential {
                        partly(value)
                    } else {
                        MASK.into()
                    }];
                    if let Some(text) = value.as_str() {
                        measure(ctx, def, text, false, &mut view);
                    }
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
                                    view.checks.push(done);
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
                        _ => {
                            show_derived(ctx, def, value, &mut view);
                            if let Some(text) = value.as_str() {
                                measure(ctx, def, text, revealed, &mut view);
                            }
                        }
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
    fn catalog_results_have_a_rendered_and_a_concealed_form() {
        use crate::shape::tests::catalog_sample;
        use passcloud_core::{Keys, Link, Memory, ProfileFile, SecurityMode, field_types};

        let profile = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
        let keys = Keys::from_bytes(profile.profile.profile_id.clone(), [7; 64], [7; 32]);
        let mut session = Session::create_with(keys, &profile).unwrap();
        let target = Item::record("custom", "Fixture reference target");
        let target_id = target.id.clone();
        session.put(target, 1).unwrap();

        for kind in field_types() {
            let mut item = Item::record("custom", "Fixture");
            let mut def = FieldDef::new("sample", kind.label, kind.id);
            let value = catalog_sample(kind);
            match def.storage() {
                Storage::Computed => def.formula = Some("'Calculated example'".into()),
                Storage::Reference => item.set_value(
                    &def.id,
                    Some(FieldValue::Reference { to: vec![Link { item: target_id.clone(), field: None }] }),
                ),
                _ if value.is_null() => {
                    assert!(!has_value(&item, &def), "{}", kind.id);
                    continue;
                }
                _ => item.set_value(&def.id, Some(FieldValue::stored(value))),
            }
            let ctx = Ctx {
                session: &session,
                item: &item,
                today: day("2027-01-01").unwrap(),
                now_ms: 1_800_000_000_000,
                this_year: 2027,
            };
            let shown = field_view(&ctx, &def, true, true);
            assert!(
                shown.lines.iter().any(|line| !line.trim().is_empty()) && shown.reveal != Some(false),
                "{} did not render an available result: {:?}",
                kind.id,
                shown.lines,
            );
            let hidden = field_view(&ctx, &def, false, true);
            assert_eq!(hidden.reveal, Some(false), "{}", kind.id);
            assert_ne!(hidden.lines, shown.lines, "{}", kind.id);
            assert!(hidden.href.is_none() && hidden.code.is_none() && hidden.links.is_empty(), "{}", kind.id);
        }
    }

    #[test]
    fn only_safe_addresses_are_followed() {
        assert!(safe_href("https://a.com") && safe_href("mailto:a@b.co"));
        assert!(!safe_href("javascript:alert(1)") && !safe_href("file:///etc") && !safe_href("https://a.com/ x"));
    }
}
