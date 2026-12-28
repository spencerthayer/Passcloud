//! The vault's schemas, folders, views and links, on top of its items.

use serde_json::Value;

use crate::{
    Context, Error, FieldDef, FieldValue, GenerateError, Id, Item, ItemKind, Problem, RecoverySecret, Result, Schema,
    Session, Storage, VaultFile, builtin, builtins,
    date::parse_date,
    evaluate,
    keys::{derive_kek, secret_for},
    references, site_name, validate,
};

/// How many links are followed to reach a value.
const DEPTH: usize = 8;

impl Session {
    fn of_kind(&self, kind: ItemKind) -> Vec<&Item> {
        let mut all: Vec<_> =
            self.items.values().filter(|i| i.kind == kind && !i.deleted && i.trashed.is_none()).collect();
        all.sort_by_cached_key(|item| (item.title.to_lowercase(), item.id.clone()));
        all
    }

    pub fn folders(&self) -> Vec<&Item> {
        self.of_kind(ItemKind::Folder)
    }

    pub fn views(&self) -> Vec<&Item> {
        self.of_kind(ItemKind::View)
    }

    /// Folders from the outermost to the one given.
    pub fn folder_path(&self, folder: &Id) -> Vec<&Item> {
        let mut path = Vec::new();
        let mut next = Some(folder);
        while let Some(found) = next.and_then(|id| self.items.get(id)) {
            // Two devices can each move one folder into the other.
            if found.kind != ItemKind::Folder || found.deleted || path.iter().any(|p: &&Item| p.id == found.id) {
                break;
            }
            path.push(found);
            next = found.folder.as_ref();
        }
        path.reverse();
        path
    }

    /// Records and folders in the trash, newest first.
    pub fn trashed(&self) -> Vec<&Item> {
        let mut all: Vec<_> = self.items.values().filter(|i| i.trashed.is_some() && !i.deleted).collect();
        all.sort_by(|a, b| b.trashed.cmp(&a.trashed));
        all
    }

    pub fn trash(&mut self, id: &Id, now_ms: u64) -> Result<VaultFile> {
        let mut item = self.live(id)?.clone();
        item.trashed = Some(self.clock.tick(now_ms));
        self.put(item, now_ms)
    }

    pub fn untrash(&mut self, id: &Id, now_ms: u64) -> Result<VaultFile> {
        let mut item = self.live(id)?.clone();
        item.trashed = None;
        self.put(item, now_ms)
    }

    pub(crate) fn live(&self, id: &Id) -> Result<&Item> {
        self.items.get(id).filter(|item| !item.deleted).ok_or(Error::NoSuchItem)
    }

    /// Any item that is not deleted: a record, folder, view or collection, trashed ones included.
    pub fn entry(&self, id: &Id) -> Option<&Item> {
        self.live(id).ok()
    }

    /// The item holding the definition of one of the user's collections.
    pub fn schema_item(&self, schema: &str) -> Option<&Item> {
        self.of_kind(ItemKind::Schema)
            .into_iter()
            .filter(|item| item.definition.as_ref().is_some_and(|d| d.id == schema))
            .max_by_key(|item| item.definition.as_ref().map(|d| d.version))
    }

    /// Checks the master password again, for what an unlocked vault does not give without it. As slow as
    /// unlocking.
    pub fn verify(&self, master: &str, secret: Option<&RecoverySecret>) -> Result<()> {
        let secret = secret_for(self.header.profile.security_mode, secret)?;
        let kek = derive_kek(master, secret, &self.header.kdf)?;
        self.header.open_data_key(&kek).map(drop)
    }

    /// The user's own schemas. One that reuses a built-in ID is ignored: a shared definition must not quietly
    /// change what "login" means.
    pub fn custom_schemas(&self) -> Vec<&Schema> {
        let mut all: Vec<&Schema> = self
            .of_kind(ItemKind::Schema)
            .into_iter()
            .filter_map(|item| item.definition.as_deref())
            .filter(|schema| builtin(&schema.id).is_none())
            .collect();
        all.sort_by(|a, b| a.id.cmp(&b.id).then(b.version.cmp(&a.version)));
        all.dedup_by(|a, b| a.id == b.id);
        all
    }

    /// Built-in schemas, then the user's.
    pub fn schemas(&self) -> Vec<&Schema> {
        builtins().iter().chain(self.custom_schemas()).collect()
    }

    pub fn schema(&self, id: &str) -> Option<&Schema> {
        builtin(id).or_else(|| self.custom_schemas().into_iter().find(|schema| schema.id == id))
    }

    /// Every field of a record, with values or not. A value nothing defines, as when the schema has not
    /// arrived from another device, is treated as a concealed secret.
    pub fn defs(&self, item: &Item) -> Vec<FieldDef> {
        let mut all: Vec<FieldDef> = self.schema(&item.schema).map(|s| s.fields.clone()).unwrap_or_default();
        for def in &item.custom {
            if !all.iter().any(|f| f.id == def.id) {
                all.push(def.clone());
            }
        }
        for field in &item.fields {
            if !all.iter().any(|f| f.id == field.id) {
                all.push(FieldDef::new(&field.id, &field.id, "unknown"));
            }
        }
        all
    }

    /// The text of one field: typed, made, computed or followed through links.
    pub fn value_of(&self, item: &Item, field: &str, this_year: i32, today: i64) -> Option<Result<String>> {
        self.follow(item, field, this_year, today, 0)
    }

    fn follow(&self, item: &Item, field: &str, year: i32, today: i64, depth: usize) -> Option<Result<String>> {
        if depth > DEPTH {
            return Some(Err(GenerateError::Reference.into()));
        }
        let def = self.defs(item).into_iter().find(|f| f.id == field);
        if let Some(formula) = def.as_ref().and_then(|d| d.formula.as_deref()) {
            let value = self.compute(item, formula, today);
            return Some(value.map(|v| crate::Data::new(v).text().to_string()));
        }
        match item.value(field)? {
            FieldValue::Reference { to } => {
                let link = to.first()?;
                let other = self.live(&link.item).ok()?;
                let wanted = link.field.as_deref().unwrap_or("password");
                match link.field {
                    Some(_) => self.follow(other, wanted, year, today, depth + 1),
                    None => Some(Ok(other.title.clone())),
                }
            }
            value => Some(value.resolve(self.root(), year).map(|text| text.to_string()).map_err(Into::into)),
        }
    }

    /// A computed field. It may not read a secret one, here or through a link: its result is shown openly.
    pub fn compute(&self, item: &Item, formula: &str, today: i64) -> Result<Value> {
        let defs = self.defs(item);
        let secret = |name: &str| match name.split_once('.') {
            None => defs.iter().any(|f| f.id == name && f.is_secret()),
            Some((link, field)) => self
                .linked(item, link)
                .iter()
                .any(|other| self.defs(other).iter().any(|f| f.id == field && f.is_secret())),
        };
        if references(formula)?.iter().any(|name| secret(name)) {
            return Err(Error::SecretInFormula);
        }
        Ok(evaluate(formula, &Values { session: self, item, today })?)
    }

    fn linked(&self, item: &Item, field: &str) -> Vec<&Item> {
        match item.value(field) {
            Some(FieldValue::Reference { to }) => to.iter().filter_map(|link| self.live(&link.item).ok()).collect(),
            _ => Vec::new(),
        }
    }

    /// Records that point at this one.
    pub fn referrers(&self, id: &Id) -> Vec<&Item> {
        let points =
            |value: &FieldValue| matches!(value, FieldValue::Reference { to } if to.iter().any(|l| l.item == *id));
        self.items().into_iter().filter(|item| item.fields.iter().any(|f| points(&f.value))).collect()
    }

    /// What is wrong with a record, before it is saved or for the dashboard.
    pub fn problems(&self, item: &Item, today: i64) -> Vec<Problem> {
        let defs = self.defs(item);
        let values = |field: &str| match item.value(field) {
            Some(FieldValue::Stored { value }) => Some(value.reveal().clone()),
            // There is a value, though not one to check.
            Some(FieldValue::Derived { .. }) => Some(Value::Null),
            // One link to a field that takes one is checked as one, not as a list of one.
            Some(value @ FieldValue::Reference { .. }) => {
                let many = defs.iter().any(|d| d.id == field && d.relation.as_ref().is_some_and(|r| r.many));
                Some(match plain(Some(value)) {
                    Value::Array(mut ids) if !many && ids.len() == 1 => ids.remove(0),
                    ids => ids,
                })
            }
            None => None,
        };
        let made = |field: &str| matches!(item.value(field), Some(FieldValue::Derived { .. }));
        let mut found = validate(&defs, &values, today);
        found.retain(|problem| !made(&problem.field));
        for problem in &mut found {
            if let Some(def) = defs.iter().find(|d| d.id == problem.field) {
                problem.message = format!("{}: {}", def.label, problem.message);
            }
        }
        for def in &defs {
            let Some(value) = item.value(&def.id) else { continue };
            let mut wrong = |message: &str| {
                found.push(Problem { field: def.id.clone(), message: format!("{} {message}", def.label) })
            };
            if let FieldValue::Reference { to } = value {
                let relation = def.relation.clone().unwrap_or_default();
                if !relation.many && to.len() > 1 {
                    wrong("takes one record.");
                }
                for link in to {
                    match self.live(&link.item) {
                        Err(_) => wrong("points at a record that is gone."),
                        Ok(other) if !relation.schemas.is_empty() && !relation.schemas.contains(&other.schema) => {
                            wrong("points at the wrong kind of record.")
                        }
                        Ok(_) => {}
                    }
                }
            }
            let same = |other: &&Item| {
                other.id != item.id && other.schema == item.schema && other.value(&def.id) == Some(value)
            };
            if def.unique && self.items().iter().any(same) {
                wrong("is already used by another record.");
            }
        }
        found
    }

    /// The title a record gets when none is typed: its schema's `{field}` template, filled with plain values.
    pub fn title_for(&self, item: &Item) -> String {
        let Some(schema) = self.schema(&item.schema) else { return String::new() };
        let defs = self.defs(item);
        let mut title = String::new();
        let mut rest = schema.title.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            let Some((name, tail)) = after.split_once('}') else { break };
            title += before;
            if let (Some(def), Some(value)) = (defs.iter().find(|f| f.id == name), item.value(name))
                && !def.is_secret()
            {
                title += &self.title_part(def, value);
            }
            rest = tail;
        }
        title += rest;
        let title = title.replace("()", "");
        let title = title.trim_matches(|c: char| c.is_whitespace() || "-–—·:/,@".contains(c));
        // `{database} on {hostname}` with one of the two.
        let title = title.strip_suffix(" on").or_else(|| title.strip_prefix("on ")).unwrap_or(title);
        if title.is_empty() { schema.name.clone() } else { title.to_owned() }
    }

    /// A value as a title shows it: of several websites the first one's site, of several names all of them,
    /// and of a link the title of what it points at.
    fn title_part(&self, def: &FieldDef, value: &FieldValue) -> String {
        match value {
            FieldValue::Reference { to } => to
                .iter()
                .filter_map(|link| self.entry(&link.item))
                .map(|other| other.title.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            FieldValue::Stored { value } if def.storage() == Storage::Text && def.field_type().id == "url" => {
                let first = match value.reveal() {
                    Value::Array(all) => all.iter().find_map(Value::as_str),
                    other => other.as_str(),
                };
                first.map(|url| site_name(url, false)).unwrap_or_default()
            }
            FieldValue::Stored { value } => match value.reveal() {
                Value::Array(all) => all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                _ => value.text().to_string(),
            },
            FieldValue::Derived { .. } => String::new(),
        }
    }
}

struct Values<'a> {
    session: &'a Session,
    item: &'a Item,
    today: i64,
}

fn plain(value: Option<&FieldValue>) -> Value {
    match value {
        Some(FieldValue::Stored { value }) => value.reveal().clone(),
        Some(FieldValue::Reference { to }) => to.iter().map(|l| Value::from(l.item.as_str())).collect(),
        _ => Value::Null,
    }
}

impl Context for Values<'_> {
    fn value(&self, field: &str) -> Option<Value> {
        self.item.value(field).map(|value| plain(Some(value)))
    }

    fn related(&self, reference: &str, field: &str) -> Vec<Value> {
        self.session
            .linked(self.item, reference)
            .into_iter()
            .map(|other| if field.is_empty() { Value::from(other.id.as_str()) } else { plain(other.value(field)) })
            .collect()
    }

    fn today(&self) -> i64 {
        self.today
    }
}

/// `2027-03-01` as a day number, for callers that hold the date as text.
pub fn day(date: &str) -> Option<i64> {
    parse_date(date)
}
