//! Puts named source values into the fields of a template. What has no place is kept, hidden.

use std::collections::HashMap;

use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Map, Value, json};

use super::{ImportError, Imported, Result};
use crate::{
    Data, Display, FieldDef, FieldValue, Id, Interface, Item, ItemKind, Sensitivity, Storage, builtin, check_value,
    is_site_like, site_name,
};

const MAX_ITEMS: usize = 20_000;
/// Values of one record.
const MAX_FIELDS: usize = 500;
/// Bytes of one value.
const MAX_TEXT: usize = 1024 * 1024;
const MAX_NAME: usize = 256;
const MAX_FOLDER_DEPTH: usize = 32;
const MAX_ATTACHMENT: usize = 8 * 1024 * 1024;
pub(super) const MAX_ATTACHED: usize = 48 * 1024 * 1024;

/// `(template or any, names a source uses, field)`. A field's own ID and label need no entry.
#[rustfmt::skip]
const ALIASES: &[(&str, &str, &str)] = &[
    ("login", "url website webaddress loginuri urls uri", "websites"),
    ("login", "user loginname login userid", "username"),
    ("login", "totp otp otpauth otpsecret otpurl onetimepassword totpuri timeotpsecretbase32 totpseed", "totp"),
    ("credit-card", "ccnum number cardnumber ccnumber creditcardnumber", "number"),
    ("credit-card", "nameoncard cardholdername ccname cardholder accountholder", "cardholder"),
    ("credit-card", "cvv cvc securitycode code cccvc cvvcvc verificationnumber", "verification-code"),
    ("credit-card", "expiry expirationdate expiration ccexpiry expdate expirydate", "expiration"),
    ("credit-card", "bank issuingbank issuername", "issuer"),
    ("bank-account", "bankname bank institutionname", "institution"),
    ("bank-account", "type accounttype", "account-type"),
    ("bank-account", "accountno accountnumber", "account-number"),
    ("bank-account", "routingno routingnumber aba", "routing-number"),
    ("bank-account", "swiftcode swift bic", "swift"),
    ("bank-account", "ibannumber", "iban"),
    ("database", "type databasetype", "engine"),
    ("database", "server host", "hostname"),
    ("database", "databasename", "database"),
    ("server", "url host server address", "hostname"),
    ("wireless-network", "networkname network name", "ssid"),
    ("wireless-network", "wirelesspassword passphrase wifipassword", "password"),
    ("wireless-network", "wirelesssecurity authentication encryptiontype encryption securitytype", "security"),
    ("software-license", "licensekey regcode key", "license-key"),
    ("software-license", "productversion", "version"),
    ("software-license", "licensedto regname registeredname licensee", "purchaser"),
    ("software-license", "numberoflicenses", "seats"),
    ("passport", "fullname", "name"),
    ("passport", "passportnumber", "number"),
    ("passport", "issuingauthority authority issuingcountry placeofissue", "issuer"),
    ("passport", "dateofbirth birthdate", "birth-date"),
    ("passport", "issuedate issueddate dateofissue", "issued"),
    ("passport", "expirydate expirationdate expiry", "expiration"),
    ("driver-license", "fullname", "name"),
    ("driver-license", "licensenumber licenseno", "number"),
    ("driver-license", "state", "jurisdiction"),
    ("driver-license", "licenseclass", "class"),
    ("driver-license", "issuedate issueddate dateofissue", "issued"),
    ("driver-license", "expirydate expirationdate expiry", "expiration"),
    ("national-identity-card", "fullname", "name"),
    ("social-security-record", "ssn socialsecuritynumber", "number"),
    ("membership", "membershipno membershipnumber memberid", "member-id"),
    ("membership", "membername fullname", "name"),
    ("membership", "orgname group", "organization"),
    ("membership", "expirydate expirationdate expiry", "expiration"),
    ("reward-program", "companyname", "program"),
    ("reward-program", "membershipno memberid", "membership-number"),
    ("email-account", "email emailaddress", "address"),
    ("email-account", "url weburl", "webmail"),
    ("identity", "firstname", "given-name"),
    ("identity", "initial middleinitial", "middle-name"),
    ("identity", "lastname surname", "family-name"),
    ("identity", "title", "prefix"),
    ("identity", "email emailaddress", "emails"),
    ("identity", "phone telephone defphone homephone cellphone busphone phonenumber", "telephones"),
    ("identity", "dateofbirth birthdate", "birth-date"),
    ("api-credential", "credential apikey clientid", "key"),
    ("api-credential", "apisecret clientsecret", "secret"),
    ("api-credential", "url hostname", "endpoint"),
    ("api-credential", "expires expirydate", "expiration"),
    ("ssh-key", "keytype type", "algorithm"),
    ("insurance-policy", "company companyname", "provider"),
    ("insurance-policy", "number", "policy-number"),
    ("health-insurance", "company companyname", "provider"),
    ("health-insurance", "policyid policynumber", "policy-number"),
    ("health-insurance", "memberid", "member-id"),
    ("health-insurance", "groupid groupnumber", "group-number"),
    ("instant-messaging-account", "nickname", "username"),
];

/// Lowercase letters and digits: `Card Number`, `card_number` and `cardNumber` are one name.
pub(super) fn normal(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub(super) struct Record {
    pub item: Item,
    unmapped: usize,
}

impl Record {
    pub fn new(schema: &str, title: &str) -> Self {
        Self { item: Item::record(schema, title.trim()), unmapped: 0 }
    }

    /// The template field a source name means.
    fn target(&self, name: &str) -> Option<&'static FieldDef> {
        let schema = builtin(&self.item.schema)?;
        let key = normal(name);
        if key.is_empty() {
            return None;
        }
        let alias = ALIASES
            .iter()
            .find(|(of, names, _)| *of == schema.id && names.split(' ').any(|n| n == key))
            .map(|(_, _, field)| *field);
        match alias {
            Some(id) => schema.field(id),
            None => schema.fields.iter().find(|f| normal(&f.id) == key || normal(&f.label) == key),
        }
    }

    pub fn has(&self, field: &str) -> bool {
        self.item.value(field).is_some()
    }

    pub fn text(&self, field: &str) -> &str {
        match self.item.value(field) {
            Some(FieldValue::Stored { value }) => value.as_str().unwrap_or_default(),
            _ => "",
        }
    }

    /// A value under the name the source gives it.
    pub fn put(&mut self, name: &str, value: &str) {
        self.put_named(&[name], value);
    }

    /// The first name that means a field wins; the last is the label if none does.
    pub fn put_named(&mut self, names: &[&str], value: &str) {
        if value.is_empty() {
            return;
        }
        let label = names.iter().rev().find(|n| !n.is_empty()).copied().unwrap_or("Value");
        for name in names {
            match normal(name).as_str() {
                "notes" | "note" | "comments" | "comment" => return self.note(value),
                "tags" | "labels" => return self.tags(value),
                "email" if matches!(self.item.schema.as_str(), "login") && !self.has("username") => {
                    return self.put("username", value);
                }
                _ => {}
            }
            if let Some(def) = self.target(name) {
                if !self.fill(def, value) {
                    self.hidden(label, value);
                }
                return;
            }
        }
        self.hidden(label, value);
    }

    /// A value the source kept hidden. It goes to a field that keeps it so, or to a secret one of its own,
    /// whatever its name suggests.
    pub fn put_secret(&mut self, names: &[&str], value: &str) {
        if value.is_empty() {
            return;
        }
        let target = names.iter().filter_map(|name| self.target(name)).find(|def| def.is_secret());
        if target.is_some_and(|def| self.fill(def, value)) {
            return;
        }
        let label = names.iter().rev().find(|n| !n.is_empty()).copied().unwrap_or("Value");
        self.hidden(label, value);
    }

    /// Whether the value fits the field and was taken.
    fn fill(&mut self, def: &'static FieldDef, text: &str) -> bool {
        let Some(value) = convert(def, text) else { return false };
        let list = def.repeated || def.storage() == Storage::List;
        match self.item.value(&def.id) {
            None => {
                let value = if list && !value.is_array() { json!([value]) } else { value };
                self.item.set_value(&def.id, Some(FieldValue::stored(value)));
            }
            Some(FieldValue::Stored { value: old }) if list => {
                let mut all = old.reveal().as_array().cloned().unwrap_or_default();
                match value {
                    Value::Array(more) => all.extend(more),
                    one if all.contains(&one) => return true,
                    one => all.push(one),
                }
                self.item.set_value(&def.id, Some(FieldValue::stored(all)));
            }
            Some(FieldValue::Stored { value: old }) => return *old.reveal() == value,
            _ => return false,
        }
        true
    }

    /// Free text, in the template's notes.
    pub fn note(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let id = if self.item.schema == "secure-note" { "content" } else { "notes" };
        let joined = match self.text(id) {
            "" => text.to_owned(),
            old => format!("{old}\n\n{text}"),
        };
        if builtin(&self.item.schema).is_none_or(|s| s.field(id).is_none())
            && !self.item.custom.iter().any(|f| f.id == id)
        {
            self.item.custom.push(FieldDef::new(id, "Notes", "markdown"));
        }
        self.item.set_value(id, Some(FieldValue::stored(joined)));
    }

    pub fn tags(&mut self, text: &str) {
        for tag in text.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()) {
            if !self.item.tags.iter().any(|t| t == tag) {
                self.item.tags.push(tag.to_owned());
            }
        }
    }

    fn free_id(&self, label: &str) -> String {
        let slug: String =
            label.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(64).collect();
        let slug = slug.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
        let base = format!("x-{}", if slug.is_empty() { "field" } else { &slug });
        let mut id = base.clone();
        let mut n = 1;
        while self.item.custom.iter().any(|f| f.id == id) {
            n += 1;
            id = format!("{base}-{n}");
        }
        id
    }

    fn custom(&mut self, label: &str, kind: &str, value: Value, secret: bool) {
        // One past the limit is kept, so that `push` refuses the file and nothing is dropped unnoticed.
        if self.item.fields.len() > MAX_FIELDS {
            return;
        }
        let label: String = label.chars().take(MAX_NAME / 4).collect();
        let mut def = FieldDef::new(self.free_id(&label), label, kind);
        if secret {
            def.sensitivity = Some(Sensitivity::Secret);
            def.display = Some(Display::Concealed);
            if def.interface() == Interface::Input {
                def.interface = Some(Interface::Masked);
            }
        }
        self.item.set_value(&def.id, Some(FieldValue::stored(value)));
        self.item.custom.push(def);
    }

    /// A value the source had no place for here. Secret, since nothing says it is not.
    pub fn hidden(&mut self, label: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        self.unmapped += 1;
        let kind = if value.contains('\n') { "long-text" } else { "short-text" };
        self.custom(label, kind, value.into(), true);
    }

    /// A custom value whose kind the source declares not to be secret.
    pub fn plain(&mut self, label: &str, kind: &str, value: &str) {
        let def = FieldDef::new("x", label, kind);
        if value.is_empty() {
        } else if check_value(&def, &value.into(), i64::MAX / 2).is_empty() {
            self.custom(label, kind, value.into(), false);
        } else {
            self.hidden(label, value);
        }
    }

    /// Whatever a JSON source holds under a name.
    pub fn json(&mut self, label: &str, value: &Value) {
        match value {
            Value::Null => {}
            Value::String(text) => self.put(label, text),
            Value::Bool(_) | Value::Number(_) => self.put(label, &value.to_string()),
            Value::Array(all) if all.iter().all(Value::is_string) => {
                all.iter().filter_map(Value::as_str).for_each(|one| self.put(label, one));
            }
            Value::Object(all) if all.is_empty() => {}
            _ => {
                self.unmapped += 1;
                self.custom(label, "json", value.clone(), true);
            }
        }
    }

    /// Everything left in a JSON object after the known keys were taken.
    pub fn rest(&mut self, prefix: &str, object: &Map<String, Value>) {
        for (key, value) in object {
            let blank = matches!(value, Value::Null | Value::Bool(false))
                || value.as_str() == Some("")
                || value.as_array().is_some_and(Vec::is_empty)
                || value.as_object().is_some_and(Map::is_empty);
            if !blank {
                let label = if prefix.is_empty() { key.clone() } else { format!("{prefix} {key}") };
                self.json(&label, value);
            }
        }
    }

    /// Passwords the source remembered.
    pub fn old_passwords(&mut self, old: &[&str]) {
        let current = self.text("password").to_owned();
        let mut kept: Vec<&str> = Vec::new();
        for password in old {
            if !password.is_empty() && *password != current && !kept.contains(password) {
                kept.push(password);
            }
        }
        if !kept.is_empty() {
            self.custom("Previous passwords", "long-text", kept.join("\n").into(), true);
        }
    }

    pub fn favorite(&mut self, flag: &str) {
        self.item.favorite |= matches!(normal(flag).as_str(), "1" | "true" | "yes" | "y");
    }

    fn file(&mut self, name: &str, bytes: &[u8]) {
        let value = json!({
            "name": name,
            "type": "application/octet-stream",
            "size": bytes.len(),
            "data": BASE64_STANDARD.encode(bytes),
        });
        self.custom(name, "file", value, true);
    }
}

/// The text as the field's storage holds it, or `None` when it does not fit.
fn convert(def: &FieldDef, text: &str) -> Option<Value> {
    let trimmed = text.trim();
    let value = match def.storage() {
        Storage::Text if !def.options.choices.is_empty() => {
            let key = normal(trimmed);
            let key = key.strip_suffix("personal").unwrap_or(&key);
            return def.options.choices.iter().find(|c| normal(c) == key).map(|c| c.clone().into());
        }
        Storage::Text | Storage::LongText => {
            // Sites are often saved without their scheme.
            let bare = def.kind == "url" && !text.contains("://") && is_site_like(trimmed);
            let value: Value = if bare { format!("https://{trimmed}") } else { text.to_owned() }.into();
            // A secret is taken as it is; anything else must have the shape the field asks for.
            let entry = if def.repeated { json!([value]) } else { value.clone() };
            return (def.is_secret() || check_value(def, &entry, i64::MAX / 2).is_empty()).then_some(value);
        }
        Storage::Integer => trimmed.parse::<i64>().ok()?.into(),
        Storage::Date => date(trimmed)?.into(),
        Storage::Month => month(trimmed)?.into(),
        Storage::List if def.fields.is_empty() => {
            return Some(text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().into());
        }
        _ => return None,
    };
    check_value(def, &value, i64::MAX / 2).is_empty().then_some(value)
}

fn date(text: &str) -> Option<String> {
    let text = text.replace('/', "-");
    crate::day(&text).map(|_| text.chars().take(10).collect())
}

/// `2027-03`, `03/2027`, `03/27`, `202703`, `March,2027`.
fn month(text: &str) -> Option<String> {
    const NAMES: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let parts: Vec<&str> = text.split(['-', '/', ',', ' ']).filter(|p| !p.is_empty()).collect();
    let (year, month) = match parts[..] {
        [one] if one.len() == 6 && one.bytes().all(|b| b.is_ascii_digit()) => {
            (one[..4].to_owned(), one[4..].to_owned())
        }
        [a, b] if a.len() == 4 && a.bytes().all(|c| c.is_ascii_digit()) => (a.to_owned(), b.to_owned()),
        [a, b] => (if b.len() == 2 { format!("20{b}") } else { b.to_owned() }, a.to_owned()),
        _ => return None,
    };
    let lower = month.to_ascii_lowercase();
    let month = match NAMES.iter().position(|n| lower.starts_with(n)) {
        Some(at) => at + 1,
        None => month.parse().ok()?,
    };
    let year: u32 = year.parse().ok()?;
    ((1..=12).contains(&month) && (1000..=9999).contains(&year)).then(|| format!("{year}-{month:02}"))
}

/// Collects what one import makes.
#[derive(Default)]
pub(crate) struct Builder {
    out: Imported,
    folders: HashMap<(Option<Id>, String), Id>,
    unmapped: usize,
    attached: usize,
}

impl Builder {
    pub fn warn(&mut self, warning: impl Into<String>) {
        let warning = warning.into();
        if !self.out.warnings.contains(&warning) {
            self.out.warnings.push(warning);
        }
    }

    /// The folder at the end of a path, made as needed.
    pub fn folder<'a>(&mut self, path: impl IntoIterator<Item = &'a str>) -> Result<Option<Id>> {
        let mut parent: Option<Id> = None;
        for (depth, name) in path.into_iter().map(str::trim).filter(|n| !n.is_empty()).enumerate() {
            if depth >= MAX_FOLDER_DEPTH {
                return Err(ImportError::TooLarge("folders nested too deeply"));
            }
            let key = (parent.clone(), name.to_owned());
            let id = match self.folders.get(&key) {
                Some(id) => id.clone(),
                None => {
                    if self.folders.len() >= MAX_ITEMS || name.len() > MAX_NAME * 4 {
                        return Err(ImportError::TooLarge("too many folders or a folder name that is too long"));
                    }
                    let mut folder = Item::of_kind(ItemKind::Folder, name);
                    folder.folder = parent.clone();
                    let id = folder.id.clone();
                    self.out.folders.push(folder);
                    self.folders.insert(key, id.clone());
                    id
                }
            };
            parent = Some(id);
        }
        Ok(parent)
    }

    /// A file that came with a record, unless it is too large to hold in one.
    pub fn attach(&mut self, record: &mut Record, name: &str, bytes: &[u8]) {
        if bytes.len() > MAX_ATTACHMENT || self.attached + bytes.len() > MAX_ATTACHED {
            self.warn("Some attachments are too large to keep in a record and were not imported.");
        } else {
            self.attached += bytes.len();
            record.file(name, bytes);
        }
    }

    pub fn push(&mut self, record: Record) -> Result<()> {
        let Record { mut item, unmapped } = record;
        if self.out.items.len() >= MAX_ITEMS {
            return Err(ImportError::TooLarge("too many records"));
        }
        if item.fields.len() > MAX_FIELDS {
            return Err(ImportError::TooLarge("a record with too many fields"));
        }
        let size = |data: &Data| match data.reveal() {
            Value::String(text) => text.len(),
            Value::Array(all) => all.iter().filter_map(Value::as_str).map(str::len).sum(),
            _ => 0,
        };
        let long =
            item.fields.iter().any(|f| matches!(&f.value, FieldValue::Stored { value } if size(value) > MAX_TEXT));
        if long || item.title.len() > MAX_TEXT || item.tags.len() > MAX_FIELDS {
            return Err(ImportError::TooLarge("a value that is too long"));
        }

        let schema = builtin(&item.schema);
        let url = item
            .value("websites")
            .and_then(|v| match v {
                FieldValue::Stored { value } => value.reveal().get(0).and_then(Value::as_str),
                _ => None,
            })
            .filter(|url| url.starts_with("http"));
        item.site = url.map(|url| site_name(url, false));
        if item.title.is_empty() {
            let name = schema.map_or("Imported", |s| s.name.as_str());
            item.title = item.site.clone().unwrap_or_else(|| name.to_owned());
        }
        // A required field that holds no secret can take the title: a Wi-Fi network is named after its SSID.
        for def in schema.into_iter().flat_map(|s| &s.fields) {
            if def.required && !def.is_secret() && def.storage() == Storage::Text && item.value(&def.id).is_none() {
                item.set_value(&def.id, Some(FieldValue::stored(item.title.clone())));
            }
        }
        self.unmapped += unmapped;
        self.out.items.push(item);
        Ok(())
    }

    pub fn finish(mut self) -> Result<Imported> {
        if self.unmapped > 0 {
            let warning = format!(
                "{} values had no matching field and were kept as hidden fields of their records.",
                self.unmapped
            );
            self.warn(warning);
        }
        Ok(self.out)
    }
}
