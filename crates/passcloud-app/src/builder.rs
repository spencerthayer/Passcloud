//! The schema builder: a collection, and one field of a collection or of a single record.

use passcloud_core::{
    Condition, Display, FieldDef, FieldVisibility, Id, Item, ItemKind, Options, Relation, Schema, Section, Sensitivity,
    Storage, export_schema, field_type, parse_schema, references,
};
use serde_json::Value;

use crate::{
    App,
    dialogs::Dialog,
    pick::{Pick, Purpose},
    records::FIELD_VISIBILITIES,
    shape::{self, Shape},
    sheet::{Body, Control, Failed, Kind, Next, Sheet},
};

/// Lowercase letters and digits with dashes between, not one of `taken`.
pub(crate) fn slug(name: &str, taken: &[String]) -> String {
    let base = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() { "field".to_owned() } else { base };
    let mut slug = base.clone();
    let mut n = 1;
    while taken.contains(&slug) {
        n += 1;
        slug = format!("{base}-{n}");
    }
    slug
}

/// `{Host name}` for the ID of the field called so, so that either can be typed.
fn by_id(template: &str, fields: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, tail)) = after.split_once('}') else { break };
        out += before;
        let (name, more) = name.split_once('.').map_or((name, None), |(a, b)| (a, Some(b)));
        let id = fields
            .iter()
            .find(|(id, _)| id == name)
            .or_else(|| fields.iter().find(|(_, label)| label.eq_ignore_ascii_case(name)))
            .map_or(name, |(id, _)| id.as_str());
        out.push('{');
        out += id;
        if let Some(more) = more {
            out.push('.');
            out += more;
        }
        out.push('}');
        rest = tail;
    }
    out + rest
}

const CONCEALMENT: [(&str, Option<Sensitivity>); 5] = [
    ("as the type says", None),
    ("private", Some(Sensitivity::Private)),
    ("partly hidden", Some(Sensitivity::Confidential)),
    ("secret", Some(Sensitivity::Secret)),
    ("asks the master password", Some(Sensitivity::Restricted)),
];

/// What filling a form takes a field for (data architecture 11), besides what its type says.
const ROLES: [&str; 21] = [
    "username",
    "email",
    "current-password",
    "new-password",
    "one-time-code",
    "given-name",
    "family-name",
    "organization",
    "street-address",
    "address-level1",
    "address-level2",
    "postal-code",
    "country",
    "tel",
    "bday",
    "cc-name",
    "cc-number",
    "cc-exp",
    "cc-csc",
    "name",
    "security-answer",
];
const AS_ITS_TYPE: &str = "as its type says";
/// The displays a value of each kind of storage can be given, by name.
fn displays(storage: Storage) -> &'static [(&'static str, Display)] {
    use Display as D;
    match storage {
        Storage::Text => &[
            ("plain", D::Raw),
            ("large type", D::LargeType),
            ("strength meter", D::Strength),
            ("QR code", D::QrCode),
            ("barcode", D::Barcode),
            ("badge", D::Badge),
            ("fingerprint", D::Fingerprint),
            ("changes", D::Diff),
        ],
        Storage::LongText => &[
            ("plain", D::Raw),
            ("code block", D::CodeBlock),
            ("large type", D::LargeType),
            ("QR code", D::QrCode),
            ("certificate summary", D::Certificate),
            ("changes", D::Diff),
        ],
        Storage::Integer | Storage::Decimal => &[
            ("plain", D::Raw),
            ("rating", D::Rating),
            ("progress bar", D::Progress),
            ("gauge", D::Gauge),
            ("percentage", D::Percentage),
            ("currency", D::Currency),
            ("sparkline", D::Sparkline),
            ("chart", D::Chart),
        ],
        Storage::List => &[("tags", D::Tags), ("sparkline", D::Sparkline), ("chart", D::Chart)],
        Storage::Date | Storage::Month | Storage::DateTime => &[
            ("formatted", D::Formatted),
            ("relative date", D::RelativeDate),
            ("countdown", D::Countdown),
            ("expiry status", D::Expiry),
        ],
        Storage::Reference => &[("linked records", D::Related), ("number of records", D::RelatedCount)],
        _ => &[],
    }
}
const NEVER_FILLED: &str = "never filled";
const BY_NAME: &str = "a field by its name";

const ALWAYS: &str = "always";
const AS_WRITTEN: &str = "as written";
const WHEN: [&str; 5] = [ALWAYS, "is", "is not", "is filled", "is empty"];

/// When a field is shown or required, as the form holds it.
#[derive(Clone)]
struct When {
    op: &'static str,
    field: String,
    value: String,
    /// One this form cannot express, kept as it is.
    written: Option<Condition>,
}

impl When {
    fn of(condition: Option<&Condition>) -> Self {
        let mut when = Self { op: ALWAYS, field: String::new(), value: String::new(), written: None };
        let text = |v: &Value| match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
            other => other.to_string(),
        };
        match condition {
            None => {}
            Some(Condition::Equals { field, value }) => {
                (when.op, when.field, when.value) = ("is", field.clone(), text(value));
            }
            Some(Condition::NotEquals { field, value }) => {
                (when.op, when.field, when.value) = ("is not", field.clone(), text(value));
            }
            Some(Condition::Filled { field }) => (when.op, when.field) = ("is filled", field.clone()),
            Some(Condition::Blank { field }) => (when.op, when.field) = ("is empty", field.clone()),
            Some(other) => (when.op, when.written) = (AS_WRITTEN, Some(other.clone())),
        }
        when
    }

    fn condition(&self, others: &[FieldDef]) -> Result<Option<Condition>, String> {
        if self.op == ALWAYS {
            return Ok(None);
        }
        if self.op == AS_WRITTEN {
            return Ok(self.written.clone());
        }
        let other = others.iter().find(|d| d.id == self.field).ok_or("Choose the field the condition looks at.")?;
        let field = other.id.clone();
        let value = match (other.storage(), self.value.as_str()) {
            (Storage::Boolean | Storage::TriState, "yes") => Value::Bool(true),
            (Storage::Boolean | Storage::TriState, "no") => Value::Bool(false),
            (Storage::Integer, text) => text.parse::<i64>().map_or_else(|_| text.into(), Value::from),
            (_, text) => text.into(),
        };
        Ok(Some(match self.op {
            "is" => Condition::Equals { field, value },
            "is not" => Condition::NotEquals { field, value },
            "is filled" => Condition::Filled { field },
            _ => Condition::Blank { field },
        }))
    }
}

/// The collection a field is part of, for what only makes sense in one.
pub(crate) struct Around {
    pub sections: Vec<Section>,
    pub others: Vec<FieldDef>,
}

pub(crate) struct FieldDraft {
    /// As it was, so that what the form does not show stays.
    def: FieldDef,
    new: bool,
    part: bool,
    taken: Vec<String>,
    around: Option<Around>,
    /// Built-in and own collections, by ID and name, for what a link may point at.
    collections: Vec<(String, String)>,
    label: String,
    kind: String,
    required: bool,
    repeated: bool,
    sensitivity: Option<Sensitivity>,
    display: Option<Display>,
    visibility: FieldVisibility,
    autofill: Option<String>,
    section: String,
    choices: String,
    targets: Vec<String>,
    many: bool,
    formula: String,
    help: String,
    shown: When,
    needed: When,
    parts: Vec<FieldDef>,
}

/// Whether the type picks from choices.
fn chooses(def: &FieldDef) -> bool {
    use passcloud_core::Interface as I;
    matches!(def.interface(), I::Dropdown | I::Radio | I::Checkboxes | I::Cards | I::MultiSelect | I::Tree)
}

/// Whether the type is a group of parts that the user names.
fn grouped(def: &FieldDef) -> bool {
    use passcloud_core::Interface as I;
    matches!(def.interface(), I::Repeater | I::Table)
        && matches!(def.storage(), Storage::List | Storage::Object)
        && matches!(
            shape::shape(&FieldDef::new("x", "x", &def.kind)),
            Shape::Items(_) | Shape::Pairs { .. } | Shape::One(_)
        )
}

impl FieldDraft {
    pub(crate) fn of(app: &App, def: FieldDef, taken: Vec<String>) -> Self {
        let collections = app
            .session
            .as_ref()
            .map(|s| s.schemas().iter().map(|s| (s.id.clone(), s.name.clone())).collect())
            .unwrap_or_default();
        Self {
            label: def.label.clone(),
            kind: def.kind.clone(),
            required: def.required,
            repeated: def.repeated,
            sensitivity: def.sensitivity,
            display: def.display,
            visibility: def.visibility,
            autofill: def.autofill.clone(),
            section: def.section.clone(),
            choices: def.options.choices.join("\n"),
            targets: def.relation.as_ref().map(|r| r.schemas.clone()).unwrap_or_default(),
            many: def.relation.as_ref().is_some_and(|r| r.many),
            formula: def.formula.clone().unwrap_or_default(),
            help: def.help.clone(),
            shown: When::of(def.visible_when.as_ref()),
            needed: When::of(def.required_when.as_ref()),
            parts: def.fields.clone(),
            new: def.id.is_empty(),
            part: false,
            def,
            taken,
            around: None,
            collections,
        }
    }

    pub(crate) fn new(app: &App, kind: &str, taken: Vec<String>, around: Option<Around>) -> Self {
        let mut draft = Self::of(app, FieldDef::new("", "", kind), taken);
        draft.around = around;
        draft
    }

    pub(crate) fn part(mut self) -> Self {
        self.part = true;
        self
    }

    pub(crate) fn around(mut self, around: Around) -> Self {
        self.around = Some(around);
        self
    }

    pub(crate) fn heading(&self) -> String {
        if self.new { "New field".into() } else { format!("Field {}", self.def.label) }
    }

    /// The definition the form describes, apart from its ID and conditions.
    fn shaped(&self) -> FieldDef {
        let mut def = self.def.clone();
        if def.kind != self.kind {
            // Settings of the old type do not carry over.
            def = FieldDef::new(def.id, def.label, self.kind.clone());
        }
        // One this form cannot offer, as an imported definition may name, stays with its type.
        def.display = self.display.filter(|d| {
            self.kind == self.def.kind && self.def.display == Some(*d)
                || displays(def.storage()).iter().any(|(_, one)| one == d)
        });
        def
    }

    pub(crate) fn controls(&self) -> Vec<Control> {
        let def = self.shaped();
        let storage = def.storage();
        let toggle = |key: &str, label: &str, on: bool| {
            let mut c = Control::new(key, Kind::Toggle, label).value(if on { "yes" } else { "no" });
            c.on = Some(on);
            c
        };
        let select = |key: &str, label: &str, value: &str, options: Vec<String>| {
            let mut c = Control::new(key, Kind::Select, label).value(value);
            c.options = options;
            c
        };
        let mut all = vec![
            Control::new("label", Kind::Text, "Label").value(&*self.label),
            Control::new("type", Kind::Open, "Type").value(field_type(&self.kind).label),
        ];
        let formula = storage == Storage::Computed;
        if !formula {
            all.push(toggle("required", "Required", self.required));
        }
        let concealment = CONCEALMENT.iter().find(|(_, s)| *s == self.sensitivity).map_or("secret", |(n, _)| n);
        all.push(select("sensitivity", "Sensitivity", concealment, CONCEALMENT.iter().map(|c| c.0.into()).collect()));
        if !self.part {
            let options = FIELD_VISIBILITIES.iter().map(|(label, _)| (*label).into()).collect();
            let visibility = FIELD_VISIBILITIES.iter().find(|(_, mode)| *mode == self.visibility).unwrap().0;
            let mut c = select("visibility", "Result visibility", visibility, options);
            c.help = "Always show displays even secret values in open, unlocked records. Restricted fields still ask for the master password.".into();
            all.push(c);
        }
        let choices = displays(storage);
        if !choices.is_empty() {
            // A choice made for another type does not carry over, so it shows as the type's own.
            let chosen = def.display.and_then(|d| choices.iter().find(|(_, one)| *one == d));
            let options = std::iter::once(AS_ITS_TYPE).chain(choices.iter().map(|c| c.0)).map(str::to_owned);
            let mut c = select("display", "Shown as", chosen.map_or(AS_ITS_TYPE, |c| c.0), options.collect());
            c.help = "How the result is formatted, not whether it is visible.".into();
            all.push(c);
        }
        if !formula && !matches!(storage, Storage::List | Storage::Reference) {
            all.push(toggle("repeated", "Several values", self.repeated));
        }
        if !formula && storage != Storage::Reference && !matches!(shape::shape(&def), Shape::Files { .. }) {
            let (role, bound) = match self.autofill.as_deref() {
                None => (AS_ITS_TYPE, None),
                Some("off") => (NEVER_FILLED, None),
                Some(role) => match role.strip_prefix("custom:") {
                    Some(name) => (BY_NAME, Some(name)),
                    None => (role, None),
                },
            };
            let options = [AS_ITS_TYPE, NEVER_FILLED].into_iter().chain(ROLES).chain([BY_NAME]);
            let mut c = select("autofill", "Autofill as", role, options.map(str::to_owned).collect());
            c.help = "What a web form's field must ask for to take this.".into();
            all.push(c);
            if let Some(name) = bound {
                let mut c = Control::new("autofill/name", Kind::Text, "Form field").value(name);
                c.hint = "the name or id on the page".into();
                c.depth = 1;
                all.push(c);
            }
        }
        if let Some(around) = &self.around
            && !around.sections.is_empty()
        {
            let label = around.sections.iter().find(|s| s.id == self.section).map_or("none", |s| &s.label);
            let options = std::iter::once("none".to_owned()).chain(around.sections.iter().map(|s| s.label.clone()));
            all.push(select("section", "Section", label, options.collect()));
        }
        if chooses(&def) {
            let mut c = Control::new("choices", Kind::Area, "Choices").value(&*self.choices);
            c.hint = "one on each line".into();
            all.push(c);
        }
        if storage == Storage::Reference {
            all.push(toggle("many", "Several records", self.many));
            let names: Vec<&str> = self
                .targets
                .iter()
                .map(|t| self.collections.iter().find(|(id, _)| id == t).map_or(t.as_str(), |(_, n)| n))
                .collect();
            let mut c = Control::new("targets", Kind::Open, "Records of").value(names.join(", "));
            c.hint = "any collection".into();
            c.remove = !names.is_empty();
            all.push(c);
        }
        if formula {
            let mut c = Control::new("formula", Kind::Text, "Formula").value(&*self.formula);
            c.hint = "{price} * {quantity}".into();
            c.help = "Fields in braces. if, concat, sum, count, days_until, age and others.".into();
            all.push(c);
        }
        if grouped(&def) {
            all.push(Control::new("parts", Kind::Heading, "Parts"));
            for (at, part) in self.parts.iter().enumerate() {
                let mut c =
                    Control::new(format!("part/{at}"), Kind::Open, part.label.clone()).value(part.field_type().label);
                (c.edit, c.remove, c.depth) = (true, true, 1);
                all.push(c);
            }
            all.push(Control::new("add/part", Kind::Button, "Add a part"));
        }
        let mut help = Control::new("help", Kind::Text, "Help").value(&*self.help);
        help.hint = "what to put here".into();
        all.push(help);
        if let Some(around) = &self.around
            && !around.others.is_empty()
        {
            for (key, label, when) in [("shown", "Shown", &self.shown), ("needed", "Required when", &self.needed)] {
                let mut options: Vec<String> = WHEN.iter().map(|s| (*s).into()).collect();
                if when.written.is_some() {
                    options.push(AS_WRITTEN.into());
                }
                all.push(select(key, label, when.op, options));
                if matches!(when.op, ALWAYS | AS_WRITTEN) {
                    continue;
                }
                let other = around.others.iter().find(|d| d.id == when.field);
                let labels = around.others.iter().map(|d| d.label.clone()).collect();
                let mut field = select(&format!("{key}/field"), "which field", other.map_or("", |d| &d.label), labels);
                field.depth = 1;
                all.push(field);
                if matches!(when.op, "is" | "is not") {
                    let choices = match other.map(FieldDef::storage) {
                        Some(Storage::Boolean | Storage::TriState) => vec!["yes".into(), "no".into()],
                        _ => other.map(|d| d.options.choices.clone()).unwrap_or_default(),
                    };
                    let mut value = if choices.is_empty() {
                        Control::new(format!("{key}/value"), Kind::Text, "value").value(&*when.value)
                    } else {
                        select(&format!("{key}/value"), "value", &when.value, choices)
                    };
                    value.depth = 1;
                    all.push(value);
                }
            }
        }
        all.push(Control::new("save", Kind::Button, "Save field"));
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        let on = value == "true";
        match key {
            "label" => self.label = value.into(),
            "type" => self.kind = value.into(),
            "required" => self.required = on,
            "repeated" => self.repeated = on,
            "many" => self.many = on,
            "sensitivity" => {
                if let Some((_, sensitivity)) = CONCEALMENT.iter().find(|(name, _)| *name == value) {
                    self.sensitivity = *sensitivity;
                }
            }
            "display" => {
                let choices = displays(self.shaped().storage());
                self.display = choices.iter().find(|(name, _)| *name == value).map(|(_, display)| *display);
            }
            "visibility" => {
                if let Some((_, mode)) = FIELD_VISIBILITIES.iter().find(|(label, _)| *label == value) {
                    self.visibility = *mode;
                }
            }
            "autofill" => {
                self.autofill = match value {
                    AS_ITS_TYPE => None,
                    NEVER_FILLED => Some("off".into()),
                    BY_NAME => Some("custom:".into()),
                    role => Some(role.into()),
                }
            }
            "autofill/name" => self.autofill = Some(format!("custom:{value}")),
            "section" => {
                let sections = self.around.as_ref().map(|a| a.sections.as_slice()).unwrap_or_default();
                self.section = sections.iter().find(|s| s.label == value).map(|s| s.id.clone()).unwrap_or_default();
            }
            "choices" => self.choices = value.into(),
            "formula" => self.formula = value.into(),
            "help" => self.help = value.into(),
            "targets" => self.targets = value.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            _ => {
                let (key, part) = key.split_once('/').unwrap_or((key, ""));
                let other = self.around.as_ref().and_then(|a| a.others.iter().find(|d| d.label == value));
                let when = match key {
                    "shown" => &mut self.shown,
                    "needed" => &mut self.needed,
                    _ => return,
                };
                match part {
                    "" => {
                        when.op = WHEN.into_iter().find(|op| *op == value).unwrap_or(AS_WRITTEN);
                    }
                    "field" => when.field = other.map(|d| d.id.clone()).unwrap_or_default(),
                    _ => when.value = value.into(),
                }
            }
        }
    }

    pub(crate) fn check(&mut self, _: &str) {}

    pub(crate) fn remove(&mut self, key: &str) {
        if key == "targets" {
            self.targets.clear();
        } else if let Some(at) = key.strip_prefix("part/").and_then(|at| at.parse::<usize>().ok())
            && at < self.parts.len()
        {
            self.parts.remove(at);
        }
    }

    pub(crate) fn press(&mut self, app: &mut App, key: &str) -> Next {
        match key {
            "type" => Next::over(Dialog::Pick(Pick::new(Purpose::SheetType { key: key.into() }))),
            "targets" => {
                Next::over(Dialog::Pick(Pick::new(Purpose::Targets { key: key.into(), chosen: self.targets.clone() })))
            }
            "add/part" => Next::over(Dialog::Pick(Pick::new(Purpose::FieldType))),
            _ => self.edit(app, key),
        }
    }

    pub(crate) fn edit(&mut self, app: &mut App, key: &str) -> Next {
        let Some(part) = key.strip_prefix("part/").and_then(|at| self.parts.get(at.parse::<usize>().ok()?)) else {
            return Next::Stay;
        };
        let draft = FieldDraft::of(app, part.clone(), self.taken_parts()).part();
        Next::over(Dialog::Sheet(Sheet::new(app, Body::Field(Box::new(draft)))))
    }

    pub(crate) fn taken_parts(&self) -> Vec<String> {
        self.parts.iter().map(|p| p.id.clone()).collect()
    }

    pub(crate) fn put_part(&mut self, part: FieldDef) {
        match self.parts.iter_mut().find(|p| p.id == part.id) {
            Some(known) => *known = part,
            None => self.parts.push(part),
        }
    }

    /// The finished definition, or why it cannot be one.
    fn finish(&self) -> Result<FieldDef, String> {
        let label = self.label.trim();
        if label.is_empty() {
            return Err("Give the field a label.".into());
        }
        let mut def = self.shaped();
        def.label = label.into();
        if def.id.is_empty() {
            def.id = slug(label, &self.taken);
        }
        let storage = def.storage();
        def.required = self.required && storage != Storage::Computed;
        def.repeated = self.repeated && !matches!(storage, Storage::List | Storage::Reference | Storage::Computed);
        def.sensitivity = self.sensitivity;
        def.visibility = self.visibility;
        // A field bound to no name is bound to nothing.
        def.autofill = self.autofill.clone().filter(|role| role != "custom:");
        def.section.clone_from(&self.section);
        def.help = self.help.trim().into();
        if chooses(&def) {
            let choices: Vec<String> =
                self.choices.lines().map(str::trim).filter(|c| !c.is_empty()).map(str::to_owned).collect();
            if choices.is_empty() {
                return Err("Give it at least one choice.".into());
            }
            def.options = Options { choices, ..def.options };
        }
        def.relation =
            (storage == Storage::Reference).then(|| Relation { schemas: self.targets.clone(), many: self.many });
        let others = self.around.as_ref().map(|a| a.others.as_slice()).unwrap_or_default();
        def.formula = None;
        if storage == Storage::Computed {
            let names: Vec<(String, String)> = others.iter().map(|d| (d.id.clone(), d.label.clone())).collect();
            let formula = by_id(self.formula.trim(), &names);
            if formula.is_empty() {
                return Err("Type the formula.".into());
            }
            let read = references(&formula).map_err(|e| format!("The formula is wrong: {e}."))?;
            if read.iter().any(|name| others.iter().any(|d| d.id == *name && d.is_secret())) {
                return Err("A formula can't read a secret field: its result is shown openly.".into());
            }
            def.formula = Some(formula);
        }
        if self.around.is_some() {
            def.visible_when = self.shown.condition(others)?;
            def.required_when = self.needed.condition(others)?;
        }
        def.fields = if grouped(&def) { self.parts.clone() } else { Vec::new() };
        Ok(def)
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let def = self.finish()?;
        let Some(Dialog::Sheet(parent)) = app.below.last_mut() else { return Err("Nothing to add it to.".into()) };
        let key = match &mut parent.body {
            Body::Record(draft) => {
                let key = format!("custom/{}", def.id);
                draft.put_custom(def);
                key
            }
            Body::Collection(draft) => draft.put_field(def),
            Body::Field(draft) => {
                draft.put_part(def);
                "add/part".into()
            }
            _ => return Err("Nothing to add it to.".into()),
        };
        parent.dirty = true;
        parent.at = key;
        app.refocus();
        Ok(())
    }
}

pub(crate) struct SchemaDraft {
    /// The item being changed, for a collection that exists.
    item: Option<Id>,
    schema: Schema,
}

impl SchemaDraft {
    pub(crate) fn new() -> Self {
        let schema = Schema { version: 1, group: "Your collections".into(), ..Schema::default() };
        Self { item: None, schema }
    }

    /// A copy of a template or collection, to make one's own.
    pub(crate) fn copy(schema: &Schema) -> Self {
        let mut schema = schema.clone();
        schema.id.clear();
        schema.version = 1;
        schema.name = format!("{} copy", schema.name);
        schema.group = "Your collections".into();
        Self { item: None, schema }
    }

    pub(crate) fn of(item: &Item) -> Option<Self> {
        let schema = item.definition.as_deref()?.clone();
        Some(Self { item: Some(item.id.clone()), schema })
    }

    pub(crate) fn heading(&self) -> String {
        match self.item {
            Some(_) => format!("Collection {}", self.schema.name),
            None => "New collection".into(),
        }
    }

    pub(crate) fn controls(&self, app: &App) -> Vec<Control> {
        let schema = &self.schema;
        let name = Control::new("name", Kind::Text, "Name").value(&*schema.name);
        let mut group = Control::new("group", Kind::Text, "Group").value(&*schema.group);
        if let Some(session) = &app.session {
            for other in session.schemas() {
                if !other.group.is_empty() && !group.options.contains(&other.group) {
                    group.options.push(other.group.clone());
                }
            }
        }
        let mut title = Control::new("title", Kind::Text, "Title from").value(&*schema.title);
        title.hint = "{hostname} ({environment})".into();
        title.help = "How a record is titled when you give none: fields in braces.".into();
        let mut all = vec![name, group, title, Control::new("sections", Kind::Heading, "Sections")];
        for (at, section) in schema.sections.iter().enumerate() {
            let mut c = Control::new(format!("section/{at}"), Kind::Text, (at + 1).to_string()).value(&*section.label);
            (c.remove, c.moves, c.depth) = (true, true, 1);
            all.push(c);
        }
        all.push(Control::new("add/section", Kind::Button, "Add a section"));
        all.push(Control::new("fields", Kind::Heading, "Fields"));
        for (at, def) in schema.fields.iter().enumerate() {
            let mut about = vec![def.field_type().label.to_owned()];
            if def.required {
                about.push("required".into());
            }
            if def.is_secret() {
                about.push("secret".into());
            }
            if let Some(section) = schema.sections.iter().find(|s| s.id == def.section) {
                about.push(section.label.clone());
            }
            let mut c = Control::new(format!("field/{at}"), Kind::Open, def.label.clone()).value(about.join(" · "));
            (c.edit, c.remove, c.moves, c.depth) = (true, true, true, 1);
            all.push(c);
        }
        all.push(Control::new("add/field", Kind::Button, "Add a field"));
        all.push(Control::new("save", Kind::Button, "Save collection"));
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match key {
            "name" => self.schema.name = value.into(),
            "group" => self.schema.group = value.into(),
            "title" => self.schema.title = value.into(),
            _ => {
                if let Some(section) =
                    key.strip_prefix("section/").and_then(|at| self.schema.sections.get_mut(at.parse::<usize>().ok()?))
                {
                    section.label = value.into();
                }
            }
        }
    }

    pub(crate) fn remove(&mut self, key: &str) {
        let at = |prefix: &str| key.strip_prefix(prefix).and_then(|at| at.parse::<usize>().ok());
        if let Some(at) = at("section/").filter(|at| *at < self.schema.sections.len()) {
            let gone = self.schema.sections.remove(at).id;
            self.schema.fields.iter_mut().filter(|f| f.section == gone).for_each(|f| f.section.clear());
        }
        if let Some(at) = at("field/").filter(|at| *at < self.schema.fields.len()) {
            let gone = self.schema.fields.remove(at).id;
            // A condition on a field that is gone would hide its field for good.
            let looks_at = |c: &Option<Condition>| {
                matches!(c, Some(Condition::Equals { field, .. } | Condition::NotEquals { field, .. }
                    | Condition::Filled { field } | Condition::Blank { field }) if *field == gone)
            };
            for field in &mut self.schema.fields {
                if looks_at(&field.visible_when) {
                    field.visible_when = None;
                }
                if looks_at(&field.required_when) {
                    field.required_when = None;
                }
            }
        }
    }

    pub(crate) fn move_line(&mut self, key: &str, forward: bool) -> Option<String> {
        let (what, at) = key.split_once('/')?;
        let at: usize = at.parse().ok()?;
        let count = match what {
            "section" => self.schema.sections.len(),
            "field" => self.schema.fields.len(),
            _ => return None,
        };
        let to = if forward { at + 1 } else { at.checked_sub(1)? };
        if at >= count || to >= count {
            return None;
        }
        match what {
            "section" => self.schema.sections.swap(at, to),
            _ => self.schema.fields.swap(at, to),
        }
        Some(format!("{what}/{to}"))
    }

    fn around(&self, except: Option<usize>) -> Around {
        let others = self.schema.fields.iter().enumerate().filter(|(i, _)| Some(*i) != except);
        Around { sections: self.schema.sections.clone(), others: others.map(|(_, d)| d.clone()).collect() }
    }

    fn taken(&self) -> Vec<String> {
        self.schema.fields.iter().map(|f| f.id.clone()).collect()
    }

    /// A field form for a new field of this collection.
    pub(crate) fn new_field(&self, app: &App, kind: &str) -> FieldDraft {
        FieldDraft::new(app, kind, self.taken(), Some(self.around(None)))
    }

    pub(crate) fn put_field(&mut self, def: FieldDef) -> String {
        match self.schema.fields.iter().position(|f| f.id == def.id) {
            Some(at) => {
                self.schema.fields[at] = def;
                format!("field/{at}")
            }
            None => {
                self.schema.fields.push(def);
                format!("field/{}", self.schema.fields.len() - 1)
            }
        }
    }

    pub(crate) fn press(&mut self, app: &mut App, key: &str) -> Next {
        match key {
            "add/section" => {
                let taken: Vec<String> = self.schema.sections.iter().map(|s| s.id.clone()).collect();
                let id = slug("section", &taken);
                self.schema.sections.push(Section { id, label: String::new() });
                Next::Stay
            }
            "add/field" => Next::over(Dialog::Pick(Pick::new(Purpose::FieldType))),
            _ => self.edit(app, key),
        }
    }

    pub(crate) fn edit(&mut self, app: &mut App, key: &str) -> Next {
        let Some((at, def)) = key
            .strip_prefix("field/")
            .and_then(|at| at.parse::<usize>().ok())
            .and_then(|at| Some((at, self.schema.fields.get(at)?)))
        else {
            return Next::Stay;
        };
        let draft = FieldDraft::of(app, def.clone(), self.taken()).around(self.around(Some(at)));
        Next::over(Dialog::Sheet(Sheet::new(app, Body::Field(Box::new(draft)))))
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let mut schema = self.schema.clone();
        schema.name = schema.name.trim().into();
        if schema.name.is_empty() {
            return Err("Give the collection a name.".into());
        }
        if schema.sections.iter().any(|s| s.label.trim().is_empty()) {
            return Err("Name every section, or remove it.".into());
        }
        let names: Vec<(String, String)> = schema.fields.iter().map(|d| (d.id.clone(), d.label.clone())).collect();
        schema.title = by_id(schema.title.trim(), &names);
        let session = app.session.as_ref().ok_or("Locked.")?;
        let item = self.item.as_ref().and_then(|id| session.entry(id)).cloned();
        match &item {
            Some(known) => schema.version = known.definition.as_ref().map_or(1, |d| d.version + 1),
            None => {
                // Its own ID on every device, and never a built-in's.
                let random = Id::random().to_string();
                schema.id = format!("{}-{}", slug(&schema.name, &[]), &random[..6]);
            }
        }
        parse_schema(&export_schema(&schema))?;
        let mut item = item.unwrap_or_else(|| Item::of_kind(ItemKind::Schema, ""));
        item.title.clone_from(&schema.name);
        let name = schema.name.clone();
        item.definition = Some(Box::new(schema));
        if !app.store(item) {
            return Err(app.status().map(|s| s.text.clone()).unwrap_or_default().into());
        }
        app.say(format!("Saved the {name} collection."));
        Ok(())
    }
}
