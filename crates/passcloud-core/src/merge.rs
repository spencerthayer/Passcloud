use std::collections::BTreeMap;

use zeroize::Zeroizing;

use crate::{Hlc, Item, Revision};

const HISTORY_LIMIT: usize = 20;

/// One result from two versions of an item, whichever order they arrive in. The newer edit wins and the
/// older one goes into its history, so nothing is lost without a trace, except by deleting.
pub(crate) fn merge(a: Item, b: Item) -> Item {
    // Equal times mean the same edit. Compare the contents anyway, so the result never depends on order.
    let text = |item: &Item| Zeroizing::new(serde_json::to_string(item).unwrap_or_default());
    let order = a.updated.cmp(&b.updated).then_with(|| text(&a).cmp(&text(&b)));
    let (mut newer, older) = if order.is_ge() { (a, b) } else { (b, a) };

    let purged = newer.purged.take().max(older.purged);
    let mut history: BTreeMap<Hlc, Revision> =
        older.history.into_iter().chain(newer.history.drain(..)).map(|r| (r.updated.clone(), r)).collect();
    if !older.deleted {
        history.insert(
            older.updated.clone(),
            Revision { updated: older.updated, title: older.title, fields: older.fields, extra: Default::default() },
        );
    }
    history.remove(&newer.updated);
    newer.history = history
        .into_values()
        .rev()
        .filter(|r| purged.as_ref().is_none_or(|purged| r.updated > *purged))
        .take(HISTORY_LIMIT)
        .collect();
    newer.settings = match (newer.settings.take(), older.settings) {
        (Some(newer), Some(older)) => Some(newer.merge(older)),
        (newer, older) => newer.or(older),
    };
    newer.created = newer.created.min(older.created);
    newer.purged = purged;
    newer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Secret, hlc::Clock};

    fn versions() -> Vec<Item> {
        let base = Item::kept("base", "", Secret::new("0"));
        let mut clock = Clock::new(1);
        (0..4)
            .map(|i| {
                let at = clock.tick(100 + i);
                let mut item =
                    Item { title: format!("v{i}"), updated: at.clone(), created: at.clone(), ..base.clone() };
                if i == 1 {
                    item = Item { deleted: true, purged: Some(at), title: String::new(), fields: Vec::new(), ..item };
                }
                item
            })
            .collect()
    }

    fn titles(item: &Item) -> Vec<&str> {
        item.history.iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn every_order_gives_the_same_result() {
        let v = versions();
        let expected = merge(merge(merge(v[0].clone(), v[1].clone()), v[2].clone()), v[3].clone());
        assert_eq!(expected.title, "v3");
        // v0 was deleted by v1, so it does not come back.
        assert_eq!(titles(&expected), ["v2"]);
        assert_eq!(expected.created, v[0].created);
        for a in 0..4 {
            for b in (0..4).filter(|b| *b != a) {
                for c in (0..4).filter(|c| *c != a && *c != b) {
                    let d = 6 - a - b - c;
                    let chain = merge(merge(merge(v[a].clone(), v[b].clone()), v[c].clone()), v[d].clone());
                    assert_eq!(chain, expected);
                    let pairs = merge(merge(v[a].clone(), v[b].clone()), merge(v[c].clone(), v[d].clone()));
                    assert_eq!(pairs, expected);
                }
            }
        }
        assert_eq!(merge(expected.clone(), expected.clone()), expected);
    }

    #[test]
    fn a_deletion_beats_older_edits_and_loses_to_newer_ones() {
        let v = versions();
        let gone = merge(v[1].clone(), v[0].clone());
        assert!(gone.deleted && gone.history.is_empty());
        assert!(!merge(v[1].clone(), v[2].clone()).deleted);
    }

    #[test]
    fn history_keeps_the_newest_twenty() {
        let mut clock = Clock::new(1);
        let base = Item::kept("x", "", Secret::new("0"));
        let merged = (0..30)
            .map(|i| Item { title: i.to_string(), updated: clock.tick(i), ..base.clone() })
            .reduce(merge)
            .unwrap();
        assert_eq!(merged.history.len(), 20);
        assert_eq!((titles(&merged)[0], titles(&merged)[19]), ("28", "9"));
    }
}
