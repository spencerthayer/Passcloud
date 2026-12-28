use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::{
    GenerateError, Hlc, PassType, RootKey, Settings, SiteConfig, encode::base32, generate, login_name, site_name,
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

/// One account or secret. `extra` keeps what a newer version wrote, so saving here does not lose it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: Id,
    pub template: Template,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// The first tag is the item's group in lists.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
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
    /// Only the one [`Template::Settings`] item has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Template {
    Login,
    /// Not an account: the user's choices, kept as an item so that they merge and sync like one.
    Settings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub updated: Hlc,
    pub title: String,
    pub fields: Vec<Field>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: FieldKind,
    pub value: FieldValue,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Username,
    Password,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum FieldValue {
    /// `secret` marks a kept secret: it cannot be made again, so it needs a backup.
    Stored {
        text: Secret,
        secret: bool,
    },
    Derived {
        recipe: Recipe,
    },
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
    fn blank(title: String, site: Option<String>, login: &str, password: FieldValue) -> Self {
        let field = |id: &str, label: &str, kind, value| Field {
            id: id.into(),
            label: label.into(),
            kind,
            value,
            extra: Map::new(),
        };
        let never: Hlc = "0:0:0".parse().expect("a valid time");
        Self {
            id: Id::random(),
            template: Template::Login,
            title,
            site,
            tags: Vec::new(),
            favorite: false,
            fields: vec![
                field(
                    "username",
                    "Login",
                    FieldKind::Username,
                    FieldValue::Stored { text: Secret::new(login), secret: false },
                ),
                field("password", "Password", FieldKind::Password, password),
            ],
            created: never.clone(),
            updated: never,
            history: Vec::new(),
            deleted: false,
            purged: None,
            settings: None,
            extra: Map::new(),
        }
    }

    /// The one item that holds the settings has this ID in every vault, so that two devices' settings merge.
    pub fn settings_id() -> Id {
        Id("settingsaaaaaaaaaaaaaaaaaa".into())
    }

    /// Dated before any edit, so that settings carried by a profile file yield to those a backup holds.
    pub(crate) fn holding(settings: Settings) -> Self {
        let never: Hlc = "0:0:0".parse().expect("a valid time");
        Self {
            id: Self::settings_id(),
            template: Template::Settings,
            title: String::new(),
            site: None,
            tags: Vec::new(),
            favorite: false,
            fields: Vec::new(),
            created: never.clone(),
            updated: never,
            history: Vec::new(),
            deleted: false,
            purged: None,
            settings: Some(settings),
            extra: Map::new(),
        }
    }

    /// An account whose password is made from a recipe. Titled after the site.
    pub fn derived(recipe: SiteRecipe) -> Self {
        let site = site_name(&recipe.config.site, recipe.config.keep_www);
        let login = recipe.config.login.clone();
        Self::blank(site.clone(), Some(site), &login, FieldValue::Derived { recipe: Recipe::Site(recipe) })
    }

    /// An account whose password was given by someone else and has to be kept.
    pub fn kept(title: impl Into<String>, login: &str, secret: Secret) -> Self {
        Self::blank(title.into(), None, login, FieldValue::Stored { text: secret, secret: true })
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
        self.fields
            .iter()
            .find_map(|f| match &f.value {
                FieldValue::Stored { text, .. } if f.kind == FieldKind::Username => Some(text.reveal()),
                _ => None,
            })
            .unwrap_or_default()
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
        self.set(FieldKind::Username, FieldValue::Stored { text: Secret::new(login), secret: false });
    }

    pub fn set_password(&mut self, value: FieldValue) {
        self.set(FieldKind::Password, value);
    }

    fn set(&mut self, kind: FieldKind, value: FieldValue) {
        if let Some(field) = self.fields.iter_mut().find(|f| f.kind == kind) {
            field.value = value;
        }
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
            Self::Stored { text, .. } => Ok(Zeroizing::new(text.reveal().to_owned())),
            Self::Derived { recipe: Recipe::Site(recipe) } => recipe.resolve(root, this_year),
        }
    }
}

fn password_in(fields: &[Field]) -> Option<&FieldValue> {
    fields.iter().find(|f| f.kind == FieldKind::Password).map(|f| &f.value)
}

fn recipe_in(fields: &[Field]) -> Option<&SiteRecipe> {
    match password_in(fields)? {
        FieldValue::Derived { recipe: Recipe::Site(recipe) } => Some(recipe),
        FieldValue::Stored { .. } => None,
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
}
