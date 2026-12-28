//! What was used, and how lately: the frequency and recency behind search ranking (quick access 20.2).
//!
//! An entry holds a record ID, a field ID, a verb and a time, and nothing a record contains: a field is kept
//! only when its ID is one of the record's own. The log stays on the device; whoever saves it encrypts it.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Deserializer, Serialize};

use crate::{Id, Item};

/// After this long without use, a use counts half.
pub const HALF_LIFE_MS: u64 = 30 * 86_400_000;
/// Entries kept: one for each record, field and action. The least used ones give way.
const MAX_ENTRIES: usize = 4096;

/// What can be done with a record or one of its fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Fill the form in front.
    Autofill,
    Copy,
    /// Copy the one-time code of the moment. Never the secret it is made from.
    CopyCode,
    Reveal,
    Regenerate,
    OpenUrl,
    /// Show the whole record.
    Open,
    Authenticate,
    Connect,
    /// Hand values to a program as environment variables.
    Inject,
    DisplayQr,
    Preview,
    Export,
    Inspect,
}

impl Action {
    pub const ALL: [Self; 14] = [
        Self::Autofill,
        Self::Copy,
        Self::CopyCode,
        Self::Reveal,
        Self::Regenerate,
        Self::OpenUrl,
        Self::Open,
        Self::Authenticate,
        Self::Connect,
        Self::Inject,
        Self::DisplayQr,
        Self::Preview,
        Self::Export,
        Self::Inspect,
    ];

    /// Its name in `action:` queries.
    pub fn name(self) -> &'static str {
        match self {
            Self::Autofill => "autofill",
            Self::Copy => "copy",
            Self::CopyCode => "otp",
            Self::Reveal => "reveal",
            Self::Regenerate => "regenerate",
            Self::OpenUrl => "url",
            Self::Open => "open",
            Self::Authenticate => "authenticate",
            Self::Connect => "connect",
            Self::Inject => "inject",
            Self::DisplayQr => "qr",
            Self::Preview => "preview",
            Self::Export => "export",
            Self::Inspect => "inspect",
        }
    }

    /// The action a typed name means.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "fill" => Some(Self::Autofill),
            "code" => Some(Self::CopyCode),
            "website" => Some(Self::OpenUrl),
            _ => Self::ALL.into_iter().find(|action| action.name() == name),
        }
    }
}

/// The uses of one action on one record or field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Used {
    pub item: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub action: Action,
    /// The latest use, in milliseconds since 1970.
    pub at: u64,
    /// The uses, each halved for every [`HALF_LIFE_MS`] it was before `at`.
    pub weight: f64,
}

impl Used {
    fn weight_at(&self, now_ms: u64) -> f64 {
        self.weight * decay(now_ms.saturating_sub(self.at))
    }
}

fn decay(age_ms: u64) -> f64 {
    0.5_f64.powf(age_ms as f64 / HALF_LIFE_MS as f64)
}

/// The usage history of one device. It never grows beyond a few thousand entries.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct UsageLog(Vec<Used>);

impl<'de> Deserialize<'de> for UsageLog {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut entries = Vec::<Used>::deserialize(d)?;
        entries.retain(|used| used.weight.is_finite() && used.weight > 0.0);
        if entries.len() > MAX_ENTRIES {
            entries.sort_by_key(|used| std::cmp::Reverse(used.at));
            entries.truncate(MAX_ENTRIES);
        }
        Ok(Self(entries))
    }
}

impl UsageLog {
    /// Notes that an action ran. A field the record does not have is left out of the entry.
    pub fn record(&mut self, item: &Item, field: Option<&str>, action: Action, now_ms: u64) {
        let field =
            field.filter(|id| item.fields.iter().any(|f| f.id == *id) || item.custom.iter().any(|def| def.id == *id));
        let known = |used: &&mut Used| used.item == item.id && used.action == action && used.field.as_deref() == field;
        if let Some(used) = self.0.iter_mut().find(known) {
            // A clock that was set back: the older use is the later one, so it is this one that fades.
            if now_ms >= used.at {
                used.weight = used.weight_at(now_ms) + 1.0;
                used.at = now_ms;
            } else {
                used.weight += decay(used.at - now_ms);
            }
            return;
        }
        if self.0.len() >= MAX_ENTRIES {
            let weakest = self
                .0
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| a.weight_at(now_ms).total_cmp(&b.weight_at(now_ms)))
                .map(|(at, _)| at);
            if let Some(at) = weakest {
                self.0.swap_remove(at);
            }
        }
        let field = field.map(str::to_owned);
        self.0.push(Used { item: item.id.clone(), field, action, at: now_ms, weight: 1.0 });
    }

    /// Every entry, in no particular order.
    pub fn entries(&self) -> &[Used] {
        &self.0
    }

    /// How much a record is used: its uses, older ones counting for less.
    pub fn score(&self, item: &Id, now_ms: u64) -> f64 {
        self.0.iter().filter(|used| used.item == *item).map(|used| used.weight_at(now_ms)).sum()
    }

    /// [`UsageLog::score`] of every record used, in one pass.
    pub fn scores(&self, now_ms: u64) -> HashMap<&Id, f64> {
        let mut scores = HashMap::new();
        for used in &self.0 {
            *scores.entry(&used.item).or_insert(0.0) += used.weight_at(now_ms);
        }
        scores
    }

    /// How much one action on one field is used.
    pub fn action_score(&self, item: &Id, field: Option<&str>, action: Action, now_ms: u64) -> f64 {
        self.0
            .iter()
            .filter(|used| used.item == *item && used.action == action && used.field.as_deref() == field)
            .map(|used| used.weight_at(now_ms))
            .sum()
    }

    /// When each record was last used, as [`crate::Session::health`] takes it.
    pub fn last_uses(&self) -> BTreeMap<Id, u64> {
        let mut last = BTreeMap::new();
        for used in &self.0 {
            let at = last.entry(used.item.clone()).or_insert(used.at);
            *at = used.at.max(*at);
        }
        last
    }

    /// Drops everything about a record, as when it is deleted.
    pub fn forget(&mut self, item: &Id) {
        self.0.retain(|used| used.item != *item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FieldValue, Secret};

    const DAY: u64 = 86_400_000;

    fn item() -> Item {
        Item::kept("GitHub", "octocat", Secret::new("hunter2"))
    }

    #[test]
    fn a_use_counts_half_after_thirty_days() {
        let (item, mut log) = (item(), UsageLog::default());
        log.record(&item, Some("password"), Action::Copy, 0);
        assert!((log.score(&item.id, 30 * DAY) - 0.5).abs() < 1e-12);
        assert!((log.score(&item.id, 60 * DAY) - 0.25).abs() < 1e-12);
        log.record(&item, Some("password"), Action::Copy, 30 * DAY);
        assert!((log.score(&item.id, 30 * DAY) - 1.5).abs() < 1e-12);
        assert_eq!(log.entries().len(), 1);
        assert_eq!(log.last_uses()[&item.id], 30 * DAY);
    }

    #[test]
    fn a_clock_set_back_neither_inflates_nor_rewinds() {
        let (item, mut log) = (item(), UsageLog::default());
        log.record(&item, None, Action::Open, 60 * DAY);
        log.record(&item, None, Action::Open, 30 * DAY);
        assert!((log.score(&item.id, 60 * DAY) - 1.5).abs() < 1e-12);
        assert_eq!(log.last_uses()[&item.id], 60 * DAY);
    }

    #[test]
    fn actions_and_fields_are_counted_apart() {
        let (item, mut log) = (item(), UsageLog::default());
        log.record(&item, Some("password"), Action::Copy, 0);
        log.record(&item, Some("username"), Action::Copy, 0);
        log.record(&item, Some("username"), Action::Copy, 0);
        assert_eq!(log.action_score(&item.id, Some("username"), Action::Copy, 0), 2.0);
        assert_eq!(log.action_score(&item.id, Some("password"), Action::Copy, 0), 1.0);
        assert_eq!(log.score(&item.id, 0), 3.0);
        assert_eq!(log.scores(0)[&item.id], 3.0);
        log.forget(&item.id);
        assert!(log.entries().is_empty());
    }

    #[test]
    fn a_value_passed_as_a_field_is_not_kept() {
        let (mut item, mut log) = (item(), UsageLog::default());
        item.set_value("token", Some(FieldValue::stored("s3cret-token")));
        log.record(&item, Some("hunter2"), Action::Copy, 1);
        log.record(&item, Some("token"), Action::Copy, 1);
        let saved = serde_json::to_string(&log).unwrap();
        assert!(!saved.contains("hunter2") && !saved.contains("s3cret-token"), "{saved}");
        assert_eq!(serde_json::from_str::<UsageLog>(&saved).unwrap(), log);
    }

    #[test]
    fn the_log_stays_bounded() {
        let mut log = UsageLog::default();
        let favorite = item();
        for _ in 0..3 {
            log.record(&favorite, None, Action::Open, 0);
        }
        for _ in 0..MAX_ENTRIES + 10 {
            log.record(&item(), None, Action::Open, 0);
        }
        assert_eq!(log.entries().len(), MAX_ENTRIES);
        assert_eq!(log.score(&favorite.id, 0), 3.0);

        let mut saved = serde_json::to_value(&log).unwrap();
        let entry = saved[0].clone();
        saved.as_array_mut().unwrap().extend(std::iter::repeat_n(entry, 100));
        assert_eq!(serde_json::from_value::<UsageLog>(saved).unwrap().entries().len(), MAX_ENTRIES);
    }

    #[test]
    fn every_action_is_found_by_its_name() {
        for action in Action::ALL {
            assert_eq!(Action::parse(action.name()), Some(action));
        }
        assert_eq!(Action::parse("fly"), None);
    }
}
