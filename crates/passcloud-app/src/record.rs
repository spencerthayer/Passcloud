//! The record editor: every field of a record's schema, and its own, as controls.

use std::collections::BTreeMap;

use passcloud_core::{
    Attachment, Condition, Display, FieldDef, FieldValue, Id, Interface, Item, Link, Problem, Schema, SiteConfig,
    holds, site_name, uuid,
};
use serde_json::{Map, Value, json};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    App, Choice,
    autofill::{Match, sites_in},
    builder::FieldDraft,
    dialogs::Dialog,
    generator::{GeneratorDraft, Sort},
    organize::folder_label,
    pick::{Pick, Purpose},
    present::{concealed, otp, readable, stored},
    shape::{self, Scalar, Shape, from_draft, to_draft},
    sheet::{Body, Control, Failed, Kind, Next, Sheet},
};

pub(crate) struct RecordDraft {
    /// As it was when the editor opened, or blank.
    item: Item,
    new: bool,
    schema: Schema,
    custom: Vec<FieldDef>,
    title: String,
    /// Field values as typed, by field ID.
    values: Map<String, Value>,
    original: Map<String, Value>,
    tags: String,
    aliases: String,
    folder: Option<Id>,
    favorite: bool,
    pinned: bool,
    /// The password is made from the master password, and the recipe is changed elsewhere.
    derived: bool,
    /// The control that asked for a file to attach.
    pub(crate) picking: Option<String>,
    /// How each website of a field is matched for filling, by field ID, in the order of its entries.
    matches: BTreeMap<String, Vec<Match>>,
}

impl Drop for RecordDraft {
    fn drop(&mut self) {
        for map in [&mut self.values, &mut self.original] {
            map.values_mut().for_each(wipe);
        }
    }
}

pub(crate) fn wipe(value: &mut Value) {
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(all) => all.iter_mut().for_each(wipe),
        Value::Object(all) => all.values_mut().for_each(wipe),
        _ => {}
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Whether a generator can make a value for a field.
fn generates(def: &FieldDef) -> bool {
    matches!(
        def.kind.as_str(),
        "password"
            | "passphrase"
            | "pin"
            | "application-password"
            | "wi-fi-credential"
            | "api-key"
            | "api-secret"
            | "bearer-token"
            | "oauth-client-secret"
            | "session-token"
            | "symmetric-encryption-key"
            | "uuid"
    )
}

/// A sheet over this one to make a value with, shown as it is made.
fn generator(app: &mut App, target: String, sort: Sort) -> Next {
    let draft = GeneratorDraft::new(app, target, sort);
    let mut sheet = Sheet::new(app, Body::Generator(Box::new(draft)));
    sheet.show(app, "made");
    Next::over(Dialog::Sheet(sheet))
}

fn split_list(typed: &str) -> Vec<String> {
    typed.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// What an entry of a new list holds.
fn blank(shape: &Shape) -> Value {
    match shape {
        Shape::Checklist => json!({"text": "", "done": false}),
        Shape::Pairs { .. } => json!({"name": "", "value": ""}),
        Shape::Entries(_) => Value::Object(Map::new()),
        _ => "".into(),
    }
}

/// Whether the entries of a field are websites that filling matches against.
fn matches_sites(def: &FieldDef, shape: &Shape) -> bool {
    matches!(def.kind.as_str(), "url" | "uri" | "domain") && matches!(shape, Shape::Items(_))
}

struct Build<'a> {
    app: &'a App,
    out: Vec<Control>,
}

impl RecordDraft {
    /// An empty record of a schema, in a folder.
    pub(crate) fn blank(schema: &Schema, folder: Option<Id>) -> Self {
        let item = Item::record(schema.id.clone(), "");
        let mut draft = Self::from(item, schema.clone(), true);
        draft.folder = folder;
        for def in &schema.fields {
            if let Some(value) = &def.default {
                draft.values.insert(def.id.clone(), to_draft(&shape::shape(def), value));
            }
        }
        draft
    }

    pub(crate) fn of(app: &App, item: &Item) -> Self {
        let schema = app.session.as_ref().and_then(|s| s.schema(&item.schema)).cloned().unwrap_or_else(|| Schema {
            id: item.schema.clone(),
            name: "Record".into(),
            ..Schema::default()
        });
        Self::from(item.clone(), schema, false)
    }

    fn from(item: Item, schema: Schema, new: bool) -> Self {
        let custom = item.custom.clone();
        let derived = item.recipe().is_some();
        let mut values = Map::new();
        let mut matches = BTreeMap::new();
        for def in schema.fields.iter().chain(&custom) {
            if matches_sites(def, &shape::shape(def)) {
                let sites = stored(&item, &def.id).map(sites_in).unwrap_or_default();
                matches.insert(def.id.clone(), sites.into_iter().map(|site| Match::of(&item, site)).collect());
            }
            let value = match item.value(&def.id) {
                Some(FieldValue::Stored { value }) => value.reveal().clone(),
                Some(FieldValue::Reference { to }) => to.iter().map(|l| Value::from(l.item.as_str())).collect(),
                _ => Value::Null,
            };
            values.insert(def.id.clone(), to_draft(&shape::shape(def), &value));
        }
        Self {
            title: item.title.clone(),
            tags: item.tags.join(", "),
            aliases: item.aliases.join(", "),
            folder: item.folder.clone(),
            favorite: item.favorite,
            pinned: item.pinned,
            original: values.clone(),
            values,
            custom,
            schema,
            new,
            derived,
            picking: None,
            matches,
            item,
        }
    }

    pub(crate) fn heading(&self) -> String {
        let what = self.schema.name.to_lowercase();
        if self.new { format!("New {what}") } else { format!("Edit {what}") }
    }

    pub(crate) fn note(&self) -> &'static str {
        if self.new { "Empty fields are not saved." } else { "" }
    }

    /// Starts a new login for the site in the search field.
    pub(crate) fn prefill(&mut self, site: &str) {
        if let Some(def) = self.schema.field("websites") {
            self.values.insert(def.id.clone(), json!([site]));
        }
    }

    fn defs(&self) -> impl Iterator<Item = &FieldDef> {
        self.schema.fields.iter().chain(self.custom.iter().filter(|c| self.schema.field(&c.id).is_none()))
    }

    /// The field a control key belongs to, and the rest of the path.
    fn field_of<'k>(&self, key: &'k str) -> Option<(FieldDef, &'k str)> {
        let rest = key.strip_prefix("f/")?;
        self.defs().find_map(|def| {
            let after = rest.strip_prefix(def.id.as_str())?;
            let after = match after {
                "" => "",
                _ => after.strip_prefix('/')?,
            };
            Some((def.clone(), after))
        })
    }

    /// The definition of the value a path ends at.
    pub(crate) fn def_at(&self, key: &str) -> Option<FieldDef> {
        let (mut def, path) = self.field_of(key)?;
        let mut held = self.values.get(&def.id).unwrap_or(&Value::Null);
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            if let Some(entries) = held.as_array() {
                held = entries.get(seg.parse::<usize>().ok()?)?;
            } else if let Shape::Parts(parts) | Shape::Entries(parts) = shape::shape(&def) {
                def = shape::all_parts(&parts, held).into_iter().find(|part| part.id == seg)?;
                held = held.get(seg).unwrap_or(&Value::Null);
            }
        }
        Some(def)
    }

    pub(crate) fn restricted(&self, key: &str) -> bool {
        self.field_of(key).is_some_and(|(def, _)| def.highest() >= passcloud_core::Sensitivity::Restricted)
    }

    fn get<'a>(map: &'a Map<String, Value>, field: &str, path: &str) -> Option<&'a Value> {
        let mut at = map.get(field)?;
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            at = match at {
                Value::Array(all) => all.get(seg.parse::<usize>().ok()?)?,
                other => other.get(seg)?,
            };
        }
        Some(at)
    }

    /// The place a path points at, made if it is not there.
    fn slot(&mut self, field: &str, path: &str) -> Option<&mut Value> {
        let mut at = self.values.entry(field.to_owned()).or_insert(Value::Null);
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            at = match at {
                Value::Array(all) => all.get_mut(seg.parse::<usize>().ok()?)?,
                other => {
                    if !other.is_object() {
                        *other = Value::Object(Map::new());
                    }
                    other.as_object_mut()?.entry(seg.to_owned()).or_insert(Value::Null)
                }
            };
        }
        Some(at)
    }

    pub(crate) fn original(&self, key: &str) -> Option<String> {
        let (def, path) = self.field_of(key)?;
        let held = Self::get(&self.original, &def.id, path)?;
        let held = match (held, path.rsplit('/').next()) {
            (Value::Object(entry), _) if entry.contains_key("done") => entry.get("text")?,
            _ => held,
        };
        held.as_str().map(str::to_owned)
    }

    /// Every value as typed.
    pub(crate) fn values(&self) -> impl Iterator<Item = &Value> {
        self.values.values()
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        if let Some((field, at)) = key.strip_prefix("match/").and_then(|path| path.rsplit_once('/')) {
            if let (Some(all), Ok(at), Some(mode)) =
                (self.matches.get_mut(field), at.parse::<usize>(), Match::labelled(value))
            {
                all.resize(all.len().max(at + 1), Match::default());
                all[at] = mode;
            }
            return;
        }
        match key {
            "title" => self.title = value.to_owned(),
            "tags" => self.tags = value.to_owned(),
            "aliases" => self.aliases = value.to_owned(),
            "folder" => self.folder = value.parse().ok(),
            "favorite" => self.favorite = value == "true",
            "pinned" => self.pinned = value == "true",
            _ => {
                if let Some((parent, choice)) = key.split_once("/=") {
                    let Some((root, path)) = self.field_of(parent) else { return };
                    let Some(def) = self.def_at(parent) else { return };
                    let Some(slot) = self.slot(&root.id, path) else { return };
                    let mut chosen = slot.as_array().cloned().unwrap_or_default();
                    chosen.retain(|c| c != choice);
                    if value == "true" {
                        chosen.push(choice.into());
                    }
                    // In the order of the choices, so that unchecking and checking changes nothing.
                    chosen.sort_by_key(|c| def.options.choices.iter().position(|x| c == x.as_str()));
                    *slot = chosen.into();
                    return;
                }
                let Some((root, path)) = self.field_of(key) else { return };
                let sub = if path.is_empty() {
                    shape::shape(&root)
                } else {
                    self.def_at(key).map_or(Shape::One(Scalar::Text), |d| shape::shape(&d))
                };
                let Some(slot) = self.slot(&root.id, path) else { return };
                if matches!(sub, Shape::Checklist)
                    && let Value::Object(entry) = slot
                    && entry.contains_key("done")
                {
                    entry.insert("text".into(), value.into());
                    return;
                }
                *slot = match sub {
                    Shape::Links { .. } => value.split(',').filter(|s| !s.is_empty()).map(Value::from).collect(),
                    Shape::Flag => Value::Bool(value == "true"),
                    // Choosing what is chosen puts it back to nothing.
                    Shape::Choice { radio: true } | Shape::Tristate if slot.as_str() == Some(value) => "".into(),
                    _ => value.into(),
                };
            }
        }
    }

    pub(crate) fn check(&mut self, key: &str) {
        if let Some((parent, choice)) = key.split_once("/=") {
            let Some((root, path)) = self.field_of(parent) else { return };
            let on = Self::get(&self.values, &root.id, path)
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().any(|v| v == choice));
            return self.set(key, if on { "false" } else { "true" });
        }
        let Some((def, path)) = self.field_of(key) else { return };
        if let Some(Value::Object(entry)) = self.slot(&def.id, path) {
            let done = entry.get("done").and_then(Value::as_bool).unwrap_or(false);
            entry.insert("done".into(), (!done).into());
        }
    }

    pub(crate) fn remove(&mut self, key: &str) {
        if key == "folder" {
            self.folder = None;
            return;
        }
        if let Some(id) = key.strip_prefix("custom/") {
            self.custom.retain(|def| def.id != id);
            self.values.remove(id);
            return;
        }
        let Some((def, path)) = self.field_of(key) else { return };
        if let Some(all) = self.matches.get_mut(&def.id)
            && let Ok(at) = path.parse::<usize>()
            && at < all.len()
        {
            all.remove(at);
        }
        // The name and the value of a pair go together.
        let path = path.strip_suffix("/name").or_else(|| path.strip_suffix("/value")).unwrap_or(path);
        if path.is_empty() {
            let empty = to_draft(&shape::shape(&def), &Value::Null);
            self.values.insert(def.id, empty);
            return;
        }
        let (parent, last) = path.rsplit_once('/').unwrap_or(("", path));
        if let Ok(at) = last.parse::<usize>()
            && let Some(Value::Array(all)) = self.slot(&def.id, parent)
            && at < all.len()
        {
            wipe(&mut all.remove(at));
        }
    }

    /// Puts an attached file where it was asked for, and says which control shows it.
    pub(crate) fn put_file(&mut self, file: Attachment) -> String {
        let Some(key) = self.picking.take() else { return String::new() };
        let add = key.strip_prefix("attach/");
        let path = add.unwrap_or(&key);
        let Some((def, rest)) = self.field_of(path).map(|(def, rest)| (def, rest.to_owned())) else {
            return String::new();
        };
        let many =
            matches!(shape::shape(&self.def_at(path).unwrap_or_else(|| def.clone())), Shape::Files { many: true });
        let Some(slot) = self.slot(&def.id, &rest) else { return String::new() };
        if add.is_some() && many {
            let mut all = match slot.take() {
                Value::Array(all) => all,
                Value::Null => Vec::new(),
                one => vec![one],
            };
            all.push(file.value());
            let at = all.len() - 1;
            *slot = all.into();
            return format!("{path}/{at}");
        }
        // Another content for the same attachment is its next revision.
        let file = match Attachment::from_value(slot) {
            Some(old) => file.revising(&old),
            None => file,
        };
        *slot = file.value();
        path.to_owned()
    }

    /// What a control holds as typed.
    pub(crate) fn value(&self, key: &str) -> Option<String> {
        let (def, path) = self.field_of(key)?;
        Self::get(&self.values, &def.id, path).and_then(Value::as_str).map(str::to_owned)
    }

    /// Takes what the generator made: a value for a control, or codes to add to a set.
    pub(crate) fn generated(&mut self, key: &str, made: &[Zeroizing<String>]) {
        let Some(path) = key.strip_prefix("gen/") else {
            if let Some(value) = made.first() {
                self.set(key, value);
            }
            return;
        };
        let Some((root, path)) = self.field_of(path) else { return };
        if let Some(slot) = self.slot(&root.id, path) {
            let codes = made.iter().map(|code| json!({"text": code.as_str(), "done": false}));
            match slot {
                Value::Array(all) => all.extend(codes),
                other => *other = codes.collect(),
            }
        }
    }

    /// Stores what a field form made: a new field of this record, or a changed one.
    pub(crate) fn put_custom(&mut self, def: FieldDef) {
        let after = shape::shape(&def);
        match self.custom.iter().position(|c| c.id == def.id) {
            Some(at) => {
                let before = shape::shape(&self.custom[at]);
                if before != after {
                    let held = from_draft(&before, &self.custom[at], self.values.get(&def.id).unwrap_or(&Value::Null));
                    self.values.insert(def.id.clone(), to_draft(&after, &held));
                }
                self.custom[at] = def;
            }
            None => {
                self.values.insert(def.id.clone(), to_draft(&after, def.default.as_ref().unwrap_or(&Value::Null)));
                self.custom.push(def);
            }
        }
    }

    /// The IDs a new field must not reuse.
    pub(crate) fn taken(&self) -> Vec<String> {
        self.defs().map(|d| d.id.clone()).chain(self.item.fields.iter().map(|f| f.id.clone())).collect()
    }

    pub(crate) fn press(&mut self, app: &mut App, key: &str) -> Next {
        match key {
            "folder" => return Next::over(Dialog::Pick(Pick::new(Purpose::SheetFolder { key: key.into() }))),
            "custom/add" => return Next::over(Dialog::Pick(Pick::new(Purpose::FieldType))),
            "keep/password" => {
                self.derived = false;
                return Next::Stay;
            }
            _ => {}
        }
        if key.starts_with("attach/") {
            self.picking = Some(key.to_owned());
            app.choose_file();
            return Next::Stay;
        }
        if let Some(file) = self.file_at(key) {
            let restricted = self.restricted(key);
            app.save_attachment(file, restricted);
            return Next::Stay;
        }
        if key.starts_with("gen/") {
            return generator(app, key.to_owned(), Sort::Codes);
        }
        if let Some(path) = key.strip_prefix("generate/") {
            let Some(def) = self.def_at(path) else { return Next::Stay };
            if def.kind == "uuid" {
                self.set(path, &uuid());
                return Next::Stay;
            }
            return generator(app, path.to_owned(), Sort::of(&def.kind));
        }
        if let Some(key) = key.strip_prefix("add/") {
            if let Some((root, path)) = self.field_of(key)
                && let Some(def) = self.def_at(key)
                && let Some(slot) = self.slot(&root.id, path)
            {
                let entry = blank(&shape::shape(&def));
                match slot {
                    Value::Array(all) => all.push(entry),
                    other => *other = Value::Array(vec![entry]),
                }
            }
            return Next::Stay;
        }
        if let Some((root, path)) = self.field_of(key)
            && let Some(def) = self.def_at(key)
            && let Shape::Links { many } = shape::shape(&def)
        {
            let chosen = Self::get(&self.values, &root.id, path).and_then(Value::as_array).into_iter().flatten();
            let chosen: Vec<Id> = chosen.filter_map(|v| v.as_str()?.parse().ok()).collect();
            let schemas = def.relation.map(|r| r.schemas).unwrap_or_default();
            let own = self.item.id.clone();
            return Next::over(Dialog::Pick(Pick::new(Purpose::Link { key: key.into(), many, schemas, chosen, own })));
        }
        Next::Stay
    }

    /// The attached file a control shows.
    fn file_at(&self, key: &str) -> Option<Attachment> {
        let (def, path) = self.field_of(key)?;
        if !matches!(shape::shape(&self.def_at(key)?), Shape::Files { .. }) {
            return None;
        }
        Self::get(&self.values, &def.id, path).and_then(Attachment::from_value)
    }

    pub(crate) fn edit(&mut self, app: &mut App, key: &str) -> Next {
        // Another file in place of this one.
        if self.file_at(key).is_some() {
            self.picking = Some(key.to_owned());
            app.choose_file();
            return Next::Stay;
        }
        let Some(def) = key.strip_prefix("custom/").and_then(|id| self.custom.iter().find(|d| d.id == id)) else {
            return Next::Stay;
        };
        let draft = FieldDraft::of(app, def.clone(), self.taken());
        Next::over(Dialog::Sheet(Sheet::new(app, Body::Field(Box::new(draft)))))
    }

    /// Whether a condition holds for the values as typed, `entry` being the group it is inside.
    fn met(&self, condition: &Condition, entry: Option<(&[FieldDef], &Value)>) -> bool {
        holds(condition, &|name| {
            if let Some((parts, object)) = entry
                && let Some(part) = parts.iter().find(|p| p.id == name)
            {
                return Some(from_draft(&shape::shape(part), part, object.get(name)?));
            }
            let def = self.defs().find(|d| d.id == name)?;
            Some(from_draft(&shape::shape(def), def, self.values.get(name)?))
        })
    }

    /// The controls of one value: a whole field, or one part of a group.
    #[allow(clippy::too_many_arguments)]
    fn value_controls(
        &self,
        build: &mut Build,
        def: &FieldDef,
        shape: &Shape,
        key: String,
        label: String,
        value: &Value,
        depth: u8,
        hidden: bool,
    ) {
        let secret = hidden || concealed(def);
        let base = |kind: Kind, value: String| {
            let mut c = Control::new(key.clone(), kind, label.clone()).value(value);
            c.secret = secret;
            c.hint = def.placeholder.clone();
            c.help = def.help.clone();
            c.required = def.required;
            c.depth = depth;
            c
        };
        let session = build.app.session.as_ref();
        if def.read_only && !matches!(shape, Shape::Computed) {
            build.out.push(base(Kind::Readonly, readable(value)));
            return;
        }
        match shape {
            Shape::Computed => {
                let worked = def.formula.as_deref().zip(session).map(|(formula, session)| {
                    let item = self.build(build.app);
                    match session.compute(&item, formula, build.app.today()) {
                        Ok(Value::Null) => String::new(),
                        Ok(value) => readable(&value),
                        Err(e) => format!("Can't be worked out: {e}"),
                    }
                });
                let mut c = base(Kind::Readonly, worked.unwrap_or_default());
                c.help = "Worked out from other fields.".into();
                build.out.push(c);
            }
            Shape::Files { many } => {
                let files = Attachment::all_in(value);
                if *many {
                    let mut heading = Control::new(key.clone(), Kind::Heading, label.clone());
                    (heading.depth, heading.required) = (depth, def.required);
                    heading.help = def.help.clone();
                    build.out.push(heading);
                }
                for (at, file) in files.iter().enumerate() {
                    let view = build.app.file_view(file);
                    let mut c = if *many {
                        let mut c = Control::new(format!("{key}/{at}"), Kind::File, (at + 1).to_string());
                        c.depth = depth + 1;
                        c.secret = secret;
                        c
                    } else {
                        base(Kind::File, String::new())
                    };
                    c.value = if view.missing { format!("{} · missing", view.about) } else { view.about };
                    c.preview = view.image.then_some(view.id);
                    (c.remove, c.edit) = (true, true);
                    build.out.push(c);
                }
                if files.is_empty() && !value.is_null() && value.as_array().is_none_or(|all| !all.is_empty()) {
                    let mut c = base(Kind::Readonly, "kept".into());
                    c.help = "Set by another program.".into();
                    c.remove = true;
                    build.out.push(c);
                } else if *many || files.is_empty() {
                    let what = if files.is_empty() { "Attach a file" } else { "Attach another file" };
                    let what = if *many { what.to_owned() } else { format!("{what}: {label}") };
                    let mut add = Control::new(format!("attach/{key}"), Kind::Button, what);
                    add.depth = if *many { depth + 1 } else { depth };
                    add.required = def.required && files.is_empty() && !*many;
                    build.out.push(add);
                }
            }
            Shape::Kept(why) => {
                let held = if value.is_null() { String::new() } else { "kept".into() };
                let mut c = base(Kind::Readonly, held);
                c.help = (*why).into();
                c.remove = !value.is_null();
                build.out.push(c);
            }
            Shape::Links { .. } => {
                let ids = value.as_array().into_iter().flatten().filter_map(|v| v.as_str()?.parse::<Id>().ok());
                let titles: Vec<String> = ids
                    .map(|id| {
                        let found = session.and_then(|s| s.get(&id));
                        found.map_or_else(|| "a record that is gone".into(), |i| i.title.clone())
                    })
                    .collect();
                let mut c = base(Kind::Open, titles.join(", "));
                c.remove = !titles.is_empty();
                build.out.push(c);
            }
            Shape::Flag => {
                let mut c = base(Kind::Toggle, String::new());
                c.on = Some(value.as_bool().unwrap_or(false));
                c.value = if c.on == Some(true) { "yes" } else { "no" }.into();
                build.out.push(c);
            }
            Shape::Tristate => {
                let mut c = base(Kind::Radio, text(value));
                c.options = vec!["yes".into(), "no".into(), "unknown".into()];
                build.out.push(c);
            }
            Shape::Slider { min, max, step } => {
                let mut c = base(Kind::Slider, text(value));
                c.range = Some([*min, *max, *step]);
                build.out.push(c);
            }
            Shape::Choice { radio } => {
                let mut c = base(if *radio { Kind::Radio } else { Kind::Select }, text(value));
                c.options = def.options.choices.clone();
                if !radio && !def.required {
                    c.options.insert(0, String::new());
                }
                build.out.push(c);
            }
            Shape::One(scalar) => {
                let kind = match scalar {
                    Scalar::Area | Scalar::Json | Scalar::Data => Kind::Area,
                    Scalar::Number => Kind::Number,
                    Scalar::Date => Kind::Date,
                    Scalar::Time => Kind::Time,
                    Scalar::Month => Kind::Month,
                    _ => Kind::Text,
                };
                let mut c = base(kind, text(value));
                if let Some(unit) = &def.options.unit {
                    c.label = format!("{} ({unit})", c.label);
                }
                if c.hint.is_empty() {
                    c.hint = match scalar {
                        Scalar::Date => "2027-03-01",
                        Scalar::Time => "13:45",
                        Scalar::Month => "2027-03",
                        Scalar::DateTime => "2027-03-01T13:45:00Z",
                        Scalar::Duration => "90d",
                        Scalar::Color => "#5b40ec",
                        Scalar::Json => "JSON",
                        Scalar::Data => "JSON or plain text",
                        _ => "",
                    }
                    .into();
                }
                if *scalar == Scalar::Color && !text(value).is_empty() {
                    c.swatch = Some(text(value))
                        .filter(|color| passcloud_core::check_value(def, &color.as_str().into(), 0).is_empty());
                }
                c.generate = generates(def);
                if def.interface() == Interface::Autocomplete && !secret {
                    c.options = self.suggestions(build.app, def);
                }
                build.out.push(c);
            }
            Shape::Words => {
                let mut c = base(Kind::Text, text(value));
                c.hint = "one, two".into();
                build.out.push(c);
            }
            Shape::Many => {
                let mut heading = Control::new(key.clone(), Kind::Heading, label.clone());
                (heading.depth, heading.required) = (depth, def.required);
                build.out.push(heading);
                let chosen: Vec<Value> = value.as_array().cloned().unwrap_or_default();
                for choice in &def.options.choices {
                    let mut c = Control::new(format!("{key}/={choice}"), Kind::Check, choice.clone());
                    c.on = Some(chosen.iter().any(|v| v == choice.as_str()));
                    (c.secret, c.depth) = (secret, depth + 1);
                    build.out.push(c);
                }
            }
            Shape::Items(_) | Shape::Checklist | Shape::Pairs { .. } | Shape::Entries(_) => {
                let mut heading = Control::new(key.clone(), Kind::Heading, label.clone());
                (heading.depth, heading.required) = (depth, def.required);
                heading.help = def.help.clone();
                build.out.push(heading);
                let entries: &[Value] = value.as_array().map(Vec::as_slice).unwrap_or_default();
                let matches = self.matches.get(&def.id).filter(|_| depth == 0);
                for (at, entry) in entries.iter().enumerate() {
                    self.entry_controls(build, def, shape, &format!("{key}/{at}"), at, entry, depth + 1, secret);
                    if let Some(matches) = matches {
                        let mode = matches.get(at).copied().unwrap_or_default();
                        let mut c = Control::new(format!("match/{}/{at}", def.id), Kind::Select, "fill on");
                        c.value = mode.label().into();
                        c.options = Match::ALL.iter().map(|m| m.label().to_owned()).collect();
                        c.depth = depth + 2;
                        build.out.push(c);
                    }
                }
                let what = match shape {
                    Shape::Pairs { .. } => "Add a pair".to_owned(),
                    _ => format!("Add to {label}"),
                };
                let mut add = Control::new(format!("add/{key}"), Kind::Button, what);
                add.depth = depth + 1;
                build.out.push(add);
                if def.kind == "recovery-code-set" {
                    let mut new = Control::new(format!("gen/{key}"), Kind::Button, "Generate 10 codes");
                    new.depth = depth + 1;
                    build.out.push(new);
                }
            }
            Shape::Parts(parts) => {
                let mut heading = Control::new(key.clone(), Kind::Heading, label.clone());
                (heading.depth, heading.required) = (depth, def.required);
                build.out.push(heading);
                self.part_controls(build, parts, &key, value, depth + 1, secret);
            }
        }
    }

    fn part_controls(&self, build: &mut Build, parts: &[FieldDef], key: &str, value: &Value, depth: u8, hidden: bool) {
        let all = shape::all_parts(parts, value);
        for part in &all {
            if part.hidden || part.visible_when.as_ref().is_some_and(|c| !self.met(c, Some((&all, value)))) {
                continue;
            }
            let held = value.get(&part.id).cloned().unwrap_or(Value::Null);
            let shape = shape::shape(part);
            let held = if held.is_null() { to_draft(&shape, &held) } else { held };
            let start = build.out.len();
            self.value_controls(
                build,
                part,
                &shape,
                format!("{key}/{}", part.id),
                part.label.clone(),
                &held,
                depth,
                hidden,
            );
            if part.required_when.as_ref().is_some_and(|c| self.met(c, Some((&all, value))))
                && let Some(c) = build.out.get_mut(start)
            {
                c.required = true;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn entry_controls(
        &self,
        build: &mut Build,
        def: &FieldDef,
        shape: &Shape,
        key: &str,
        at: usize,
        entry: &Value,
        depth: u8,
        secret: bool,
    ) {
        let number = (at + 1).to_string();
        match shape {
            Shape::Items(scalar) => {
                let kind =
                    if matches!(scalar, Scalar::Area | Scalar::Json | Scalar::Data) { Kind::Area } else { Kind::Text };
                let mut c = Control::new(key, kind, number).value(text(entry));
                c.hint = if *scalar == Scalar::Data && def.placeholder.is_empty() {
                    "JSON or plain text".into()
                } else {
                    def.placeholder.clone()
                };
                (c.secret, c.remove, c.depth) = (secret, true, depth);
                build.out.push(c);
            }
            Shape::Checklist => {
                let mut c = Control::new(key, Kind::Check, number).value(text(&entry["text"]));
                c.on = Some(entry["done"].as_bool().unwrap_or(false));
                c.hint = if def.kind == "recovery-code-set" { "code" } else { "what to do" }.into();
                (c.secret, c.remove, c.depth) = (secret, true, depth);
                build.out.push(c);
            }
            Shape::Pairs { .. } => {
                let mut name = Control::new(format!("{key}/name"), Kind::Text, "name").value(text(&entry["name"]));
                (name.remove, name.depth) = (true, depth);
                let mut value = Control::new(format!("{key}/value"), Kind::Text, "value").value(text(&entry["value"]));
                (value.secret, value.depth) = (secret, depth);
                build.out.extend([name, value]);
            }
            Shape::Entries(parts) => {
                let label = def.label.trim_end_matches('s');
                let mut heading = Control::new(key, Kind::Heading, format!("{label} {number}"));
                (heading.remove, heading.depth) = (true, depth);
                build.out.push(heading);
                self.part_controls(build, parts, key, entry, depth + 1, secret);
            }
            _ => {}
        }
    }

    /// Values this field has in other records, to pick up again.
    fn suggestions(&self, app: &App, def: &FieldDef) -> Vec<String> {
        let mut all = def.options.choices.clone();
        if let Some(session) = &app.session {
            for item in session.items().into_iter().filter(|i| i.schema == self.schema.id) {
                if let Some(value) = stored(item, &def.id).and_then(Value::as_str)
                    && !value.is_empty()
                    && !all.iter().any(|v| v == value)
                    && all.len() < 50
                {
                    all.push(value.to_owned());
                }
            }
        }
        all
    }

    /// Whether this field is made from the master password, or goes with one that is.
    fn made(&self, def: &FieldDef) -> bool {
        self.derived && matches!(def.id.as_str(), "password" | "username") && self.schema.id == "login"
    }

    fn field_controls(&self, build: &mut Build, def: &FieldDef, custom: bool) {
        let value = self.values.get(&def.id).cloned().unwrap_or(Value::Null);
        let held = self.original.get(&def.id).is_some_and(|v| v != &to_draft(&shape::shape(def), &Value::Null));
        if def.hidden || def.deprecated && !held {
            return;
        }
        if def.visible_when.as_ref().is_some_and(|c| !self.met(c, None)) {
            return;
        }
        let key = format!("f/{}", def.id);
        if custom {
            let mut heading = Control::new(format!("custom/{}", def.id), Kind::Heading, def.label.clone());
            (heading.edit, heading.remove) = (true, true);
            build.out.push(heading);
        }
        if self.made(def) {
            let shown = if def.id == "password" {
                "made from your master password".to_owned()
            } else {
                self.item.login().to_owned()
            };
            let mut c = Control::new(key, Kind::Readonly, def.label.clone()).value(shown);
            if def.id == "username" {
                c.help = "Part of the recipe: change it in the recipe settings.".into();
                build.out.push(c);
            } else {
                build.out.push(c);
                let keep = Control::new("keep/password", Kind::Button, "Keep a typed password instead");
                build.out.push(keep);
            }
            return;
        }
        let start = build.out.len();
        let shape = shape::shape(def);
        let label = if custom { "Value".to_owned() } else { def.label.clone() };
        self.value_controls(build, def, &shape, key, label, &value, 0, false);
        if let Some(first) = build.out.get_mut(start) {
            if def.required_when.as_ref().is_some_and(|c| self.met(c, None)) {
                first.required = true;
            }
            if def.id == "password" && self.new && self.schema.id == "login" && first.hint.is_empty() {
                first.hint = "empty: made from the website".into();
            }
        }
    }

    pub(crate) fn controls(&self, app: &App) -> Vec<Control> {
        let mut build = Build { app, out: Vec::new() };
        let mut title = Control::new("title", Kind::Text, "Title").value(&*self.title);
        title.hint = "named after what is in it".into();
        build.out.push(title);
        let unsectioned = |d: &&FieldDef| !self.schema.sections.iter().any(|s| s.id == d.section);
        for def in self.schema.fields.iter().filter(unsectioned) {
            self.field_controls(&mut build, def, false);
        }
        for section in &self.schema.sections {
            build.out.push(Control::new(format!("section/{}", section.id), Kind::Heading, section.label.clone()));
            for def in self.schema.fields.iter().filter(|d| d.section == section.id) {
                self.field_controls(&mut build, def, false);
            }
        }
        for def in self.custom.iter().filter(|c| self.schema.field(&c.id).is_none()) {
            self.field_controls(&mut build, def, true);
        }
        // A value nothing defines, as when its collection has not arrived from another device.
        let unknown = self.item.fields.iter().filter(|f| !self.defs().any(|d| d.id == f.id)).count();
        if unknown > 0 {
            let note = format!("{unknown} more values are kept that this version has no field for.");
            build.out.push(Control::new("unknown", Kind::Note, note));
        }
        build.out.push(Control::new("custom/add", Kind::Button, "Add a field"));

        build.out.push(Control::new("organize", Kind::Heading, "Organize"));
        let mut tags = Control::new("tags", Kind::Text, "Tags").value(&*self.tags);
        tags.hint = "work, email".into();
        tags.help = "The first tag is the group in the list.".into();
        let folder = app.session.as_ref().and_then(|s| self.folder.as_ref().map(|f| folder_label(s, f)));
        let mut folder = Control::new("folder", Kind::Open, "Folder").value(folder.unwrap_or_default());
        folder.hint = "none".into();
        folder.remove = self.folder.is_some();
        let mut aliases = Control::new("aliases", Kind::Text, "Other names").value(&*self.aliases);
        aliases.hint = "also find it by".into();
        let toggle = |key: &str, label: &str, on: bool| {
            let mut c = Control::new(key, Kind::Toggle, label).value(if on { "yes" } else { "no" });
            c.on = Some(on);
            c
        };
        build.out.extend([
            tags,
            folder,
            aliases,
            toggle("favorite", "Favorite", self.favorite),
            toggle("pinned", "Pinned", self.pinned),
            Control::new("save", Kind::Button, "Save"),
        ]);
        build.out
    }

    /// The record as it would be saved: what was changed, on top of the latest version.
    fn build(&self, app: &App) -> Item {
        let latest = app.session.as_ref().and_then(|s| s.get(&self.item.id)).filter(|_| !self.new);
        let mut item = latest.unwrap_or(&self.item).clone();
        for gone in self.item.custom.iter().filter(|c| !self.custom.iter().any(|d| d.id == c.id)) {
            item.set_value(&gone.id, None);
            item.custom.retain(|d| d.id != gone.id);
        }
        for def in &self.custom {
            match item.custom.iter_mut().find(|d| d.id == def.id) {
                Some(known) => *known = def.clone(),
                None => item.custom.push(def.clone()),
            }
        }
        for def in self.defs() {
            let draft = self.values.get(&def.id).unwrap_or(&Value::Null);
            if self.made(def) || !self.new && Some(draft) == self.original.get(&def.id) {
                continue;
            }
            let shape = shape::shape(def);
            if matches!(shape, Shape::Computed) {
                continue;
            }
            let held = from_draft(&shape, def, draft);
            let value = match (shape, held) {
                (_, Value::Null) => None,
                (_, Value::String(empty)) if empty.is_empty() => None,
                (Shape::Links { .. }, ids) => {
                    let ids = match ids {
                        Value::Array(all) => all,
                        one => vec![one],
                    };
                    // A link to one field of a record stays one.
                    let was = match self.item.value(&def.id) {
                        Some(FieldValue::Reference { to }) => to.clone(),
                        _ => Vec::new(),
                    };
                    let to = ids
                        .iter()
                        .filter_map(|v| v.as_str()?.parse::<Id>().ok())
                        .map(|id| was.iter().find(|l| l.item == id).cloned().unwrap_or(Link { item: id, field: None }))
                        .collect();
                    Some(FieldValue::Reference { to })
                }
                (_, held) => Some(FieldValue::stored(held)),
            };
            item.set_value(&def.id, value);
        }
        let mut chosen = Vec::new();
        for (field, modes) in &self.matches {
            let entries = self.values.get(field).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            for (at, entry) in entries.iter().enumerate() {
                let mode = modes.get(at).copied().unwrap_or_default();
                if let Some(site) = entry.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    chosen.push((site, mode));
                }
            }
        }
        if !self.matches.is_empty() {
            Match::keep(&mut item, &chosen);
        }
        if self.new || self.tags != self.item.tags.join(", ") {
            item.tags = split_list(&self.tags).into_iter().map(|t| t.trim_start_matches('#').to_owned()).collect();
        }
        if self.new || self.aliases != self.item.aliases.join(", ") {
            item.aliases = split_list(&self.aliases);
        }
        if self.new || self.folder != self.item.folder {
            item.folder.clone_from(&self.folder);
        }
        if self.new || self.favorite != self.item.favorite {
            item.favorite = self.favorite;
        }
        if self.new || self.pinned != self.item.pinned {
            item.pinned = self.pinned;
        }
        self.name(app, &mut item);
        item
    }

    /// Sets the site and title, and makes a new login's password from its website if none was typed.
    fn name(&self, app: &App, item: &mut Item) {
        let Some(session) = &app.session else { return };
        if self.schema.id == "login" && item.recipe().is_none() {
            let first = |item: &Item| {
                let websites = stored(item, "websites")?;
                let first = websites.as_array().map_or(websites.as_str(), |all| all.first()?.as_str())?;
                Some(first.to_owned()).filter(|s| !s.trim().is_empty())
            };
            let website = first(item);
            match &website {
                Some(website) if self.new && item.value("password").is_none() => {
                    let login = item.login().to_owned();
                    item.set_recipe(session.recipe(SiteConfig::new(website.as_str(), login)));
                }
                Some(website) if self.new || first(&self.item) != Some(website.clone()) => {
                    item.site = Some(site_name(website, !session.settings().ignore_www));
                }
                _ => {}
            }
        }
        if self.new || self.title != self.item.title {
            item.title = match self.title.trim() {
                "" => {
                    let title = session.title_for(item);
                    match &item.site {
                        Some(site) if title == self.schema.name => site.clone(),
                        _ => title,
                    }
                }
                title => title.to_owned(),
            };
        }
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let item = self.build(app);
        let session = app.session.as_ref().ok_or("Locked.")?;
        let mut problems = session.problems(&item, app.today());
        // A one-time code secret that was just typed or pasted has to make codes.
        for def in self.defs().filter(|def| def.display() == Display::Otp) {
            let typed = self.values.get(&def.id);
            if typed != self.original.get(&def.id)
                && typed.and_then(Value::as_str).is_some_and(|t| !t.is_empty())
                && otp(&item, def).is_none()
            {
                problems.push(Problem {
                    field: def.id.clone(),
                    message: "Paste an otpauth:// address or a base32 secret.".into(),
                });
            }
        }
        if !problems.is_empty() {
            return Err(self.failed(app, problems));
        }
        let (id, title) = (item.id.clone(), item.title.clone());
        if !app.store(item) {
            return Err(app.status().map(|s| s.text.clone()).unwrap_or_default().into());
        }
        if !self.derived {
            app.drafts.remove(&id);
        }
        if self.new && app.in_palette() {
            app.pick_in_palette(&id);
        } else if self.new {
            app.show_record(&id);
        } else if app.selected != Some(Choice::Saved(id.clone())) {
            app.select(Some(Choice::Saved(id)));
        }
        app.say(format!("Saved {title}."));
        Ok(())
    }

    /// Problems beside the controls of their fields.
    fn failed(&self, app: &App, problems: Vec<Problem>) -> Failed {
        let keys: Vec<String> = self.controls(app).into_iter().map(|c| c.key).collect();
        let mut fields = BTreeMap::new();
        let mut all = Vec::new();
        for Problem { field, message } in problems {
            // `servers[1].port` is the control `f/servers/1/port`.
            let path = format!("f/{}", field.replace("].", "/").replace(['[', '.'], "/").replace(']', ""));
            let label = self.defs().find(|d| d.id == field).map(|d| d.label.clone());
            let short =
                label.as_ref().and_then(|label| message.strip_prefix(&format!("{label}: "))).unwrap_or(&message);
            let key = keys
                .iter()
                .find(|k| **k == path)
                .or_else(|| keys.iter().find(|k| k.starts_with(&format!("{path}/"))))
                .or_else(|| keys.iter().find(|k| **k == format!("add/{path}")));
            if let Some(key) = key {
                fields.insert(key.clone(), short.to_owned());
            }
            all.push(match &label {
                Some(label) if !message.starts_with(label.as_str()) => format!("{label}: {message}"),
                _ => message,
            });
        }
        Failed { problem: all.join(" "), fields }
    }
}
