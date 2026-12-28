use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Hlc;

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
    /// The recovery profile or a backup has been saved somewhere.
    pub profile_saved: bool,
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
            profile_saved: false,
            changed: BTreeMap::new(),
            extra: Map::new(),
        }
    }
}

impl Settings {
    /// The choices by name, as recorded in [`Settings::changed`].
    fn choices(&mut self) -> [(&'static str, &mut bool); 3] {
        [
            ("loginIgnoresCase", &mut self.login_ignores_case),
            ("ignoreWww", &mut self.ignore_www),
            ("askForSecret", &mut self.ask_for_secret),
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
        self.changed = changed;
        // Once saved somewhere, it stays saved.
        self.profile_saved |= older.profile_saved;
        for (name, value) in older.extra {
            self.extra.entry(name).or_insert(value);
        }
        self
    }
}
