use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::{
    FieldDef, GenerateError, Hlc, PassType, RootKey, Schema, Settings, SiteConfig, encode::base32, generate,
    login_name, site_name,
};

/// 128 random bits as 26 lowercase base32 characters. Also a file name, so parsing accepts nothing else.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Id(String);

impl Id {
    const LENGTH: usize = 26;

    pub fn random() -> Self {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).expect("the system has random numbers");
        Self::from_bytes(bytes)
    }

    pub(crate) fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(base32(&bytes))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Id {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let valid = text.len() == Self::LENGTH && text.bytes().all(|b| matches!(b, b'a'..=b'z' | b'2'..=b'7'));
        if valid { Ok(Self(text.to_owned())) } else { Err("not a Passcloud ID") }
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// Text that is wiped when dropped and never printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[hidden]")
    }
}

/// A value as it was typed or imported: text, a number, a flag, a list or named parts. Wiped when dropped
/// and never printed.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Data(Value);

impl Data {
    pub fn new(value: impl Into<Value>) -> Self {
        Self(value.into())
    }

    pub fn reveal(&self) -> &Value {
        &self.0
    }

    /// The text of a text value.
    pub fn as_str(&self) -> Option<&str> {
        self.0.as_str()
    }

    /// As it would be copied: text as it is, anything else as JSON.
    pub fn text(&self) -> Zeroizing<String> {
        Zeroizing::new(match &self.0 {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
    }

    pub fn is_blank(&self) -> bool {
        match &self.0 {
            Value::Null => true,
            Value::String(text) => text.is_empty(),
            Value::Array(all) => all.is_empty(),
            Value::Object(all) => all.is_empty(),
            _ => false,
        }
    }
}

fn wipe(value: &mut Value) {
    match value {
        Value::String(text) => zeroize::Zeroize::zeroize(text),
        Value::Array(all) => all.iter_mut().for_each(wipe),
        Value::Object(all) => all.values_mut().for_each(wipe),
        _ => {}
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

impl fmt::Debug for Data {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[hidden]")
    }
}

/// A record of any schema, or one of the things that organise records: see [`ItemKind`]. `extra` keeps what a newer version wrote, so saving here does not lose it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: Id,
    #[serde(default, skip_serializing_if = "ItemKind::is_record")]
    pub kind: ItemKind,
    /// A record's [`Schema`] ID, built in or the user's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub schema: String,
    /// Fields this record has beyond its schema.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<FieldDef>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// The first tag is the item's group in lists.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    /// Kept at the top of lists.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Kept but left out of everyday lists and search.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// When it was put in the trash. It can be taken out until it is deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed: Option<Hlc>,
    /// The folder item it is in. A folder's parent, for a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Id>,
    /// Other names to find it by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// The schema a [`ItemKind::Schema`] item defines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<Box<Schema>>,
    /// The filter and layout of a [`ItemKind::View`] item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
    pub fields: Vec<Field>,
    pub created: Hlc,
    pub updated: Hlc,
    /// Earlier versions, newest first.
    #[serde(default)]
    pub history: Vec<Revision>,
    #[serde(default)]
    pub deleted: bool,
    /// When the item was last deleted. Versions from before then are gone for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purged: Option<Hlc>,
    /// Only the one [`ItemKind::Settings`] item has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What an item is. All are encrypted, merged and synced the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    #[default]
    Record,
    /// The user's choices.
    Settings,
    /// A collection the user defined.
    Schema,
    Folder,
    /// A saved search with a layout.
    View,
}

impl ItemKind {
    fn is_record(&self) -> bool {
        *self == Self::Record
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// In the search language.
    pub query: String,
    /// `list`, `table`, `gallery`, `calendar`, and so on. A layout this version lacks is shown as a list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub layout: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sort: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub updated: Hlc,
    pub title: String,
    pub fields: Vec<Field>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One value of a record. What it means is in the field definition with the same ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub value: FieldValue,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Field {
    pub fn new(id: impl Into<String>, value: FieldValue) -> Self {
        Self { id: id.into(), value, extra: Map::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum FieldValue {
    /// Kept as given. A secret kept this way cannot be made again, so it needs a backup.
    Stored {
        #[serde(alias = "text")]
        value: Data,
    },
    /// Made from the master password, never kept.
    Derived { recipe: Recipe },
    /// Records of this vault, or one of their fields. Nothing reaches into another vault.
    Reference { to: Vec<Link> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub item: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

impl FieldValue {
    pub fn stored(value: impl Into<Value>) -> Self {
        Self::Stored { value: Data::new(value) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Recipe {
    Site(SiteRecipe),
}

/// A password recipe, with the profile, site and login it was made for. Renaming the item does not touch it.
///
/// A future change that alters passwords needs a new [`Recipe`] variant, not a new field here: an older
/// version ignores fields it does not know, and would make the old password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteRecipe {
    /// The derivation profile, which pins the suite and the key settings.
    pub profile: Id,
    #[serde(flatten)]
    pub config: SiteConfig,
    /// For yearly passwords: keep using this year instead of the current one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
}

impl SiteRecipe {
    pub fn new(profile: Id, config: SiteConfig) -> Self {
        Self { profile, config, year: None }
    }

    /// Fails rather than make a password under another profile's key.
    pub fn resolve(&self, root: &RootKey, this_year: i32) -> Result<Zeroizing<String>, GenerateError> {
        if self.profile != root.profile {
            return Err(GenerateError::OtherProfile);
        }
        generate(root, &self.config, self.year.unwrap_or(this_year))
    }

    /// `16 characters`, `4-digit PIN`, `6 words`.
    pub fn summary(&self) -> String {
        let n = self.config.length;
        match self.config.kind {
            PassType::Password => format!("{n} characters"),
            PassType::Pin => format!("{n}-digit PIN"),
            PassType::Username => "Username".into(),
            PassType::Phrase => "Phrase".into(),
            PassType::Pronounceable => "Pronounceable".into(),
            PassType::Diceware => format!("{n} words"),
        }
    }
}

impl Item {
    /// An empty item of a kind, not yet saved.
    pub fn of_kind(kind: ItemKind, title: impl Into<String>) -> Self {
        let never: Hlc = "0:0:0".parse().expect("a valid time");
        Self {
            id: Id::random(),
            kind,
            schema: String::new(),
            custom: Vec::new(),
            title: title.into(),
            site: None,
            tags: Vec::new(),
            favorite: false,
            pinned: false,
            archived: false,
            trashed: None,
            folder: None,
            aliases: Vec::new(),
            definition: None,
            view: None,
            fields: Vec::new(),
            created: never.clone(),
            updated: never,
            history: Vec::new(),
            deleted: false,
            purged: None,
            settings: None,
            extra: Map::new(),
        }
    }

    /// Reads an item written before records had schemas, by builds of 27 December 2026.
    pub(crate) fn upgrade(mut self) -> Self {
        match self.extra.remove("template").as_ref().and_then(Value::as_str) {
            Some("settings") => self.kind = ItemKind::Settings,
            Some("login") => self.schema = "login".into(),
            _ => {}
        }
        self
    }

    /// An empty record of a schema.
    pub fn record(schema: impl Into<String>, title: impl Into<String>) -> Self {
        Self { schema: schema.into(), ..Self::of_kind(ItemKind::Record, title) }
    }

    fn login_record(title: String, site: Option<String>, login: &str, password: FieldValue) -> Self {
        let mut item = Self::record("login", title);
        item.site = site;
        item.fields = vec![Field::new("username", FieldValue::stored(login)), Field::new("password", password)];
        item
    }

    /// The one item that holds the settings has this ID in every vault, so that two devices' settings merge.
    pub fn settings_id() -> Id {
        Id("settingsaaaaaaaaaaaaaaaaaa".into())
    }

    /// Dated before any edit, so that settings carried by a profile file yield to those a backup holds.
    pub(crate) fn holding(settings: Settings) -> Self {
        let mut item = Self::of_kind(ItemKind::Settings, "");
        item.id = Self::settings_id();
        item.settings = Some(settings);
        item
    }

    /// An account whose password is made from a recipe. Titled after the site.
    pub fn derived(recipe: SiteRecipe) -> Self {
        let site = site_name(&recipe.config.site, recipe.config.keep_www);
        let login = recipe.config.login.clone();
        Self::login_record(site.clone(), Some(site), &login, FieldValue::Derived { recipe: Recipe::Site(recipe) })
    }

    /// An account whose password was given by someone else and has to be kept.
    pub fn kept(title: impl Into<String>, login: &str, secret: Secret) -> Self {
        Self::login_record(title.into(), None, login, FieldValue::stored(secret.reveal()))
    }

    pub fn value(&self, field: &str) -> Option<&FieldValue> {
        self.fields.iter().find(|f| f.id == field).map(|f| &f.value)
    }

    /// Adds, replaces or, with `None`, removes a value.
    pub fn set_value(&mut self, field: &str, value: Option<FieldValue>) {
        match (self.fields.iter().position(|f| f.id == field), value) {
            (Some(at), Some(value)) => self.fields[at].value = value,
            (Some(at), None) => drop(self.fields.remove(at)),
            (None, Some(value)) => self.fields.push(Field::new(field, value)),
            (None, None) => {}
        }
    }

    pub fn password(&self) -> Option<&FieldValue> {
        password_in(&self.fields)
    }

    pub fn recipe(&self) -> Option<&SiteRecipe> {
        recipe_in(&self.fields)
    }

    pub fn is_kept(&self) -> bool {
        matches!(self.password(), Some(FieldValue::Stored { .. }))
    }

    pub fn login(&self) -> &str {
        match self.value("username") {
            Some(FieldValue::Stored { value }) => value.as_str().unwrap_or_default(),
            _ => "",
        }
    }

    /// The login, as this account's recipe reads it: two spellings that make one password are equal.
    pub fn login_key(&self) -> String {
        login_name(self.login(), self.recipe().is_some_and(|recipe| recipe.config.exact_login))
    }

    /// Changes how the password is made. The login shown follows the recipe's.
    pub fn set_recipe(&mut self, recipe: SiteRecipe) {
        self.site = Some(site_name(&recipe.config.site, recipe.config.keep_www));
        self.set_login(&recipe.config.login);
        self.set_password(FieldValue::Derived { recipe: Recipe::Site(recipe) });
    }

    pub fn set_login(&mut self, login: &str) {
        self.set_value("username", Some(FieldValue::stored(login)));
    }

    pub fn set_password(&mut self, value: FieldValue) {
        self.set_value("password", Some(value));
    }
}

impl Revision {
    pub fn recipe(&self) -> Option<&SiteRecipe> {
        recipe_in(&self.fields)
    }

    pub fn password(&self) -> Option<&FieldValue> {
        password_in(&self.fields)
    }
}

impl FieldValue {
    pub fn resolve(&self, root: &RootKey, this_year: i32) -> Result<Zeroizing<String>, GenerateError> {
        match self {
            Self::Stored { value } => Ok(value.text()),
            Self::Derived { recipe: Recipe::Site(recipe) } => recipe.resolve(root, this_year),
            // Followed by the session, which holds the record it points at.
            Self::Reference { .. } => Err(GenerateError::Reference),
        }
    }
}

fn password_in(fields: &[Field]) -> Option<&FieldValue> {
    fields.iter().find(|f| f.id == "password").map(|f| &f.value)
}

fn recipe_in(fields: &[Field]) -> Option<&SiteRecipe> {
    match password_in(fields)? {
        FieldValue::Derived { recipe: Recipe::Site(recipe) } => Some(recipe),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Id {
        Id::from_bytes([1; 16])
    }

    fn root() -> RootKey {
        RootKey::from_bytes(profile(), [7; 64])
    }

    fn recipe(config: SiteConfig) -> SiteRecipe {
        SiteRecipe::new(profile(), config)
    }

    #[test]
    fn a_recipe_resolves_as_generate_does() {
        let key = root();
        for kind in PassType::ALL {
            let config =
                SiteConfig { kind, length: kind.default_length(), yearly: true, ..SiteConfig::new("x.com", "me") };
            let item = Item::derived(recipe(config.clone()));
            let made = item.password().unwrap().resolve(&key, 2026).unwrap();
            assert_eq!(made, generate(&key, &config, 2026).unwrap());
            let pinned = SiteRecipe { year: Some(2024), ..recipe(config.clone()) };
            assert_eq!(pinned.resolve(&key, 2026).unwrap(), generate(&key, &config, 2024).unwrap());
        }
    }

    #[test]
    fn another_profiles_recipe_makes_nothing() {
        let foreign = SiteRecipe::new(Id::from_bytes([2; 16]), SiteConfig::new("x.com", "me"));
        assert_eq!(foreign.resolve(&root(), 2026), Err(GenerateError::OtherProfile));
    }

    #[test]
    fn renaming_never_changes_the_password() {
        let key = root();
        let mut item = Item::derived(recipe(SiteConfig::new("https://www.GitHub.com/x", "Spencer")));
        assert_eq!(
            (item.title.as_str(), item.site.as_deref(), item.login()),
            ("github.com", Some("github.com"), "Spencer")
        );
        let before = item.password().unwrap().resolve(&key, 2026).unwrap();
        item.title = "Work".into();
        item.site = Some("example.com".into());
        item.set_login("someone else");
        assert_eq!(item.password().unwrap().resolve(&key, 2026).unwrap(), before);
    }

    /// A kind of recipe this version does not know is not read as another. The file stays as it is.
    #[test]
    fn an_unknown_recipe_is_refused() {
        let item = Item::derived(recipe(SiteConfig::new("x.com", "me")));
        let json = serde_json::to_string(&item).unwrap();
        let newer = json.replace("\"site\":{\"profile\"", "\"site2\":{\"profile\"");
        assert_ne!(json, newer);
        assert!(serde_json::from_str::<Item>(&newer).is_err());
    }

    #[test]
    fn keeps_what_a_newer_version_wrote() {
        let mut json = serde_json::to_value(Item::kept("Wi-Fi", "", Secret::new("hunter2"))).unwrap();
        json["color"] = "red".into();
        json["fields"][1]["strength"] = 3.into();
        let item: Item = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&item).unwrap(), json);
        assert!(!format!("{item:?}").contains("hunter2"));
    }

    #[test]
    fn ids_are_safe_file_names() {
        assert_eq!(Id::from_bytes([0; 16]).as_str(), "a".repeat(26));
        assert_eq!(Id::from_bytes([255; 16]).as_str(), format!("{}4", "7".repeat(25)));
        let id = Id::random();
        assert_eq!(id.as_str().parse(), Ok(id));
        for bad in ["", "../../etc/passwd", "AAAAAAAAAAAAAAAAAAAAAAAAAA", "a/aaaaaaaaaaaaaaaaaaaaaaaa"] {
            assert!(bad.parse::<Id>().is_err());
        }
    }

    /// The first builds wrote a `template` and kept text under `text`. Vaults made with them still open.
    #[test]
    fn an_item_from_before_schemas_still_reads() {
        let old = r#"{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","template":"login","title":"x.com","site":"x.com","fields":[
            {"id":"username","label":"Login","kind":"username","value":{"mode":"stored","text":"me","secret":false}},
            {"id":"password","label":"Password","kind":"password","value":{"mode":"stored","text":"pw","secret":true}}],
            "created":"1:0:0","updated":"1:0:0"}"#;
        let item = serde_json::from_str::<Item>(old).unwrap().upgrade();
        assert_eq!((item.kind, item.schema.as_str(), item.login()), (ItemKind::Record, "login", "me"));
        assert_eq!(item.password().unwrap().resolve(&root(), 2026).unwrap().as_str(), "pw");
        let settings = old.replace("\"login\",\"title\"", "\"settings\",\"title\"");
        assert_eq!(serde_json::from_str::<Item>(&settings).unwrap().upgrade().kind, ItemKind::Settings);
    }
}
