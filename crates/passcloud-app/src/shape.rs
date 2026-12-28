//! How each kind of field is edited: the shape of its value while it is being typed, and back again.
//!
//! While edited, every value is text, flags, lists and named parts, so that what is half typed survives.
//! [`to_draft`] makes that from a stored value and [`from_draft`] turns it back.

use passcloud_core::{FieldDef, Interface, Storage};
use serde_json::{Map, Value, json};

/// The editor of a whole field.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Worked out from other fields, or kept by something else. Only shown.
    Computed,
    /// Links to other records.
    Links {
        many: bool,
    },
    Flag,
    Tristate,
    Slider {
        min: f64,
        max: f64,
        step: f64,
    },
    /// One of the choices.
    Choice {
        radio: bool,
    },
    One(Scalar),
    /// Some of the choices.
    Many,
    /// Words separated by commas.
    Words,
    /// Several values of one kind.
    Items(Scalar),
    /// Entries that are each done or not.
    Checklist,
    /// Names and values: a map, or a list of `{name, value}`.
    Pairs {
        list: bool,
    },
    Parts(Vec<FieldDef>),
    /// A repeatable group of parts.
    Entries(Vec<FieldDef>),
    /// Attached files: one, or a list of them.
    Files {
        many: bool,
    },
    /// Shown and kept, but not editable here, and why.
    Kept(&'static str),
}

/// The editor of one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scalar {
    Text,
    Area,
    Number,
    Date,
    Time,
    DateTime,
    Month,
    Duration,
    Color,
    /// Typed as JSON.
    Json,
}

fn part(id: &str, label: &str, kind: &str) -> FieldDef {
    FieldDef::new(id, label, kind)
}

/// The parts of a type whose values have names but no definition of their own.
fn parts(kind: &str) -> Vec<FieldDef> {
    let text = |id: &str, label: &str| part(id, label, "short-text");
    match kind {
        "security-question" => vec![text("question", "Question"), text("answer", "Answer")],
        "date-range" => vec![part("start", "Start", "date"), part("end", "End", "date")],
        "time-range" => vec![part("start", "Start", "time"), part("end", "End", "time")],
        "range" => vec![part("min", "From", "decimal"), part("max", "To", "decimal")],
        "coordinates" | "geographic-point" | "geographic-path" | "geographic-polygon" | "geographic-collection" => {
            vec![part("latitude", "Latitude", "decimal"), part("longitude", "Longitude", "decimal")]
        }
        "location" => vec![
            text("name", "Name"),
            part("latitude", "Latitude", "decimal"),
            part("longitude", "Longitude", "decimal"),
        ],
        "network-endpoint" => vec![text("host", "Host"), part("port", "Port", "port"), text("protocol", "Protocol")],
        "address" => vec![
            part("street", "Street", "long-text"),
            text("city", "City"),
            text("region", "State"),
            text("postalCode", "Postal code"),
            text("country", "Country"),
        ],
        "recurring-cost" => {
            vec![part("amount", "Amount", "decimal"), text("currency", "Currency"), text("interval", "Every")]
        }
        "database-connection" => vec![
            text("host", "Host"),
            part("port", "Port", "port"),
            text("database", "Database"),
            part("username", "Username", "username"),
            part("password", "Password", "password"),
        ],
        "ssh-connection" => {
            vec![text("host", "Host"), part("port", "Port", "port"), part("username", "Username", "username")]
        }
        "proxy-configuration" => vec![
            text("host", "Host"),
            part("port", "Port", "port"),
            part("username", "Username", "username"),
            part("password", "Password", "password"),
        ],
        "dns-record" => {
            vec![text("name", "Name"), text("type", "Type"), text("value", "Value"), part("ttl", "TTL", "integer")]
        }
        "http-authentication" => vec![
            text("scheme", "Scheme"),
            part("username", "Username", "username"),
            part("password", "Password", "password"),
        ],
        "asymmetric-key-pair" => {
            vec![part("public", "Public key", "long-text"), part("private", "Private key", "long-text")]
        }
        _ => Vec::new(),
    }
}

/// The editor for one value of a field, ignoring that it may be repeated.
fn single(def: &FieldDef) -> Shape {
    use Interface as I;
    let interface = def.interface();
    let choices = !def.options.choices.is_empty();
    match def.storage() {
        Storage::Boolean => Shape::Flag,
        Storage::TriState => Shape::Tristate,
        Storage::Integer | Storage::Decimal if interface == I::Slider => {
            let (mut min, mut max, mut step) = match def.kind.as_str() {
                "rating" => (1.0, 5.0, 1.0),
                "progress" => (0.0, 100.0, 5.0),
                _ => (0.0, 100.0, 1.0),
            };
            min = def.options.min.unwrap_or(min);
            max = def.options.max.unwrap_or(max).max(min);
            step = def.options.step.filter(|s| *s > 0.0).unwrap_or(step);
            Shape::Slider { min, max, step }
        }
        Storage::Integer | Storage::Decimal => Shape::One(Scalar::Number),
        Storage::Duration => Shape::One(Scalar::Duration),
        Storage::Date => Shape::One(Scalar::Date),
        Storage::Time => Shape::One(Scalar::Time),
        Storage::DateTime => Shape::One(Scalar::DateTime),
        Storage::Month => Shape::One(Scalar::Month),
        Storage::Json => Shape::One(Scalar::Json),
        Storage::Binary => Shape::One(Scalar::Area),
        Storage::List => match interface {
            I::MultiSelect | I::Checkboxes | I::Cards | I::Dropdown | I::Radio if choices => Shape::Many,
            I::MultiSelect | I::Checkboxes | I::Cards | I::Tags => Shape::Words,
            I::Checklist => Shape::Checklist,
            I::KeyValue => Shape::Pairs { list: true },
            I::Table => Shape::One(Scalar::Json),
            I::KeyImport => Shape::Items(Scalar::Area),
            I::Map => Shape::Entries(parts(&def.kind)),
            _ => Shape::Items(Scalar::Text),
        },
        Storage::Object => {
            let parts = parts(&def.kind);
            if interface == I::KeyValue || parts.is_empty() {
                Shape::Pairs { list: false }
            } else {
                Shape::Parts(parts)
            }
        }
        Storage::Text | Storage::LongText => match interface {
            I::Dropdown | I::Radio | I::Cards | I::Tree | I::Checkboxes if choices => {
                Shape::Choice { radio: matches!(interface, I::Radio | I::Cards | I::Checkboxes) }
            }
            I::Color => Shape::One(Scalar::Color),
            I::Textarea | I::Markdown | I::Code | I::Table => Shape::One(Scalar::Area),
            _ if def.storage() == Storage::LongText => Shape::One(Scalar::Area),
            I::Number => Shape::One(Scalar::Number),
            _ => Shape::One(Scalar::Text),
        },
        Storage::Reference => Shape::Links { many: def.relation.as_ref().is_some_and(|r| r.many) },
        Storage::Computed => Shape::Computed,
    }
}

pub fn shape(def: &FieldDef) -> Shape {
    let interface = def.interface();
    let storage = def.storage();
    if def.formula.is_some() || storage == Storage::Computed {
        return Shape::Computed;
    }
    if storage == Storage::Reference {
        return single(def);
    }
    if !def.fields.is_empty() {
        return if def.repeated || storage == Storage::List {
            Shape::Entries(def.fields.clone())
        } else {
            Shape::Parts(def.fields.clone())
        };
    }
    if matches!(interface, Interface::Upload | Interface::Camera | Interface::Drawing)
        && matches!(storage, Storage::Object | Storage::List)
    {
        return Shape::Files { many: def.repeated || storage == Storage::List };
    }
    if interface == Interface::Passkey {
        return Shape::Kept("Passkeys are registered with their site. This version can't do that.");
    }
    if interface == Interface::ReadOnly {
        return Shape::Kept("Set by other programs.");
    }
    match single(def) {
        one if !def.repeated => one,
        Shape::Parts(parts) => Shape::Entries(parts),
        Shape::One(scalar) => Shape::Items(scalar),
        Shape::Choice { .. } => Shape::Many,
        Shape::Pairs { .. } => {
            Shape::Entries(vec![part("name", "Name", "short-text"), part("value", "Value", "short-text")])
        }
        already @ (Shape::Many | Shape::Words | Shape::Items(_) | Shape::Checklist | Shape::Entries(_)) => already,
        _ => Shape::Items(Scalar::Text),
    }
}

/// `90d`, `1d 2h 30m`, or seconds.
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(seconds) = text.parse() {
        return Some(seconds);
    }
    let mut total: u64 = 0;
    let mut number = String::new();
    for c in text.chars() {
        match c {
            '0'..='9' => number.push(c),
            ' ' | ',' => {}
            unit => {
                let each = match unit.to_ascii_lowercase() {
                    'w' => 604_800,
                    'd' => 86_400,
                    'h' => 3600,
                    'm' => 60,
                    's' => 1,
                    _ => return None,
                };
                total = total.checked_add(number.parse::<u64>().ok()?.checked_mul(each)?)?;
                number.clear();
            }
        }
    }
    number.is_empty().then_some(total)
}

pub fn format_duration(mut seconds: u64) -> String {
    let mut out = Vec::new();
    for (each, unit) in [(86_400, "d"), (3600, "h"), (60, "m"), (1, "s")] {
        if seconds >= each || (seconds == 0 && each == 1 && out.is_empty()) {
            out.push(format!("{}{unit}", seconds / each));
            seconds %= each;
        }
    }
    out.join(" ")
}

/// A value as typed text.
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn scalar_to_draft(scalar: Scalar, value: &Value) -> Value {
    Value::String(match (scalar, value) {
        (_, Value::Null) => String::new(),
        (Scalar::Duration, value) => value.as_u64().map_or_else(|| text(value), format_duration),
        (Scalar::Json, Value::String(typed)) => typed.clone(),
        (Scalar::Json, value) => serde_json::to_string_pretty(value).unwrap_or_default(),
        (_, value) => text(value),
    })
}

fn scalar_from_draft(scalar: Scalar, storage: Storage, draft: &Value) -> Value {
    let typed = draft.as_str().unwrap_or_default();
    let trimmed = typed.trim();
    if trimmed.is_empty() {
        return Value::Null;
    }
    // What does not parse stays as typed, for validation to point at.
    match scalar {
        Scalar::Number if storage == Storage::Integer => trimmed
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| trimmed.parse::<u64>().map(Value::from))
            .unwrap_or_else(|_| typed.into()),
        Scalar::Duration => parse_duration(trimmed).map_or_else(|| typed.into(), Value::from),
        Scalar::Number | Scalar::Date | Scalar::Time | Scalar::DateTime | Scalar::Month | Scalar::Color => {
            trimmed.into()
        }
        Scalar::Text | Scalar::Area | Scalar::Json => typed.into(),
    }
}

/// The first of several names a value may be kept under.
fn named<'a>(object: &'a Map<String, Value>, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|name| object.get(*name))
}

/// The parts of a value, plus any it holds that have no definition, so that nothing in it is out of sight.
pub fn all_parts(parts: &[FieldDef], value: &Value) -> Vec<FieldDef> {
    let mut all = parts.to_vec();
    let objects = match value {
        Value::Array(entries) => entries.iter().filter_map(Value::as_object).collect(),
        Value::Object(object) => vec![object],
        _ => Vec::new(),
    };
    for object in objects {
        for name in object.keys() {
            if !all.iter().any(|p| p.id == *name) {
                all.push(part(name, name, "short-text"));
            }
        }
    }
    all
}

/// A stored value, or `Null` for none, as the editor holds it.
pub fn to_draft(shape: &Shape, value: &Value) -> Value {
    let list = || match value {
        Value::Array(all) => all.clone(),
        Value::Null => Vec::new(),
        one => vec![one.clone()],
    };
    let parts_draft = |parts: &[FieldDef], value: &Value| {
        let mut draft = Map::new();
        for def in all_parts(parts, value) {
            let held = value.get(&def.id).unwrap_or(&Value::Null);
            draft.insert(def.id.clone(), to_draft(&self::shape(&def), held));
        }
        Value::Object(draft)
    };
    match shape {
        Shape::Computed => Value::Null,
        // Several files are a list, also where one was kept on its own.
        Shape::Files { many: true } if value.is_object() => Value::Array(vec![value.clone()]),
        Shape::Kept(_) | Shape::Files { .. } => value.clone(),
        Shape::Links { .. } => list().into(),
        Shape::Flag => value.as_bool().unwrap_or(false).into(),
        Shape::Tristate => match value {
            Value::Bool(true) => "yes",
            Value::Bool(false) => "no",
            Value::String(_) => "unknown",
            _ => "",
        }
        .into(),
        Shape::Slider { .. } | Shape::Choice { .. } => text(value).into(),
        Shape::One(scalar) => scalar_to_draft(*scalar, value),
        Shape::Many => list().into(),
        Shape::Words => list().iter().map(text).collect::<Vec<_>>().join(", ").into(),
        Shape::Items(scalar) => list().iter().map(|v| scalar_to_draft(*scalar, v)).collect::<Vec<_>>().into(),
        Shape::Checklist => list()
            .iter()
            .map(|entry| match entry {
                Value::Object(object) => {
                    let words = named(object, &["text", "code", "value"]).map(text).unwrap_or_default();
                    let done = named(object, &["done", "used", "checked"]).and_then(Value::as_bool).unwrap_or(false);
                    json!({"text": words, "done": done})
                }
                other => json!({"text": text(other), "done": false}),
            })
            .collect::<Vec<_>>()
            .into(),
        Shape::Pairs { list: true } => list()
            .iter()
            .map(|entry| {
                let part = |name: &str| entry.get(name).map(text).unwrap_or_default();
                json!({"name": part("name"), "value": part("value")})
            })
            .collect::<Vec<_>>()
            .into(),
        Shape::Pairs { list: false } => match value {
            Value::Object(object) => {
                object.iter().map(|(name, v)| json!({"name": name, "value": text(v)})).collect::<Vec<_>>().into()
            }
            Value::Null => Value::Array(Vec::new()),
            other => json!([{"name": "value", "value": text(other)}]),
        },
        Shape::Parts(parts) => parts_draft(parts, value),
        Shape::Entries(parts) => list().iter().map(|entry| parts_draft(parts, entry)).collect::<Vec<_>>().into(),
    }
}

/// What to store for a draft, or `Null` for nothing.
pub fn from_draft(shape: &Shape, def: &FieldDef, draft: &Value) -> Value {
    let storage = def.storage();
    let entries = || draft.as_array().map(Vec::as_slice).unwrap_or_default();
    let list = |all: Vec<Value>| if all.is_empty() { Value::Null } else { Value::Array(all) };
    let typed = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let parts_value = |parts: &[FieldDef], draft: &Value| {
        let mut object = Map::new();
        for part in all_parts(parts, draft) {
            let held = from_draft(&self::shape(&part), &part, draft.get(&part.id).unwrap_or(&Value::Null));
            // A part that is merely off says nothing.
            if !held.is_null() && held != Value::Bool(false) {
                object.insert(part.id, held);
            }
        }
        if object.is_empty() { Value::Null } else { Value::Object(object) }
    };
    match shape {
        Shape::Computed => Value::Null,
        Shape::Files { .. } if draft.as_array().is_some_and(Vec::is_empty) => Value::Null,
        Shape::Kept(_) | Shape::Files { .. } => draft.clone(),
        Shape::Links { many } => match entries() {
            [] => Value::Null,
            [one] if !many => one.clone(),
            all => Value::Array(all.to_vec()),
        },
        Shape::Flag => draft.clone(),
        Shape::Tristate => match draft.as_str() {
            Some("yes") => true.into(),
            Some("no") => false.into(),
            Some("unknown") => "unknown".into(),
            _ => Value::Null,
        },
        Shape::Slider { .. } => scalar_from_draft(Scalar::Number, storage, draft),
        Shape::Choice { .. } => scalar_from_draft(Scalar::Text, storage, draft),
        Shape::One(scalar) => scalar_from_draft(*scalar, storage, draft),
        Shape::Many => list(entries().to_vec()),
        Shape::Words => {
            list(typed(draft).split(',').map(str::trim).filter(|word| !word.is_empty()).map(Value::from).collect())
        }
        Shape::Items(scalar) => {
            list(entries().iter().map(|v| scalar_from_draft(*scalar, storage, v)).filter(|v| !v.is_null()).collect())
        }
        Shape::Checklist => list(
            entries()
                .iter()
                .filter_map(|entry| {
                    let words = typed(entry.get("text")?);
                    let done = entry.get("done").and_then(Value::as_bool).unwrap_or(false);
                    // A recovery code that has not been used is just the code.
                    let plain = !done && def.kind == "recovery-code-set";
                    (!words.is_empty()).then(|| if plain { words.into() } else { json!({"text": words, "done": done}) })
                })
                .collect(),
        ),
        Shape::Pairs { list: as_list } => {
            let pairs = entries().iter().filter_map(|entry| {
                let name = typed(entry.get("name")?);
                let value = typed(entry.get("value").unwrap_or(&Value::Null));
                (!name.is_empty() || !value.is_empty()).then_some((name, value))
            });
            if *as_list {
                list(pairs.map(|(name, value)| json!({"name": name, "value": value})).collect())
            } else {
                let object: Map<String, Value> = pairs.map(|(name, value)| (name, value.into())).collect();
                if object.is_empty() { Value::Null } else { Value::Object(object) }
            }
        }
        Shape::Parts(parts) => parts_value(parts, draft),
        Shape::Entries(parts) => {
            list(entries().iter().map(|entry| parts_value(parts, entry)).filter(|v| !v.is_null()).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_typed_in_days_and_hours() {
        assert_eq!(parse_duration("90d"), Some(7_776_000));
        assert_eq!(parse_duration("1d 2h, 3m 4s"), Some(93_784));
        assert_eq!(parse_duration("45"), Some(45));
        for bad in ["", "d", "1x", "1d2", "99999999999999999999d"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(format_duration(93_784), "1d 2h 3m 4s");
        assert_eq!(format_duration(0), "0s");
    }

    /// Editing and saving without a change keeps the value as it was, for every built-in field.
    #[test]
    fn a_value_survives_the_editor() {
        for (kind, value) in [
            ("short-text", json!("a")),
            ("integer", json!(5)),
            ("decimal", json!("1.50")),
            ("boolean", json!(true)),
            ("tri-state", json!("unknown")),
            ("date", json!("2027-01-02")),
            ("duration", json!(3600)),
            ("tags", json!(["a", "b"])),
            ("recovery-code-set", json!(["abc", {"text": "def", "done": true}])),
            ("checklist", json!([{"text": "x", "done": false}])),
            ("key-value-pairs", json!({"a": "1", "b": "2"})),
            ("http-headers", json!([{"name": "a", "value": "1"}])),
            ("date-range", json!({"start": "2027-01-01"})),
            ("geographic-path", json!([{"latitude": "1", "longitude": "2"}])),
            ("record-reference", json!("abc")),
            ("json", json!("{\"a\": 1}")),
            ("file", json!({"name": "x", "size": 3})),
            ("address", json!({"city": "Bend", "planet": "Earth"})),
        ] {
            let def = FieldDef::new("f", "F", kind);
            let shape = shape(&def);
            assert_eq!(from_draft(&shape, &def, &to_draft(&shape, &value)), value, "{kind}");
        }
    }

    #[test]
    fn every_built_in_field_has_an_editor() {
        for schema in passcloud_core::builtins() {
            for def in &schema.fields {
                let shape = shape(def);
                assert_eq!(from_draft(&shape, def, &to_draft(&shape, &Value::Null)).is_null(), shape != Shape::Flag);
            }
        }
    }
}
