//! Field-selective sharing (data architecture 13): a separate encrypted file that holds only the chosen
//! fields of the chosen records. It is a projection, not a record with parts hidden: nothing that was not
//! chosen is ever put in. `docs/cryptography.md` specifies the file.
//!
//! An expiry is advisory. It is checked here, and anyone who has the passphrase can use other software.

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{
    Argon2Settings, Attachment, Data, Field, FieldDef, FieldValue, Id, Item, Memory, Options, Sensitivity, Session,
    builtin, encode::Fields, field_type, keys::derive_kek, kmac::kmac256,
};

const FORMAT: &str = "passcloud-share";
const VERSION: u32 = 1;
const KEY: &str = "passcloud.kmac.v1.share";
const PAD: usize = 512;
/// A share holds no files, so a bigger one is not one.
const LARGEST: usize = 16 * 1024 * 1024;

/// The shortest passphrase someone may choose for a share.
pub const MIN_SHARE_PASSPHRASE: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareError {
    NotAShare,
    Unsupported,
    /// The passphrase is wrong, or the file was changed: encryption cannot tell which.
    Passphrase,
    /// Past the time in milliseconds it was made to last until.
    Expired(u64),
    ShortPassphrase,
    Nothing,
    /// A chosen field cannot be shared, by its label.
    Field(String),
}

impl std::fmt::Display for ShareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAShare => write!(f, "That is not a Passcloud share."),
            Self::Unsupported => write!(f, "That share was made by a newer version of Passcloud."),
            Self::Passphrase => write!(f, "Wrong passphrase, or the file was changed."),
            Self::Expired(_) => write!(f, "That share has expired."),
            Self::ShortPassphrase => write!(f, "Use a passphrase of at least {MIN_SHARE_PASSPHRASE} characters."),
            Self::Nothing => write!(f, "Choose at least one field to share."),
            Self::Field(label) => write!(f, "{label} can't be shared."),
        }
    }
}

impl std::error::Error for ShareError {}

/// What to share of one record.
pub struct Chosen {
    pub record: Id,
    /// What the record is called in the share. A title can be made from fields that are not shared.
    pub title: String,
    /// Field IDs.
    pub fields: Vec<String>,
}

/// One field of a share: what it is called and how it is concealed, and its value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedField {
    pub def: FieldDef,
    pub value: Data,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedRecord {
    pub title: String,
    /// The template the fields came from.
    pub schema: String,
    pub fields: Vec<SharedField>,
}

/// What a share holds: this and nothing else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<u64>,
    pub records: Vec<SharedRecord>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format: String,
    version: u32,
    kdf: Argon2Settings,
    iv: String,
    ct: String,
}

/// Whether a text claims to be a share, whatever its version.
pub fn is_share(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Kind {
        format: Value,
    }
    text.len() <= LARGEST && serde_json::from_str::<Kind>(text).is_ok_and(|kind| kind.format == FORMAT)
}

fn key(passphrase: &str, kdf: &Argon2Settings) -> Result<Zeroizing<[u8; 32]>, ShareError> {
    let derived = derive_kek(passphrase, None, kdf).map_err(|_| ShareError::Passphrase)?;
    Ok(kmac256(&*derived, &[], KEY))
}

fn context(kdf: &Argon2Settings) -> Vec<u8> {
    kdf.encode(Fields::new("passcloud.share").u32(VERSION)).finish()
}

/// Encrypts a share under a passphrase.
fn seal(share: &Share, passphrase: &str) -> Result<String, ShareError> {
    let json = Zeroizing::new(serde_json::to_vec(share).expect("valid JSON"));
    // Rounded up, as items are, so a file's size says little.
    let mut plain = Zeroizing::new(Vec::with_capacity((4 + json.len()).next_multiple_of(PAD)));
    plain.extend_from_slice(&u32::try_from(json.len()).map_err(|_| ShareError::Nothing)?.to_be_bytes());
    plain.extend_from_slice(&json);
    let padded = plain.len().next_multiple_of(PAD);
    plain.resize(padded, 0);
    let kdf = Argon2Settings::new(Memory::Mib64);
    let mut iv = [0; 12];
    getrandom::fill(&mut iv).expect("the system has random numbers");
    let ct = Aes256Gcm::new((&*key(passphrase, &kdf)?).into())
        .encrypt(&iv.into(), Payload { msg: &plain, aad: &context(&kdf) })
        .expect("the text is short enough");
    let envelope = Envelope {
        format: FORMAT.into(),
        version: VERSION,
        kdf,
        iv: BASE64_STANDARD.encode(iv),
        ct: BASE64_STANDARD.encode(ct),
    };
    Ok(crate::session::json(&envelope))
}

/// Opens a share at the time `now_ms`, refusing one past its expiry.
pub fn open_share(text: &str, passphrase: &str, now_ms: u64) -> Result<Share, ShareError> {
    if !is_share(text) {
        return Err(ShareError::NotAShare);
    }
    let value: Value = serde_json::from_str(text).map_err(|_| ShareError::NotAShare)?;
    if value["version"] != VERSION {
        return Err(ShareError::Unsupported);
    }
    let envelope: Envelope = serde_json::from_value(value).map_err(|_| ShareError::NotAShare)?;
    // Refused before any memory is set aside for Argon2id.
    envelope.kdf.memory().map_err(|_| ShareError::Unsupported)?;
    let iv: [u8; 12] =
        BASE64_STANDARD.decode(&envelope.iv).ok().and_then(|iv| iv.try_into().ok()).ok_or(ShareError::Passphrase)?;
    let ct = BASE64_STANDARD.decode(&envelope.ct).map_err(|_| ShareError::Passphrase)?;
    let plain = Aes256Gcm::new((&*key(passphrase, &envelope.kdf)?).into())
        .decrypt(&iv.into(), Payload { msg: &ct, aad: &context(&envelope.kdf) })
        .map(Zeroizing::new)
        .map_err(|_| ShareError::Passphrase)?;
    let (length, rest) = plain.split_first_chunk().ok_or(ShareError::NotAShare)?;
    let json = rest.get(..u32::from_be_bytes(*length) as usize).ok_or(ShareError::NotAShare)?;
    let share: Share = serde_json::from_slice(json).map_err(|_| ShareError::NotAShare)?;
    match share.expires {
        Some(until) if until <= now_ms => Err(ShareError::Expired(until)),
        _ => Ok(share),
    }
}

/// Only what is needed to read a value and keep it concealed: no help, rules, formula, choices or links.
fn project(def: &FieldDef, kind: Option<&str>, sensitivity: Sensitivity) -> FieldDef {
    let mut out = FieldDef::new(&def.id, &def.label, kind.unwrap_or(&def.kind));
    if kind.is_none() {
        (out.storage, out.interface, out.display, out.repeated) =
            (def.storage, def.interface, def.display, def.repeated);
        out.options = Options { choices: Vec::new(), ..def.options.clone() };
        out.fields = def.fields.iter().map(|part| project(part, None, part.sensitivity())).collect();
    }
    out.sensitivity = (sensitivity > field_type(&out.kind).sensitivity).then_some(sensitivity);
    out
}

impl Session {
    /// The fields of a record a share can take, as the share would describe them. Files, fields a collection
    /// keeps from export, and keys that are only ever used are left out.
    pub fn shareable(&self, item: &Item) -> Vec<FieldDef> {
        self.defs(item).iter().filter_map(|def| self.shared_def(item, def)).collect()
    }

    fn shared_def(&self, item: &Item, def: &FieldDef) -> Option<FieldDef> {
        let open = |def: &FieldDef| def.exportable != Some(false) && def.sensitivity() < Sensitivity::OperationOnly;
        if def.hidden || !open(def) {
            return None;
        }
        let mut sensitivity = def.sensitivity();
        match item.value(&def.id) {
            None => return def.formula.is_some().then(|| project(def, Some("short-text"), sensitivity)),
            Some(FieldValue::Stored { value }) => {
                if value.is_blank() || !Attachment::all_in(value.reveal()).is_empty() {
                    return None;
                }
            }
            Some(FieldValue::Derived { .. }) => {}
            // A link goes as text: the name of what it points at, or the one value it borrows, concealed as
            // that value is.
            Some(FieldValue::Reference { to }) => {
                for link in to {
                    let other = self.get(&link.item)?;
                    if let Some(field) = &link.field {
                        let target = self.defs(other).into_iter().find(|d| d.id == *field)?;
                        if !open(&target) {
                            return None;
                        }
                        sensitivity = sensitivity.max(target.sensitivity());
                    }
                }
                let kind = if sensitivity.is_secret() { "password" } else { "short-text" };
                return (!to.is_empty()).then(|| project(def, Some(kind), sensitivity));
            }
        }
        Some(project(def, None, sensitivity))
    }

    fn shared_value(&self, item: &Item, def: &FieldDef, this_year: i32, today: i64) -> Option<Value> {
        if let Some(formula) = &def.formula {
            return self.compute(item, formula, today).ok().filter(|v| !v.is_null());
        }
        match item.value(&def.id)? {
            FieldValue::Stored { value } => Some(value.reveal().clone()),
            made @ FieldValue::Derived { .. } => {
                made.resolve(self.root(), this_year).ok().map(|text| Value::String(text.to_string()))
            }
            FieldValue::Reference { to } => {
                let mut all = to
                    .iter()
                    .map(|link| {
                        let other = self.get(&link.item)?;
                        match &link.field {
                            Some(field) => {
                                let text = self.value_of(other, field, this_year, today)?.ok()?;
                                Some(Value::String(text))
                            }
                            None => Some(Value::String(other.title.clone())),
                        }
                    })
                    .collect::<Option<Vec<_>>>()?;
                if all.len() == 1 { all.pop() } else { Some(Value::Array(all)) }
            }
        }
    }

    /// A share of the chosen fields, encrypted with `passphrase`. `expires` is in milliseconds.
    pub fn share(
        &self,
        chosen: &[Chosen],
        passphrase: &str,
        expires: Option<u64>,
        now_ms: u64,
        this_year: i32,
        today: i64,
    ) -> Result<String, ShareError> {
        if passphrase.chars().count() < MIN_SHARE_PASSPHRASE {
            return Err(ShareError::ShortPassphrase);
        }
        let mut records = Vec::new();
        for choice in chosen.iter().filter(|c| !c.fields.is_empty()) {
            let item = self.get(&choice.record).ok_or(ShareError::Nothing)?;
            let defs = self.defs(item);
            let mut fields = Vec::new();
            for def in defs.iter().filter(|d| choice.fields.contains(&d.id)) {
                let wrong = || ShareError::Field(def.label.clone());
                let shared = self.shared_def(item, def).ok_or_else(wrong)?;
                let value = self.shared_value(item, def, this_year, today).ok_or_else(wrong)?;
                fields.push(SharedField { def: shared, value: Data::new(value) });
            }
            if fields.len() != choice.fields.len() {
                return Err(ShareError::Nothing);
            }
            let title = choice.title.trim();
            let title = if title.is_empty() { "Shared record" } else { title };
            records.push(SharedRecord { title: title.into(), schema: item.schema.clone(), fields });
        }
        if records.is_empty() {
            return Err(ShareError::Nothing);
        }
        seal(&Share { created: now_ms, expires, records }, passphrase)
    }
}

impl SharedRecord {
    /// A new record with the shared fields, to save into a vault. Fields go where the built-in template of
    /// the same name has them; any other comes along as a field of the record itself.
    pub fn to_item(&self) -> Item {
        let schema = builtin(&self.schema).or_else(|| builtin("custom"));
        let mut item = Item::record(schema.map_or("custom", |s| s.id.as_str()), self.title.clone());
        for SharedField { def, value } in &self.fields {
            let known = schema.and_then(|s| s.field(&def.id));
            let fits = known.is_some_and(|k| k.kind == def.kind && k.sensitivity() >= def.sensitivity());
            let mut def = def.clone();
            if !fits {
                if known.is_some() || item.custom.iter().any(|c| c.id == def.id) {
                    def.id = format!("shared-{}", def.id);
                }
                item.custom.push(def.clone());
            }
            item.fields.push(Field::new(def.id, FieldValue::Stored { value: value.clone() }));
        }
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Keys, ProfileFile, SecurityMode, SiteConfig};

    const PASSPHRASE: &str = "correct-horse-battery-staple";
    const NOW: u64 = 1_800_000_000_000;

    fn session() -> Session {
        let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
        let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
        Session::create_with(keys, &setup).unwrap()
    }

    fn login(session: &mut Session) -> Item {
        let mut item = Item::derived(session.recipe(SiteConfig::new("example.com", "spencer-login")));
        item.title = "Secret title".into();
        item.tags = vec!["private-tag".into()];
        item.set_value("websites", Some(FieldValue::stored(serde_json::json!(["https://hidden.example"]))));
        item.set_value("notes", Some(FieldValue::stored("old notes")));
        session.put(item.clone(), NOW).unwrap();
        item.set_value("notes", Some(FieldValue::stored("new notes")));
        session.put(item.clone(), NOW + 1).unwrap();
        session.get(&item.id).unwrap().clone()
    }

    fn share(session: &Session, item: &Item, fields: &[&str], expires: Option<u64>) -> String {
        let fields = fields.iter().map(|f| (*f).to_owned()).collect();
        let chosen = [Chosen { record: item.id.clone(), title: "Example".into(), fields }];
        session.share(&chosen, PASSPHRASE, expires, NOW, 2027, 0).unwrap()
    }

    #[test]
    fn a_share_holds_the_chosen_fields_and_nothing_else() {
        let mut session = session();
        let item = login(&mut session);
        let password = item.password().unwrap().resolve(session.root(), 2027).unwrap();
        let text = share(&session, &item, &["password"], None);
        for absent in ["Example", "spencer", "password", password.as_str()] {
            assert!(!text.contains(absent), "{absent} is in the clear");
        }
        let opened = open_share(&text, PASSPHRASE, NOW).unwrap();
        // The whole content, so that anything added shows up here.
        let expected = serde_json::json!({
            "created": NOW,
            "records": [{
                "title": "Example",
                "schema": "login",
                "fields": [{"def": {"id": "password", "label": "Password", "type": "password"}, "value": password.as_str()}],
            }],
        });
        assert_eq!(serde_json::to_value(&opened).unwrap(), expected);

        let added = opened.records[0].to_item();
        assert_eq!((added.schema.as_str(), added.title.as_str()), ("login", "Example"));
        assert!(added.custom.is_empty() && added.tags.is_empty() && added.history.is_empty());
        assert_eq!(added.fields.len(), 1);
        assert_eq!(added.password(), Some(&FieldValue::stored(password.as_str())));
    }

    #[test]
    fn only_the_passphrase_and_an_untouched_file_open_it() {
        let mut session = session();
        let item = login(&mut session);
        let text = share(&session, &item, &["username", "password"], None);
        assert_eq!(open_share(&text, "correct-horse-battery-stapler", NOW), Err(ShareError::Passphrase));
        let at = text.find("\"ct\":\"").unwrap() + 10;
        let swapped = if &text[at..=at] == "A" { "B" } else { "A" };
        let flipped = format!("{}{swapped}{}", &text[..at], &text[at + 1..]);
        assert_eq!(open_share(&flipped, PASSPHRASE, NOW), Err(ShareError::Passphrase));
        let mut envelope: Value = serde_json::from_str(&text).unwrap();
        envelope["kdf"]["memoryKiB"] = 131_072.into();
        assert_eq!(open_share(&envelope.to_string(), PASSPHRASE, NOW), Err(ShareError::Passphrase));
        envelope["kdf"]["memoryKiB"] = 4_000_000_000u32.into();
        assert_eq!(open_share(&envelope.to_string(), PASSPHRASE, NOW), Err(ShareError::Unsupported));
        envelope["version"] = 2.into();
        assert_eq!(open_share(&envelope.to_string(), PASSPHRASE, NOW), Err(ShareError::Unsupported));
        assert_eq!(open_share("{}", PASSPHRASE, NOW), Err(ShareError::NotAShare));
        assert_eq!(
            session.share(
                &[Chosen { record: item.id.clone(), title: String::new(), fields: vec!["password".into()] }],
                "short",
                None,
                NOW,
                2027,
                0
            ),
            Err(ShareError::ShortPassphrase)
        );
    }

    #[test]
    fn an_expired_share_is_refused() {
        let mut session = session();
        let item = login(&mut session);
        let text = share(&session, &item, &["username"], Some(NOW + 1000));
        assert!(open_share(&text, PASSPHRASE, NOW + 999).is_ok());
        assert_eq!(open_share(&text, PASSPHRASE, NOW + 1000), Err(ShareError::Expired(NOW + 1000)));
    }

    /// A field reference goes as the value it borrows, concealed as that value is.
    #[test]
    fn a_borrowed_password_stays_concealed_and_files_stay_behind() {
        let mut session = session();
        let target = Item::kept("Shared credential", "me", crate::Secret::new("borrowed-secret"));
        session.put(target.clone(), NOW).unwrap();
        let mut item = Item::record("server", "web");
        let link = crate::Link { item: target.id.clone(), field: Some("password".into()) };
        item.set_value("admin-credentials", Some(FieldValue::Reference { to: vec![link] }));
        session.put(item.clone(), NOW).unwrap();
        let defs = session.shareable(session.get(&item.id).unwrap());
        assert_eq!(defs.len(), 1);
        assert!(defs[0].is_secret() && defs[0].relation.is_none());
        let opened = open_share(&share(&session, &item, &["admin-credentials"], None), PASSPHRASE, NOW).unwrap();
        let added = opened.records[0].to_item();
        assert_eq!(added.custom[0].id, "shared-admin-credentials", "the template's field takes links, not text");
        assert!(added.custom[0].is_secret());
        assert_eq!(added.value("shared-admin-credentials"), Some(&FieldValue::stored("borrowed-secret")));
    }
}
