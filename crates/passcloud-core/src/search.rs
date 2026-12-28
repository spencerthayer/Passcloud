//! Finding a record and saying what Enter does with it (quick access 20.2, 20.3 and 21).
//!
//! A query is words and `key:value` filters; a key that means nothing is a word like any other. Words match
//! titles, aliases, sites, tags, template names, field labels and values that are not secret: a secret value
//! is never read here. Nothing is indexed, so nothing about a vault outlives the search.
//!
//! A hit is ranked by how well it matches, then by use, the page, application and project in front, and the
//! user's own marks. The caller passes the time, so a search always gives the same answer.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Action, Display, FieldDef, FieldValue, Id, Interface, Item, ItemKind, Schema, Sensitivity, Session, Storage,
    UsageLog,
    date::{civil, days, parse_date},
    health::missing_mfa,
    is_site_like, normalize_site,
};

/// Where the search is typed, which decides what can be done from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Surface {
    /// The quick-access palette: nothing to fill.
    #[default]
    Palette,
    /// A web page is in front, and can be filled. It cannot start connections or programs.
    Browser,
    Terminal,
}

/// What is known about the moment of a search. Everything but the time may be left out.
#[derive(Debug, Clone, Copy, Default)]
pub struct SearchContext<'a> {
    pub surface: Surface,
    pub now_ms: u64,
    /// The local date, in days since 1970-01-01.
    pub today: i64,
    /// What the open vault is called, for `vault:`.
    pub vault: &'a str,
    /// The address of the page in front.
    pub site: Option<&'a str>,
    /// The name of the application in front.
    pub app: Option<&'a str>,
    /// The working directory of a terminal.
    pub directory: Option<&'a str>,
    pub project: Option<&'a str>,
}

/// An action on a record, or on one of its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordAction {
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

/// A record found, and what Enter does with it. It holds no values.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub item: Id,
    pub score: f64,
    pub action: Action,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    Less,
    AtMost,
    Equal,
    AtLeast,
    Greater,
}

/// `is:…`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Favorite,
    Archived,
    Trashed,
    Pinned,
    /// The password is stored, not made from the master password.
    Kept,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    Type(String),
    Vault(String),
    Tag(String),
    Folder(String),
    Expired(bool),
    /// Not expired yet, and will within this many days.
    Expires(i64),
    Has(String),
    Missing(String),
    Related(String),
    Field(String),
    Risk(Compare, u8),
    Action(Action),
    Is(State),
}

/// What was typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// In lowercase. All of them have to match.
    pub words: Vec<String>,
    pub filters: Vec<Filter>,
    /// The last word, when it names a field to fetch: the `otp` of `github otp`.
    pub hint: Option<String>,
}

impl Query {
    pub fn parse(typed: &str) -> Self {
        let mut query = Self::default();
        let mut last_quoted = false;
        for (word, quoted) in split(typed) {
            last_quoted = quoted;
            if !quoted && let Some(tag) = word.strip_prefix('#') {
                if !tag.is_empty() {
                    query.filters.push(Filter::Tag(tag.to_lowercase()));
                }
                continue;
            }
            match word.split_once(':').filter(|_| !quoted).and_then(|(key, value)| filter(key, value)) {
                Some(Some(filter)) => query.filters.push(filter),
                // A filter still being typed.
                Some(None) => {}
                None => query.words.push(word.to_lowercase()),
            }
        }
        query.hint = query
            .words
            .last()
            .filter(|_| !last_quoted && (query.words.len() > 1 || !query.filters.is_empty()))
            .filter(|word| field_word(word).is_some())
            .cloned();
        query
    }
}

/// Words split at spaces, except inside double quotes. The flag says the word began with a quote.
fn split(typed: &str) -> Vec<(String, bool)> {
    let mut words = Vec::new();
    let (mut word, mut quoted, mut inside) = (String::new(), false, false);
    for c in typed.chars() {
        if c == '"' {
            quoted |= word.is_empty();
            inside = !inside;
        } else if c.is_whitespace() && !inside {
            if !word.is_empty() {
                words.push((std::mem::take(&mut word), quoted));
            }
            quoted = false;
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        words.push((word, quoted));
    }
    words
}

/// `None` when `key:value` is just text, `Some(None)` when the value is still to come.
fn filter(key: &str, value: &str) -> Option<Option<Filter>> {
    let value = value.to_lowercase();
    let make: fn(&str) -> Option<Filter> = match key.to_lowercase().as_str() {
        "type" => |v| Some(Filter::Type(slug(v))),
        "vault" => |v| Some(Filter::Vault(v.into())),
        "tag" => |v| Some(Filter::Tag(v.into())),
        "folder" => |v| Some(Filter::Folder(v.into())),
        "expired" => |v| match v {
            "true" | "yes" => Some(Filter::Expired(true)),
            "false" | "no" => Some(Filter::Expired(false)),
            _ => None,
        },
        "expires" => |v| period(v).map(Filter::Expires),
        "has" => |v| Some(Filter::Has(slug(v))),
        "missing" => |v| Some(Filter::Missing(slug(v))),
        "related" => |v| Some(Filter::Related(slug(v))),
        "field" => |v| Some(Filter::Field(slug(v))),
        "risk" => risk_filter,
        "action" => |v| Action::parse(v).map(Filter::Action),
        "is" => |v| {
            let state = match v {
                "favorite" => State::Favorite,
                "archived" => State::Archived,
                "trashed" => State::Trashed,
                "pinned" => State::Pinned,
                "kept" => State::Kept,
                _ => return None,
            };
            Some(Filter::Is(state))
        },
        _ => return None,
    };
    if value.is_empty() { Some(None) } else { make(&value).map(Some) }
}

/// `30d`, `2w`, `3m`, `1y` or a number of days.
fn period(text: &str) -> Option<i64> {
    let (number, unit) = match text.char_indices().last()? {
        (at, 'd') => (&text[..at], 1),
        (at, 'w') => (&text[..at], 7),
        (at, 'm') => (&text[..at], 30),
        (at, 'y') => (&text[..at], 365),
        _ => (text, 1),
    };
    number.parse::<u32>().ok().map(|n| i64::from(n) * unit)
}

/// `>=4`, `<3`, `5` or `high`.
fn risk_filter(text: &str) -> Option<Filter> {
    let operators = [
        (">=", Compare::AtLeast),
        ("<=", Compare::AtMost),
        (">", Compare::Greater),
        ("<", Compare::Less),
        ("=", Compare::Equal),
    ];
    let (compare, level) = operators
        .iter()
        .find_map(|(sign, compare)| text.strip_prefix(sign).map(|rest| (*compare, rest)))
        .unwrap_or((Compare::Equal, text));
    level.parse().ok().or_else(|| level_of(level)).map(|level| Filter::Risk(compare, level))
}

fn level_of(word: &str) -> Option<u8> {
    Some(match word {
        "none" => 0,
        "info" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "critical" => 5,
        _ => return None,
    })
}

/// `Credit card` and `credit_card` are `credit-card`.
fn slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
        if !out.is_empty() {
            out.push('-');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    out
}

/// The field types and field IDs a word typed after a record's name asks for.
fn field_word(word: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    const OTP: &[&str] = &["totp-secret", "hotp-secret", "otp-provisioning-uri"];
    Some(match word {
        "password" | "pass" | "pw" => (&["password", "application-password", "wi-fi-credential"], &["password"]),
        "otp" | "totp" | "2fa" | "mfa" => (OTP, &[]),
        "code" => (OTP, &["code"]),
        "username" | "user" => (&["username", "email-username"], &["username"]),
        "email" => (&["email-address", "email-username"], &["email", "emails"]),
        "url" | "website" | "site" => (&["url", "uri", "domain"], &[]),
        "token" => {
            (&["bearer-token", "oauth-access-token", "oauth-refresh-token", "session-token", "api-key"], &["token"])
        }
        "key" => (
            &[
                "api-key",
                "license-key",
                "ssh-private-key",
                "ssh-public-key",
                "pgp-private-key",
                "pgp-public-key",
                "symmetric-encryption-key",
                "activation-code",
            ],
            &["key", "private-key"],
        ),
        "secret" => (&["api-secret", "oauth-client-secret"], &["secret", "client-secret", "signing-secret"]),
        "pin" => (&["pin"], &["pin"]),
        "passphrase" => (&["passphrase"], &["passphrase"]),
        "number" => {
            (&["credit-card-number", "debit-card-number", "bank-account-number", "passport-number"], &["number"])
        }
        "cvv" | "cvc" => (&["card-verification-code"], &[]),
        "host" | "hostname" => (&["hostname"], &["host", "hostname"]),
        "ip" => (&["ipv4-address", "ipv6-address"], &[]),
        "port" => (&["port"], &["port"]),
        "fingerprint" => (&["fingerprint", "ssh-key-fingerprint"], &["fingerprint"]),
        "license" => (&["license-key"], &[]),
        "recovery" => (&["recovery-code", "recovery-code-set"], &[]),
        "address" => (&["address", "street-address", "wallet-address"], &["address", "addresses"]),
        "phone" | "telephone" => (&["telephone-number"], &[]),
        "note" | "notes" => (&[], &["notes"]),
        _ => return None,
    })
}

/// Whether a field is what a name asks for: by a field word, its ID, its type or its label.
fn named(id: &str, def: &FieldDef, name: &str) -> bool {
    let is = |text: &str| text.strip_prefix(name).is_some_and(|plural| plural.is_empty() || plural == "s");
    field_word(name).is_some_and(|(kinds, ids)| kinds.contains(&def.kind.as_str()) || ids.contains(&id))
        || is(id)
        || is(&def.kind)
        || is(&slug(&def.label))
}

fn is_otp(def: &FieldDef) -> bool {
    matches!(def.kind.as_str(), "totp-secret" | "hotp-secret" | "otp-provisioning-uri")
        || def.interface() == Interface::Otp
}

fn is_url(def: &FieldDef) -> bool {
    matches!(def.kind.as_str(), "url" | "uri" | "domain")
}

fn is_file(def: &FieldDef) -> bool {
    def.kind == "attachment-reference"
        || matches!(def.storage(), Storage::Object | Storage::List)
            && matches!(def.interface(), Interface::Upload | Interface::Camera | Interface::Drawing)
}

/// A field with something in it.
struct Slot<'a> {
    id: &'a str,
    def: &'a FieldDef,
    value: &'a FieldValue,
}

struct Record<'a> {
    item: &'a Item,
    schema: Option<&'a Schema>,
    /// In the order of the schema, then the record's own.
    slots: Vec<Slot<'a>>,
}

/// What a value without a definition is read as: a secret.
static UNDEFINED: LazyLock<FieldDef> = LazyLock::new(|| FieldDef::new("unknown", "", "unknown"));

impl<'a> Record<'a> {
    fn new(item: &'a Item, schema: Option<&'a Schema>) -> Self {
        let defs = || schema.iter().flat_map(|s| &s.fields).chain(&item.custom);
        let order = |id: &str| defs().position(|def| def.id == id).unwrap_or(usize::MAX);
        let mut slots: Vec<Slot> = item
            .fields
            .iter()
            .filter(|field| match &field.value {
                FieldValue::Stored { value } => !value.is_blank(),
                FieldValue::Derived { .. } => true,
                FieldValue::Reference { to } => !to.is_empty(),
            })
            .map(|field| Slot {
                id: &field.id,
                def: defs().find(|def| def.id == field.id).unwrap_or(&UNDEFINED),
                value: &field.value,
            })
            .collect();
        slots.sort_by_cached_key(|slot| order(slot.id));
        Self { item, schema, slots }
    }

    fn filled(&self, id: &str) -> bool {
        self.slots.iter().any(|slot| slot.id == id)
    }

    /// Fields that could be filled, filled or not.
    fn defines(&self, name: &str) -> bool {
        self.schema.iter().flat_map(|s| &s.fields).chain(&self.item.custom).any(|def| named(&def.id, def, name))
    }

    fn has(&self, name: &str) -> bool {
        let any = |test: fn(&FieldDef) -> bool| self.slots.iter().any(|slot| test(slot.def));
        match name {
            "attachment" | "attachments" => any(is_file),
            "mfa" => any(|def| is_otp(def) || matches!(def.kind.as_str(), "passkey" | "hardware-security-key")),
            "tag" | "tags" => !self.item.tags.is_empty(),
            "alias" | "aliases" => !self.item.aliases.is_empty(),
            "folder" => self.item.folder.is_some(),
            _ => {
                matches!(name, "url" | "website" | "site") && self.item.site.is_some()
                    || self.slots.iter().any(|slot| named(slot.id, slot.def, name))
            }
        }
    }

    fn missing(&self, session: &Session, name: &str) -> bool {
        match name {
            "mfa" | "2fa" => missing_mfa(session, self.item),
            "attachment" | "attachments" | "tag" | "tags" | "alias" | "aliases" | "folder" => !self.has(name),
            _ => self.defines(name) && !self.has(name),
        }
    }

    /// The days its open expiry dates fall on. A month lasts to its end.
    fn expiries(&self) -> impl Iterator<Item = i64> {
        self.slots
            .iter()
            .filter(|slot| {
                (slot.def.kind == "expiration-date" || slot.def.display() == Display::Expiry) && !slot.def.is_secret()
            })
            .filter_map(|slot| match slot.value {
                FieldValue::Stored { value } => expiry_day(value.as_str()?),
                _ => None,
            })
    }

    /// The highest of its risk ratings: a field of the risk level type, or one called risk.
    fn risk(&self) -> Option<f64> {
        self.slots
            .iter()
            .filter(|slot| !slot.def.is_secret())
            .filter(|slot| {
                slot.def.kind == "risk-level"
                    || [slot.id, slot.def.label.as_str()]
                        .iter()
                        .any(|name| matches!(slug(name).as_str(), "risk" | "risk-level" | "risk-rating"))
            })
            .filter_map(|slot| {
                let FieldValue::Stored { value } = slot.value else { return None };
                let value = value.reveal();
                if let Some(number) = value.as_f64() {
                    return Some(number);
                }
                let text = value.as_str()?.trim().to_lowercase();
                let choice = || slot.def.options.choices.iter().position(|c| c.to_lowercase() == text);
                text.parse()
                    .ok()
                    .or_else(|| level_of(&text).map(f64::from))
                    .or_else(|| choice().map(|at| at as f64 + 1.0))
            })
            .max_by(f64::total_cmp)
    }

    fn links(&self) -> impl Iterator<Item = &Id> {
        self.slots
            .iter()
            .filter_map(|slot| match slot.value {
                FieldValue::Reference { to } => Some(to),
                _ => None,
            })
            .flatten()
            .map(|link| &link.item)
    }

    /// The strings it holds that may be searched and shown: never those of a secret field.
    fn texts(&self, found: &mut dyn FnMut(&str)) {
        for slot in &self.slots {
            let FieldValue::Stored { value } = slot.value else { continue };
            texts(slot.def, value.reveal(), found);
        }
    }

    /// Addresses of the sites it is for.
    fn addresses(&self, found: &mut dyn FnMut(&str)) {
        if let Some(site) = &self.item.site {
            found(site);
        }
        for slot in self.slots.iter().filter(|slot| is_url(slot.def)) {
            if let FieldValue::Stored { value } = slot.value {
                texts(slot.def, value.reveal(), found);
            }
        }
    }

    /// Everything that can be done with it. `surface` leaves out what cannot be done from there.
    fn actions(&self, surface: Option<Surface>) -> Vec<RecordAction> {
        let mut all = Vec::new();
        let mut add = |action: Action, field: Option<&str>| {
            all.push(RecordAction { action, field: field.map(str::to_owned) });
        };
        let schema = self.item.schema.as_str();
        let filled = |id: &str| self.filled(id);
        let secret = || self.slots.iter().any(|slot| slot.def.is_secret() && !is_otp(slot.def));
        match schema {
            "login" | "email-account" | "instant-messaging-account" if filled("username") || filled("password") => {
                add(Action::Autofill, None)
            }
            "credit-card" | "debit-card" if filled("number") => add(Action::Autofill, None),
            "identity" | "form-fill-profile" if !self.slots.is_empty() => add(Action::Autofill, None),
            "ssh-key" if filled("private-key") => add(Action::Authenticate, Some("private-key")),
            "ssh-connection" | "remote-desktop-connection" if filled("host") => add(Action::Connect, None),
            "server" if filled("hostname") || filled("ssh-connections") => add(Action::Connect, None),
            "database" if filled("hostname") || filled("connection-string") => add(Action::Connect, None),
            "api-credential" | "access-token" | "iam-service-account" if secret() => add(Action::Inject, None),
            "environment-configuration" if !self.slots.is_empty() => {
                add(Action::Inject, None);
                add(Action::Export, None);
            }
            "wireless-network" if filled("ssid") => add(Action::DisplayQr, None),
            _ => {}
        }
        for slot in &self.slots {
            let (def, id) = (slot.def, Some(slot.id));
            if matches!(slot.value, FieldValue::Reference { .. }) {
                continue;
            }
            if is_otp(def) {
                // Only ever the code: copying or showing the seed is editing, not fetching.
                add(Action::CopyCode, id);
                continue;
            }
            if is_file(def) {
                add(Action::Preview, id);
                add(Action::Export, id);
                continue;
            }
            if def.kind == "passkey" {
                add(Action::Authenticate, id);
                continue;
            }
            if def.copyable() {
                add(Action::Copy, id);
            }
            if def.is_secret() && def.sensitivity() < Sensitivity::OperationOnly {
                add(Action::Reveal, id);
            }
            if matches!(slot.value, FieldValue::Derived { .. }) {
                add(Action::Regenerate, id);
            }
            if is_url(def) {
                add(Action::OpenUrl, id);
            }
            if matches!(def.kind.as_str(), "x509-certificate" | "certificate-chain" | "pkcs12-container") {
                add(Action::Inspect, id);
            }
        }
        add(Action::Open, None);
        all.retain(|choice| match choice.action {
            Action::Autofill => surface.is_none_or(|s| s == Surface::Browser),
            Action::Connect | Action::Inject => surface != Some(Surface::Browser),
            _ => true,
        });
        all
    }

    /// What Enter does: the record's own choice, its schema's, then the requirements' default for its kind.
    /// Only something in `available` is chosen, so no choice can get past what a field allows.
    fn default(&self, available: &[RecordAction]) -> RecordAction {
        let chosen = |choice: Option<RecordAction>| choice.filter(|c| available.contains(c));
        if let Some(choice) = chosen(self.item.default_action_override())
            .or_else(|| chosen(self.schema.and_then(|s| stored_action(s.extra.get(DEFAULT_ACTION)?))))
        {
            return choice;
        }
        let find = |action: Action, field: Option<&str>| {
            available.iter().find(|c| c.action == action && (field.is_none() || c.field.as_deref() == field))
        };
        if let Some(choice) = preferred(&self.item.schema).iter().find_map(|(action, field)| find(*action, *field)) {
            return choice.clone();
        }
        // A collection of the user's: the most likely thing to be after.
        let of = |action: Action, test: fn(&FieldDef) -> bool| {
            self.slots.iter().filter(|slot| test(slot.def)).find_map(|slot| find(action, Some(slot.id)))
        };
        of(Action::Copy, |def| matches!(def.kind.as_str(), "password" | "passphrase" | "application-password"))
            .or_else(|| of(Action::CopyCode, is_otp))
            .or_else(|| of(Action::Copy, |def| matches!(def.kind.as_str(), "api-key" | "bearer-token")))
            .or_else(|| of(Action::OpenUrl, is_url))
            .or_else(|| of(Action::Copy, FieldDef::is_secret))
            .cloned()
            .unwrap_or(RecordAction { action: Action::Open, field: None })
    }

    /// The field a word asks for, preferring the one whose ID it is, and what to do with it.
    fn hinted(&self, word: &str) -> Option<RecordAction> {
        let slot = self
            .slots
            .iter()
            .find(|slot| slot.id == word)
            .or_else(|| self.slots.iter().find(|slot| named(slot.id, slot.def, word)))?;
        let action = if is_otp(slot.def) {
            Action::CopyCode
        } else if is_url(slot.def) {
            Action::OpenUrl
        } else if is_file(slot.def) {
            Action::Preview
        } else if slot.def.kind == "passkey" {
            Action::Authenticate
        } else if slot.def.copyable() {
            Action::Copy
        } else {
            return Some(RecordAction { action: Action::Open, field: None });
        };
        Some(RecordAction { action, field: Some(slot.id.to_owned()) })
    }

    /// How well every word matches something of the record; `None` when one matches nothing. A `literal`
    /// word has to be there as typed, not just its letters in order.
    fn relevance(&self, words: &[String], literal: Option<&str>) -> Option<f64> {
        let mut total = 0.0;
        for word in words {
            total += self.best(word, literal != Some(word.as_str()))?;
        }
        if words.is_empty() {
            return Some(0.0);
        }
        let phrase = words.len() > 1 && self.named_with(words);
        Some(total / words.len() as f64 + if phrase { 20.0 } else { 0.0 })
    }

    /// The words, as typed, are in its title or in another name of it.
    fn named_with(&self, words: &[String]) -> bool {
        let phrase = words.join(" ");
        std::iter::once(&self.item.title).chain(&self.item.aliases).any(|name| name.to_lowercase().contains(&phrase))
    }

    fn best(&self, word: &str, fuzzy: bool) -> Option<f64> {
        let mut best = 0.0_f64;
        // From the places that count most to those that count least, skipping what cannot improve.
        let look = |weight: f64, text: &str, best: &mut f64| {
            if *best < 100.0 * weight
                && let Some(grade) = grade(text, word, fuzzy)
            {
                *best = best.max(grade * weight);
            }
        };
        look(1.0, &self.item.title, &mut best);
        for alias in &self.item.aliases {
            look(0.95, alias, &mut best);
        }
        if is_site_like(word) {
            let site = normalize_site(word);
            self.addresses(&mut |address| {
                if normalize_site(address) == site {
                    best = best.max(90.0);
                }
            });
        }
        if let Some(site) = &self.item.site {
            look(0.9, site, &mut best);
        }
        for tag in &self.item.tags {
            look(0.6, tag, &mut best);
        }
        if best < 45.0 {
            self.texts(&mut |text| look(0.45, text, &mut best));
        }
        if let Some(schema) = self.schema {
            look(0.4, &schema.name, &mut best);
        }
        for slot in &self.slots {
            look(0.3, &slot.def.label, &mut best);
        }
        (best > 0.0).then_some(best)
    }
}

fn texts(def: &FieldDef, value: &Value, found: &mut dyn FnMut(&str)) {
    if def.sensitivity().is_secret() || def.searchable == Some(false) {
        return;
    }
    // The parts of a group or a repeater are judged one by one: a server's host name, not its password.
    if !def.fields.is_empty() {
        let entries = match value {
            Value::Array(all) => all.as_slice(),
            other => std::slice::from_ref(other),
        };
        for entry in entries {
            for part in &def.fields {
                if let Some(value) = entry.get(&part.id) {
                    texts(part, value, found);
                }
            }
        }
    } else if def.searchable() {
        if is_file(def) {
            file_names(value, found);
        } else {
            strings(value, found);
        }
    }
}

/// Only what a file is called: its contents are not text to search.
fn file_names(value: &Value, found: &mut dyn FnMut(&str)) {
    match value {
        Value::Array(all) => all.iter().for_each(|one| file_names(one, found)),
        Value::Object(all) => {
            if let Some(Value::String(name)) = all.get("name") {
                found(name);
            }
        }
        _ => {}
    }
}

fn strings(value: &Value, found: &mut dyn FnMut(&str)) {
    match value {
        Value::String(text) => found(text),
        Value::Number(number) => found(&number.to_string()),
        Value::Array(all) => all.iter().for_each(|one| strings(one, found)),
        Value::Object(all) => all.values().for_each(|one| strings(one, found)),
        Value::Null | Value::Bool(_) => {}
    }
}

/// How well a lowercase word matches a text: whole, its start, the start of one of its words, anywhere in
/// it, or only its letters in order, beginning at the start of a word.
fn grade(text: &str, word: &str, fuzzy: bool) -> Option<f64> {
    /// Longer texts, such as notes, would hold the letters of almost any word.
    const FUZZY_BYTES: usize = 64;
    let lower = text.to_lowercase();
    if lower == word {
        return Some(100.0);
    }
    if lower.starts_with(word) {
        return Some(80.0);
    }
    // Capitals mark words too ("GitHub"), where lowercasing has not moved them.
    let cased = if text.len() == lower.len() && text.is_char_boundary(text.len()) { text } else { &lower };
    let starts = |before: Option<char>, c: char| {
        before.is_none_or(|b| !b.is_alphanumeric() || b.is_lowercase() && c.is_uppercase())
    };
    let mut found = None;
    for (at, _) in lower.match_indices(word) {
        let boundary = cased.is_char_boundary(at)
            && cased[at..].chars().next().is_some_and(|c| starts(cased[..at].chars().next_back(), c));
        if boundary {
            return Some(65.0);
        }
        found = Some(50.0);
    }
    let length = word.chars().count();
    if found.is_some() || !fuzzy || length < 2 || text.len() > FUZZY_BYTES {
        return found;
    }
    let mut wanted = word.chars().peekable();
    let (mut before, mut good, mut gaps, mut last) = (None, 0, 0, None);
    for (at, c) in cased.chars().enumerate() {
        let Some(&want) = wanted.peek() else { break };
        let start = starts(before, c);
        before = Some(c);
        if c.to_lowercase().next() == Some(want) && (last.is_some() || start) {
            let follows = last.is_some_and(|l| l + 1 == at);
            good += usize::from(start || follows);
            gaps += last.map_or(0, |l| at - l - 1);
            last = Some(at);
            wanted.next();
        }
    }
    (wanted.peek().is_none()).then(|| 10.0 + 20.0 * good as f64 / length as f64 - gaps.min(10) as f64 * 0.5)
}

fn expiry_day(text: &str) -> Option<i64> {
    if text.len() != 7 {
        return parse_date(text);
    }
    let (year, month, _) = civil(parse_date(&format!("{text}-01"))?);
    Some(days(year + month / 12, month % 12 + 1, 1) - 1)
}

/// The key under which a record or a schema keeps the user's choice of default action.
const DEFAULT_ACTION: &str = "defaultAction";
const WEIGHT: &str = "searchWeight";
const MAX_WEIGHT: f64 = 50.0;

fn stored_action(value: &Value) -> Option<RecordAction> {
    RecordAction::deserialize(value).ok()
}

impl Schema {
    /// The action set for Enter on every record of this collection.
    pub fn default_action_override(&self) -> Option<RecordAction> {
        stored_action(self.extra.get(DEFAULT_ACTION)?)
    }

    pub fn set_default_action(&mut self, choice: Option<&RecordAction>) {
        match choice.and_then(|c| serde_json::to_value(c).ok()) {
            Some(value) => drop(self.extra.insert(DEFAULT_ACTION.into(), value)),
            None => drop(self.extra.remove(DEFAULT_ACTION)),
        }
    }
}

impl Item {
    /// The action the user set for Enter on this record.
    pub fn default_action_override(&self) -> Option<RecordAction> {
        stored_action(self.extra.get(DEFAULT_ACTION)?)
    }

    pub fn set_default_action(&mut self, choice: Option<&RecordAction>) {
        match choice.and_then(|c| serde_json::to_value(c).ok()) {
            Some(value) => drop(self.extra.insert(DEFAULT_ACTION.into(), value)),
            None => drop(self.extra.remove(DEFAULT_ACTION)),
        }
    }

    /// The user's own push up or down the results, from -50 to 50.
    pub fn search_weight(&self) -> f64 {
        self.extra.get(WEIGHT).and_then(Value::as_f64).unwrap_or(0.0).clamp(-MAX_WEIGHT, MAX_WEIGHT)
    }

    pub fn set_search_weight(&mut self, weight: f64) {
        if weight == 0.0 || !weight.is_finite() {
            self.extra.remove(WEIGHT);
        } else {
            self.extra.insert(WEIGHT.into(), weight.clamp(-MAX_WEIGHT, MAX_WEIGHT).into());
        }
    }
}

/// The requirements' default actions (section 21), best first: the first that the record and the surface
/// allow.
fn preferred(schema: &str) -> &'static [(Action, Option<&'static str>)] {
    use Action as A;
    match schema {
        "login" | "email-account" | "instant-messaging-account" => {
            &[(A::Autofill, None), (A::Copy, Some("password")), (A::CopyCode, None), (A::Copy, Some("username"))]
        }
        "password" => &[(A::Copy, Some("password"))],
        "two-factor-authentication" => &[(A::CopyCode, None)],
        "passkey" => &[(A::Authenticate, None)],
        "ssh-key" => &[(A::Authenticate, None), (A::Copy, Some("public-key"))],
        "ssh-connection" | "remote-desktop-connection" => &[(A::Connect, None), (A::Copy, Some("host"))],
        "server" => &[(A::Connect, None), (A::Copy, Some("hostname"))],
        "api-credential" => &[(A::Copy, Some("key")), (A::Copy, Some("secret"))],
        "access-token" => &[(A::Copy, Some("token"))],
        "database" => &[(A::Connect, None), (A::Copy, Some("connection-string")), (A::Copy, Some("password"))],
        "credit-card" | "debit-card" => &[(A::Autofill, None), (A::Copy, Some("number"))],
        "identity" => &[(A::Autofill, None), (A::Copy, Some("addresses")), (A::Copy, Some("telephones"))],
        "secure-note" => &[(A::Open, None)],
        "document" => &[(A::Preview, Some("file"))],
        "wireless-network" => &[(A::DisplayQr, None), (A::Copy, Some("password"))],
        "software-license" => &[(A::Copy, Some("license-key"))],
        "environment-configuration" => &[(A::Inject, None), (A::Export, None)],
        "ssl-tls-certificate" => &[(A::Inspect, Some("certificate"))],
        "bookmark" => &[(A::OpenUrl, Some("url"))],
        _ => &[],
    }
}

/// The records linked, either way, with one whose name `is` accepts.
fn related<'a>(records: &[Record<'a>], is: impl Fn(&str) -> bool) -> HashSet<&'a Id> {
    let targets: HashSet<&Id> = records
        .iter()
        .filter(|r| std::iter::once(&r.item.title).chain(&r.item.aliases).any(|name| is(&slug(name))))
        .map(|r| &r.item.id)
        .collect();
    let mut found = HashSet::new();
    if targets.is_empty() {
        return found;
    }
    let ids: HashMap<&Id, &'a Id> = records.iter().map(|r| (&r.item.id, &r.item.id)).collect();
    for record in records {
        for link in record.links() {
            if targets.contains(link) {
                found.insert(&record.item.id);
            }
            if targets.contains(&record.item.id)
                && let Some(id) = ids.get(link)
            {
                found.insert(*id);
            }
        }
    }
    found
}

/// What the moment of a search says about which records are wanted.
struct Surroundings<'a> {
    host: Option<String>,
    app: Option<String>,
    directory: Option<&'a str>,
    /// The project's name, and the last folders of the working directory.
    names: Vec<String>,
    related: HashSet<&'a Id>,
}

impl<'a> Surroundings<'a> {
    fn new(context: &SearchContext<'a>, records: &[Record<'a>]) -> Self {
        let folders = context.directory.iter().flat_map(|d| d.rsplit(['/', '\\']).filter(|p| !p.is_empty()).take(3));
        let names: Vec<String> =
            context.project.into_iter().chain(folders).map(slug).filter(|name| name.len() > 2).collect();
        Self {
            host: context.site.filter(|site| is_site_like(site)).map(normalize_site),
            app: context.app.map(slug).filter(|app| !app.is_empty()),
            directory: context.directory,
            related: if names.is_empty() {
                HashSet::new()
            } else {
                related(records, |name| names.iter().any(|n| n == name))
            },
            names,
        }
    }

    fn score(&self, record: &Record) -> f64 {
        let item = record.item;
        let mut score = 0.0;
        if let Some(host) = &self.host {
            let under = |a: &str, b: &str| a.strip_suffix(b).is_some_and(|rest| rest.ends_with('.'));
            let mut best = 0.0_f64;
            record.addresses(&mut |address| {
                let address = normalize_site(address);
                if address == *host {
                    best = 60.0;
                } else if address.contains('.') && (under(host, &address) || under(&address, host)) {
                    best = best.max(30.0);
                }
            });
            score += best;
        }
        if let Some(app) = &self.app {
            let mut matches = std::iter::once(&item.title).chain(&item.aliases).any(|name| {
                let name = slug(name);
                name == *app || name.split('-').any(|word| word == app)
            });
            record.addresses(&mut |address| {
                let host = normalize_site(address);
                // Every label but the last: `slack.com` is for Slack, not for an application called Com.
                matches |= host.rsplit('.').skip(1).any(|label| label == app);
            });
            if matches {
                score += 35.0;
            }
        }
        let in_names = |text: &str| !self.names.is_empty() && self.names.contains(&slug(text));
        if item.tags.iter().any(|tag| in_names(tag)) {
            score += 30.0;
        }
        if in_names(&item.title) {
            score += 25.0;
        }
        if self.related.contains(&item.id) {
            score += 30.0;
        }
        if let Some(directory) = self.directory {
            let inside =
                record.slots.iter().filter(|slot| slot.def.kind == "file-path" && !slot.def.is_secret()).any(|slot| {
                    match slot.value {
                        FieldValue::Stored { value } => value.as_str().is_some_and(|path| {
                            let path = path.trim_end_matches('/');
                            !path.is_empty()
                                && directory
                                    .strip_prefix(path)
                                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                        }),
                        _ => false,
                    }
                });
            if inside {
                score += 40.0;
            }
        }
        score
    }
}

impl Session {
    /// The records a query finds, best first. With nothing typed, the ones most likely wanted.
    ///
    /// Trashed and archived records are found only by `is:trashed` and `is:archived`.
    pub fn search(&self, query: &str, context: &SearchContext, usage: &UsageLog) -> Vec<Hit> {
        let query = Query::parse(query);
        let state = |state| query.filters.contains(&Filter::Is(state));
        let (trashed, archived) = (state(State::Trashed), state(State::Archived));
        let schemas: HashMap<&str, &Schema> = self.schemas().into_iter().map(|s| (s.id.as_str(), s)).collect();
        let records: Vec<Record> = self
            .items
            .values()
            .filter(|item| item.kind == ItemKind::Record && !item.deleted && item.trashed.is_some() == trashed)
            .map(|item| Record::new(item, schemas.get(item.schema.as_str()).copied()))
            .collect();
        let surroundings = Surroundings::new(context, &records);
        let linked: Vec<HashSet<&Id>> = query
            .filters
            .iter()
            .map(|filter| match filter {
                Filter::Related(name) => related(&records, |found| found.starts_with(name.as_str())),
                _ => HashSet::new(),
            })
            .collect();
        let used = usage.scores(context.now_ms);
        let field = query.filters.iter().find_map(|filter| match filter {
            Filter::Field(name) => Some(name.as_str()),
            _ => None,
        });
        let action = query.filters.iter().find_map(|filter| match filter {
            Filter::Action(action) => Some(*action),
            _ => None,
        });

        let mut hits: Vec<(Hit, String)> = records
            .iter()
            .filter(|record| trashed || record.item.archived == archived)
            .filter(|record| {
                query
                    .filters
                    .iter()
                    .zip(&linked)
                    .all(|(filter, linked)| self.passes(record, filter, linked, context, &schemas))
            })
            .filter_map(|record| {
                let mut wanted = None;
                let mut relevance = None;
                // "github otp": the record's one-time code, if the rest names the record.
                if let Some(hint) = &query.hint
                    && !(query.words.len() > 1 && record.named_with(&query.words))
                    && let Some(choice) = record.hinted(hint)
                    && let Some(found) = record.relevance(&query.words[..query.words.len() - 1], None)
                {
                    (wanted, relevance) = (Some(choice), Some(found + 10.0));
                }
                let relevance = match relevance {
                    Some(relevance) => relevance,
                    None => record.relevance(&query.words, query.hint.as_deref())?,
                };
                let choice = wanted.or_else(|| field.and_then(|name| record.hinted(name))).unwrap_or_else(|| {
                    let available = record.actions(Some(context.surface));
                    let default = record.default(&available);
                    match action {
                        Some(action) if default.action != action => {
                            available.into_iter().find(|c| c.action == action).unwrap_or(default)
                        }
                        _ => default,
                    }
                });
                let item = record.item;
                let score = relevance
                    + used.get(&item.id).map_or(0.0, |used| (used.ln_1p() * 12.0).min(30.0))
                    + surroundings.score(record)
                    + if item.favorite { 8.0 } else { 0.0 }
                    + if item.pinned { 12.0 } else { 0.0 }
                    + item.search_weight();
                let hit = Hit { item: item.id.clone(), score, action: choice.action, field: choice.field };
                Some((hit, item.title.to_lowercase()))
            })
            .collect();
        hits.sort_by(|(a, a_title), (b, b_title)| {
            b.score.total_cmp(&a.score).then_with(|| a_title.cmp(b_title)).then_with(|| a.item.cmp(&b.item))
        });
        hits.into_iter().map(|(hit, _)| hit).collect()
    }

    fn passes(
        &self,
        record: &Record,
        filter: &Filter,
        linked: &HashSet<&Id>,
        context: &SearchContext,
        schemas: &HashMap<&str, &Schema>,
    ) -> bool {
        let item = record.item;
        match filter {
            // A schema's own ID means just that one: `type:password` is not application passwords.
            Filter::Type(wanted) if schemas.contains_key(wanted.as_str()) => item.schema == *wanted,
            Filter::Type(wanted) => {
                let starts = |id: &str| id.starts_with(wanted.as_str()) || id.contains(&format!("-{wanted}"));
                starts(&item.schema) || record.schema.is_some_and(|s| starts(&slug(&s.name)))
            }
            Filter::Vault(name) => context.vault.to_lowercase().starts_with(name),
            Filter::Tag(tag) => item.tags.iter().any(|t| t.to_lowercase().starts_with(tag)),
            Filter::Folder(name) => item
                .folder
                .as_ref()
                .is_some_and(|f| self.folder_path(f).iter().any(|f| f.title.to_lowercase().starts_with(name))),
            Filter::Expired(expired) => record.expiries().any(|day| day < context.today) == *expired,
            Filter::Expires(within) => {
                record.expiries().any(|day| (context.today..=context.today.saturating_add(*within)).contains(&day))
            }
            Filter::Has(name) => record.has(name),
            Filter::Missing(name) => record.missing(self, name),
            Filter::Related(_) => linked.contains(&item.id),
            Filter::Field(name) => record.has(name),
            Filter::Risk(compare, level) => record.risk().is_some_and(|risk| {
                let level = f64::from(*level);
                match compare {
                    Compare::Less => risk < level,
                    Compare::AtMost => risk <= level,
                    Compare::Equal => risk == level,
                    Compare::AtLeast => risk >= level,
                    Compare::Greater => risk > level,
                }
            }),
            Filter::Action(action) => record.actions(None).iter().any(|c| c.action == *action),
            Filter::Is(State::Favorite) => item.favorite,
            Filter::Is(State::Pinned) => item.pinned,
            Filter::Is(State::Kept) => item.is_kept(),
            // Decided before the records were gathered.
            Filter::Is(State::Archived | State::Trashed) => true,
        }
    }

    /// Everything that can be done with a record from a surface: Enter's action first, then the others, the
    /// ones used most before the rest.
    pub fn actions(&self, item: &Item, context: &SearchContext, usage: &UsageLog) -> Vec<RecordAction> {
        self.actions_where(item, context, usage, |_| true)
    }

    /// [`Session::actions`] for an app that cannot run them all: only those `can` allows, with Enter's
    /// chosen among them.
    pub fn actions_where(
        &self,
        item: &Item,
        context: &SearchContext,
        usage: &UsageLog,
        can: impl Fn(&RecordAction) -> bool,
    ) -> Vec<RecordAction> {
        let record = Record::new(item, self.schema(&item.schema));
        let mut actions = record.actions(Some(context.surface));
        actions.retain(|choice| can(choice));
        let default = record.default(&actions);
        actions.sort_by_cached_key(|choice| {
            let used = usage.action_score(&item.id, choice.field.as_deref(), choice.action, context.now_ms);
            // Sorting is stable, so what was never used keeps its order. The default goes before everything.
            (*choice != default, std::cmp::Reverse((used * 1000.0) as u64))
        });
        actions
    }

    /// What Enter does with a record. A field word, as in `github otp`, asks for that field; otherwise it is
    /// the record's own choice, its schema's, or the default for its kind, as far as the surface allows.
    pub fn default_action(&self, item: &Item, surface: Surface, hint: Option<&str>) -> RecordAction {
        let record = Record::new(item, self.schema(&item.schema));
        hint.and_then(|word| record.hinted(word)).unwrap_or_else(|| record.default(&record.actions(Some(surface))))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Keys, Link, Memory, ProfileFile, SecurityMode, SiteConfig, day};

    const NOW: u64 = 1_800_000_000_000;
    const DAY: u64 = 86_400_000;
    /// Values no search may ever find.
    const SECRETS: [&str; 9] = [
        "correct-horse-battery",
        "JBSWY3DPEHPK3PXP",
        "ghp_q8Zr4tKe",
        "OPENSSHPRIVATEMATERIAL",
        "xk29-recovery-zz81",
        "mailbox-secret-77",
        "undefined-field-value",
        "vault-env-qq93",
        "737",
    ];

    fn session() -> Session {
        let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
        let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
        Session::create_with(keys, &setup).unwrap()
    }

    fn record(schema: &str, title: &str, values: &[(&str, Value)]) -> Item {
        let mut item = Item::record(schema, title);
        for (field, value) in values {
            item.set_value(field, Some(FieldValue::stored(value.clone())));
        }
        item
    }

    fn put(session: &mut Session, item: Item) -> Id {
        let id = item.id.clone();
        session.put(item, NOW).unwrap();
        id
    }

    fn to(ids: &[&Id]) -> FieldValue {
        FieldValue::Reference { to: ids.iter().map(|id| Link { item: (*id).clone(), field: None }).collect() }
    }

    struct Vault {
        session: Session,
        ids: HashMap<&'static str, Id>,
    }

    impl Vault {
        fn new() -> Self {
            let mut vault = Self { session: session(), ids: HashMap::new() };
            let work = put(&mut vault.session, Item::of_kind(ItemKind::Folder, "Work"));

            let mut github = record(
                "login",
                "GitHub",
                &[
                    ("username", json!("octocat")),
                    ("password", json!("correct-horse-battery")),
                    ("websites", json!(["https://github.com/login"])),
                    ("totp", json!("JBSWY3DPEHPK3PXP")),
                    ("recovery-codes", json!(["xk29-recovery-zz81"])),
                    ("notes", json!("Personal account with the purple avatar")),
                ],
            );
            github.set_value("orphan", Some(FieldValue::stored("undefined-field-value")));
            vault.add("github", github);

            let mut gitlab = record(
                "login",
                "GitLab",
                &[
                    ("username", json!("tanuki")),
                    ("password", json!("correct-horse-battery")),
                    ("websites", json!(["https://gitlab.com"])),
                ],
            );
            gitlab.folder = Some(work);
            gitlab.aliases = vec!["work code".into()];
            vault.add("gitlab", gitlab);

            vault.add(
                "pat",
                record(
                    "api-credential",
                    "GitHub PAT",
                    &[
                        ("service", json!("GitHub")),
                        ("key", json!("ghp_q8Zr4tKe")),
                        ("expiration", json!("2027-01-21")),
                    ],
                ),
            );
            let mut ssh = record(
                "ssh-key",
                "Production SSH",
                &[("private-key", json!("OPENSSHPRIVATEMATERIAL")), ("public-key", json!("ssh-ed25519 AAAAC3Nz"))],
            );
            ssh.tags = vec!["Production".into()];
            vault.add("ssh-key", ssh);
            vault.add(
                "ssh",
                record(
                    "ssh-connection",
                    "Bastion",
                    &[("host", json!("bastion.example.net")), ("username", json!("ops"))],
                ),
            );

            let mut server = record(
                "server",
                "Production server",
                &[("hostname", json!("db1.prod.example.com")), ("environment", json!("Production"))],
            );
            server.tags = vec!["production".into()];
            server.custom = vec![FieldDef::new("risk", "Risk rating", "risk-level")];
            server.set_value("risk", Some(FieldValue::stored("High")));
            let server = vault.add("server", server);
            let other = record("server", "Prod staging mirror", &[("hostname", json!("mirror.example.com"))]);
            vault.add("mirror", other);

            let mut project = record("project", "Project X", &[]);
            project.set_value("infrastructure", Some(to(&[&server])));
            vault.add("project", project);

            vault.add(
                "card",
                record(
                    "credit-card",
                    "Old card",
                    &[("expiration", json!("2026-11")), ("verification-code", json!("737"))],
                ),
            );
            vault.add(
                "document",
                record(
                    "document",
                    "Passport scan",
                    &[("file", json!({"name": "passport.pdf", "data": "JVBERi0xLjQ="}))],
                ),
            );
            vault.add(
                "mail",
                record(
                    "email-account",
                    "Mailbox",
                    &[("servers", json!([{"hostname": "imap.fastmail.test", "password": "mailbox-secret-77"}]))],
                ),
            );
            vault.add(
                "env",
                record(
                    "environment-configuration",
                    "Staging env",
                    &[("variables", json!({"TOKEN": "vault-env-qq93"}))],
                ),
            );
            vault
        }

        fn add(&mut self, name: &'static str, item: Item) -> Id {
            let id = put(&mut self.session, item);
            self.ids.insert(name, id.clone());
            id
        }

        fn context() -> SearchContext<'static> {
            SearchContext { now_ms: NOW, today: day("2027-01-01").unwrap(), vault: "Work", ..Default::default() }
        }

        fn name(&self, id: &Id) -> &'static str {
            self.ids.iter().find(|(_, known)| *known == id).map(|(name, _)| *name).unwrap()
        }

        fn hits(&self, query: &str) -> Vec<Hit> {
            self.session.search(query, &Self::context(), &UsageLog::default())
        }

        /// The names found, in alphabetical order.
        fn found(&self, query: &str) -> Vec<&'static str> {
            let mut names: Vec<_> = self.hits(query).iter().map(|hit| self.name(&hit.item)).collect();
            names.sort_unstable();
            names
        }

        /// The best hit: its record, action and field.
        fn first(&self, query: &str) -> (&'static str, Action, Option<String>) {
            let hit = self.hits(query).into_iter().next().unwrap_or_else(|| panic!("nothing for {query}"));
            (self.name(&hit.item), hit.action, hit.field)
        }
    }

    fn field(name: &str) -> Option<String> {
        Some(name.into())
    }

    #[test]
    fn a_word_finds_every_matching_record() {
        let vault = Vault::new();
        assert_eq!(vault.found("github"), ["github", "pat"]);
        assert_eq!(vault.first("github").0, "github");
        // Letters in order, another name, a tag, a template, a label, values.
        assert_eq!(vault.first("gthb").0, "github");
        assert_eq!(vault.first("work code").0, "gitlab");
        assert_eq!(vault.found("ssh connection"), ["ssh"]);
        assert_eq!(vault.found("purple"), ["github"]);
        assert_eq!(vault.found("tanuki"), ["gitlab"]);
        assert_eq!(vault.found("db1.prod"), ["server"]);
        assert_eq!(vault.found("imap.fastmail"), ["mail"]);
        assert_eq!(vault.found("passport.pdf"), ["document"]);
        assert_eq!(vault.found("https://www.github.com/x"), ["github"]);
        assert_eq!(vault.found("hub ssh"), Vec::<&str>::new());
        assert_eq!(vault.found("#prod"), ["server", "ssh-key"]);
    }

    #[test]
    fn a_trailing_field_word_asks_for_that_field() {
        let vault = Vault::new();
        assert_eq!(vault.found("github password"), ["github"]);
        assert_eq!(vault.first("github password"), ("github", Action::Copy, field("password")));
        assert_eq!(vault.found("github otp"), ["github"]);
        assert_eq!(vault.first("github otp"), ("github", Action::CopyCode, field("totp")));
        assert_eq!(vault.first("github token"), ("pat", Action::Copy, field("key")));
        assert_eq!(vault.first("gitlab user"), ("gitlab", Action::Copy, field("username")));
        // A field word that is part of a name is still a word of it.
        let mut vault = vault;
        vault.add("master", record("password", "Master key", &[("password", json!("p"))]));
        assert_eq!(vault.first("master key"), ("master", Action::Copy, field("password")));
    }

    #[test]
    fn structured_queries() {
        let vault = Vault::new();
        assert_eq!(vault.found("type:ssh"), ["ssh", "ssh-key"]);
        assert_eq!(vault.found("type:password"), Vec::<&str>::new());
        assert_eq!(vault.found("type:\"credit card\""), ["card"]);
        assert_eq!(vault.found("vault:work").len(), vault.ids.len());
        assert_eq!(vault.found("vault:home"), Vec::<&str>::new());
        assert_eq!(vault.found("folder:work"), ["gitlab"]);
        assert_eq!(vault.found("tag:production"), ["server", "ssh-key"]);
        assert_eq!(vault.found("expired:true"), ["card"]);
        assert_eq!(vault.found("expired:false").len(), vault.ids.len() - 1);
        assert_eq!(vault.found("expires:30d"), ["pat"]);
        assert_eq!(vault.found("expires:2w"), Vec::<&str>::new());
        assert_eq!(vault.found("has:otp"), ["github"]);
        assert_eq!(vault.found("has:attachment"), ["document"]);
        assert_eq!(vault.found("missing:mfa"), ["gitlab"]);
        assert_eq!(vault.found("missing:otp"), ["gitlab", "mail"]);
        assert_eq!(vault.found("related:project-x"), ["server"]);
        assert_eq!(vault.found("field:hostname"), ["mirror", "server", "ssh"]);
        assert_eq!(vault.first("field:hostname db1"), ("server", Action::Copy, field("hostname")));
        assert_eq!(vault.found("risk:>=4"), ["server"]);
        assert_eq!(vault.found("risk:high"), ["server"]);
        assert_eq!(vault.found("risk:>4"), Vec::<&str>::new());
        assert_eq!(vault.found("action:connect"), ["mirror", "server", "ssh"]);
        assert_eq!(vault.first("action:connect bastion"), ("ssh", Action::Connect, None));
        assert_eq!(vault.first("action:reveal gitlab"), ("gitlab", Action::Reveal, field("password")));
        assert_eq!(vault.found("is:kept tag:production"), Vec::<&str>::new());
        assert_eq!(vault.first("type:login github otp"), ("github", Action::CopyCode, field("totp")));
    }

    #[test]
    fn states_hide_and_reveal_records() {
        let mut vault = Vault::new();
        let mut old = record("login", "GitHub old", &[("username", json!("x"))]);
        old.archived = true;
        vault.add("archived", old);
        let mut favorite = vault.session.get(&vault.ids["gitlab"]).unwrap().clone();
        favorite.favorite = true;
        favorite.pinned = true;
        vault.session.put(favorite, NOW).unwrap();
        vault.session.trash(&vault.ids["pat"], NOW).unwrap();

        assert_eq!(vault.found("github"), ["github"]);
        assert_eq!(vault.found("is:archived"), ["archived"]);
        assert_eq!(vault.found("is:trashed"), ["pat"]);
        assert_eq!(vault.found("is:favorite"), ["gitlab"]);
        assert_eq!(vault.found("is:pinned"), ["gitlab"]);
        assert_eq!(vault.first("").0, "gitlab");
    }

    #[test]
    fn unknown_keys_and_half_typed_filters() {
        let query = Query::parse("Foo:bar https://x.test risk:soon tag: #Work \"type:ssh\" action:fly");
        assert_eq!(query.words, ["foo:bar", "https://x.test", "risk:soon", "type:ssh", "action:fly"]);
        assert_eq!(query.filters, [Filter::Tag("work".into())]);
        assert_eq!(Query::parse("github OTP").hint.as_deref(), Some("otp"));
        assert_eq!(Query::parse("type:login password").hint.as_deref(), Some("password"));
        for plain in ["password", "github \"otp\"", "otp github"] {
            assert_eq!(Query::parse(plain).hint, None, "{plain}");
        }
        for (typed, days) in [("expires:30d", 30), ("expires:45", 45), ("expires:2w", 14), ("expires:1y", 365)] {
            assert_eq!(Query::parse(typed).filters, [Filter::Expires(days)]);
        }
    }

    #[test]
    fn secret_values_never_match() {
        let mut vault = Vault::new();
        let mut derived = Item::derived(vault.session.recipe(SiteConfig::new("derived.test", "me")));
        derived.title = "Derived".into();
        vault.add("derived", derived);
        let made = vault.session.get(&vault.ids["derived"]).unwrap();
        let made = made.password().unwrap().resolve(vault.session.root(), 2027).unwrap();

        for secret in SECRETS.iter().copied().chain([made.as_str()]) {
            let part: String = secret.chars().take(secret.len().max(6) - 2).collect();
            for typed in [secret.to_owned(), secret.to_lowercase(), part, format!("github {secret}")] {
                assert_eq!(vault.found(&typed), Vec::<&str>::new(), "{typed}");
            }
        }
        // Nor through a filter that takes text.
        for filtered in ["tag:correct", "related:correct-horse-battery", "has:jbswy3dpehpk3pxp", "field:ghp-q8zr4tke"] {
            assert_eq!(vault.found(filtered), Vec::<&str>::new(), "{filtered}");
        }
    }

    #[test]
    fn use_recent_use_and_marks_rank_records() {
        let vault = Vault::new();
        let item = |name: &str| vault.session.get(&vault.ids[name]).unwrap().clone();
        let mut usage = UsageLog::default();
        let first = |usage: &UsageLog| vault.name(&vault.session.search("git", &Vault::context(), usage)[0].item);
        assert_eq!(first(&usage), "github");
        for _ in 0..3 {
            usage.record(&item("gitlab"), Some("password"), Action::Copy, NOW - 200 * DAY);
        }
        usage.record(&item("pat"), Some("key"), Action::Copy, NOW - DAY);
        // One use yesterday outweighs three from half a year ago.
        assert_eq!(first(&usage), "pat");

        let mut weighted = item("gitlab");
        weighted.set_search_weight(40.0);
        let mut vault = Vault { session: vault.session, ids: vault.ids };
        vault.session.put(weighted, NOW).unwrap();
        assert_eq!(vault.name(&vault.session.search("git", &Vault::context(), &usage)[0].item), "gitlab");
    }

    #[test]
    fn the_page_application_and_project_in_front_rank_records() {
        let vault = Vault::new();
        let first = |query: &str, context: SearchContext| {
            vault.name(&vault.session.search(query, &context, &UsageLog::default())[0].item)
        };
        let base = Vault::context;
        assert_eq!(first("git", SearchContext { site: Some("https://gitlab.com/x"), ..base() }), "gitlab");
        assert_eq!(first("", SearchContext { site: Some("gist.github.com"), ..base() }), "github");
        assert_eq!(first("", SearchContext { app: Some("GitLab"), ..base() }), "gitlab");
        assert_eq!(first("prod", base()), "mirror");
        let terminal = SearchContext { surface: Surface::Terminal, ..base() };
        assert_eq!(first("prod", SearchContext { directory: Some("/home/me/project-x/src"), ..terminal }), "server");
        assert_eq!(first("prod", SearchContext { project: Some("Project X"), ..terminal }), "server");
    }

    #[test]
    fn default_actions_of_the_requirements() {
        use Action as A;
        use Surface::{Browser, Palette, Terminal};
        let session = session();
        let check = |schema: &str, values: &[(&str, Value)], surface, action, name: Option<&str>| {
            let got = session.default_action(&record(schema, "r", values), surface, None);
            assert_eq!((got.action, got.field.as_deref()), (action, name), "{schema} {surface:?}");
        };
        let text = |name: &'static str| (name, json!("v"));
        let login = [text("username"), text("password"), text("totp")];
        check("login", &login, Browser, A::Autofill, None);
        check("login", &login, Palette, A::Copy, Some("password"));
        check("login", &[text("totp")], Palette, A::CopyCode, Some("totp"));
        check("password", &[text("password")], Palette, A::Copy, Some("password"));
        check("two-factor-authentication", &[text("secret")], Palette, A::CopyCode, Some("secret"));
        check("passkey", &[("key", json!({"id": "a"}))], Browser, A::Authenticate, Some("key"));
        check("ssh-key", &[text("private-key"), text("public-key")], Terminal, A::Authenticate, Some("private-key"));
        check("ssh-connection", &[text("host")], Terminal, A::Connect, None);
        check("ssh-connection", &[text("host")], Browser, A::Copy, Some("host"));
        check("api-credential", &[text("key")], Palette, A::Copy, Some("key"));
        let database = [text("hostname"), text("connection-string")];
        check("database", &database, Palette, A::Connect, None);
        check("database", &database, Browser, A::Copy, Some("connection-string"));
        check("credit-card", &[text("number")], Browser, A::Autofill, None);
        check("credit-card", &[text("number")], Palette, A::Copy, Some("number"));
        check("identity", &[text("given-name")], Browser, A::Autofill, None);
        check("secure-note", &[text("content")], Palette, A::Open, None);
        check("document", &[("file", json!({"name": "a.pdf"}))], Palette, A::Preview, Some("file"));
        check("wireless-network", &[text("ssid"), text("password")], Palette, A::DisplayQr, None);
        check("software-license", &[text("license-key")], Palette, A::Copy, Some("license-key"));
        check("environment-configuration", &[("variables", json!({"A": "b"}))], Terminal, A::Inject, None);
        check("environment-configuration", &[("variables", json!({"A": "b"}))], Browser, A::Export, None);
        check("ssl-tls-certificate", &[text("certificate")], Palette, A::Inspect, Some("certificate"));
        check("bookmark", &[text("url")], Palette, A::OpenUrl, Some("url"));
        check("login", &[], Palette, A::Open, None);
        check("from-another-device", &[text("x")], Palette, A::Copy, Some("x"));
    }

    #[test]
    fn a_one_time_code_seed_is_never_copied_or_shown() {
        let vault = Vault::new();
        let mut github = vault.session.get(&vault.ids["github"]).unwrap().clone();
        let seed = RecordAction { action: Action::Copy, field: field("totp") };
        github.set_default_action(Some(&seed));
        for surface in [Surface::Palette, Surface::Browser, Surface::Terminal] {
            let context = SearchContext { surface, ..Vault::context() };
            let actions = vault.session.actions(&github, &context, &UsageLog::default());
            let on_seed: Vec<_> = actions.iter().filter(|a| a.field.as_deref() == Some("totp")).collect();
            assert_eq!(on_seed.iter().map(|a| a.action).collect::<Vec<_>>(), [Action::CopyCode]);
            assert_ne!(vault.session.default_action(&github, surface, None), seed);
            assert_eq!(vault.session.default_action(&github, surface, Some("otp")).action, Action::CopyCode);
        }
    }

    #[test]
    fn the_users_choice_of_default_wins_but_a_typed_field_beats_it() {
        let mut vault = Vault::new();
        let mut github = vault.session.get(&vault.ids["github"]).unwrap().clone();
        let username = RecordAction { action: Action::Copy, field: field("username") };
        github.set_default_action(Some(&username));
        vault.session.put(github, NOW).unwrap();
        assert_eq!(vault.first("github"), ("github", Action::Copy, field("username")));
        assert_eq!(vault.first("github password"), ("github", Action::Copy, field("password")));

        let mut usage = UsageLog::default();
        let github = vault.session.get(&vault.ids["github"]).unwrap();
        usage.record(github, Some("websites"), Action::OpenUrl, NOW);
        let actions = vault.session.actions(github, &Vault::context(), &usage);
        assert_eq!(actions[0], username);
        assert_eq!(actions[1], RecordAction { action: Action::OpenUrl, field: field("websites") });

        let mut cleared = github.clone();
        cleared.set_default_action(None);
        assert_eq!(cleared.default_action_override(), None);
    }

    #[test]
    fn a_users_collection_is_searched_and_can_choose_its_default() {
        let mut session = session();
        let mut schema = Schema {
            id: "gate".into(),
            version: 1,
            name: "Gate code".into(),
            fields: vec![FieldDef::new("where", "Where", "short-text"), FieldDef::new("entry", "Entry", "pin")],
            ..Schema::default()
        };
        schema.extra.insert(DEFAULT_ACTION.into(), json!({"action": "copy", "field": "where"}));
        let mut definition = Item::of_kind(ItemKind::Schema, "Gate code");
        definition.definition = Some(Box::new(schema));
        put(&mut session, definition);
        let id = put(&mut session, record("gate", "North", &[("where", json!("Orchard")), ("entry", json!("4821"))]));

        let context = Vault::context();
        for query in ["type:gate", "orchard", "gate code"] {
            let hits = session.search(query, &context, &UsageLog::default());
            assert_eq!(hits.len(), 1, "{query}");
            assert_eq!((&hits[0].item, hits[0].action, hits[0].field.as_deref()), (&id, Action::Copy, Some("where")));
        }
        assert!(session.search("4821", &context, &UsageLog::default()).is_empty());
    }
}
