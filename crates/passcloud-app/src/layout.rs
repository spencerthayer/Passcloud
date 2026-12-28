//! The layouts of a saved view (data architecture 6): the same records, arranged. [`App::rows`] is the
//! arrangement, so every app can walk it with the keys; a row's [`Card`] and the [`Layout`] are what an app
//! that paints with HTML draws besides. Nothing concealed is read for any of it.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
};

use passcloud_core::{Attachment, Display, FieldDef, FieldValue, Id, Item, Storage, View};
use serde::Serialize;
use serde_json::Value;

use crate::{
    App, Choice, Row, Side,
    attach::is_image,
    organize::{date_of, folder_label, folder_tree},
    present::{concealed, day_of, stored},
};

/// Each layout, and what its view sheet says it shows.
pub(crate) const LAYOUTS: [(&str, &str); 9] = [
    ("list", ""),
    ("table", ""),
    ("gallery", "A card for each record, with its first picture."),
    ("kanban", "A column for each choice of a field. Moving a card changes the field."),
    ("calendar", "Expiry, renewal and rotation dates, by month."),
    ("tree", "Records in their folders."),
    ("timeline", "When records were made and changed, and what has expired, newest first."),
    ("graph", "Which records link to which."),
    ("map", "A list of the coordinates records hold. No map is drawn, and nothing is sent anywhere."),
];

/// The colors a tag can have.
pub const TAG_COLORS: [&str; 8] = ["red", "orange", "yellow", "green", "blue", "violet", "pink", "gray"];
const TAG_KEY: &str = "tagColor:";

/// A timeline shows this many of the newest events.
const EVENTS: usize = 500;

/// What a row shows besides its title and side.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Card {
    /// A gallery card's fields, a record's links or its places.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<CardLine>,
    /// An image file for [`App::preview`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// `2027-03-01`, on a calendar or a timeline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    /// ``, `warn` or `bad`.
    pub tone: &'static str,
    /// How deep in the tree.
    pub depth: usize,
    /// The color of the first tag that has one.
    pub color: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardLine {
    pub text: String,
    /// The record it leads to.
    pub id: Option<String>,
}

/// What is around the rows of a layout other than a list or a table.
#[derive(Serialize)]
pub struct Layout {
    pub kind: &'static str,
    /// Said above the records: what is left out, or why there is nothing.
    pub note: String,
    /// The columns of a kanban board, in order. A row's group says which it is in.
    pub lanes: Vec<String>,
    /// The folders of a tree, parents before what is in them.
    pub folders: Vec<TreeFolder>,
    pub today: String,
}

#[derive(Serialize)]
pub struct TreeFolder {
    /// The group of the rows in it: `Work / Servers`.
    pub path: String,
    pub name: String,
    pub depth: usize,
}

/// A choice field a kanban board or a group can go by.
pub(crate) struct ChoiceField {
    pub id: String,
    pub label: String,
    pub choices: Vec<String>,
}

/// Whether a field picks one of its choices, and may be shown and changed openly.
fn choosable(def: &FieldDef) -> bool {
    def.storage() == Storage::Text
        && !def.options.choices.is_empty()
        && !def.repeated
        && !def.hidden
        && !def.read_only
        && !concealed(def)
}

fn date(day: i64) -> jiff::civil::Date {
    jiff::civil::date(1970, 1, 1).saturating_add(jiff::Span::new().days(day.clamp(-700_000, 2_900_000)))
}

/// `HH:MM`, where this device is.
fn time_of(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms as i64)
        .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string())
        .unwrap_or_default()
}

fn text_of(item: &Item, field: &str) -> String {
    stored(item, field).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// The points and codes a geographic value holds.
fn places(value: &Value) -> Vec<String> {
    match value {
        Value::String(code) if !code.is_empty() => vec![code.clone()],
        Value::Array(all) => all.iter().flat_map(places).collect(),
        Value::Object(point) => {
            let part = |name: &str| point.get(name).map(crate::present::readable);
            match (part("latitude"), part("longitude")) {
                (Some(latitude), Some(longitude)) if !latitude.is_empty() && !longitude.is_empty() => {
                    vec![format!("{latitude}, {longitude}")]
                }
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// One record's links to another, for the graph.
struct Edge {
    from: Id,
    to: Id,
    label: String,
}

impl App {
    /// How the view on screen is laid out: `list` without one, or for a layout this version lacks.
    pub fn layout_kind(&self) -> &'static str {
        let layout = self.current_view().map(|(_, view)| view.layout.as_str()).unwrap_or_default();
        LAYOUTS.iter().map(|(id, _)| *id).find(|id| *id == layout).unwrap_or("list")
    }

    /// The choice fields of the records a search finds: a `status` first, then those most records have.
    pub(crate) fn choice_fields(&self, query: &str) -> Vec<ChoiceField> {
        let Some(session) = &self.session else { return Vec::new() };
        // Every record of a schema has the same fields but for its own, so each schema is looked at once.
        let mut kinds: BTreeMap<&str, (&Item, usize)> = BTreeMap::new();
        let mut own: Vec<(&Item, usize)> = Vec::new();
        for hit in session.search(query, &self.context(&self.vault), &self.usage) {
            let Some(item) = session.get(&hit.item) else { continue };
            if item.custom.is_empty() {
                kinds.entry(&item.schema).or_insert((item, 0)).1 += 1;
            } else {
                own.push((item, 1));
            }
        }
        let mut all: Vec<(usize, ChoiceField)> = Vec::new();
        for (item, records) in kinds.into_values().chain(own) {
            for def in session.defs(item).iter().filter(|d| choosable(d)) {
                let at = all.iter().position(|(_, f)| f.id == def.id).unwrap_or_else(|| {
                    all.push((0, ChoiceField { id: def.id.clone(), label: def.label.clone(), choices: Vec::new() }));
                    all.len() - 1
                });
                let (count, field) = &mut all[at];
                *count += records;
                for choice in &def.options.choices {
                    if !field.choices.contains(choice) {
                        field.choices.push(choice.clone());
                    }
                }
            }
        }
        all.sort_by_key(|(records, field)| (field.id != "status", Reverse(*records)));
        all.into_iter().map(|(_, field)| field).collect()
    }

    /// The field a board goes by, if the records still have it.
    fn board(&self, view: &View) -> Option<ChoiceField> {
        let wanted = view.group.strip_prefix("field/")?;
        self.choice_fields(&view.query).into_iter().find(|f| f.id == wanted)
    }

    fn lane_none(field: &ChoiceField) -> String {
        format!("No {}", field.label.to_lowercase())
    }

    /// Turns the rows of a plain list into the layout of the view.
    pub(crate) fn arrange(&self, rows: Vec<Row>) -> Vec<Row> {
        let Some((_, view)) = self.current_view() else { return rows };
        match self.layout_kind() {
            "gallery" => self.gallery(rows),
            "kanban" => self.kanban(rows, view),
            "calendar" => self.calendar(rows),
            "tree" => self.tree(rows),
            "timeline" => self.timeline(rows),
            "graph" => self.graph(rows),
            "map" => self.map(rows),
            _ => rows,
        }
    }

    fn record(&self, row: &Row) -> Option<&Item> {
        let Choice::Saved(id) = &row.choice else { return None };
        self.session.as_ref()?.get(id)
    }

    fn collection(&self, item: &Item) -> String {
        self.session.as_ref().and_then(|s| s.schema(&item.schema)).map_or("Record", |s| &s.name).to_owned()
    }

    /// The first picture of a record that may be shown openly.
    fn picture_of(&self, item: &Item) -> Option<Attachment> {
        let session = self.session.as_ref()?;
        session
            .defs(item)
            .iter()
            .filter(|def| !def.hidden && !concealed(def))
            .filter_map(|def| stored(item, &def.id))
            .flat_map(Attachment::all_in)
            .find(|file| is_image(file) && !self.is_missing(file))
    }

    /// A gallery card's picture with this ID, for [`App::preview`].
    pub(crate) fn gallery_file(&self, id: &Id) -> Option<Attachment> {
        if self.layout_kind() != "gallery" {
            return None;
        }
        let items = self.session.as_ref()?.items();
        items.into_iter().filter_map(|item| self.picture_of(item)).find(|file| file.id == *id)
    }

    fn gallery(&self, mut rows: Vec<Row>) -> Vec<Row> {
        for row in &mut rows {
            let Some(item) = self.record(row) else { continue };
            let Some(session) = &self.session else { continue };
            let lines = session
                .defs(item)
                .iter()
                .filter(|def| !def.hidden && !concealed(def) && !def.is_secret())
                .filter(|def| !matches!(crate::shape::shape(def), crate::shape::Shape::Files { .. }))
                .filter(|def| item.value(&def.id).is_some())
                .filter_map(|def| {
                    let value = self.cell(&item.id, &def.id);
                    let first: String = value.lines().next()?.chars().take(60).collect();
                    (!first.is_empty() && first != item.title)
                        .then(|| CardLine { text: format!("{}: {first}", def.label), id: None })
                })
                .take(3)
                .collect();
            row.card.lines = lines;
            row.card.image = self.picture_of(item).map(|file| file.id.to_string());
            row.side = Side::Of(self.collection(item));
        }
        rows
    }

    fn kanban(&self, rows: Vec<Row>, view: &View) -> Vec<Row> {
        let Some(field) = self.board(view) else { return Vec::new() };
        let none = Self::lane_none(&field);
        let mut placed: Vec<(usize, Row)> = Vec::new();
        for mut row in rows {
            let Some(item) = self.record(&row) else { continue };
            let Some(session) = &self.session else { continue };
            if !session.defs(item).iter().any(|d| d.id == field.id && choosable(d)) {
                continue;
            }
            let value = text_of(item, &field.id);
            row.side = Side::Of(self.collection(item));
            let at = field.choices.iter().position(|c| *c == value).unwrap_or(field.choices.len());
            row.group = if value.is_empty() { none.clone() } else { value };
            placed.push((at, row));
        }
        placed.sort_by(|a, b| (a.0, &a.1.group).cmp(&(b.0, &b.1.group)));
        placed.into_iter().map(|(_, row)| row).collect()
    }

    /// Moves a card of the board to another column, which changes its field.
    pub fn move_card(&mut self, id: &str, lane: &str) {
        let Ok(id) = id.parse::<Id>() else { return };
        let Some((_, view)) = self.current_view().filter(|_| self.layout_kind() == "kanban") else { return };
        let Some(field) = self.board(view) else { return };
        let Some(mut item) = self.session.as_ref().and_then(|s| s.get(&id)).cloned() else { return };
        let def = self.session.as_ref().and_then(|s| s.defs(&item).into_iter().find(|d| d.id == field.id));
        let Some(def) = def.filter(choosable) else {
            return self.complain(format!("{} can't be changed here.", field.label));
        };
        let value = if lane == Self::lane_none(&field) {
            None
        } else if def.options.choices.iter().any(|c| c == lane) {
            Some(FieldValue::stored(lane))
        } else {
            return self.complain(format!("{lane} is not one of the choices of {}.", item.title));
        };
        if text_of(&item, &field.id) == value.as_ref().map_or("", |_| lane) {
            return;
        }
        item.set_value(&field.id, value);
        let said = format!("Moved {} to {lane}.", item.title);
        if self.store(item) {
            self.say(said);
            self.select(Some(Choice::Saved(id)));
        }
    }

    /// Moves the selected card one column along.
    pub(crate) fn shift_card(&mut self, forward: bool) {
        let Some((_, view)) = self.current_view().filter(|_| self.layout_kind() == "kanban") else { return };
        let Some(field) = self.board(view) else { return };
        let Some(item) = self.item() else { return };
        let mut lanes = field.choices.clone();
        lanes.push(Self::lane_none(&field));
        let value = text_of(item, &field.id);
        let at = lanes.iter().position(|l| *l == value).unwrap_or(lanes.len() - 1);
        let next = if forward { at + 1 } else { at.wrapping_sub(1) };
        if let Some(lane) = lanes.get(next) {
            let id = item.id.to_string();
            self.move_card(&id, lane);
        }
    }

    /// The expiry, renewal and rotation dates of a record: the day, and what it is.
    pub(crate) fn dues(&self, item: &Item) -> Vec<(i64, String)> {
        let Some(session) = &self.session else { return Vec::new() };
        let mut all = Vec::new();
        for def in session.defs(item) {
            let storage = def.storage();
            let dated = matches!(storage, Storage::Date | Storage::Month | Storage::DateTime);
            let due = matches!(def.display(), Display::Expiry | Display::Countdown)
                || def.kind == "reminder"
                || def.id.contains("rotation");
            if !dated || !due || def.hidden || concealed(&def) {
                continue;
            }
            let entries = match stored(item, &def.id) {
                Some(Value::Array(entries)) => entries.iter().filter_map(Value::as_str).collect(),
                Some(Value::String(text)) => vec![text.as_str()],
                _ => Vec::new(),
            };
            all.extend(entries.into_iter().filter_map(day_of).map(|day| (day, def.label.clone())));
        }
        if let Some(day) = session.rotation_due(item, &session.policy()) {
            all.push((day, "Rotation due".into()));
        }
        all
    }

    fn calendar(&self, rows: Vec<Row>) -> Vec<Row> {
        let Some(session) = &self.session else { return Vec::new() };
        let today = self.today();
        let warning = i64::from(session.policy().expiry_warning_days);
        let mut dated: Vec<(i64, Row)> = Vec::new();
        for row in rows {
            let Some(item) = self.record(&row) else { continue };
            for (day, what) in self.dues(item) {
                let on = date(day);
                let tone = match day - today {
                    ..0 => "bad",
                    left if left <= warning => "warn",
                    _ => "",
                };
                let card = Card { day: Some(on.to_string()), tone, color: row.card.color, ..Card::default() };
                let group = on.strftime("%B %Y").to_string();
                let side = Side::Of(format!("{} · {what}", on.day()));
                dated.push((day, Row { choice: row.choice.clone(), group, title: row.title.clone(), side, card }));
            }
        }
        dated.sort_by(|a, b| (a.0, &a.1.title).cmp(&(b.0, &b.1.title)));
        dated.into_iter().map(|(_, row)| row).collect()
    }

    /// Records under their folders, the folders in the order of the tree and the unfiled last.
    fn tree(&self, rows: Vec<Row>) -> Vec<Row> {
        let Some(session) = &self.session else { return Vec::new() };
        let order: HashMap<&Id, (usize, usize)> =
            folder_tree(session).into_iter().enumerate().map(|(at, (depth, f))| (&f.id, (at, depth))).collect();
        let mut placed: Vec<(usize, Row)> = rows
            .into_iter()
            .map(|mut row| {
                let folder = self.record(&row).and_then(|item| item.folder.as_ref());
                let found = folder.and_then(|f| order.get(f).map(|&at| (f, at)));
                let (at, depth, group) = match found {
                    Some((folder, (at, depth))) => (at, depth + 1, folder_label(session, folder)),
                    None => (usize::MAX, 1, "No folder".into()),
                };
                if let Some(item) = self.record(&row) {
                    row.side = Side::Of(self.collection(item));
                }
                (row.group, row.card.depth) = (group, depth);
                (at, row)
            })
            .collect();
        placed.sort_by_key(|(at, _)| *at);
        placed.into_iter().map(|(_, row)| row).collect()
    }

    /// What happened to a record, newest first: when, and what.
    fn events(&self, item: &Item) -> Vec<(u64, String)> {
        let Some(session) = &self.session else { return Vec::new() };
        let defs = session.defs(item);
        let label =
            |id: &str| defs.iter().find(|d| d.id == id).map_or_else(|| id.to_owned(), |d| d.label.to_lowercase());
        let states: Vec<(u64, &str, &[passcloud_core::Field])> =
            std::iter::once((item.updated.ms, item.title.as_str(), item.fields.as_slice()))
                .chain(item.history.iter().map(|r| (r.updated.ms, r.title.as_str(), r.fields.as_slice())))
                .collect();
        let mut all = Vec::new();
        for pair in states.windows(2) {
            let ((at, title, after), (_, was_title, before)) = (pair[0], pair[1]);
            let mut changed: Vec<String> = Vec::new();
            if title != was_title {
                changed.push("title".into());
            }
            for field in after.iter().chain(before) {
                let held =
                    |all: &[passcloud_core::Field]| all.iter().find(|f| f.id == field.id).map(|f| f.value.clone());
                let name = label(&field.id);
                if held(after) != held(before) && !changed.contains(&name) {
                    changed.push(name);
                }
            }
            let what = if changed.is_empty() { "organized".into() } else { format!("changed {}", changed.join(", ")) };
            all.push((at, what));
        }
        let oldest = states.last().map_or(item.updated.ms, |state| state.0);
        // History is kept only so far back: then the oldest kept is a change, not the making.
        if oldest > item.created.ms {
            all.push((oldest, "changed".into()));
        }
        all.push((item.created.ms, "created".into()));
        all
    }

    fn timeline(&self, rows: Vec<Row>) -> Vec<Row> {
        let today = self.today();
        let mut events: Vec<(i64, u64, Row)> = Vec::new();
        for row in rows {
            let Some(item) = self.record(&row) else { continue };
            let changes = self.events(item).into_iter().map(|(ms, what)| {
                let day = day_of(&date_of(ms)).unwrap_or_default();
                (day, ms, format!("{} · {what}", time_of(ms)), "")
            });
            let lapsed = self
                .dues(item)
                .into_iter()
                .filter(|(day, _)| *day < today)
                .map(|(day, what)| (day, day.max(0) as u64 * 86_400_000, format!("{what} passed"), "bad"));
            for (day, ms, what, tone) in changes.chain(lapsed) {
                let on = date(day).to_string();
                let card = Card { day: Some(on.clone()), tone, color: row.card.color, ..Card::default() };
                let (choice, title) = (row.choice.clone(), row.title.clone());
                events.push((day, ms, Row { choice, group: on, title, side: Side::Of(what), card }));
            }
        }
        events.sort_by_key(|&(day, ms, _)| Reverse((day, ms)));
        events.truncate(EVENTS);
        events.into_iter().map(|(.., row)| row).collect()
    }

    /// Every link between two records that may be shown openly.
    fn edges(&self) -> Vec<Edge> {
        let Some(session) = &self.session else { return Vec::new() };
        let mut all = Vec::new();
        for item in session.items() {
            if !item.fields.iter().any(|f| matches!(f.value, FieldValue::Reference { .. })) {
                continue;
            }
            for def in session.defs(item).iter().filter(|d| !d.hidden && !concealed(d)) {
                let Some(FieldValue::Reference { to }) = item.value(&def.id) else { continue };
                let known = to.iter().filter(|l| session.get(&l.item).is_some_and(|other| other.trashed.is_none()));
                all.extend(known.map(|l| Edge { from: item.id.clone(), to: l.item.clone(), label: def.label.clone() }));
            }
        }
        all
    }

    /// Records that have links, the ones linked together next to each other under the one with most.
    fn graph(&self, rows: Vec<Row>) -> Vec<Row> {
        let Some(session) = &self.session else { return Vec::new() };
        let edges = self.edges();
        let mut near: BTreeMap<&Id, Vec<&Edge>> = BTreeMap::new();
        for edge in &edges {
            near.entry(&edge.from).or_default().push(edge);
            near.entry(&edge.to).or_default().push(edge);
        }
        let title = |id: &Id| session.get(id).map_or_else(String::new, |item| item.title.clone());
        // Each record's group of linked records: its size, the title of the one with most links, and that one.
        let mut groups: HashMap<&Id, (usize, String, &Id)> = HashMap::new();
        for start in near.keys() {
            if groups.contains_key(start) {
                continue;
            }
            let mut seen = BTreeSet::from([*start]);
            let mut left = vec![*start];
            while let Some(id) = left.pop() {
                for edge in &near[id] {
                    for next in [&edge.from, &edge.to] {
                        if seen.insert(next) {
                            left.push(next);
                        }
                    }
                }
            }
            let hub = seen.iter().copied().max_by_key(|id| (near[id].len(), Reverse(title(id)))).unwrap_or(start);
            let group = (seen.len(), title(hub), hub);
            groups.extend(seen.iter().map(|id| (*id, group.clone())));
        }
        // Sorted by the size of the group, then its name, then how many links the record has.
        let mut placed = Vec::new();
        for mut row in rows {
            let Choice::Saved(id) = row.choice.clone() else { continue };
            let Some(links) = near.get(&id) else { continue };
            let (size, hub_title, _) = &groups[&id];
            row.card.lines = links
                .iter()
                .enumerate()
                .map(|(at, edge)| {
                    let branch = if at + 1 == links.len() { "└" } else { "├" };
                    let (other, text) = if edge.from == id {
                        (&edge.to, format!("{branch}─▶ {}: {}", edge.label, title(&edge.to)))
                    } else {
                        (&edge.from, format!("{branch}◀─ {} · {}", title(&edge.from), edge.label))
                    };
                    CardLine { text, id: Some(other.to_string()) }
                })
                .collect();
            row.group = format!("{hub_title} and {} linked", size - 1);
            row.side = Side::Of(plural(links.len(), "link", "links"));
            placed.push(((Reverse(*size), hub_title.clone(), Reverse(links.len())), row));
        }
        placed.sort_by(|a, b| a.0.cmp(&b.0));
        placed.into_iter().map(|(_, row)| row).collect()
    }

    fn map(&self, rows: Vec<Row>) -> Vec<Row> {
        let Some(session) = &self.session else { return Vec::new() };
        rows.into_iter()
            .filter_map(|mut row| {
                let item = self.record(&row)?;
                let mut first = None;
                let mut lines = Vec::new();
                for def in session.defs(item) {
                    let geographic =
                        def.display() == Display::Map || matches!(def.kind.as_str(), "geohash" | "plus-code");
                    if !geographic || def.hidden || concealed(&def) {
                        continue;
                    }
                    for place in stored(item, &def.id).map(places).unwrap_or_default() {
                        first.get_or_insert_with(|| place.clone());
                        lines.push(CardLine { text: format!("{}: {place}", def.label), id: None });
                    }
                }
                row.side = Side::Of(first?);
                row.card.lines = lines;
                Some(row)
            })
            .collect()
    }

    /// What goes around the rows of the layout on screen. `None` for a list or a table.
    pub(crate) fn layout_screen(&self, rows: &[Row]) -> Option<Layout> {
        let kind = self.layout_kind();
        if matches!(kind, "list" | "table") {
            return None;
        }
        let (_, view) = self.current_view()?;
        let session = self.session.as_ref()?;
        let mut layout = Layout {
            kind,
            note: String::new(),
            lanes: Vec::new(),
            folders: Vec::new(),
            today: date(self.today()).to_string(),
        };
        // Records the search finds that the layout has nothing to show for.
        let found = || session.search(&view.query, &self.context(&self.vault), &self.usage).len();
        let shown = || rows.iter().map(|row| &row.choice).map(|c| format!("{c:?}")).collect::<BTreeSet<_>>().len();
        let left_out = |why: &str| match found().saturating_sub(shown()) {
            0 => String::new(),
            n => format!("{} {why}", plural(n, "record", "records")),
        };
        match kind {
            "kanban" => match self.board(view) {
                Some(field) => {
                    layout.lanes = field.choices.clone();
                    for row in rows {
                        if !layout.lanes.contains(&row.group) {
                            layout.lanes.push(row.group.clone());
                        }
                    }
                    let none = Self::lane_none(&field);
                    if !layout.lanes.contains(&none) {
                        layout.lanes.push(none);
                    }
                    layout.note = left_out(&format!("without the {} field not shown.", field.label));
                }
                None => layout.note = "None of these records has the choice field of this board.".into(),
            },
            "calendar" => layout.note = left_out("with no expiry, renewal or rotation date not shown."),
            "graph" => layout.note = left_out("with no links not shown."),
            "map" => {
                layout.note = format!(
                    "Coordinates only: no map is drawn, and nothing is sent to a map provider. {}",
                    left_out("with no coordinates not shown.")
                );
            }
            "tree" => {
                // Empty folders too, unless something is being searched for.
                let all = self.prompt.text().is_empty();
                for (depth, folder) in folder_tree(session) {
                    let path = folder_label(session, &folder.id);
                    let inside = format!("{path} / ");
                    if all || rows.iter().any(|r| r.group == path || r.group.starts_with(&inside)) {
                        layout.folders.push(TreeFolder { path, name: folder.title.clone(), depth });
                    }
                }
            }
            _ => {}
        }
        Some(layout)
    }

    /// The color of each tag that has one. Kept with the vault's settings, so every device agrees.
    pub fn tag_colors(&self) -> BTreeMap<String, &'static str> {
        let Some(session) = &self.session else { return BTreeMap::new() };
        session
            .settings()
            .extra
            .iter()
            .filter_map(|(key, value)| {
                let color = TAG_COLORS.into_iter().find(|c| value.as_str() == Some(c))?;
                Some((key.strip_prefix(TAG_KEY)?.to_owned(), color))
            })
            .collect()
    }

    /// Gives a tag a color, or takes it away with an empty one.
    pub(crate) fn set_tag_color(&mut self, tag: &str, color: &str) {
        let now = self.now_ms();
        let Some(session) = &mut self.session else { return };
        let key = format!("{TAG_KEY}{tag}");
        // Kept even when empty, so that another device's color does not come back.
        let save = self.dir.save_settings(
            session,
            |settings| {
                settings.extra.insert(key, color.into());
            },
            now,
        );
        match save {
            Ok(()) => self.say(match color {
                "" => format!("#{tag} has no color now."),
                color => format!("#{tag} is now {color}."),
            }),
            Err(e) => self.complain(e.to_string()),
        }
    }
}
