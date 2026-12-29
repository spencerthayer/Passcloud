use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Exception, Hlc, Policy, Session};

/// Names in [`Settings::changed`].
const POLICY: &str = "policy";
const EXCEPTION: &str = "exception:";
const AUTO_LOCK: &str = "autoLockMinutes";
const THEME: &str = "theme";
const CLIPBOARD: &str = "clipboardSeconds";
const COLOR_MODE: &str = "colorMode";
pub(crate) const DEFAULT_AUTO_LOCK_MINUTES: u32 = 15;

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorTheme {
    DosBios,
    C64,
    #[default]
    Passcloud,
    #[serde(untagged)]
    Gogh {
        gogh: String,
    },
}

impl<'de> Deserialize<'de> for ColorTheme {
    fn deserialize<D: serde::Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(source)? {
            Value::String(name) if name == "dosBios" => Self::DosBios,
            Value::String(name) if name == "c64" => Self::C64,
            Value::Object(mut data) => match data.remove("gogh") {
                Some(Value::String(gogh)) if Self::gogh_catalog().contains_key(&gogh) => Self::Gogh { gogh },
                _ => Self::Passcloud,
            },
            _ => Self::Passcloud,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(from = "GoghSource")]
pub struct GoghPalette {
    pub name: String,
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub colors: [String; 16],
}

#[derive(Deserialize)]
struct GoghSource {
    name: String,
    background: String,
    foreground: String,
    cursor: String,
    color_01: String,
    color_02: String,
    color_03: String,
    color_04: String,
    color_05: String,
    color_06: String,
    color_07: String,
    color_08: String,
    color_09: String,
    color_10: String,
    color_11: String,
    color_12: String,
    color_13: String,
    color_14: String,
    color_15: String,
    color_16: String,
}

impl From<GoghSource> for GoghPalette {
    fn from(s: GoghSource) -> Self {
        Self {
            name: s.name,
            background: s.background,
            foreground: s.foreground,
            cursor: s.cursor,
            colors: [
                s.color_01, s.color_02, s.color_03, s.color_04, s.color_05, s.color_06, s.color_07, s.color_08,
                s.color_09, s.color_10, s.color_11, s.color_12, s.color_13, s.color_14, s.color_15, s.color_16,
            ],
        }
    }
}

impl ColorTheme {
    pub fn gogh_catalog() -> &'static BTreeMap<String, GoghPalette> {
        static CATALOG: std::sync::LazyLock<BTreeMap<String, GoghPalette>> = std::sync::LazyLock::new(|| {
            let source: Vec<GoghPalette> =
                serde_json::from_str(include_str!("../../../ui/gogh.json")).expect("invalid bundled Gogh palettes");
            source
                .into_iter()
                .map(|palette| {
                    let slug = palette
                        .name
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .filter(|word| !word.is_empty())
                        .collect::<Vec<_>>()
                        .join("-")
                        .to_ascii_lowercase();
                    (slug, palette)
                })
                .collect()
        });
        &CATALOG
    }

    pub fn gogh_palette(&self) -> Option<&'static GoghPalette> {
        match self {
            Self::Gogh { gogh } => Self::gogh_catalog().get(gogh),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorMode {
    Light,
    Dark,
    #[default]
    #[serde(other)]
    System,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Appearance {
    pub theme: ColorTheme,
    pub mode: ColorMode,
}

/// The user's choices. They live in the vault, so they reach every device the vault does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `Spencer` and `spencer` are one login.
    pub login_ignores_case: bool,
    /// `www.github.com` and `github.com` are one site.
    pub ignore_www: bool,
    /// Never keep the recovery secret on a device.
    pub ask_for_secret: bool,
    /// Minutes without activity before locking; zero disables idle locking.
    pub auto_lock_minutes: u32,
    /// The original system-only preset, retained when reading older vaults.
    pub auto_lock_on_system: bool,
    /// Independently lock when the operating system locks or sleeps.
    pub lock_on_device_events: bool,
    /// The recovery profile or a backup has been saved somewhere.
    pub profile_saved: bool,
    /// The color palette, independently of its light or dark variant.
    pub theme: ColorTheme,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub installed_themes: std::collections::BTreeSet<String>,
    pub color_mode: ColorMode,
    pub clipboard_seconds: u64,
    /// The health thresholds the user chose, without exceptions. `None` is the default policy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy: Option<Policy>,
    /// Each finding the user approved (`true`) or took the approval back from, by its [`Exception`] as JSON.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub exceptions: BTreeMap<String, bool>,
    /// When each choice was last made, by its name, so that two devices' changes to different ones both hold.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub changed: BTreeMap<String, Hlc>,
    /// What a newer version added, kept so that saving here does not lose it.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            login_ignores_case: true,
            ignore_www: true,
            ask_for_secret: false,
            auto_lock_minutes: DEFAULT_AUTO_LOCK_MINUTES,
            auto_lock_on_system: false,
            lock_on_device_events: false,
            profile_saved: false,
            theme: ColorTheme::default(),
            installed_themes: Default::default(),
            color_mode: ColorMode::default(),
            clipboard_seconds: 30,
            policy: None,
            exceptions: BTreeMap::new(),
            changed: BTreeMap::new(),
            extra: Map::new(),
        }
    }
}

impl Settings {
    pub fn clipboard_seconds(&self) -> u64 {
        match self.clipboard_seconds {
            seconds @ (0 | 30 | 60 | 120 | 240) => seconds,
            _ => 30,
        }
    }

    pub fn set_idle_lock(&mut self, minutes: u32) {
        self.normalize_system_only();
        self.auto_lock_minutes = minutes;
    }

    pub fn set_device_lock(&mut self, on: bool) {
        self.normalize_system_only();
        self.lock_on_device_events = on;
    }

    fn normalize_system_only(&mut self) {
        if self.auto_lock_on_system {
            self.auto_lock_on_system = false;
            self.auto_lock_minutes = 0;
            self.lock_on_device_events = true;
        }
    }

    /// The choices by name, as recorded in [`Settings::changed`].
    fn choices(&mut self) -> [(&'static str, &mut bool); 4] {
        [
            ("loginIgnoresCase", &mut self.login_ignores_case),
            ("ignoreWww", &mut self.ignore_www),
            ("askForSecret", &mut self.ask_for_secret),
            ("lockOnDeviceEvents", &mut self.lock_on_device_events),
        ]
    }

    /// Records `at` for every choice that differs from `before`.
    pub(crate) fn stamp(&mut self, mut before: Self, at: &Hlc) {
        let changed: Vec<&str> = self
            .choices()
            .into_iter()
            .zip(before.choices())
            .filter(|((_, now), (_, was))| now != was)
            .map(|((name, _), _)| name)
            .collect();
        for name in changed {
            self.changed.insert(name.to_owned(), at.clone());
        }
        if (self.auto_lock_minutes, self.auto_lock_on_system) != (before.auto_lock_minutes, before.auto_lock_on_system)
        {
            self.changed.insert(AUTO_LOCK.into(), at.clone());
        }
        if self.clipboard_seconds != before.clipboard_seconds {
            self.changed.insert(CLIPBOARD.into(), at.clone());
        }
        if self.theme != before.theme {
            self.changed.insert(THEME.into(), at.clone());
        }
        if self.color_mode != before.color_mode {
            self.changed.insert(COLOR_MODE.into(), at.clone());
        }
        if self.policy != before.policy {
            self.changed.insert(POLICY.to_owned(), at.clone());
        }
        for (key, dismissed) in &self.exceptions {
            if before.exceptions.get(key) != Some(dismissed) {
                self.changed.insert(format!("{EXCEPTION}{key}"), at.clone());
            }
        }
    }

    /// Changes the health thresholds. Exceptions are changed one at a time, by [`Settings::set_exception`].
    pub fn set_policy(&mut self, policy: &Policy) {
        let policy = Policy { exceptions: Vec::new(), ..policy.clone() };
        self.policy = (policy != Policy::default()).then_some(policy);
    }

    /// Approves a finding, or takes the approval back. Each one merges on its own.
    pub fn set_exception(&mut self, exception: &Exception, dismissed: bool) {
        let key = serde_json::to_string(exception).expect("valid JSON");
        self.exceptions.insert(key, dismissed);
    }

    /// Takes each choice that `older` made later. `self` is from the newer item.
    pub(crate) fn merge(mut self, mut older: Self) -> Self {
        let older_changed = std::mem::take(&mut older.changed);
        let mut changed = std::mem::take(&mut self.changed);
        for ((name, value), (_, theirs)) in self.choices().into_iter().zip(older.choices()) {
            if let Some(at) = older_changed.get(name)
                && changed.get(name).is_none_or(|ours| at > ours)
            {
                *value = *theirs;
                changed.insert(name.to_owned(), at.clone());
            }
        }
        // Whether `older` made the choice called `name` later than this one did.
        let mut later = |name: String| {
            let Some(at) = older_changed.get(&name).filter(|at| changed.get(&name).is_none_or(|ours| *at > ours))
            else {
                return false;
            };
            changed.insert(name, at.clone());
            true
        };
        if later(AUTO_LOCK.into()) {
            (self.auto_lock_minutes, self.auto_lock_on_system) = (older.auto_lock_minutes, older.auto_lock_on_system);
        }
        self.installed_themes.extend(older.installed_themes);
        if later(CLIPBOARD.into()) {
            self.clipboard_seconds = older.clipboard_seconds;
        }
        if later(THEME.into()) {
            self.theme = older.theme;
        }
        if later(COLOR_MODE.into()) {
            self.color_mode = older.color_mode;
        }
        if later(POLICY.to_owned()) {
            self.policy = older.policy.take();
        }
        for (key, dismissed) in older.exceptions {
            if later(format!("{EXCEPTION}{key}")) {
                self.exceptions.insert(key, dismissed);
            } else {
                self.exceptions.entry(key).or_insert(dismissed);
            }
        }
        self.changed = changed;
        // Once saved somewhere, it stays saved.
        self.profile_saved |= older.profile_saved;
        for (name, value) in older.extra {
            self.extra.entry(name).or_insert(value);
        }
        self
    }
}

impl Session {
    /// The health policy this vault keeps, with the findings the user approved.
    pub fn policy(&self) -> Policy {
        let settings = self.settings();
        let mut policy = settings.policy.unwrap_or_default();
        policy.exceptions = settings
            .exceptions
            .iter()
            .filter(|(_, dismissed)| **dismissed)
            .filter_map(|(key, _)| serde_json::from_str(key).ok())
            .collect();
        policy
    }
}
