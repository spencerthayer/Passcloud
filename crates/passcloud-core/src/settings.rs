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
const HEADER: &str = "header";
const APP_ICON: &str = "appIcon";
const INSTALLED: &str = "installed:";
const CUSTOM: &str = "custom:";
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
    #[serde(untagged)]
    Custom {
        custom: String,
    },
}

impl<'de> Deserialize<'de> for ColorTheme {
    fn deserialize<D: serde::Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(source)? {
            Value::String(name) if name == "dosBios" => Self::DosBios,
            Value::String(name) if name == "c64" => Self::C64,
            Value::Object(mut data) => match (data.remove("gogh"), data.remove("custom")) {
                (Some(Value::String(gogh)), _) if Self::gogh_catalog().contains_key(&gogh) => Self::Gogh { gogh },
                (_, Some(Value::String(custom))) if !custom.is_empty() => Self::Custom { custom },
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

    pub fn palette(&self, custom: &BTreeMap<String, ThemePalette>) -> Option<ThemePalette> {
        match self {
            Self::Gogh { gogh } => Self::gogh_catalog().get(gogh).map(ThemePalette::from),
            Self::Custom { custom: id } => custom.get(id).cloned(),
            _ => None,
        }
    }
}

/// Colors a custom theme or a Gogh theme paints with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePalette {
    pub name: String,
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub colors: [String; 16],
}

impl ThemePalette {
    pub fn valid(&self) -> bool {
        let hex = |value: &str| {
            value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
        };
        !self.name.trim().is_empty()
            && hex(&self.background)
            && hex(&self.foreground)
            && hex(&self.cursor)
            && self.colors.iter().all(|color| hex(color))
    }
}

impl From<&GoghPalette> for ThemePalette {
    fn from(palette: &GoghPalette) -> Self {
        Self {
            name: palette.name.clone(),
            background: palette.background.clone(),
            foreground: palette.foreground.clone(),
            cursor: palette.cursor.clone(),
            colors: palette.colors.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HeaderStyle {
    #[default]
    Logo,
    Compact,
}

/// The picture the app wears. `scripts/make-icons.py` draws each of them, under the same names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppIcon {
    BlockP,
    PixelCloud,
    Prompt,
    Masked,
    DitherCloud,
    BoxLock,
    Keyhole,
    Window,
    Monogram,
    Key,
    Brackets,
    ScanLock,
    /// The default, and what an icon from a newer version reads as.
    #[default]
    #[serde(other)]
    CloudLock,
}

impl AppIcon {
    /// Every icon with its name, in the order they are offered.
    pub const ALL: [(Self, &str); 13] = [
        (Self::CloudLock, "Cloud lock"),
        (Self::BlockP, "Block P"),
        (Self::PixelCloud, "Pixel cloud"),
        (Self::Prompt, "Prompt"),
        (Self::Masked, "Masked input"),
        (Self::DitherCloud, "Dither cloud"),
        (Self::BoxLock, "Box-drawn lock"),
        (Self::Keyhole, "Dithered keyhole"),
        (Self::Window, "Terminal window"),
        (Self::Monogram, "PC monogram"),
        (Self::Key, "Pixel key"),
        (Self::Brackets, "Brackets"),
        (Self::ScanLock, "Scanline lock"),
    ];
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
    pub header: HeaderStyle,
    pub icon: AppIcon,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub palette: Option<ThemePalette>,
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
    /// Themes the user made. The key is the id stored in [`ColorTheme::Custom`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_themes: BTreeMap<String, ThemePalette>,
    pub color_mode: ColorMode,
    /// Big logo, or the one-line header.
    pub header: HeaderStyle,
    pub app_icon: AppIcon,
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
            custom_themes: BTreeMap::new(),
            color_mode: ColorMode::default(),
            header: HeaderStyle::default(),
            app_icon: AppIcon::default(),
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
        if self.header != before.header {
            self.changed.insert(HEADER.into(), at.clone());
        }
        if self.app_icon != before.app_icon {
            self.changed.insert(APP_ICON.into(), at.clone());
        }
        for slug in self.installed_themes.iter().chain(before.installed_themes.iter()) {
            if self.installed_themes.contains(slug) != before.installed_themes.contains(slug) {
                self.changed.insert(format!("{INSTALLED}{slug}"), at.clone());
            }
        }
        for id in self.custom_themes.keys().chain(before.custom_themes.keys()) {
            if self.custom_themes.get(id) != before.custom_themes.get(id) {
                self.changed.insert(format!("{CUSTOM}{id}"), at.clone());
            }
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
        let stamped: std::collections::BTreeSet<String> = changed.keys().cloned().collect();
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
        let mut slugs: std::collections::BTreeSet<String> =
            self.installed_themes.iter().chain(older.installed_themes.iter()).cloned().collect();
        slugs.extend(
            older_changed
                .keys()
                .chain(stamped.iter())
                .filter_map(|name| name.strip_prefix(INSTALLED).map(str::to_owned)),
        );
        for slug in slugs {
            let key = format!("{INSTALLED}{slug}");
            let ours = stamped.contains(&key);
            if later(key) {
                if older.installed_themes.contains(&slug) {
                    self.installed_themes.insert(slug);
                } else {
                    self.installed_themes.remove(&slug);
                }
            } else if !ours && older.installed_themes.contains(&slug) {
                // Older vaults listed a theme without recording when it was added.
                self.installed_themes.insert(slug);
            }
        }
        let mut ids: std::collections::BTreeSet<String> =
            self.custom_themes.keys().chain(older.custom_themes.keys()).cloned().collect();
        ids.extend(
            older_changed.keys().chain(stamped.iter()).filter_map(|name| name.strip_prefix(CUSTOM).map(str::to_owned)),
        );
        for id in ids {
            let key = format!("{CUSTOM}{id}");
            let ours = stamped.contains(&key);
            if later(key) {
                match older.custom_themes.get(&id) {
                    Some(theme) => {
                        self.custom_themes.insert(id, theme.clone());
                    }
                    None => {
                        self.custom_themes.remove(&id);
                    }
                }
            } else if !ours && let Some(theme) = older.custom_themes.get(&id) {
                self.custom_themes.entry(id).or_insert_with(|| theme.clone());
            }
        }
        if later(CLIPBOARD.into()) {
            self.clipboard_seconds = older.clipboard_seconds;
        }
        if later(THEME.into()) {
            self.theme = older.theme;
        }
        if later(COLOR_MODE.into()) {
            self.color_mode = older.color_mode;
        }
        if later(HEADER.into()) {
            self.header = older.header;
        }
        if later(APP_ICON.into()) {
            self.app_icon = older.app_icon;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_theme_does_not_come_back_from_an_older_copy() {
        let mut kept = Settings::default();
        kept.installed_themes.insert("1984-dark".into());
        kept.stamp(Settings::default(), &"1:0:00000001".parse().unwrap());
        let mut removed = kept.clone();
        removed.installed_themes.remove("1984-dark");
        removed.stamp(kept.clone(), &"2:0:00000001".parse().unwrap());
        let merged = removed.merge(kept);
        assert!(!merged.installed_themes.contains("1984-dark"));
    }
}
