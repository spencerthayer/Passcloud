//! The security dashboard (requirements section 12): every finding that can be worked out on this device.
//!
//! Left out: breached passwords and compromised email addresses need the network, and untrusted devices
//! need a register of devices, which a vault does not have.
//!
//! Trashed and archived records are not assessed. No message repeats a secret value.
//!
//! # Score
//!
//! Each assessed record has a penalty: the sum over its findings of Critical 1, High 0.6, Medium 0.3 and
//! Low 0.1, at most 1. The score is `floor(100 × (1 − total penalty / assessed records))`, so only a vault
//! without findings scores 100, and so does an empty one. Findings the user has approved do not count.

use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use x509_cert::{
    Certificate,
    der::{
        Decode,
        asn1::{AnyRef, ObjectIdentifier, UintRef},
    },
    spki::{AlgorithmIdentifierRef, SubjectPublicKeyInfoRef},
};
use zeroize::Zeroizing;

use crate::{
    Display, FieldDef, FieldValue, Format, Id, Item, ItemKind, Link, Recipe, Session, Storage,
    date::{civil, days, parse_date},
    normalize_login, normalize_site,
    words::WORDS,
};

const DAY_MS: u64 = 86_400_000;
/// Field types whose text is a password a person or a service checks.
const PASSWORDS: [&str; 4] = ["password", "passphrase", "application-password", "wi-fi-credential"];
/// Field types that show a second factor is set up.
const FACTORS: [&str; 5] = ["totp-secret", "hotp-secret", "otp-provisioning-uri", "passkey", "hardware-security-key"];
/// Field types that hold certificates or keys as text.
const KEYS: [&str; 8] = [
    "x509-certificate",
    "certificate-chain",
    "pem",
    "ssh-private-key",
    "ssh-public-key",
    "pgp-private-key",
    "pgp-public-key",
    "asymmetric-key-pair",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    WeakPassword,
    ReusedPassword,
    OldPassword,
    MissingMfa,
    MissingPasskey,
    ExpiringCredential,
    ExpiredCredential,
    OverdueRotation,
    ExpiringCertificate,
    /// Expired, or not valid yet.
    CertificateNotValid,
    WeakKey,
    InsecureUrl,
    DuplicateRecord,
    UnusedCredential,
    OrphanedSecret,
    BrokenRelationship,
    InvalidField,
    MissingRecovery,
    UnsupportedSchema,
    ExcessiveScope,
}

impl FindingKind {
    pub const ALL: [Self; 20] = [
        Self::WeakPassword,
        Self::ReusedPassword,
        Self::OldPassword,
        Self::MissingMfa,
        Self::MissingPasskey,
        Self::ExpiringCredential,
        Self::ExpiredCredential,
        Self::OverdueRotation,
        Self::ExpiringCertificate,
        Self::CertificateNotValid,
        Self::WeakKey,
        Self::InsecureUrl,
        Self::DuplicateRecord,
        Self::UnusedCredential,
        Self::OrphanedSecret,
        Self::BrokenRelationship,
        Self::InvalidField,
        Self::MissingRecovery,
        Self::UnsupportedSchema,
        Self::ExcessiveScope,
    ];

    /// The heading of a group of findings.
    pub fn label(self) -> &'static str {
        match self {
            Self::WeakPassword => "Weak passwords",
            Self::ReusedPassword => "Reused passwords",
            Self::OldPassword => "Old passwords",
            Self::MissingMfa => "Missing MFA",
            Self::MissingPasskey => "Missing passkeys",
            Self::ExpiringCredential => "Expiring soon",
            Self::ExpiredCredential => "Expired",
            Self::OverdueRotation => "Overdue rotation",
            Self::ExpiringCertificate => "Expiring certificates",
            Self::CertificateNotValid => "Certificates not valid",
            Self::WeakKey => "Weak keys",
            Self::InsecureUrl => "Insecure addresses",
            Self::DuplicateRecord => "Duplicates",
            Self::UnusedCredential => "Unused",
            Self::OrphanedSecret => "Orphaned secrets",
            Self::BrokenRelationship => "Broken links",
            Self::InvalidField => "Invalid fields",
            Self::MissingRecovery => "Missing recovery",
            Self::UnsupportedSchema => "Needs migration",
            Self::ExcessiveScope => "Broad token scopes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    /// In tenths of a record.
    fn weight(self) -> u64 {
        match self {
            Self::Low => 1,
            Self::Medium => 3,
            Self::High => 6,
            Self::Critical => 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub record: Id,
    /// A field ID or a path into it (`servers[1].password`). `None` is the record as a whole.
    pub field: Option<String>,
    pub kind: FindingKind,
    pub severity: Severity,
    pub message: String,
    /// The other records of a reuse or a duplicate.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Id>,
}

/// A finding the user has looked at and accepts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exception {
    pub record: Id,
    /// `None` covers every field of the record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub kind: FindingKind,
}

impl Exception {
    fn covers(&self, finding: &Finding) -> bool {
        self.record == finding.record
            && self.kind == finding.kind
            && (self.field.is_none() || self.field == finding.field)
    }
}

/// What counts as a problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Policy {
    /// Passwords estimated below this many bits are weak; below half of it, critically so.
    pub min_password_bits: u32,
    /// `None` never calls a password old.
    pub password_max_age_days: Option<u32>,
    pub expiry_warning_days: u32,
    pub certificate_warning_days: u32,
    pub unused_days: u32,
    pub min_rsa_bits: u32,
    pub min_ec_bits: u32,
    /// Lowercase names without spaces or dashes.
    pub weak_algorithms: Vec<String>,
    /// URL schemes that must not be used, except to this computer.
    pub insecure_schemes: Vec<String>,
    /// How often the secrets of a schema's records must change. A record's own rotation interval wins.
    pub rotation_days: BTreeMap<String, u32>,
    /// Schemas whose records are only of use when another record refers to them.
    pub orphan_schemas: Vec<String>,
    /// Sites known to accept passkeys, subdomains included.
    pub passkey_sites: Vec<String>,
    /// Token scopes that grant too much. Any scope ending in `:*`, `.*` or `/*` does too.
    pub broad_scopes: Vec<String>,
    pub max_scopes: u32,
    pub exceptions: Vec<Exception>,
}

impl Default for Policy {
    fn default() -> Self {
        let list = |words: &str| words.split_whitespace().map(String::from).collect();
        Self {
            min_password_bits: 50,
            password_max_age_days: Some(365),
            expiry_warning_days: 30,
            certificate_warning_days: 30,
            unused_days: 365,
            min_rsa_bits: 2048,
            min_ec_bits: 224,
            weak_algorithms: list("dsa des 3des tripledes rc2 rc4 blowfish md4 md5"),
            insecure_schemes: list("http ftp telnet git ldap"),
            rotation_days: BTreeMap::new(),
            orphan_schemas: list("ssh-key"),
            passkey_sites: list(
                "adobe.com amazon.com apple.com bestbuy.com cloudflare.com coinbase.com dropbox.com ebay.com \
                 github.com gitlab.com google.com linkedin.com microsoft.com nintendo.com paypal.com \
                 shopify.com tiktok.com x.com yahoo.com",
            ),
            broad_scopes: list(
                "* admin root owner all full_access full-access write:all delete_repo admin:org \
                 https://www.googleapis.com/auth/cloud-platform",
            ),
            max_scopes: 20,
            exceptions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// 0 to 100. The formula is in the module documentation.
    pub score: u8,
    /// How many records were assessed.
    pub records: usize,
    /// Worst first.
    pub findings: Vec<Finding>,
    /// Findings covered by an exception.
    pub excepted: Vec<Finding>,
}

impl Session {
    /// Assesses the vault. `last_used` is when each record was last used, in milliseconds since 1970: a
    /// record it lacks has not been used since it was last edited, and an empty map means no usage history.
    pub fn health(&self, policy: &Policy, last_used: &BTreeMap<Id, u64>, now_ms: u64) -> Report {
        let today = (now_ms / DAY_MS) as i64;
        let defined: Vec<(&Item, Vec<FieldDef>)> = self
            .items
            .values()
            .filter(|item| item.kind == ItemKind::Record && !item.deleted)
            .map(|item| (item, self.defs(item)))
            .collect();
        let records: Vec<Record> = defined.iter().map(|(item, defs)| Record::new(item, defs)).collect();
        let assessed: Vec<&Record> = records.iter().filter(|r| r.item.trashed.is_none() && !r.item.archived).collect();

        let mut check = Check { session: self, policy, today, now_ms, found: Vec::new() };
        // Made once: both the strength and the reuse checks read them.
        let passwords: Vec<Vec<Password>> = assessed.iter().map(|record| check.passwords(record)).collect();
        for (record, passwords) in assessed.iter().zip(&passwords) {
            check.passwords_of(record, passwords);
            check.fields(record);
            check.links(record);
            check.sign_in(record);
            check.rotation(record);
            check.unused(record, last_used);
            check.validity(record);
        }
        check.reused(&assessed, &passwords);
        check.duplicates(&assessed);
        check.orphaned(&records, &assessed);

        let mut findings = check.found;
        findings
            .sort_by(|a, b| (b.severity, a.kind, &a.record, &a.field).cmp(&(a.severity, b.kind, &b.record, &b.field)));
        let (excepted, findings): (Vec<_>, Vec<_>) =
            findings.into_iter().partition(|f| policy.exceptions.iter().any(|e| e.covers(f)));
        Report { score: score(&findings, assessed.len()), records: assessed.len(), findings, excepted }
    }
}

fn score(findings: &[Finding], records: usize) -> u8 {
    if records == 0 {
        return 100;
    }
    let mut penalties: BTreeMap<&Id, u64> = BTreeMap::new();
    for finding in findings {
        let penalty = penalties.entry(&finding.record).or_default();
        *penalty = (*penalty + finding.severity.weight()).min(10);
    }
    let all = records as u64 * 10;
    (100 * all.saturating_sub(penalties.values().sum()) / all) as u8
}

struct Record<'a> {
    item: &'a Item,
    defs: &'a [FieldDef],
    /// The stored values, down to the parts of objects and repeaters.
    leaves: Vec<Leaf<'a>>,
    /// The records this one refers to, with the path of the field that does.
    links: Vec<(String, Link)>,
}

impl<'a> Record<'a> {
    fn new(item: &'a Item, defs: &'a [FieldDef]) -> Self {
        let leaves = leaves(defs, item);
        let links = links(item, &leaves);
        Self { item, defs, leaves, links }
    }

    fn def(&self, id: &str) -> Option<&'a FieldDef> {
        self.defs.iter().find(|d| d.id == id)
    }

    fn has_value(&self, field: &str) -> bool {
        match self.item.value(field) {
            Some(FieldValue::Stored { value }) => !value.is_blank(),
            Some(FieldValue::Reference { to }) => !to.is_empty(),
            Some(FieldValue::Derived { .. }) => true,
            None => false,
        }
    }

    fn filled(&self, kinds: &[&str]) -> bool {
        self.defs.iter().any(|d| kinds.contains(&d.kind.as_str()) && self.has_value(&d.id))
    }

    fn text(&self, field: &str) -> Option<&str> {
        match self.item.value(field)? {
            FieldValue::Stored { value } => value.as_str().filter(|s| !s.is_empty()),
            _ => None,
        }
    }

    fn date(&self, field: &str) -> Option<i64> {
        self.text(field).and_then(parse_date)
    }

    /// The host names this record is for.
    fn hosts(&self) -> Vec<String> {
        let urls = self.leaves.iter().filter(|l| l.def.kind == "url").flat_map(|l| strings(l.value));
        urls.chain(self.item.site.as_deref())
            .filter(|s| !s.is_empty())
            .map(|s| {
                let host = url::Url::parse(s).ok().and_then(|u| u.host_str().map(String::from));
                let host = host.unwrap_or_else(|| normalize_site(s));
                host.strip_prefix("www.").map(String::from).unwrap_or(host)
            })
            .collect()
    }

    fn has_secret(&self) -> bool {
        self.defs.iter().any(|d| d.is_secret() && self.has_value(&d.id))
    }
}

struct Leaf<'a> {
    path: String,
    /// The field of the record it is in.
    top: &'a str,
    def: &'a FieldDef,
    value: &'a Value,
}

fn leaves<'a>(defs: &'a [FieldDef], item: &'a Item) -> Vec<Leaf<'a>> {
    fn walk<'a>(path: String, top: &'a str, def: &'a FieldDef, value: &'a Value, out: &mut Vec<Leaf<'a>>) {
        if def.fields.is_empty() {
            out.push(Leaf { path, top, def, value });
            return;
        }
        let mut parts = |prefix: &str, entry: &'a Value| {
            for part in &def.fields {
                if let Some(value) = entry.get(&part.id) {
                    walk(format!("{prefix}.{}", part.id), top, part, value, out);
                }
            }
        };
        match value {
            Value::Array(entries) => {
                for (at, entry) in entries.iter().enumerate() {
                    parts(&format!("{path}[{at}]"), entry);
                }
            }
            entry => parts(&path, entry),
        }
    }
    let mut out = Vec::new();
    for def in defs {
        if let Some(FieldValue::Stored { value }) = item.value(&def.id) {
            walk(def.id.clone(), &def.id, def, value.reveal(), &mut out);
        }
    }
    out
}

/// Every text in a value.
fn strings(value: &Value) -> Vec<&str> {
    let mut out = Vec::new();
    let mut left = vec![value];
    while let Some(value) = left.pop() {
        match value {
            Value::String(text) if !text.is_empty() => out.push(text.as_str()),
            Value::Array(all) => left.extend(all.iter().rev()),
            Value::Object(all) => left.extend(all.values()),
            _ => {}
        }
    }
    out
}

/// What a record refers to: its reference fields, and the links among the parts given.
fn links(item: &Item, leaves: &[Leaf]) -> Vec<(String, Link)> {
    let mut all = Vec::new();
    for field in &item.fields {
        if let FieldValue::Reference { to } = &field.value {
            all.extend(to.iter().map(|link| (field.id.clone(), link.clone())));
        }
    }
    // Parts of a repeater keep the IDs they link to as text.
    for leaf in leaves {
        if leaf.def.storage() == Storage::Reference {
            let ids = strings(leaf.value).into_iter().filter_map(|id| id.parse().ok());
            all.extend(ids.map(|item| (leaf.path.clone(), Link { item, field: None })));
        }
    }
    all
}

/// When the value of a field last changed, as far as the history of the record goes back.
fn changed_ms(item: &Item, field: &str) -> u64 {
    let current = item.value(field);
    let mut since = item.updated.ms;
    for revision in &item.history {
        if revision.fields.iter().find(|f| f.id == field).map(|f| &f.value) != current {
            break;
        }
        since = revision.updated.ms;
    }
    since
}

/// The day a record's secrets are due to change, how often they must, and the one due first. `None` for a
/// record with no rotation interval of its own or under the policy, or one that is retired.
fn rotation<'a>(record: &Record<'a>, policy: &Policy) -> Option<(i64, u64, Option<&'a str>)> {
    let item = record.item;
    if matches!(record.text("status"), Some("Retired" | "Revoked")) {
        return None;
    }
    let own = record.defs.iter().filter(|d| d.kind == "rotation-interval").find_map(|d| match item.value(&d.id)? {
        FieldValue::Stored { value } => value.reveal().as_u64().map(|seconds| seconds / 86_400),
        _ => None,
    });
    let every = own.or_else(|| policy.rotation_days.get(&item.schema).map(|d| u64::from(*d))).filter(|d| *d > 0)?;
    let secrets = record.defs.iter().filter(|d| d.is_secret() && record.has_value(&d.id));
    // The secret changed longest ago is the one that is due first.
    let stated = record.date("rotation-date").or_else(|| record.date("created"));
    let oldest = secrets.map(|d| (rotated_day(item, &d.id, stated), Some(d.id.as_str()))).min();
    let (since, field) = oldest.unwrap_or((stated.unwrap_or((item.created.ms / DAY_MS) as i64), None));
    Some((since.saturating_add(i64::try_from(every).unwrap_or(i64::MAX)), every, field))
}

impl Session {
    /// The day a record's secrets are next due to change, in days since 1970.
    pub fn rotation_due(&self, item: &Item, policy: &Policy) -> Option<i64> {
        let defs = self.defs(item);
        rotation(&Record::new(item, &defs), policy).map(|(due, ..)| due)
    }
}

/// The day a secret was last changed. A date the user gives wins, unless the vault has seen a change since.
fn rotated_day(item: &Item, field: &str, stated: Option<i64>) -> i64 {
    let since = changed_ms(item, field);
    let day = (since / DAY_MS) as i64;
    match stated {
        Some(stated) if since <= item.created.ms => stated,
        Some(stated) => stated.max(day),
        None => day,
    }
}

fn date_text(day: i64) -> String {
    let (year, month, day) = civil(day);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The last day something is good for: a date, or the end of a month.
fn last_day(text: &str, storage: Storage) -> Option<i64> {
    if storage != Storage::Month {
        return parse_date(text);
    }
    let first = parse_date(&format!("{text}-01"))?;
    let (year, month, _) = civil(first);
    Some(days(year + month / 12, month % 12 + 1, 1) - 1)
}

/// A password, typed or made.
struct Password<'a> {
    path: String,
    /// The field of the record it is in.
    top: &'a str,
    label: &'a str,
    text: Zeroizing<String>,
}

struct Check<'a> {
    session: &'a Session,
    policy: &'a Policy,
    today: i64,
    now_ms: u64,
    found: Vec<Finding>,
}

impl Check<'_> {
    fn add(
        &mut self,
        item: &Item,
        field: Option<&str>,
        kind: FindingKind,
        severity: Severity,
        message: String,
    ) -> &mut Finding {
        let at = self.found.len();
        self.found.push(Finding {
            record: item.id.clone(),
            field: field.map(String::from),
            kind,
            severity,
            message,
            related: Vec::new(),
        });
        &mut self.found[at]
    }

    /// The passwords of a record, typed and made.
    fn passwords<'r>(&self, record: &Record<'r>) -> Vec<Password<'r>> {
        let is_password = |def: &FieldDef| PASSWORDS.contains(&def.kind.as_str());
        let mut all = Vec::new();
        for leaf in record.leaves.iter().filter(|leaf| is_password(leaf.def)) {
            all.extend(strings(leaf.value).into_iter().map(|text| Password {
                path: leaf.path.clone(),
                top: leaf.top,
                label: &leaf.def.label,
                text: Zeroizing::new(text.to_owned()),
            }));
        }
        for def in record.defs.iter().filter(|d| is_password(d)) {
            if let Some(value @ FieldValue::Derived { .. }) = record.item.value(&def.id)
                && let Ok(text) = value.resolve(self.session.root(), civil(self.today).0 as i32)
            {
                all.push(Password { path: def.id.clone(), top: &def.id, label: &def.label, text });
            }
        }
        all
    }

    /// Weakness and age.
    fn passwords_of(&mut self, record: &Record, passwords: &[Password]) {
        let item = record.item;
        for Password { path, top, label, text } in passwords {
            let bits = password_bits(text) as u32;
            let min = self.policy.min_password_bits;
            if bits < min {
                let severity = if bits < min / 2 { Severity::Critical } else { Severity::High };
                let message = format!("{label} is weak: about {bits} bits, {min} or more is expected.");
                self.add(item, Some(path), FindingKind::WeakPassword, severity, message);
            }
            let Some(max) = self.policy.password_max_age_days else { continue };
            let mut since = rotated_day(item, top, record.date("rotation-date"));
            // A yearly password is new every January.
            if let Some(FieldValue::Derived { recipe: Recipe::Site(recipe) }) = item.value(top)
                && recipe.config.yearly
                && recipe.year.is_none()
            {
                since = since.max(days(civil(self.today).0, 1, 1));
            }
            let age = self.today - since;
            if age > i64::from(max) {
                let message = format!("{label} has not changed for {age} days; the limit is {max}.");
                self.add(item, Some(path), FindingKind::OldPassword, Severity::Low, message);
            }
        }
    }

    /// Expiry, addresses, keys and scopes: what each field shows on its own.
    fn fields(&mut self, record: &Record) {
        for leaf in &record.leaves {
            self.expiry(record.item, leaf);
            self.address(record.item, leaf);
            self.key(record.item, leaf);
            self.scopes(record.item, leaf);
        }
    }

    fn expiry(&mut self, item: &Item, leaf: &Leaf) {
        let storage = leaf.def.storage();
        if !matches!(leaf.def.display(), Display::Expiry | Display::Countdown)
            || !matches!(storage, Storage::Date | Storage::Month | Storage::DateTime)
        {
            return;
        }
        let label = &leaf.def.label;
        for day in strings(leaf.value).into_iter().filter_map(|text| last_day(text, storage)) {
            let left = day - self.today;
            let date = date_text(day);
            if left < 0 {
                let message = format!("{label} passed on {date}.");
                self.add(item, Some(&leaf.path), FindingKind::ExpiredCredential, Severity::High, message);
            } else if left <= i64::from(self.policy.expiry_warning_days) {
                let message = format!("{label} is in {left} days, on {date}.");
                self.add(item, Some(&leaf.path), FindingKind::ExpiringCredential, Severity::Medium, message);
            }
        }
    }

    fn address(&mut self, item: &Item, leaf: &Leaf) {
        if !(matches!(leaf.def.field_type().format, Format::Url | Format::Uri) || leaf.def.kind == "git-repository") {
            return;
        }
        for text in strings(leaf.value) {
            let Ok(url) = url::Url::parse(text) else { continue };
            let local = match url.host() {
                Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            };
            if !local && self.policy.insecure_schemes.iter().any(|s| s == url.scheme()) {
                let message = format!("{} uses {}, which is not encrypted.", leaf.def.label, url.scheme());
                self.add(item, Some(&leaf.path), FindingKind::InsecureUrl, Severity::Medium, message);
            }
        }
    }

    fn key(&mut self, item: &Item, leaf: &Leaf) {
        use FindingKind as K;
        let label = &leaf.def.label;
        if leaf.def.id == "algorithm" {
            for name in strings(leaf.value) {
                let plain: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
                let plain = plain.to_ascii_lowercase();
                let short = plain.strip_prefix("rsa").and_then(|bits| bits.parse::<u32>().ok());
                if self.policy.weak_algorithms.contains(&plain)
                    || short.is_some_and(|bits| bits < self.policy.min_rsa_bits)
                {
                    let message = format!("{label} names an algorithm that is no longer safe.");
                    self.add(item, Some(&leaf.path), K::WeakKey, Severity::High, message);
                }
            }
        }
        if !KEYS.contains(&leaf.def.kind.as_str()) {
            return;
        }
        let certificate = matches!(leaf.def.kind.as_str(), "x509-certificate" | "certificate-chain");
        for text in strings(leaf.value) {
            let mut keys: Vec<Key> = text.lines().filter_map(ssh_public_key).collect();
            let mut certificates = 0;
            for (kind, der) in pem_blocks(text) {
                if kind == "CERTIFICATE" {
                    let Ok(parsed) = Certificate::from_der(&der) else { continue };
                    certificates += 1;
                    let body = parsed.tbs_certificate();
                    let seconds = |time: &x509_cert::time::Time| time.to_unix_duration().as_secs();
                    let validity = body.validity();
                    self.certificate(item, leaf, seconds(&validity.not_before), seconds(&validity.not_after));
                    let info = body.subject_public_key_info();
                    keys.extend(public_key(info.algorithm.oid, info.subject_public_key.raw_bytes()));
                } else {
                    keys.extend(pem_key(kind, &der));
                }
            }
            if certificate && certificates == 0 {
                let message = format!("{label} could not be read as a certificate.");
                self.add(item, Some(&leaf.path), K::InvalidField, Severity::Medium, message);
            }
            for weakness in keys.into_iter().filter_map(|key| key.weakness(self.policy)) {
                let message = format!("{label}: {weakness}");
                self.add(item, Some(&leaf.path), K::WeakKey, Severity::High, message);
            }
        }
    }

    fn certificate(&mut self, item: &Item, leaf: &Leaf, from: u64, until: u64) {
        use FindingKind as K;
        let now = self.now_ms / 1000;
        let day = |seconds: u64| (seconds / 86_400) as i64;
        let label = &leaf.def.label;
        let (kind, severity, message) = if until < now {
            let message = format!("{label}: certificate expired on {}.", date_text(day(until)));
            (K::CertificateNotValid, Severity::High, message)
        } else if from > now {
            let message = format!("{label}: certificate is not valid before {}.", date_text(day(from)));
            (K::CertificateNotValid, Severity::Medium, message)
        } else if day(until) - self.today <= i64::from(self.policy.certificate_warning_days) {
            let (left, date) = (day(until) - self.today, date_text(day(until)));
            let message = format!("{label}: certificate expires in {left} days, on {date}.");
            (K::ExpiringCertificate, Severity::Medium, message)
        } else {
            return;
        };
        self.add(item, Some(&leaf.path), kind, severity, message);
    }

    fn scopes(&mut self, item: &Item, leaf: &Leaf) {
        if leaf.def.id != "scopes" {
            return;
        }
        let scopes: Vec<&str> = strings(leaf.value)
            .into_iter()
            .flat_map(|s| s.split(|c: char| c == ',' || c.is_whitespace()))
            .filter(|s| !s.is_empty())
            .collect();
        let broad = scopes
            .iter()
            .filter(|scope| {
                self.policy.broad_scopes.iter().any(|b| b.eq_ignore_ascii_case(scope))
                    || [":*", ".*", "/*"].iter().any(|end| scope.ends_with(end))
            })
            .count();
        let label = &leaf.def.label;
        let message = if broad > 0 {
            format!("{label}: {broad} of {} grant far-reaching access.", scopes.len())
        } else if scopes.len() > self.policy.max_scopes as usize {
            format!("{label}: {} granted, more than {}.", scopes.len(), self.policy.max_scopes)
        } else {
            return;
        };
        self.add(item, Some(&leaf.path), FindingKind::ExcessiveScope, Severity::Medium, message);
    }

    /// Links that lead nowhere.
    fn links(&mut self, record: &Record) {
        let mut reported: Vec<&str> = Vec::new();
        for (path, link) in &record.links {
            if reported.contains(&path.as_str()) {
                continue;
            }
            let target = self.session.items.get(&link.item).filter(|t| !t.deleted);
            let wrong = match target {
                None => "points at a record that is gone",
                Some(target) if target.trashed.is_some() => "points at a record in the trash",
                Some(target) => match &link.field {
                    Some(field)
                        if target.value(field).is_none()
                            && !self.session.defs(target).iter().any(|d| d.id == *field && d.formula.is_some()) =>
                    {
                        "points at a field that is gone"
                    }
                    _ => continue,
                },
            };
            reported.push(path);
            let label = record.def(path).map_or(path.as_str(), |d| d.label.as_str());
            let message = format!("{label} {wrong}.");
            self.add(record.item, Some(path), FindingKind::BrokenRelationship, Severity::Medium, message);
        }
    }

    /// A second factor, a passkey and a way back in.
    fn sign_in(&mut self, record: &Record) {
        use FindingKind as K;
        let item = record.item;
        if missing_mfa(self.session, item) {
            let message = "No second sign-in factor is recorded.".into();
            self.add(item, None, K::MissingMfa, Severity::Medium, message);
        }
        if self.missing_passkey(record) {
            let message = "This site accepts passkeys and none is recorded.".into();
            self.add(item, None, K::MissingPasskey, Severity::Low, message);
        }
        let codes = |d: &&FieldDef| matches!(d.kind.as_str(), "recovery-code-set" | "mnemonic-recovery-phrase");
        let Some(recovery) = record.defs.iter().find(codes) else { return };
        // What would be lost with no way back.
        let at_stake = record.filled(&FACTORS) || record.filled(&["cryptocurrency-private-key"]);
        let kept = record.defs.iter().filter(codes).any(|d| record.has_value(&d.id))
            || record.filled(&["security-question"])
            || active(self.session, "recovery-credentials")
                .any(|other| links(other, &[]).iter().any(|(_, link)| link.item == item.id));
        if at_stake && !kept {
            let message = format!("{} are not recorded.", recovery.label);
            self.add(item, Some(&recovery.id), K::MissingRecovery, Severity::Medium, message);
        }
    }

    fn missing_passkey(&self, record: &Record) -> bool {
        if !record.defs.iter().any(|d| d.kind == "passkey")
            || !record.filled(&PASSWORDS)
            || record.filled(&["passkey"])
            || record.text("sign-in") == Some("Passkey")
        {
            return false;
        }
        let within =
            |host: &str, site: &str| host == site || host.strip_suffix(site).is_some_and(|front| front.ends_with('.'));
        let hosts = record.hosts();
        if !hosts.iter().any(|host| self.policy.passkey_sites.iter().any(|site| within(host, site))) {
            return false;
        }
        // A passkey kept as its own record counts too.
        !active(self.session, "passkey").any(|other| match other.value("relying-party") {
            Some(FieldValue::Stored { value }) => {
                value.as_str().is_some_and(|party| hosts.iter().any(|h| within(h, &party.to_lowercase())))
            }
            _ => false,
        })
    }

    fn rotation(&mut self, record: &Record) {
        let item = record.item;
        let Some((due, every, field)) = rotation(record, self.policy) else { return };
        let late = self.today - due;
        if late > 0 {
            let message = format!("Rotation is {late} days overdue; it is due every {every} days.");
            self.add(item, field, FindingKind::OverdueRotation, Severity::Medium, message);
        }
    }

    fn unused(&mut self, record: &Record, last_used: &BTreeMap<Id, u64>) {
        let item = record.item;
        if last_used.is_empty() || !record.has_secret() {
            return;
        }
        let last = last_used.get(&item.id).copied().unwrap_or(0).max(item.updated.ms);
        let idle = self.now_ms.saturating_sub(last) / DAY_MS;
        if idle > u64::from(self.policy.unused_days) {
            let message = format!("Not used for {idle} days.");
            self.add(item, None, FindingKind::UnusedCredential, Severity::Low, message);
        }
    }

    /// What the record's own checks say, and whether this version understands it.
    fn validity(&mut self, record: &Record) {
        use FindingKind as K;
        let item = record.item;
        let Some(schema) = self.session.schema(&item.schema) else {
            let message = "This version does not know the record's collection, so all of it is concealed.".into();
            self.add(item, None, K::UnsupportedSchema, Severity::Medium, message);
            return;
        };
        for field in &item.fields {
            let def = record.def(&field.id);
            let defined = schema.fields.iter().chain(&item.custom).find(|d| d.id == field.id);
            let message = match (def, defined) {
                (_, None) => format!("The field `{}` is not part of this collection.", field.id),
                (Some(def), _) if def.field_type().id == "unknown" => {
                    format!("{} has a type this version does not know.", def.label)
                }
                (Some(def), _) if def.deprecated => format!("{} is no longer used; move its value.", def.label),
                _ => continue,
            };
            self.add(item, Some(&field.id), K::UnsupportedSchema, Severity::Low, message);
        }
        for problem in self.session.problems(item, self.today) {
            // A missing record is reported as a broken link.
            let gone = |d: &FieldDef| problem.message == format!("{} points at a record that is gone.", d.label);
            if record.def(&problem.field).is_some_and(gone) {
                continue;
            }
            self.add(item, Some(&problem.field), K::InvalidField, Severity::Low, problem.message);
        }
        for def in record.defs {
            if let Some(value @ FieldValue::Derived { .. }) = item.value(&def.id)
                && let Err(e) = value.resolve(self.session.root(), civil(self.today).0 as i32)
            {
                let message = format!("{}: {e}", def.label);
                self.add(item, Some(&def.id), K::InvalidField, Severity::Medium, message);
            }
        }
    }

    /// `passwords` holds those of each record, in the order of `records`.
    fn reused(&mut self, records: &[&Record], passwords: &[Vec<Password>]) {
        let mut all: Vec<(&Item, &Password)> = records
            .iter()
            .zip(passwords)
            .flat_map(|(record, passwords)| passwords.iter().map(|password| (record.item, password)))
            .collect();
        // Stable, so equal passwords stay in record order.
        all.sort_by(|a, b| a.1.text.as_str().cmp(b.1.text.as_str()));
        for same in all.chunk_by(|a, b| a.1.text.as_str() == b.1.text.as_str()) {
            let mut ids: Vec<&Id> = same.iter().map(|(item, _)| &item.id).collect();
            ids.dedup();
            if ids.len() < 2 {
                continue;
            }
            for (item, password) in same {
                let message = format!("{} is also used by {} other record(s).", password.label, ids.len() - 1);
                let kind = FindingKind::ReusedPassword;
                let finding = self.add(item, Some(&password.path), kind, Severity::High, message);
                finding.related = ids.iter().filter(|id| ***id != item.id).map(|id| (*id).clone()).collect();
            }
        }
    }

    /// Records of one collection for the same site and login, or else with the same title and contents.
    fn duplicates(&mut self, records: &[&Record]) {
        let mut all: Vec<(Zeroizing<String>, &Item)> = Vec::new();
        for record in records {
            let item = record.item;
            let login = normalize_login(item.login());
            let key = match record.hosts().first() {
                Some(host) if !login.is_empty() => serde_json::to_string(&(&item.schema, host, login)),
                _ if !item.fields.is_empty() => {
                    let mut values: Vec<_> = item.fields.iter().map(|f| (&f.id, &f.value)).collect();
                    values.sort_by_key(|(id, _)| *id);
                    serde_json::to_string(&(&item.schema, item.title.trim().to_lowercase(), values))
                }
                _ => continue,
            };
            if let Ok(key) = key {
                all.push((Zeroizing::new(key), item));
            }
        }
        all.sort_by(|a, b| (a.0.as_str(), &a.1.id).cmp(&(b.0.as_str(), &b.1.id)));
        for same in all.chunk_by(|a, b| a.0.as_str() == b.0.as_str()).filter(|same| same.len() > 1) {
            for (_, item) in same {
                let message = format!("Looks like the same entry as {} other record(s).", same.len() - 1);
                let finding = self.add(item, None, FindingKind::DuplicateRecord, Severity::Low, message);
                finding.related = same.iter().map(|(_, other)| other.id.clone()).filter(|id| *id != item.id).collect();
            }
        }
    }

    /// Secrets nothing uses any more: the records that referred to them are in the trash, or they are of a
    /// kind that is only of use when referred to and nothing does.
    fn orphaned(&mut self, all: &[Record], assessed: &[&Record]) {
        // Whether any record that is not in the trash refers to it.
        let mut referred: BTreeMap<&Id, bool> = BTreeMap::new();
        for record in all {
            for (_, link) in &record.links {
                *referred.entry(&link.item).or_default() |= record.item.trashed.is_none();
            }
        }
        for record in assessed {
            let item = record.item;
            let orphaned = match referred.get(&item.id) {
                Some(active) => !active,
                None => self.policy.orphan_schemas.contains(&item.schema),
            };
            if orphaned && record.has_secret() {
                let message = "No active record refers to this secret.".into();
                self.add(item, None, FindingKind::OrphanedSecret, Severity::Low, message);
            }
        }
    }
}

/// Whether a record that could have a second sign-in factor has a password and none. Exceptions of a
/// [`Policy`] are not applied.
pub(crate) fn missing_mfa(session: &Session, item: &Item) -> bool {
    // Only collections with a place for a one-time code or a passkey are asked for one.
    let capable = |d: &FieldDef| matches!(d.kind.as_str(), "totp-secret" | "passkey");
    if !session.schema(&item.schema).is_some_and(|s| s.fields.iter().any(capable)) {
        return false;
    }
    let defs = session.defs(item);
    let record = Record::new(item, &defs);
    if !record.filled(&PASSWORDS)
        || record.filled(&FACTORS)
        || matches!(record.text("sign-in"), Some("Passkey" | "SSO" | "OAuth" | "SAML" | "Hardware key"))
    {
        return false;
    }
    // A factor kept in its own record: linked either way, or an authenticator entry for the same account.
    let login = normalize_login(item.login());
    let title = normalize_login(&item.title);
    let site = item.site.as_deref().map(normalize_site).unwrap_or_default();
    let mut factors = active(session, "two-factor-authentication").chain(active(session, "security-key"));
    !factors.any(|other| {
        let text = |field: &str| match other.value(field) {
            Some(FieldValue::Stored { value }) => normalize_login(value.as_str().unwrap_or_default()),
            _ => String::new(),
        };
        let issuer = text("issuer");
        record.links.iter().any(|(_, link)| link.item == other.id)
            || links(other, &[]).iter().any(|(_, link)| link.item == item.id)
            || (!login.is_empty()
                && !issuer.is_empty()
                && text("account") == login
                && (issuer == title || site.split('.').next() == Some(issuer.as_str())))
    })
}

/// The records of one schema that are not in the trash.
fn active<'a>(session: &'a Session, schema: &'a str) -> impl Iterator<Item = &'a Item> {
    session
        .items
        .values()
        .filter(move |i| i.schema == schema && i.kind == ItemKind::Record && !i.deleted && i.trashed.is_none())
}

/// The passwords most often guessed, and words they are built on.
const COMMON: &str = "password passw0rd passcode 123456 12345678 123456789 1234567890 qwerty qwertyuiop \
    abc123 111111 123123 letmein welcome monkey dragon master login admin administrator iloveyou sunshine \
    princess football baseball superman batman trustno1 shadow michael jennifer jordan hunter freedom \
    whatever starwars computer internet secret summer winter spring autumn charlie donald flower cheese \
    chocolate access mustang hello pass test guest root toor changeme default passcloud love";

/// A rough estimate of how many bits a guesser has to search, for a password typed or made. It reads the
/// password as a guesser would: common passwords and dictionary words (also with `@` for `a` and the like),
/// repeats, runs such as `abc` or `qwe`, and years each count as one choice; anything else counts by the
/// character sets used.
pub fn password_bits(password: &str) -> f64 {
    let chars = Zeroizing::new(password.chars().collect::<Vec<char>>());
    let lower = Zeroizing::new(chars.iter().map(|c| c.to_ascii_lowercase()).collect::<String>());
    if COMMON.split_whitespace().any(|c| c == lower.as_str()) {
        return 7.0;
    }
    let class = |range: fn(&char) -> bool, size: u32| if chars.iter().any(range) { size } else { 0 };
    let pool = class(char::is_ascii_lowercase, 26)
        + class(char::is_ascii_uppercase, 26)
        + class(char::is_ascii_digit, 10)
        + class(|c| c.is_ascii() && !c.is_ascii_alphanumeric(), 33)
        + class(|c| !c.is_ascii(), 100);
    let pool = f64::from(pool.max(1)).log2();

    // A short block typed over and over is worth the block and the count.
    let n = chars.len();
    for period in 1..=n / 2 {
        if n.is_multiple_of(period) && (period..n).all(|i| chars[i] == chars[i - period]) {
            let block = Zeroizing::new(chars[..period].iter().collect::<String>());
            return password_bits(&block) + ((n / period) as f64).log2();
        }
    }

    let plain: Zeroizing<Vec<char>> = Zeroizing::new(lower.chars().collect());
    let unleet = Zeroizing::new(
        plain
            .iter()
            .map(|c| match c {
                '@' | '4' => 'a',
                '3' => 'e',
                '1' | '!' => 'i',
                '0' => 'o',
                '$' | '5' => 's',
                '7' => 't',
                c => *c,
            })
            .collect::<Vec<char>>(),
    );
    let mut bits = 0.0;
    let mut at = 0;
    while at < n {
        let run = run_length(&plain[at..]);
        if run >= 3 {
            bits += pool + (run as f64).log2();
            at += run;
        } else if is_year(&plain[at..]) {
            bits += 7.0;
            at += 4;
        } else if let Some((length, word, leet)) = word_at(&plain[at..], &unleet[at..]) {
            bits += word + f64::from(u8::from(leet)) + f64::from(u8::from(chars[at].is_uppercase()));
            at += length;
        } else {
            bits += pool;
            at += 1;
        }
    }
    bits
}

/// How many characters go on repeating, or stepping through the alphabet, the digits or a keyboard row.
fn run_length(chars: &[char]) -> usize {
    const ROWS: [&str; 6] =
        ["abcdefghijklmnopqrstuvwxyz", "01234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm", "!@#$%^&*()"];
    let step = |a: char, b: char, by: i32| {
        if by == 0 {
            return a == b;
        }
        ROWS.iter().any(|row| {
            row.match_indices(a).any(|(i, _)| {
                let next = i as i32 + by;
                next >= 0 && row.as_bytes().get(next as usize).is_some_and(|&c| char::from(c) == b)
            })
        })
    };
    let longest = |by| 1 + chars.windows(2).take_while(|w| step(w[0], w[1], by)).count();
    if chars.is_empty() { 0 } else { longest(0).max(longest(1)).max(longest(-1)) }
}

fn is_year(chars: &[char]) -> bool {
    matches!(chars, ['1', '9', a, b, ..] | ['2', '0', a, b, ..] if a.is_ascii_digit() && b.is_ascii_digit())
}

/// The longest common password or dictionary word starting here: its length, its worth in bits, and whether
/// it was spelled with look-alikes.
fn word_at(plain: &[char], unleet: &[char]) -> Option<(usize, f64, bool)> {
    let listed = WORDS.len() as f64;
    (4..=plain.len().min(14)).rev().find_map(|length| {
        [(plain, false), (unleet, true)].into_iter().find_map(|(chars, leet)| {
            // Digits and signs alone are not a word spelled oddly.
            if leet && !plain[..length].iter().any(char::is_ascii_alphabetic) {
                return None;
            }
            let word = Zeroizing::new(chars[..length].iter().collect::<String>());
            if COMMON.split_whitespace().any(|c| c == word.as_str()) {
                Some((length, 7.0, leet))
            } else {
                WORDS.binary_search(&word.as_str()).is_ok().then(|| (length, listed.log2(), leet))
            }
        })
    })
}

enum Key {
    Rsa(usize),
    Ec(usize),
    Dsa,
    ElGamal(usize),
    /// An OpenPGP key of a version long replaced.
    Obsolete,
}

impl Key {
    fn weakness(&self, policy: &Policy) -> Option<String> {
        let short = |name: &str, bits: usize, min: u32| {
            (bits < min as usize).then(|| format!("{name} key of {bits} bits; at least {min} is expected."))
        };
        match *self {
            Self::Rsa(bits) => short("RSA", bits, policy.min_rsa_bits),
            Self::ElGamal(bits) => short("ElGamal", bits, policy.min_rsa_bits),
            Self::Ec(bits) => short("Elliptic-curve", bits, policy.min_ec_bits),
            Self::Dsa => {
                policy.weak_algorithms.iter().any(|a| a == "dsa").then(|| "DSA keys are no longer safe.".into())
            }
            Self::Obsolete => Some("an OpenPGP key of an obsolete version.".into()),
        }
    }
}

fn bit_length(number: &[u8]) -> usize {
    match number.iter().position(|&b| b != 0) {
        Some(at) => (number.len() - at) * 8 - number[at].leading_zeros() as usize,
        None => 0,
    }
}

const RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const RSA_PSS: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.10");
const EC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
const DSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10040.4.1");

/// The `n`th integer of a DER sequence of integers.
fn integer_bits(der: &[u8], n: usize) -> Option<usize> {
    Vec::<UintRef>::from_der(der).ok()?.get(n).map(|i| bit_length(i.as_bytes()))
}

fn public_key(algorithm: ObjectIdentifier, key: &[u8]) -> Option<Key> {
    match algorithm {
        RSA | RSA_PSS => integer_bits(key, 0).map(Key::Rsa),
        // An uncompressed point is two coordinates after a marker, a compressed one is one.
        EC => {
            let coordinates = if key.first() == Some(&4) { 2 } else { 1 };
            Some(Key::Ec(key.len().checked_sub(1)? / coordinates * 8))
        }
        DSA => Some(Key::Dsa),
        _ => None,
    }
}

/// The size of the key in a PEM or armored block. Encrypted and unknown ones are not assessed.
fn pem_key(label: &str, der: &[u8]) -> Option<Key> {
    let sec1 = |der: &[u8]| Some(Key::Ec(Vec::<AnyRef>::from_der(der).ok()?.get(1)?.value().len() * 8));
    match label {
        "PUBLIC KEY" => {
            let info = SubjectPublicKeyInfoRef::from_der(der).ok()?;
            public_key(info.algorithm.oid, info.subject_public_key.raw_bytes())
        }
        "PRIVATE KEY" => {
            let parts = Vec::<AnyRef>::from_der(der).ok()?;
            let algorithm = parts.get(1)?.decode_as::<AlgorithmIdentifierRef>().ok()?;
            let inner = parts.get(2)?.value();
            match algorithm.oid {
                RSA | RSA_PSS => integer_bits(inner, 1).map(Key::Rsa),
                EC => sec1(inner),
                DSA => Some(Key::Dsa),
                _ => None,
            }
        }
        "RSA PUBLIC KEY" => integer_bits(der, 0).map(Key::Rsa),
        "RSA PRIVATE KEY" => integer_bits(der, 1).map(Key::Rsa),
        "EC PRIVATE KEY" => sec1(der),
        "DSA PRIVATE KEY" => Some(Key::Dsa),
        "OPENSSH PRIVATE KEY" => {
            // The public half is in the clear, also when the key has a passphrase.
            let mut rest = der.strip_prefix(b"openssh-key-v1\0")?;
            for _ in 0..3 {
                ssh_string(&mut rest)?;
            }
            rest = rest.get(4..)?;
            ssh_key(ssh_string(&mut rest)?)
        }
        "PGP PUBLIC KEY BLOCK" | "PGP PRIVATE KEY BLOCK" => pgp_key(der),
        _ => None,
    }
}

/// The blocks between `-----BEGIN x-----` and `-----END`, decoded. Line lengths and headers are free.
fn pem_blocks(text: &str) -> impl Iterator<Item = (&str, Zeroizing<Vec<u8>>)> {
    text.split("-----BEGIN ").skip(1).filter_map(|block| {
        let (label, rest) = block.split_once("-----")?;
        let (body, _) = rest.split_once("-----END ")?;
        let mut base64 = Zeroizing::new(String::with_capacity(body.len()));
        // Not headers, and not the checksum of OpenPGP armor.
        base64.extend(body.lines().map(str::trim).filter(|l| !l.contains(':') && !l.starts_with('=')));
        let mut bytes = Zeroizing::new(Vec::with_capacity(base64.len() / 4 * 3 + 3));
        STANDARD.decode_vec(base64.as_bytes(), &mut bytes).ok()?;
        Some((label, bytes))
    })
}

/// What a certificate says about itself, for showing it.
pub struct CertificateSummary {
    pub subject: String,
    pub issuer: String,
    /// Days since 1970.
    pub from: i64,
    pub until: i64,
}

/// The certificates in a PEM text, in order. Empty if there is none it can read.
pub fn certificate_summaries(text: &str) -> Vec<CertificateSummary> {
    pem_blocks(text)
        .filter(|(kind, _)| *kind == "CERTIFICATE")
        .filter_map(|(_, der)| Certificate::from_der(&der).ok())
        .map(|parsed| {
            let body = parsed.tbs_certificate();
            let day = |time: &x509_cert::time::Time| (time.to_unix_duration().as_secs() / 86_400) as i64;
            let validity = body.validity();
            CertificateSummary {
                subject: body.subject().to_string(),
                issuer: body.issuer().to_string(),
                from: day(&validity.not_before),
                until: day(&validity.not_after),
            }
        })
        .collect()
}

fn ssh_string<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, rest) = input.split_first_chunk::<4>()?;
    let (value, rest) = rest.split_at_checked(u32::from_be_bytes(*length) as usize)?;
    *input = rest;
    Some(value)
}

fn ssh_key(mut blob: &[u8]) -> Option<Key> {
    match ssh_string(&mut blob)? {
        b"ssh-rsa" => {
            ssh_string(&mut blob)?;
            Some(Key::Rsa(bit_length(ssh_string(&mut blob)?)))
        }
        b"ssh-dss" => Some(Key::Dsa),
        _ => None,
    }
}

/// `ssh-rsa AAAA… comment`
fn ssh_public_key(line: &str) -> Option<Key> {
    let mut words = line.split_whitespace();
    words.next().filter(|kind| matches!(*kind, "ssh-rsa" | "ssh-dss"))?;
    ssh_key(&STANDARD.decode(words.next()?).ok()?)
}

/// The first packet of an OpenPGP key (RFC 9580 sections 4.2 and 5.5).
fn pgp_key(data: &[u8]) -> Option<Key> {
    let head = *data.first()?;
    let (tag, header) = match head & 0xc0 {
        0xc0 => {
            let header = match data.get(1)? {
                0..=191 => 2,
                192..=223 => 3,
                255 => 6,
                _ => return None,
            };
            (head & 0x3f, header)
        }
        0x80 => ((head >> 2) & 0x0f, [2, 3, 5, 1][usize::from(head & 3)]),
        _ => return None,
    };
    if !matches!(tag, 5 | 6) {
        return None;
    }
    let body = data.get(header..)?;
    let material = match body.first()? {
        2 | 3 => return Some(Key::Obsolete),
        4 => 6,
        // Later versions give the length of the key material first.
        _ => 10,
    };
    let bits = || Some(usize::from(u16::from_be_bytes([*body.get(material)?, *body.get(material + 1)?])));
    match body.get(5)? {
        1..=3 => bits().map(Key::Rsa),
        16 => bits().map(Key::ElGamal),
        17 => Some(Key::Dsa),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Keys, Memory, ProfileFile, Schema, SecurityMode, SiteConfig};

    /// 2027-01-15T08:00:00Z.
    const NOW: u64 = 1_800_000_000_000;
    const STRONG: &str = "kV9#qLm2!xT7pR4z";
    const OTHER: &str = "Zr8&nWc5@hY3sD6f";

    /// EC P-256, valid from 2026-01-01 to 2028-01-01.
    const CERTIFICATE: &str = "-----BEGIN CERTIFICATE-----
MIIBgzCCASmgAwIBAgIUA8h9bGxbvZ026WS7pWmY0WgObQAwCgYIKoZIzj0EAwIw
FzEVMBMGA1UEAwwMZXhhbXBsZS50ZXN0MB4XDTI2MDEwMTAwMDAwMFoXDTI4MDEw
MTAwMDAwMFowFzEVMBMGA1UEAwwMZXhhbXBsZS50ZXN0MFkwEwYHKoZIzj0CAQYI
KoZIzj0DAQcDQgAEcZ3qBxxyaBN6e9DF/WFhALlpc7TmrNQjhX8oGs9W4UFoDV28
jv0BGuNRnAQDEWnT4AFYPx/VKfPCzH3Rq4LYPaNTMFEwHQYDVR0OBBYEFDRaUo8G
3pjkrFrbGPcNMXRODDySMB8GA1UdIwQYMBaAFDRaUo8G3pjkrFrbGPcNMXRODDyS
MA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIget+KXBAzv72KA6zW
8/EXONc8OvQbau3Z9AGzBmHkvAcCIQCa+Oass/qzFbzGiGd3l/jnPsUEhqeKFmPJ
l8si1Jw5wg==
-----END CERTIFICATE-----";

    /// Throwaway keys of 1024 bits.
    const RSA_PUBLIC: &str = "-----BEGIN PUBLIC KEY-----
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCsBFNlOaf2kr2yhss57q0mJAe4
EkHp6Qk6BGb/gOIRR3RNxK6p+axVdQl9ZXG2zlmGvRNbJf/6bxFuZIrnK2GBppLN
vx/UwM0QyVkoX/P5geWdcnehCEJBewmHmLTWLCzH7sUMeyEctazqhtkJcq1QKFfB
G4LOdq6RKwCvU7kcpQIDAQAB
-----END PUBLIC KEY-----";
    const SSH_RSA: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAgQCltZ/k8HjeBV8R2vvxd8p0gMaLt21HWb2OmcP1uOZ/54Ta/bgLVx0hf/cQIm8TlifFmOxztAUUexW9rJl66MAdO/tfDlEtgThLeZZCKyDX07fke9apif/fsXqbSOldZAMG8xs5gyblfULBbseIbTqD9PJgO5pymnotxliI/IxgCw== weak";
    const SSH_ED25519: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOazGkhVGUS2eXUnsCrptTtM/LXnvXkPY2u+YD2YusKD ok";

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

    fn link(to: &Id) -> FieldValue {
        FieldValue::Reference { to: vec![Link { item: to.clone(), field: None }] }
    }

    fn put(session: &mut Session, item: Item) -> Id {
        let id = item.id.clone();
        session.put(item, NOW).unwrap();
        id
    }

    fn report(session: &Session) -> Report {
        session.health(&Policy::default(), &BTreeMap::new(), NOW)
    }

    /// The fields one record has findings of a kind on.
    fn of(report: &Report, kind: FindingKind, id: &Id) -> Vec<Option<String>> {
        report.findings.iter().filter(|f| f.kind == kind && f.record == *id).map(|f| f.field.clone()).collect()
    }

    fn on(field: &str) -> Vec<Option<String>> {
        vec![Some(field.into())]
    }

    fn whole() -> Vec<Option<String>> {
        vec![None]
    }

    fn login(session: &mut Session, title: &str, url: &str, password: &str) -> Id {
        let item = record(
            "login",
            title,
            &[("username", "me".into()), ("password", password.into()), ("websites", serde_json::json!([url]))],
        );
        put(session, item)
    }

    #[test]
    fn strength_reads_a_password_as_a_guesser_would() {
        for weak in
            ["password", "Password1!", "P@ssw0rd2024", "qwerty123456", "aaaaaaaaaaaaaaaa", "abcabcabcabc", "x7#q"]
        {
            assert!(password_bits(weak) < 50.0, "{weak}: {}", password_bits(weak));
        }
        for strong in [STRONG, OTHER, "correct horse battery staple", "vQ3x-9mLp-Zt7w-K2rd"] {
            assert!(password_bits(strong) >= 50.0, "{strong}: {}", password_bits(strong));
        }
    }

    #[test]
    fn weak_and_reused_passwords_including_derived_ones() {
        let mut session = session();
        let weak = login(&mut session, "a", "https://a.test", "letmein");
        let first = login(&mut session, "b", "https://b.test", STRONG);
        let recipe = session.recipe(SiteConfig::new("c.test", "me"));
        let made = recipe.resolve(session.root(), 2027).unwrap();
        let derived = put(&mut session, Item::derived(recipe));
        let typed = login(&mut session, "d", "https://d.test", &made);
        let second = login(&mut session, "e", "https://e.test", STRONG);

        let report = report(&session);
        assert_eq!(of(&report, FindingKind::WeakPassword, &weak), on("password"));
        assert!(of(&report, FindingKind::WeakPassword, &derived).is_empty());
        for id in [&first, &second, &derived, &typed] {
            assert_eq!(of(&report, FindingKind::ReusedPassword, id), on("password"), "{id}");
        }
        assert!(of(&report, FindingKind::ReusedPassword, &weak).is_empty());
        let reused = report.findings.iter().find(|f| f.kind == FindingKind::ReusedPassword && f.record == first);
        assert_eq!(reused.unwrap().related, [second]);
        // No message repeats a password.
        for finding in &report.findings {
            assert!(![STRONG, "letmein", made.as_str()].iter().any(|s| finding.message.contains(s)));
        }
    }

    #[test]
    fn old_passwords_count_from_their_last_change() {
        let mut session = session();
        let id = login(&mut session, "a", "https://a.test", STRONG);
        // Editing something else later does not make the password newer.
        let mut item = session.get(&id).unwrap().clone();
        item.title = "renamed".into();
        session.put(item, NOW + 300 * DAY_MS).unwrap();
        let at = |days: u64| session.health(&Policy::default(), &BTreeMap::new(), NOW + days * DAY_MS);
        assert!(of(&at(360), FindingKind::OldPassword, &id).is_empty());
        assert_eq!(of(&at(400), FindingKind::OldPassword, &id), on("password"));
        let never = Policy { password_max_age_days: None, ..Policy::default() };
        let report = session.health(&never, &BTreeMap::new(), NOW + 400 * DAY_MS);
        assert!(of(&report, FindingKind::OldPassword, &id).is_empty());
    }

    #[test]
    fn missing_second_factor_passkey_and_recovery() {
        let mut session = session();
        let bare = login(&mut session, "GitHub", "https://github.com/login", STRONG);
        let protected = record(
            "login",
            "p",
            &[("password", OTHER.into()), ("totp", "JBSWY3DPEHPK3PXP".into()), ("websites", serde_json::json!([]))],
        );
        let protected = put(&mut session, protected);

        let first = report(&session);
        assert_eq!(of(&first, FindingKind::MissingMfa, &bare), whole());
        assert_eq!(of(&first, FindingKind::MissingPasskey, &bare), whole());
        assert!(of(&first, FindingKind::MissingRecovery, &bare).is_empty());
        assert!(of(&first, FindingKind::MissingMfa, &protected).is_empty());
        assert!(of(&first, FindingKind::MissingPasskey, &protected).is_empty());
        assert_eq!(of(&first, FindingKind::MissingRecovery, &protected), on("recovery-codes"));
        assert!(missing_mfa(&session, session.get(&bare).unwrap()));

        // A factor, a passkey and recovery codes kept in records of their own count.
        put(
            &mut session,
            record("two-factor-authentication", "t", &[("issuer", "github".into()), ("account", "me".into())]),
        );
        put(&mut session, record("passkey", "k", &[("relying-party", "github.com".into())]));
        let mut recovery = record("recovery-credentials", "r", &[]);
        recovery.set_value("account-record", Some(link(&protected)));
        put(&mut session, recovery);
        let second = report(&session);
        assert!(of(&second, FindingKind::MissingMfa, &bare).is_empty());
        assert!(of(&second, FindingKind::MissingPasskey, &bare).is_empty());
        assert!(of(&second, FindingKind::MissingRecovery, &protected).is_empty());
    }

    #[test]
    fn expiry_and_rotation() {
        let mut session = session();
        let gone = put(&mut session, record("api-credential", "a", &[("expiration", "2027-01-14".into())]));
        let soon = put(&mut session, record("api-credential", "b", &[("expiration", "2027-02-01".into())]));
        let card = put(&mut session, record("credit-card", "c", &[("expiration", "2027-01".into())]));
        let later = put(&mut session, record("api-credential", "d", &[("expiration", "2028-01-01".into())]));
        let due = record(
            "encryption-key",
            "e",
            &[("key", "k".into()), ("rotation-interval", (30 * 86_400).into()), ("created", "2026-01-01".into())],
        );
        let due = put(&mut session, due);
        let by_policy = put(&mut session, record("api-credential", "f", &[("key", "token".into())]));

        let policy = Policy { rotation_days: [("api-credential".into(), 90)].into(), ..Policy::default() };
        let report = session.health(&policy, &BTreeMap::new(), NOW);
        assert_eq!(of(&report, FindingKind::ExpiredCredential, &gone), on("expiration"));
        assert_eq!(of(&report, FindingKind::ExpiringCredential, &soon), on("expiration"));
        assert_eq!(of(&report, FindingKind::ExpiringCredential, &card), on("expiration"));
        assert!(of(&report, FindingKind::ExpiringCredential, &later).is_empty());
        assert_eq!(of(&report, FindingKind::OverdueRotation, &due), on("key"));
        assert!(of(&report, FindingKind::OverdueRotation, &by_policy).is_empty());
        let report = session.health(&policy, &BTreeMap::new(), NOW + 100 * DAY_MS);
        assert_eq!(of(&report, FindingKind::OverdueRotation, &by_policy), on("key"));
    }

    #[test]
    fn certificates_and_keys() {
        let mut session = session();
        let certificate = put(&mut session, record("ssl-tls-certificate", "c", &[("certificate", CERTIFICATE.into())]));
        let broken = put(&mut session, record("ssl-tls-certificate", "b", &[("certificate", "not a cert".into())]));
        let ssh = put(&mut session, record("ssh-key", "weak", &[("public-key", SSH_RSA.into())]));
        let fine = put(&mut session, record("ssh-key", "fine", &[("public-key", SSH_ED25519.into())]));
        let pem = put(&mut session, record("ssl-tls-certificate", "k", &[("private-key", RSA_PUBLIC.into())]));
        // Split so that secret scanners leave this throwaway key alone.
        let private = concat!(
            "-----BEGIN ",
            "PRIVATE KEY-----\n",
            "MIICeAIBADANBgkqhkiG9w0BAQEFAASCAmIwggJeAgEAAoGBAKwEU2U5p/aSvbKG\n",
            "yznurSYkB7gSQenpCToEZv+A4hFHdE3Erqn5rFV1CX1lcbbOWYa9E1sl//pvEW5k\n",
            "iucrYYGmks2/H9TAzRDJWShf8/mB5Z1yd6EIQkF7CYeYtNYsLMfuxQx7IRy1rOqG\n",
            "2QlyrVAoV8Ebgs52rpErAK9TuRylAgMBAAECgYEApE4xdkPfOrepeIgmQDzJqN/L\n",
            "e7f8u7e6927TDwSFaynMXqgaigMQ6EO1f9BREOMDQp8BiRO/8O78QGzK/MpEBCg4\n",
            "Q06Xpy+sR8R3+kELJkA6h4M8yLuDu45Ll/dYkKvWb4moZEbcEnOMGrfZAphSCa4v\n",
            "2kmQI+Ki3lAcf7eObuECQQDhTAKujU/gfwo6K+27wmWZEcsyJb75rIUKR+WlP5Iy\n",
            "/epkVBVperKI8qxTu1KNGlx2a6OUYrHUZbUeJ76FXLRtAkEAw3WFpD/OJqJtbqdc\n",
            "FNFEsJbW4rjEcYqQMAfo9ScuG/CBvzqnBhEtuqLAbTaC8S+JIA8k7Zx34mSZWJgl\n",
            "nz62GQJBAKC63JLxB9Jub7puio1QM7FPa3qcSTHQbZ2XC3On9cJhOe5Xumrk+SgQ\n",
            "kPavhkZaTyrAwhPjkWCpKtyXmCmGqMUCQDmB0EodA7hWPcA6uVren0kdeCfImPOX\n",
            "Awk+qonGd0h9II904ENmtn+c9uSrDyeLBttJ2WGXkaYoVv279gW+W7ECQQCbgE9R\n",
            "5h34mzlmN7eOse6hHAiM+UB+u/zfXolUG5lFXnVEIivoJoqqnqKgEcFx1WGfA4GE\n",
            "sGfK6ERZkQOvgJZk\n-----END PRIVATE KEY-----",
        );
        let private = put(&mut session, record("ssh-key", "p", &[("private-key", private.into())]));
        let named = put(&mut session, record("encryption-key", "n", &[("algorithm", "3-DES".into())]));

        let first = report(&session);
        assert!(first.findings.iter().all(|f| f.record != certificate), "{:?}", first.findings);
        assert_eq!(of(&first, FindingKind::InvalidField, &broken), on("certificate"));
        assert_eq!(of(&first, FindingKind::WeakKey, &ssh), on("public-key"));
        assert!(of(&first, FindingKind::WeakKey, &fine).is_empty());
        assert_eq!(of(&first, FindingKind::WeakKey, &pem), on("private-key"));
        assert_eq!(of(&first, FindingKind::WeakKey, &private), on("private-key"));
        assert_eq!(of(&first, FindingKind::WeakKey, &named), on("algorithm"));

        let at = |date: &str| {
            let now = parse_date(date).unwrap() as u64 * DAY_MS;
            session.health(&Policy::default(), &BTreeMap::new(), now)
        };
        assert_eq!(of(&at("2027-12-15"), FindingKind::ExpiringCertificate, &certificate), on("certificate"));
        assert_eq!(of(&at("2028-02-01"), FindingKind::CertificateNotValid, &certificate), on("certificate"));
        assert_eq!(of(&at("2025-12-01"), FindingKind::CertificateNotValid, &certificate), on("certificate"));
    }

    #[test]
    fn insecure_addresses_and_broad_scopes() {
        let mut session = session();
        let plain = login(&mut session, "a", "http://a.test/x", STRONG);
        let local = login(&mut session, "b", "http://localhost:8080", OTHER);
        let broad = put(&mut session, record("access-token", "t", &[("scopes", serde_json::json!(["read", "admin"]))]));
        let narrow = put(&mut session, record("access-token", "u", &[("scopes", serde_json::json!(["read:user"]))]));
        let many: Vec<String> = (0..21).map(|i| format!("read:{i}")).collect();
        let many = put(&mut session, record("access-token", "v", &[("scopes", many.into())]));

        let report = report(&session);
        assert_eq!(of(&report, FindingKind::InsecureUrl, &plain), on("websites"));
        assert!(of(&report, FindingKind::InsecureUrl, &local).is_empty());
        assert_eq!(of(&report, FindingKind::ExcessiveScope, &broad), on("scopes"));
        assert!(of(&report, FindingKind::ExcessiveScope, &narrow).is_empty());
        assert_eq!(of(&report, FindingKind::ExcessiveScope, &many), on("scopes"));
    }

    #[test]
    fn duplicates_and_unused() {
        let mut session = session();
        let one = login(&mut session, "Mail", "https://mail.test", STRONG);
        let two = login(&mut session, "Mail again", "https://www.mail.test/inbox", OTHER);
        let note = |s: &mut Session| put(s, record("secure-note", "Note", &[("content", "same".into())]));
        let (three, four) = (note(&mut session), note(&mut session));

        let first = report(&session);
        for id in [&one, &two, &three, &four] {
            assert_eq!(of(&first, FindingKind::DuplicateRecord, id), whole(), "{id}");
        }
        // Without usage history nothing is called unused.
        let later = NOW + 400 * DAY_MS;
        let none = session.health(&Policy::default(), &BTreeMap::new(), later);
        assert!(none.findings.iter().all(|f| f.kind != FindingKind::UnusedCredential));
        let used = [(one.clone(), later - DAY_MS)].into();
        let some = session.health(&Policy::default(), &used, later);
        assert!(of(&some, FindingKind::UnusedCredential, &one).is_empty());
        assert_eq!(of(&some, FindingKind::UnusedCredential, &two), whole());
        // A note holds no credential.
        assert!(of(&some, FindingKind::UnusedCredential, &three).is_empty());
    }

    #[test]
    fn orphans_and_broken_links() {
        let mut session = session();
        let lonely = put(&mut session, record("ssh-key", "a", &[("private-key", "x".into())]));
        let used = put(&mut session, record("ssh-key", "b", &[("private-key", "y".into())]));
        let shared = put(&mut session, record("password", "c", &[("password", STRONG.into())]));
        let mut connection = record("ssh-connection", "s", &[("host", "h.test".into())]);
        connection.set_value("key", Some(link(&used)));
        put(&mut session, connection);
        let mut database = record("database", "d", &[]);
        database.set_value("credential", Some(link(&shared)));
        let database = put(&mut session, database);

        let first = report(&session);
        assert_eq!(of(&first, FindingKind::OrphanedSecret, &lonely), whole());
        assert!(of(&first, FindingKind::OrphanedSecret, &used).is_empty());
        assert!(of(&first, FindingKind::OrphanedSecret, &shared).is_empty());

        session.trash(&database, NOW).unwrap();
        assert_eq!(of(&report(&session), FindingKind::OrphanedSecret, &shared), whole());

        session.untrash(&database, NOW).unwrap();
        session.remove(&shared, NOW).unwrap();
        let after = report(&session);
        assert_eq!(of(&after, FindingKind::BrokenRelationship, &database), on("credential"));
        assert!(of(&after, FindingKind::InvalidField, &database).is_empty());
    }

    #[test]
    fn invalid_fields_and_unsupported_schemas() {
        let mut session = session();
        let invalid = put(&mut session, record("server", "s", &[("hostname", "not a host!".into())]));
        let unknown = put(&mut session, record("from-the-future", "f", &[("secret", "x".into())]));
        let extra = put(&mut session, record("password", "p", &[("password", STRONG.into()), ("gone", "1".into())]));
        let mut old = Schema { id: "mine".into(), version: 2, name: "Mine".into(), ..Schema::default() };
        old.fields = vec![FieldDef { deprecated: true, ..FieldDef::new("old", "Old", "short-text") }];
        let mut definition = Item::of_kind(ItemKind::Schema, "Mine");
        definition.definition = Some(Box::new(old));
        put(&mut session, definition);
        let deprecated = put(&mut session, record("mine", "m", &[("old", "v".into())]));

        let report = report(&session);
        assert_eq!(of(&report, FindingKind::InvalidField, &invalid), on("hostname"));
        assert_eq!(of(&report, FindingKind::UnsupportedSchema, &unknown), whole());
        assert_eq!(of(&report, FindingKind::UnsupportedSchema, &extra), on("gone"));
        assert_eq!(of(&report, FindingKind::UnsupportedSchema, &deprecated), on("old"));
    }

    #[test]
    fn exceptions_and_the_score() {
        let mut session = session();
        assert_eq!((report(&session).score, report(&session).records), (100, 0));
        let good = put(&mut session, record("password", "good", &[("password", STRONG.into())]));
        assert_eq!(report(&session).score, 100);
        let bad = put(&mut session, record("password", "bad", &[("password", "letmein".into())]));
        let first = report(&session);
        // One critical finding on one of two records.
        assert_eq!((first.score, first.records), (50, 2));

        let exception = |record: &Id, field: Option<&str>| Exception {
            record: record.clone(),
            field: field.map(String::from),
            kind: FindingKind::WeakPassword,
        };
        let policy = |e| Policy { exceptions: vec![e], ..Policy::default() };
        let other = session.health(&policy(exception(&good, None)), &BTreeMap::new(), NOW);
        assert_eq!(other.score, 50);
        let approved = session.health(&policy(exception(&bad, Some("password"))), &BTreeMap::new(), NOW);
        assert_eq!((approved.score, approved.findings.len(), approved.excepted.len()), (100, 0, 1));

        // Trashed records are not assessed.
        session.trash(&bad, NOW).unwrap();
        assert_eq!((report(&session).score, report(&session).records), (100, 1));
    }

    #[test]
    fn a_policy_keeps_its_defaults_when_read() {
        let policy: Policy = serde_json::from_str(r#"{"minPasswordBits":80}"#).unwrap();
        assert_eq!(policy, Policy { min_password_bits: 80, ..Policy::default() });
    }
}
