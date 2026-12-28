//! Records from the command line: finding one, reading its fields, making and changing it.

use std::{
    collections::BTreeSet,
    fs,
    io::{self, IsTerminal, Read, Write},
};

use passcloud_app::{MASK, name, now_ms, this_year};
use passcloud_core::{
    Algorithm, Display, Factor, FieldDef, FieldValue, Id, Item, Link, Otp, Sensitivity, Session, SiteConfig,
    SiteRecipe, Storage, VaultStore, decode_secret, site_name,
};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::{
    Outcome,
    args::{Switch, Values},
    commands::print,
    master::{Secrets, confirm},
};

/// Days since 1970, where this device is.
pub fn today() -> i64 {
    passcloud_core::day(&jiff::Zoned::now().date().to_string()).unwrap_or_default()
}

/// The one record meant by an ID, a title, another name or a site.
pub fn resolve<'a>(session: &'a Session, wanted: &str) -> Outcome<&'a Item> {
    one(session, wanted, session.items())
}

/// [`resolve`], among the records given.
pub fn one<'a>(session: &'a Session, wanted: &str, among: Vec<&'a Item>) -> Outcome<&'a Item> {
    lookup(session, wanted, among)?.ok_or_else(|| format!("No record matches {wanted}.").into())
}

/// [`one`], or `None` when nothing matches. Several matches are still a question for the user.
pub fn lookup<'a>(session: &'a Session, wanted: &str, mut among: Vec<&'a Item>) -> Outcome<Option<&'a Item>> {
    if let Ok(id) = wanted.parse::<Id>()
        && let Some(item) = among.iter().find(|item| item.id == id)
    {
        return Ok(Some(item));
    }
    let lower = wanted.to_lowercase();
    let named = |item: &&Item| {
        item.title.to_lowercase() == lower || item.aliases.iter().any(|alias| alias.to_lowercase() == lower)
    };
    if among.iter().any(named) {
        among.retain(named);
    } else {
        let sites: Vec<&Id> = session.find(wanted, None).into_iter().map(|item| &item.id).collect();
        among.retain(|item| sites.contains(&&item.id));
    }
    match among[..] {
        [] => Ok(None),
        [item] => Ok(Some(item)),
        ref several => {
            let mut message = format!("{} records match {wanted}. Name one by its ID:", several.len());
            for item in several {
                message.push_str(&format!("\n  {}  {}  {}", item.id, name(item), item.schema));
            }
            Err(message.into())
        }
    }
}

/// A field by its ID or label. `variables.API_KEY` also names a part of it.
pub fn field(session: &Session, item: &Item, wanted: &str) -> Outcome<(FieldDef, Option<String>)> {
    let defs = session.defs(item);
    let find = |wanted: &str| {
        defs.iter()
            .find(|def| def.id == wanted)
            .or_else(|| defs.iter().find(|def| def.label.eq_ignore_ascii_case(wanted)))
            .cloned()
    };
    if let Some(def) = find(wanted) {
        return Ok((def, None));
    }
    if let Some((head, part)) = wanted.split_once('.')
        && let Some(def) = find(head)
    {
        return Ok((def, Some(part.to_owned())));
    }
    let all: Vec<&str> = defs.iter().map(|def| def.id.as_str()).collect();
    Err(format!("{} has no field {wanted}. It has: {}.", item.title, all.join(", ")).into())
}

pub fn stored<'a>(item: &'a Item, field: &str) -> Option<&'a Value> {
    match item.value(field)? {
        FieldValue::Stored { value } => Some(value.reveal()),
        _ => None,
    }
}

pub fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Whether a field's value stays off the screen and off the command line.
pub fn concealed(def: &FieldDef) -> bool {
    def.is_secret() || def.sensitivity() >= Sensitivity::Confidential || def.display() == Display::Concealed
}

/// The one-time code generator of a field, from its URI or its secret and the fields beside it.
fn otp(item: &Item, def: &FieldDef, text: &str) -> Option<Otp> {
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

/// A value taken out of a record. `used` is the record to save when reading it moved a counter on.
pub struct Taken {
    pub text: Zeroizing<String>,
    pub used: Option<Item>,
    pub seconds_left: Option<u32>,
}

/// The text of one field, as copying it in the apps gives it: a one-time code, never its secret.
pub fn read(session: &Session, item: &Item, def: &FieldDef, part: Option<&str>) -> Outcome<Taken> {
    let label = &def.label;
    if !def.copyable() {
        return Err(format!("{label} can't be copied.").into());
    }
    let empty = || format!("{}: {label} is empty.", item.title);
    let just = |text: Zeroizing<String>| Ok(Taken { text, used: None, seconds_left: None });
    let (this_year, today) = (this_year(), today());
    if def.formula.is_some() {
        let text = session.value_of(item, &def.id, this_year, today).ok_or_else(empty)??;
        return just(Zeroizing::new(text));
    }
    let value = match item.value(&def.id) {
        None => return Err(empty().into()),
        Some(value @ FieldValue::Derived { .. }) => return just(value.resolve(session.root(), this_year)?),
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
            if all.is_empty() {
                return Err(empty().into());
            }
            return just(Zeroizing::new(all.join("\n")));
        }
        Some(FieldValue::Stored { value }) if value.is_blank() => return Err(empty().into()),
        Some(FieldValue::Stored { value }) => value.reveal(),
    };
    let value = match part {
        None => value,
        Some(part) => part
            .split('.')
            .try_fold(value, |value, key| match value {
                Value::Array(all) => all.get(key.parse::<usize>().ok()?),
                other => other.get(key),
            })
            .ok_or_else(|| format!("{}: {label} has no {part}.", item.title))?,
    };
    if part.is_none() && def.display() == Display::Otp {
        let text = value.as_str().unwrap_or_default();
        let mut otp = otp(item, def, text).ok_or("Not a valid one-time code secret.")?;
        let code = otp.code(now_ms() / 1000);
        let mut used = None;
        if matches!(otp.factor(), Factor::Hotp { .. }) {
            let mut moved = item.clone();
            if text.trim_start().to_ascii_lowercase().starts_with("otpauth:") {
                otp.advance();
                moved.set_value(&def.id, Some(FieldValue::stored(otp.to_uri().as_str())));
                used = Some(moved);
            } else if session.defs(item).iter().any(|d| d.id == "counter") {
                let counter = stored(item, "counter").and_then(Value::as_u64).unwrap_or(0);
                moved.set_value("counter", Some(FieldValue::stored(counter.saturating_add(1))));
                used = Some(moved);
            }
        }
        return Ok(Taken { text: code.digits, used, seconds_left: code.seconds_left });
    }
    just(Zeroizing::new(match value {
        Value::Object(object) if part.is_none() => {
            object.iter().map(|(name, v)| format!("{name}={}", plain(v))).collect::<Vec<_>>().join("\n")
        }
        Value::Array(all) if all.iter().all(Value::is_string) => all.iter().map(plain).collect::<Vec<_>>().join("\n"),
        other => plain(other),
    }))
}

/// A field's value as `show` prints it, or `None` when there is nothing.
fn shown(session: &Session, item: &Item, def: &FieldDef) -> Option<String> {
    if let Some(formula) = def.formula.as_deref() {
        let value = session.compute(item, formula, today()).ok().filter(|v| !v.is_null())?;
        return Some(if concealed(def) { MASK.into() } else { plain(&value) });
    }
    Some(match item.value(&def.id)? {
        FieldValue::Derived { .. } => {
            format!("{MASK} (made, {})", item.recipe().map_or_else(|| "recipe".into(), SiteRecipe::summary))
        }
        FieldValue::Stored { value } if value.is_blank() => return None,
        _ if concealed(def) => MASK.into(),
        FieldValue::Reference { to } => to
            .iter()
            .map(|link| session.get(&link.item).map_or("A record that is gone", |other| other.title.as_str()))
            .collect::<Vec<_>>()
            .join(", "),
        FieldValue::Stored { value } => match value.reveal() {
            Value::Object(file) if file.contains_key("data") => file.get("name").map_or_else(|| "A file".into(), plain),
            Value::Object(object) => {
                object.iter().map(|(name, v)| format!("{name}: {}", plain(v))).collect::<Vec<_>>().join(", ")
            }
            Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join(", "),
            other => plain(other),
        },
    })
}

pub fn folder_label(session: &Session, folder: &Id) -> String {
    session.folder_path(folder).iter().map(|f| f.title.as_str()).collect::<Vec<_>>().join(" / ")
}

pub fn template_name(session: &Session, item: &Item) -> String {
    session.schema(&item.schema).map_or_else(|| item.schema.clone(), |schema| schema.name.clone())
}

pub fn show(session: &Session, record: &str, as_json: bool) -> Outcome {
    let item = resolve(session, record)?;
    let folder = item.folder.as_ref().map(|id| folder_label(session, id)).filter(|path| !path.is_empty());
    let fields: Vec<(FieldDef, String)> = session
        .defs(item)
        .into_iter()
        .filter(|def| !def.hidden)
        .filter_map(|def| shown(session, item, &def).map(|text| (def, text)))
        .collect();
    if as_json {
        let fields: Vec<Value> = fields
            .iter()
            .map(|(def, text)| {
                let mut row =
                    json!({ "id": def.id, "label": def.label, "type": def.kind, "concealed": concealed(def) });
                if !concealed(def) {
                    row["value"] = text.as_str().into();
                }
                row
            })
            .collect();
        let row = json!({
            "id": item.id.as_str(),
            "template": item.schema,
            "title": item.title,
            "site": item.site,
            "aliases": item.aliases,
            "tags": item.tags,
            "folder": folder,
            "favorite": item.favorite,
            "archived": item.archived,
            "fields": fields,
        });
        return print(&format!("{}\n", serde_json::to_string_pretty(&row)?));
    }
    let mut text = format!("{}  ({})\n", item.title, template_name(session, item));
    let mut line = |label: &str, value: &str| {
        text.push_str(&format!("{label}: {}\n", value.replace('\n', "\n  ")));
    };
    line("ID", item.id.as_str());
    if let Some(folder) = &folder {
        line("Folder", folder);
    }
    if !item.tags.is_empty() {
        line("Tags", &item.tags.join(", "));
    }
    for (def, value) in &fields {
        line(&def.label, value);
    }
    print(&text)
}

pub fn list(
    session: &Session,
    as_json: bool,
    template: Option<&str>,
    folder: Option<&str>,
    tag: Option<&str>,
    trashed: bool,
) -> Outcome {
    let folder = folder.map(|f| crate::organize::folder(session, f)).transpose()?;
    let mut items = if trashed { session.trashed() } else { session.items() };
    items.retain(|item| {
        item.kind == passcloud_core::ItemKind::Record
            && template.is_none_or(|t| item.schema == t)
            && tag.is_none_or(|t| item.tags.iter().any(|have| have.eq_ignore_ascii_case(t)))
            && folder.as_ref().is_none_or(|wanted| {
                item.folder.as_ref().is_some_and(|f| session.folder_path(f).iter().any(|f| f.id == *wanted))
            })
    });
    if as_json {
        let rows: Vec<_> = items
            .iter()
            .map(|item| {
                json!({
                    "id": item.id.as_str(),
                    "template": item.schema,
                    "title": item.title,
                    "site": item.site,
                    "login": item.login(),
                    "kept": item.is_kept(),
                    "recipe": item.recipe(),
                    "tags": item.tags,
                    "favorite": item.favorite,
                })
            })
            .collect();
        return print(&format!("{}\n", serde_json::to_string_pretty(&rows)?));
    }
    if items.is_empty() {
        eprintln!(
            "{}",
            if trashed {
                "The trash is empty."
            } else if template.is_some() || folder.is_some() || tag.is_some() {
                "No record matches."
            } else {
                "Nothing saved yet."
            }
        );
        return Ok(());
    }
    let rows: Vec<[String; 4]> = items
        .iter()
        .map(|item| {
            let made = match item.recipe() {
                Some(recipe) => recipe.summary(),
                None if item.schema == "login" || item.password().is_some() => "kept".into(),
                None => template_name(session, item),
            };
            [item.title.clone(), item.login().to_owned(), made, item.tags.join(", ")]
        })
        .collect();
    print(&table(&rows))
}

/// Columns padded to line up.
pub fn table<const N: usize>(rows: &[[String; N]]) -> String {
    let widths: [usize; N] =
        std::array::from_fn(|column| rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0));
    let mut text = String::new();
    for row in rows {
        let mut line = String::new();
        for (cell, width) in row.iter().zip(widths) {
            line.push_str(&format!("{cell:width$}  "));
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

/// `KEY=value` lines or a JSON object.
fn pairs(text: &str) -> Outcome<Map<String, Value>> {
    if text.trim_start().starts_with('{') {
        return serde_json::from_str(text).map_err(|_| "That is not a JSON object.".into());
    }
    let mut map = Map::new();
    for line in text.lines().map(str::trim_start).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (key, value) = line.split_once('=').ok_or("Write each entry as NAME=VALUE.")?;
        let value =
            ['"', '\''].iter().find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote)).unwrap_or(value);
        map.insert(key.trim().to_owned(), value.into());
    }
    Ok(map)
}

/// One typed value, or one entry of a list, as its field stores it. No message repeats it.
fn parse(def: &FieldDef, text: &str) -> Outcome<Value> {
    let wrong = |what: &str| format!("{} takes {what}.", def.label);
    let json = || serde_json::from_str::<Value>(text).map_err(|_| wrong("JSON"));
    Ok(match def.storage() {
        Storage::Integer | Storage::Duration => text.parse::<i64>().map_err(|_| wrong("a whole number"))?.into(),
        Storage::Decimal => match serde_json::from_str::<serde_json::Number>(text) {
            Ok(number) => number.into(),
            Err(_) => text.into(),
        },
        Storage::Boolean | Storage::TriState => match text.to_ascii_lowercase().as_str() {
            "yes" | "true" | "on" => true.into(),
            "no" | "false" | "off" => false.into(),
            "unknown" if def.storage() == Storage::TriState => "unknown".into(),
            _ => return Err(wrong("yes or no").into()),
        },
        Storage::Json | Storage::Object => json()?,
        Storage::List if !def.fields.is_empty() => json()?,
        _ => text.into(),
    })
}

fn is_map(def: &FieldDef) -> bool {
    matches!(def.kind.as_str(), "environment-variable-set" | "key-value-pairs")
}

/// Puts a typed value in a field. `fresh` is the first one typed for it, which replaces what was there.
fn assign(session: &Session, item: &mut Item, def: &FieldDef, part: Option<&str>, text: &str, fresh: bool) -> Outcome {
    if def.formula.is_some() || def.read_only || def.storage() == Storage::Computed {
        return Err(format!("{} is worked out, not typed.", def.label).into());
    }
    if def.storage() == Storage::Reference {
        let other = resolve(session, text)?.id.clone();
        let mut to = match item.value(&def.id) {
            Some(FieldValue::Reference { to }) if !fresh => to.clone(),
            _ => Vec::new(),
        };
        to.push(Link { item: other, field: None });
        item.set_value(&def.id, Some(FieldValue::Reference { to }));
        return Ok(());
    }
    let held = stored(item, &def.id).cloned();
    let value = if let Some(part) = part {
        let mut object = match held {
            Some(Value::Object(object)) => object,
            None if def.storage() == Storage::Object => Map::new(),
            _ => return Err(format!("{} has no parts.", def.label).into()),
        };
        object.insert(part.to_owned(), text.into());
        Value::Object(object)
    } else if is_map(def) {
        let mut object = match held {
            Some(Value::Object(object)) if !fresh => object,
            _ => Map::new(),
        };
        object.extend(pairs(text)?);
        Value::Object(object)
    } else if def.repeated || def.storage() == Storage::List {
        let mut all = match held {
            Some(Value::Array(all)) if !fresh => all,
            _ => Vec::new(),
        };
        all.push(parse(def, text)?);
        Value::Array(all)
    } else {
        parse(def, text)?
    };
    item.set_value(&def.id, Some(FieldValue::stored(value)));
    Ok(())
}

/// Applies `--set` and `--set-file`. A secret value is never taken from the command line.
fn apply(session: &Session, item: &mut Item, values: &Values, secrets: &Secrets) -> Outcome {
    let mut seen = BTreeSet::new();
    for entry in &values.set {
        let (wanted, typed) = match entry.split_once('=') {
            Some((wanted, typed)) => (wanted, Some(typed)),
            None => (entry.as_str(), None),
        };
        let (def, part) = field(session, item, wanted)?;
        if typed.is_some() && concealed(&def) {
            return Err(format!(
                "{} is secret and does not go on the command line. Write `--set {wanted}` to be asked for it, or \
                 use --set-file.",
                def.label
            )
            .into());
        }
        let text = match typed {
            Some(typed) => Zeroizing::new(typed.to_owned()),
            None => secrets.value(part.as_deref().unwrap_or(&def.label))?,
        };
        let fresh = seen.insert(def.id.clone());
        assign(session, item, &def, part.as_deref(), &text, fresh)?;
    }
    for entry in &values.set_file {
        let (wanted, path) = entry.split_once('=').ok_or("Write --set-file FIELD=PATH.")?;
        let (def, part) = field(session, item, wanted)?;
        let mut text = Zeroizing::new(String::new());
        if path == "-" {
            io::stdin().read_to_string(&mut text)?;
        } else {
            text = Zeroizing::new(fs::read_to_string(path).map_err(|e| format!("Could not read {path}: {e}"))?);
        }
        if def.storage() != Storage::LongText {
            let length = text.trim_end_matches(['\r', '\n']).len();
            text.truncate(length);
        }
        let fresh = seen.insert(def.id.clone());
        assign(session, item, &def, part.as_deref(), &text, fresh)?;
    }
    Ok(())
}

fn first_website(item: &Item) -> Option<String> {
    let websites = stored(item, "websites")?;
    let first = websites.as_array().map_or(websites.as_str(), |all| all.first()?.as_str())?;
    Some(first.to_owned()).filter(|s| !s.trim().is_empty())
}

fn valid(session: &Session, item: &Item) -> Outcome {
    let problems = session.problems(item, today());
    if problems.is_empty() {
        return Ok(());
    }
    Err(problems.iter().map(|p| p.message.as_str()).collect::<Vec<_>>().join("\n").into())
}

pub struct New<'a> {
    pub template: &'a str,
    pub title: Option<String>,
    pub values: &'a Values,
    pub folder: Option<&'a str>,
    pub tags: Vec<String>,
}

/// Makes a record as the apps' editor does: defaults filled in, and a login with a website and no password
/// gets one made from the master password.
pub fn add(dir: &VaultStore, session: &mut Session, new: New, secrets: &Secrets) -> Outcome {
    let schema = session
        .schema(new.template)
        .ok_or_else(|| format!("There is no template {}. `passcloud templates` lists them.", new.template))?;
    let mut item = Item::record(&schema.id, "");
    let kind_name = schema.name.clone();
    for def in &schema.fields {
        if let Some(default) = &def.default {
            item.set_value(&def.id, Some(FieldValue::stored(default.clone())));
        }
    }
    item.folder = new.folder.map(|f| crate::organize::folder(session, f)).transpose()?;
    item.tags = crate::organize::tags(&new.tags);
    apply(session, &mut item, new.values, secrets)?;
    if item.schema == "login"
        && let Some(website) = first_website(&item)
    {
        if item.value("password").is_none() {
            let login = item.login().to_owned();
            item.set_recipe(session.recipe(SiteConfig::new(website.as_str(), login)));
        } else {
            item.site = Some(site_name(&website, !session.settings().ignore_www));
        }
    }
    item.title = match new.title.filter(|t| !t.trim().is_empty()) {
        Some(title) => title.trim().to_owned(),
        None => {
            let title = session.title_for(&item);
            match &item.site {
                Some(site) if title == kind_name => site.clone(),
                _ => title,
            }
        }
    };
    valid(session, &item)?;
    let (id, added) = (item.id.clone(), name(&item));
    dir.save(session, item, now_ms())?;
    eprintln!("Added {added}.");
    print(&format!("{id}\n"))
}

pub struct Change<'a> {
    pub record: &'a str,
    pub title: Option<String>,
    pub values: &'a Values,
    pub unset: Vec<String>,
    pub folder: Option<&'a str>,
    pub no_folder: bool,
    pub tags: Vec<String>,
    pub favorite: Option<Switch>,
    pub archived: Option<Switch>,
    pub yes: bool,
}

impl Change<'_> {
    fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.values.is_empty()
            && self.unset.is_empty()
            && self.folder.is_none()
            && !self.no_folder
            && self.tags.is_empty()
            && self.favorite.is_none()
            && self.archived.is_none()
    }
}

/// Asks field by field. An empty answer keeps what is there.
fn ask(session: &Session, item: &mut Item, secrets: &Secrets) -> Outcome {
    if secrets.stdin || !io::stdin().is_terminal() {
        return Err("Say what to change, such as --set FIELD=VALUE or --title.".into());
    }
    eprintln!("Press Enter to keep what is there.");
    let title = line(&format!("Title [{}]: ", item.title))?;
    if !title.is_empty() {
        item.title = title;
    }
    for def in session.defs(item) {
        if def.hidden || def.read_only || def.formula.is_some() || def.storage() == Storage::Computed {
            continue;
        }
        let current = shown(session, item, &def).unwrap_or_default();
        let text = if concealed(&def) {
            secrets.value_or_keep(&format!("{} [{current}]", def.label))?
        } else {
            Zeroizing::new(line(&format!("{} [{current}]: ", def.label))?)
        };
        if !text.is_empty() {
            assign(session, item, &def, None, &text, true)?;
        }
    }
    Ok(())
}

fn line(prompt: &str) -> Outcome<String> {
    eprint!("{prompt}");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(answer.trim_end_matches(['\r', '\n']).to_owned())
}

pub fn edit(dir: &VaultStore, session: &mut Session, change: Change, secrets: &Secrets) -> Outcome {
    let original = resolve(session, change.record)?.clone();
    let mut item = original.clone();
    if change.is_empty() {
        ask(session, &mut item, secrets)?;
    } else {
        apply(session, &mut item, change.values, secrets)?;
        for wanted in &change.unset {
            let (def, part) = field(session, &item, wanted)?;
            match part {
                None => item.set_value(&def.id, None),
                Some(part) => {
                    let mut value = stored(&item, &def.id).cloned().unwrap_or_default();
                    if value.as_object_mut().and_then(|o| o.remove(&part)).is_none() {
                        return Err(format!("{}: {} has no {part}.", item.title, def.label).into());
                    }
                    item.set_value(&def.id, Some(FieldValue::stored(value)));
                }
            }
        }
        if let Some(title) = change.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            item.title = title.to_owned();
        }
        if let Some(folder) = change.folder {
            item.folder = Some(crate::organize::folder(session, folder)?);
        }
        if change.no_folder {
            item.folder = None;
        }
        if !change.tags.is_empty() {
            item.tags = crate::organize::tags(&change.tags);
        }
        if let Some(favorite) = change.favorite {
            item.favorite = favorite == Switch::On;
        }
        if let Some(archived) = change.archived {
            item.archived = archived == Switch::On;
        }
    }
    let website = first_website(&item);
    if item.schema == "login"
        && website != first_website(&original)
        && let Some(website) = website
    {
        item.site = Some(site_name(&website, !session.settings().ignore_www));
    }
    if item == original {
        eprintln!("Nothing changed.");
        return Ok(());
    }
    valid(session, &item)?;
    if original.recipe().is_some() && item.recipe() != original.recipe() {
        let question = format!("This replaces the made password of {} with a kept one. Save?", name(&original));
        confirm(&question, change.yes, secrets.stdin)?;
    }
    let saved = name(&item);
    dir.save(session, item, now_ms())?;
    eprintln!("Saved {saved}.");
    Ok(())
}

pub fn trash(dir: &VaultStore, session: &mut Session, record: &str) -> Outcome {
    let item = resolve(session, record)?;
    let (id, gone) = (item.id.clone(), name(item));
    dir.trash(session, &id, now_ms())?;
    eprintln!("Moved {gone} to the trash. `passcloud restore` takes it out.");
    Ok(())
}

pub fn restore(dir: &VaultStore, session: &mut Session, record: &str) -> Outcome {
    let item = one(session, record, session.trashed())
        .map_err(|e| format!("{e} `passcloud list --trashed` shows the trash."))?;
    let (id, back) = (item.id.clone(), name(item));
    dir.untrash(session, &id, now_ms())?;
    eprintln!("Restored {back}.");
    Ok(())
}
