//! A sheet: a column of controls to fill in, which every app paints and drives the same way. The record
//! editor, the collection builder, views and folders are all sheets.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::{
    App,
    builder::{FieldDraft, SchemaDraft},
    dialogs::{Confirm, Dialog},
    fieldshare::ShareDraft,
    generator::GeneratorDraft,
    health::PolicyDraft,
    input::Input,
    key::Key,
    organize::{FolderDraft, ViewDraft},
    record::RecordDraft,
    transfer::ImportDraft,
    vaults::VaultDraft,
};

/// What a control is, for a painter to draw.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Heading,
    Note,
    #[default]
    Text,
    /// Several lines.
    Area,
    Number,
    /// A number on a line, from `range`.
    Slider,
    Toggle,
    /// All of `options` side by side, one chosen.
    Radio,
    /// One of `options`, picked from a list.
    Select,
    /// Done or not, with text of its own if it is `text`.
    Check,
    Date,
    Time,
    Month,
    /// Opens a list to pick from: records, folders, types.
    Open,
    Button,
    Readonly,
    /// An attached file: pressing it saves a copy, `edit` chooses another in its place.
    File,
}

/// One line of a sheet.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    /// Names it, in what is sent back.
    pub key: String,
    pub kind: Kind,
    pub label: String,
    /// Empty for a concealed value that is not on show.
    pub value: String,
    pub hint: String,
    pub help: String,
    pub options: Vec<String>,
    /// For toggles and checks.
    pub on: Option<bool>,
    /// Least, most and step of a slider.
    pub range: Option<[f64; 3]>,
    pub error: Option<String>,
    pub secret: bool,
    /// Whether a concealed control holds something.
    pub filled: bool,
    pub revealed: bool,
    pub required: bool,
    /// Can be removed, changed or moved; a value can be generated.
    pub remove: bool,
    pub edit: bool,
    pub moves: bool,
    pub generate: bool,
    /// A color to paint beside it.
    pub swatch: Option<String>,
    /// Bumped when the value changed other than by typing, so that a field drops what was typed.
    pub rev: u32,
    /// An image file to show, by its ID.
    pub preview: Option<String>,
    pub live: bool,
    /// How far it is indented.
    pub depth: u8,
}

impl Control {
    pub(crate) fn new(key: impl Into<String>, kind: Kind, label: impl Into<String>) -> Self {
        Self { key: key.into(), kind, label: label.into(), ..Self::default() }
    }

    pub(crate) fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    /// Whether the keys can stop on it.
    fn selectable(&self) -> bool {
        match self.kind {
            Kind::Note => false,
            Kind::Heading => self.remove || self.edit || self.moves,
            _ => true,
        }
    }

    fn whole_number(&self) -> bool {
        self.kind == Kind::Number && self.range.is_some()
    }

    /// Whether letters go into it.
    pub fn types(&self) -> bool {
        match self.kind {
            Kind::Text | Kind::Area | Kind::Number | Kind::Date | Kind::Time | Kind::Month => true,
            // A checklist entry has words of its own.
            Kind::Check => !self.hint.is_empty(),
            _ => false,
        }
    }
}

/// What a click or key does to a control.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Focus,
    Text(String),
    /// A choice made: an option, or `true` and `false`.
    Set(String),
    Step(bool),
    Press,
    Remove,
    Edit,
    Reveal,
    Generate,
    Check,
    Move(bool),
}

/// What a sheet edits.
pub(crate) enum Body {
    Record(Box<RecordDraft>),
    Field(Box<FieldDraft>),
    Collection(Box<SchemaDraft>),
    View(Box<ViewDraft>),
    Folder(FolderDraft),
    Generator(Box<GeneratorDraft>),
    Policy(Box<PolicyDraft>),
    Import(Box<ImportDraft>),
    Vault(VaultDraft),
    Share(Box<ShareDraft>),
}

/// What a control asks for beyond the sheet itself.
pub(crate) enum Next {
    Stay,
    /// Opens a dialog over the sheet.
    Over(Box<Dialog>),
}

impl Next {
    pub(crate) fn over(dialog: Dialog) -> Self {
        Self::Over(Box::new(dialog))
    }
}

pub struct Sheet {
    pub(crate) body: Body,
    /// The key of the live control.
    pub(crate) at: String,
    /// What is being typed into the live control.
    pub input: Input,
    pub problem: Option<String>,
    pub(crate) errors: BTreeMap<String, String>,
    revealed: BTreeSet<String>,
    revs: BTreeMap<String, u32>,
    pub(crate) dirty: bool,
}

impl Sheet {
    pub(crate) fn new(app: &App, body: Body) -> Self {
        let mut sheet = Self {
            body,
            at: String::new(),
            input: Input::default(),
            problem: None,
            errors: BTreeMap::new(),
            revealed: BTreeSet::new(),
            revs: BTreeMap::new(),
            dirty: false,
        };
        if let Some(first) = sheet.body.controls(app).into_iter().find(|c| c.selectable()) {
            sheet.focus(app, &first.key);
        }
        sheet
    }

    pub fn title(&self) -> String {
        match &self.body {
            Body::Record(draft) => draft.heading(),
            Body::Field(draft) => draft.heading(),
            Body::Collection(draft) => draft.heading(),
            Body::View(draft) => draft.heading(),
            Body::Folder(draft) => draft.heading(),
            Body::Generator(draft) => draft.heading(),
            Body::Policy(_) => "Security policy".into(),
            Body::Import(draft) => draft.heading(),
            Body::Vault(_) => "New vault".into(),
            Body::Share(_) => "Share fields".into(),
        }
    }

    pub fn note(&self) -> &'static str {
        match &self.body {
            Body::Record(draft) => draft.note(),
            Body::Collection(_) => "A collection is the shape of its records. Exporting it shares no record.",
            Body::View(_) => "A saved search, with how it is laid out.",
            Body::Policy(_) => "What counts as a problem. Kept in the vault, so every device agrees.",
            Body::Import(_) => "Nothing is saved until you choose to import.",
            Body::Vault(_) => "A vault of its own, with its own master password.",
            Body::Share(_) => "",
            Body::Field(_) | Body::Folder(_) | Body::Generator(_) => "",
        }
    }

    /// The controls as they are painted: concealed values left out, problems beside their fields.
    pub fn controls(&self, app: &App) -> Vec<Control> {
        let mut all = self.body.controls(app);
        for control in &mut all {
            control.rev = self.revs.get(&control.key).copied().unwrap_or(0);
            if let Some(error) = self.errors.get(&control.key) {
                control.error = Some(error.clone());
            }
            control.live = control.key == self.at;
            control.filled = !control.value.is_empty();
            control.revealed = control.secret && self.revealed.contains(&control.key);
            if control.secret && !control.revealed {
                control.value.zeroize();
                control.swatch = None;
                control.preview = None;
                // For a choice, whether it is on is the value. An entry with words of its own only says it is done.
                if control.kind != Kind::Check || control.hint.is_empty() {
                    control.on = None;
                }
            }
        }
        all
    }

    fn control(&self, app: &App, key: &str) -> Option<Control> {
        self.body.controls(app).into_iter().find(|c| c.key == key)
    }

    /// Makes a control live, and loads what typing changes.
    pub(crate) fn focus(&mut self, app: &App, key: &str) {
        let Some(control) = self.control(app, key).filter(|c| c.selectable()) else { return };
        // A concealed value not yet retyped stays out of the field: typing replaces it.
        let kept = control.secret
            && !self.revealed.contains(key)
            && self.body.original(key).is_some_and(|was| was == control.value);
        self.input = Input::new(if kept { "" } else { &control.value });
        self.at = control.key;
    }

    fn bump(&mut self, app: &App, key: &str) {
        *self.revs.entry(key.to_owned()).or_default() += 1;
        if self.at == key {
            self.focus(app, key);
        }
    }

    fn step_focus(&mut self, app: &App, by: isize) {
        let keys: Vec<String> =
            self.body.controls(app).into_iter().filter(Control::selectable).map(|c| c.key).collect();
        if keys.is_empty() {
            return;
        }
        let at = keys.iter().position(|k| *k == self.at).unwrap_or(0);
        let next = (at as isize + by).rem_euclid(keys.len() as isize) as usize;
        self.focus(app, &keys[next]);
    }

    fn changed(&mut self, key: &str) {
        // Leaving the generator loses nothing that was wanted.
        self.dirty = !matches!(self.body, Body::Generator(_));
        self.problem = None;
        self.errors.remove(key);
    }

    /// Takes in typed text.
    fn typed(&mut self, app: &mut App, control: &Control, text: &str) {
        if control.whole_number() && !text.bytes().all(|b| b.is_ascii_digit()) {
            self.bump(app, &control.key);
            return;
        }
        let keep = control.secret && !self.revealed.contains(&control.key) && text.is_empty();
        let was = keep.then(|| self.body.original(&control.key)).flatten();
        self.body.set(app, &control.key, was.as_deref().unwrap_or(text));
        self.changed(&control.key);
    }

    fn set(&mut self, app: &mut App, key: &str, value: &str) {
        self.body.set(app, key, value);
        self.changed(key);
        self.bump(app, key);
    }

    /// Moves a radio, select, toggle or slider one step.
    fn step(&mut self, app: &mut App, control: &Control, forward: bool) {
        let value = match control.kind {
            Kind::Toggle => (!control.on.unwrap_or(false)).to_string(),
            Kind::Radio | Kind::Select => {
                let count = control.options.len();
                if count == 0 {
                    return;
                }
                let at = control.options.iter().position(|o| *o == control.value);
                let next = match at {
                    Some(at) => (at + if forward { 1 } else { count - 1 }) % count,
                    None if forward => 0,
                    None => count - 1,
                };
                control.options[next].clone()
            }
            Kind::Slider | Kind::Number if control.range.is_some() => {
                let [min, max, step] = control.range.unwrap_or([0.0, 100.0, 1.0]);
                let now = control.value.parse::<f64>().ok();
                let next = now.map_or(min, |n| if forward { n + step } else { n - step });
                // Off the low end it says nothing again.
                if !control.whole_number() && !forward && now.is_some_and(|n| n <= min) {
                    String::new()
                } else {
                    next.clamp(min, max).to_string()
                }
            }
            _ => return,
        };
        self.set(app, &control.key, &value);
    }

    fn reveal(&mut self, app: &mut App, key: &str) {
        let Some(control) = self.control(app, key).filter(|c| c.secret) else { return };
        if !self.revealed.remove(&control.key) {
            if self.body.restricted(key) && !app.is_verified() {
                app.ask_again(crate::records::Pending::Sheet(key.to_owned()));
                return;
            }
            self.revealed.insert(control.key.clone());
        }
        self.bump(app, key);
    }

    pub(crate) fn conceal(&mut self) {
        for key in std::mem::take(&mut self.revealed) {
            *self.revs.entry(key).or_default() += 1;
        }
    }

    pub(crate) fn show(&mut self, app: &App, key: &str) {
        self.revealed.insert(key.to_owned());
        self.bump(app, key);
    }

    fn press(&mut self, app: &mut App, control: &Control) -> Next {
        if control.key == "save" {
            self.save(app);
            return Next::Stay;
        }
        let before = self.body.controls(app).len();
        let next = self.body.press(app, &control.key);
        if self.body.controls(app).len() != before {
            self.dirty = true;
            // Onto what was just added.
            if control.key.starts_with("add/") || control.key.starts_with("gen/") {
                let all = self.body.controls(app);
                let at = all.iter().position(|c| c.key == control.key).unwrap_or(all.len());
                // How a new website is matched comes after the website itself.
                let added = |c: &&Control| c.selectable() && !c.key.starts_with("match/");
                let new = all[..at].iter().rev().find(added).map(|c| c.key.clone());
                if let Some(new) = new {
                    self.focus(app, &new);
                }
            }
        }
        next
    }

    /// Enter and clicks on a control.
    fn activate(&mut self, app: &mut App, control: &Control) -> Next {
        match control.kind {
            Kind::Button | Kind::Open | Kind::File => return self.press(app, control),
            Kind::Select => return Next::over(Dialog::choice(control)),
            Kind::Toggle | Kind::Radio => self.step(app, control, true),
            Kind::Check => self.check(app, &control.key),
            Kind::Area => {
                self.input.newline();
                let text = self.input.text().to_owned();
                self.typed(app, control, &text);
            }
            Kind::Heading if control.edit => return self.edit(app, &control.key),
            _ => self.step_focus(app, 1),
        }
        Next::Stay
    }

    fn check(&mut self, app: &mut App, key: &str) {
        self.body.check(key);
        self.changed(key);
        self.bump(app, key);
    }

    fn remove(&mut self, app: &mut App, key: &str) {
        let Some(control) = self.control(app, key).filter(|c| c.remove) else { return };
        let keys: Vec<String> =
            self.body.controls(app).into_iter().filter(Control::selectable).map(|c| c.key).collect();
        let at = keys.iter().position(|k| *k == control.key).unwrap_or(0);
        self.body.remove(&control.key);
        self.errors.clear();
        self.changed(key);
        // Lines that moved up hold other values than what was typed into their fields.
        for control in self.body.controls(app) {
            *self.revs.entry(control.key).or_default() += 1;
        }
        self.revealed.clear();
        let left: Vec<String> =
            self.body.controls(app).into_iter().filter(Control::selectable).map(|c| c.key).collect();
        if let Some(key) = left.get(at.min(left.len().saturating_sub(1))) {
            let key = key.clone();
            self.focus(app, &key);
        }
    }

    fn edit(&mut self, app: &mut App, key: &str) -> Next {
        self.body.edit(app, key)
    }

    /// Opens the generator for a control, or for one that needs no options fills it in.
    fn generate(&mut self, app: &mut App, key: &str) -> Next {
        if !self.control(app, key).is_some_and(|c| c.generate) {
            return Next::Stay;
        }
        let before = self.body.value(key);
        let next = self.body.press(app, &format!("generate/{key}"));
        if self.body.value(key) != before {
            self.changed(key);
            self.bump(app, key);
        }
        next
    }

    fn move_line(&mut self, app: &mut App, key: &str, forward: bool) {
        if !self.control(app, key).is_some_and(|c| c.moves) {
            return;
        }
        if let Some(new) = self.body.move_line(key, forward) {
            self.dirty = true;
            self.focus(app, &new);
        }
    }

    /// Fills in what was picked from a list opened over the sheet.
    pub(crate) fn picked(&mut self, app: &mut App, key: &str, value: &str) {
        self.set(app, key, value);
    }

    /// After a file was attached: goes to it.
    pub(crate) fn attached(&mut self, app: &App, key: &str) {
        self.changed(key);
        for control in self.body.controls(app) {
            *self.revs.entry(control.key).or_default() += 1;
        }
        self.focus(app, key);
    }

    /// After a change from a sheet or list opened over this one.
    pub(crate) fn touched(&mut self, app: &App, key: &str) {
        self.changed(key);
        self.bump(app, key);
    }

    pub(crate) fn save(&mut self, app: &mut App) {
        match self.body.save(app) {
            Ok(()) => {
                // Saved, so there is nothing left to discard.
                self.dirty = false;
                self.problem = None;
                self.at = SAVED.into();
            }
            Err(Failed { problem, fields }) => {
                self.problem = Some(problem);
                self.errors = fields;
                let first = self.body.controls(app).into_iter().find(|c| self.errors.contains_key(&c.key));
                if let Some(first) = first {
                    self.focus(app, &first.key);
                }
            }
        }
    }

    /// Puts the sheet back over the app, unless it was saved.
    fn keep(self, app: &mut App, next: Next) {
        if self.at == SAVED {
            // A form may have opened another over itself meanwhile.
            if app.dialog.is_none() {
                app.dialog = app.below.pop();
            }
            return;
        }
        match next {
            Next::Stay => {
                if app.dialog.is_none() {
                    app.dialog = Some(Dialog::Sheet(self));
                } else {
                    app.below.push(Dialog::Sheet(self));
                }
            }
            Next::Over(dialog) => {
                app.below.push(Dialog::Sheet(self));
                app.dialog = Some(*dialog);
            }
        }
    }

    pub(crate) fn key(mut self, app: &mut App, key: Key) {
        let control = self.control(app, &self.at);
        let next = match (key, control) {
            (Key::Esc, _) => {
                if self.dirty {
                    app.below.push(Dialog::Sheet(self));
                    app.dialog = Some(Dialog::Confirm(Confirm::discard()));
                } else {
                    app.dialog = app.below.pop();
                }
                return;
            }
            (Key::Ctrl('s'), _) => {
                self.save(app);
                Next::Stay
            }
            (Key::Up | Key::BackTab, _) => {
                self.step_focus(app, -1);
                Next::Stay
            }
            (Key::Down | Key::Tab, _) => {
                self.step_focus(app, 1);
                Next::Stay
            }
            (_, None) => Next::Stay,
            (Key::Ctrl('o'), Some(c)) => {
                self.reveal(app, &c.key);
                Next::Stay
            }
            (Key::Ctrl('g'), Some(_)) if matches!(self.body, Body::Generator(_)) => {
                self.press_again(app);
                Next::Stay
            }
            (Key::Ctrl('g'), Some(c)) => self.generate(app, &c.key),
            (Key::Ctrl('d'), Some(c)) => {
                self.remove(app, &c.key);
                Next::Stay
            }
            (Key::Ctrl('e'), Some(c)) if c.edit => self.edit(app, &c.key),
            (Key::Ctrl('k'), Some(c)) if c.kind == Kind::Check => {
                self.check(app, &c.key);
                Next::Stay
            }
            (Key::Enter, Some(c)) if c.kind == Kind::Check && c.types() => {
                self.step_focus(app, 1);
                Next::Stay
            }
            (Key::Enter, Some(c)) => self.activate(app, &c),
            (Key::Char(' '), Some(c)) if matches!(c.kind, Kind::Toggle | Kind::Check) && !c.types() => {
                self.activate(app, &c)
            }
            (Key::Left | Key::Right, Some(c))
                if c.whole_number() || matches!(c.kind, Kind::Toggle | Kind::Radio | Kind::Select | Kind::Slider) =>
            {
                self.step(app, &c, key == Key::Right);
                Next::Stay
            }
            (Key::Left | Key::Right, Some(c)) if c.moves && !c.types() => {
                self.move_line(app, &c.key, key == Key::Right);
                Next::Stay
            }
            (_, Some(c)) if c.types() => {
                let before = Input::new(self.input.text());
                if self.input.key(key) && self.input.text() != before.text() {
                    let text = self.input.text().to_owned();
                    self.typed(app, &c, &text);
                }
                Next::Stay
            }
            _ => Next::Stay,
        };
        self.keep(app, next);
    }

    /// A click or tap on a control.
    pub(crate) fn apply(mut self, app: &mut App, key: &str, op: Op) {
        let Some(control) = self.control(app, key) else {
            app.dialog = Some(Dialog::Sheet(self));
            return;
        };
        if !matches!(op, Op::Text(_)) && self.at != control.key {
            self.focus(app, &control.key);
        }
        let next = match op {
            Op::Focus => Next::Stay,
            Op::Text(mut text) => {
                if control.types() {
                    if self.at != control.key {
                        self.focus(app, &control.key);
                    }
                    self.input = Input::new(&text);
                    self.typed(app, &control, &text);
                }
                text.zeroize();
                Next::Stay
            }
            Op::Set(value) => {
                match control.kind {
                    Kind::Toggle | Kind::Radio | Kind::Select | Kind::Slider => self.set(app, key, &value),
                    Kind::Number if control.whole_number() && value.bytes().all(|b| b.is_ascii_digit()) => {
                        self.set(app, key, &value);
                    }
                    _ => {}
                }
                Next::Stay
            }
            Op::Step(forward) => {
                self.step(app, &control, forward);
                Next::Stay
            }
            Op::Press => self.activate(app, &control),
            Op::Remove => {
                self.remove(app, key);
                Next::Stay
            }
            Op::Edit => self.edit(app, key),
            Op::Reveal => {
                self.reveal(app, key);
                Next::Stay
            }
            Op::Generate => self.generate(app, key),
            Op::Check => {
                if control.kind == Kind::Check {
                    self.check(app, key);
                }
                Next::Stay
            }
            Op::Move(forward) => {
                self.move_line(app, key, forward);
                Next::Stay
            }
        };
        self.keep(app, next);
    }

    pub(crate) fn paste(&mut self, app: &mut App, text: &str) {
        let Some(control) = self.control(app, &self.at).filter(Control::types) else { return };
        if control.kind == Kind::Area {
            self.input.insert_lines(text);
        } else {
            self.input.insert(text);
        }
        let typed = self.input.text().to_owned();
        self.typed(app, &control, &typed);
    }

    /// The keys that do something on the live control, and what they do.
    pub fn keys(&self, app: &App) -> Vec<(&'static str, &'static str)> {
        let mut all = vec![("↑/↓", "choose")];
        if let Some(c) = self.control(app, &self.at) {
            match c.kind {
                Kind::Button | Kind::Open | Kind::Select => all.push(("enter", "open")),
                Kind::Area => all.push(("enter", "new line")),
                Kind::File => all.extend([("enter", "save a copy"), ("ctrl+e", "replace")]),
                Kind::Toggle | Kind::Radio | Kind::Slider => all.push(("←/→", "change")),
                Kind::Number if c.whole_number() => all.push(("←/→", "step")),
                Kind::Check => all.push(("ctrl+k", "done or not")),
                _ => {}
            }
            if c.secret {
                all.push(("ctrl+o", if self.revealed.contains(&c.key) { "hide" } else { "show" }));
            }
            if c.generate {
                all.push(("ctrl+g", "generate"));
            }
            if c.edit && c.kind != Kind::File {
                all.push(("ctrl+e", "change field"));
            }
            if c.moves && !c.types() {
                all.push(("←/→", "move"));
            }
            if c.remove {
                all.push(("ctrl+d", "remove"));
            }
        }
        if matches!(self.body, Body::Generator(_)) {
            all.extend([("ctrl+g", "another"), ("ctrl+s", "use"), ("esc", "cancel")]);
        } else if matches!(self.body, Body::Import(_)) {
            all.extend([("ctrl+s", "import"), ("esc", "cancel")]);
        } else if matches!(self.body, Body::Share(_)) {
            all.extend([("ctrl+s", "share"), ("esc", "cancel")]);
        } else {
            all.extend([("ctrl+s", "save"), ("esc", "cancel")]);
        }
        all
    }

    /// Another value from the generator, with the same options.
    fn press_again(&mut self, app: &mut App) {
        let _ = self.body.press(app, "again");
        self.bump(app, "made");
    }
}

/// Marks a sheet as done.
const SAVED: &str = "\0saved";

/// Why a sheet was not saved: what to say, and what is wrong beside which control.
pub(crate) struct Failed {
    pub problem: String,
    pub fields: BTreeMap<String, String>,
}

impl From<String> for Failed {
    fn from(problem: String) -> Self {
        Self { problem, fields: BTreeMap::new() }
    }
}

impl From<&str> for Failed {
    fn from(problem: &str) -> Self {
        problem.to_owned().into()
    }
}

impl Body {
    fn controls(&self, app: &App) -> Vec<Control> {
        match self {
            Self::Record(draft) => draft.controls(app),
            Self::Field(draft) => draft.controls(),
            Self::Collection(draft) => draft.controls(app),
            Self::View(draft) => draft.controls(app),
            Self::Folder(draft) => draft.controls(app),
            Self::Generator(draft) => draft.controls(),
            Self::Policy(draft) => draft.controls(),
            Self::Import(draft) => draft.controls(app),
            Self::Vault(draft) => draft.controls(),
            Self::Share(draft) => draft.controls(app),
        }
    }

    /// The text a record field holds as typed.
    fn value(&self, key: &str) -> Option<String> {
        match self {
            Self::Record(draft) => draft.value(key),
            _ => None,
        }
    }

    fn set(&mut self, app: &App, key: &str, value: &str) {
        match self {
            Self::Record(draft) => draft.set(key, value),
            Self::Field(draft) => draft.set(key, value),
            Self::Collection(draft) => draft.set(key, value),
            Self::View(draft) => draft.set(app, key, value),
            Self::Folder(draft) => draft.set(key, value),
            Self::Generator(draft) => draft.set(key, value),
            Self::Policy(draft) => draft.set(key, value),
            Self::Import(draft) => draft.set(key, value),
            Self::Vault(draft) => draft.set(key, value),
            Self::Share(draft) => draft.set(key, value),
        }
    }

    /// What a concealed control held when the sheet opened.
    fn original(&self, key: &str) -> Option<String> {
        match self {
            Self::Record(draft) => draft.original(key),
            _ => None,
        }
    }

    fn restricted(&self, key: &str) -> bool {
        match self {
            Self::Record(draft) => draft.restricted(key),
            _ => false,
        }
    }

    fn press(&mut self, app: &mut App, key: &str) -> Next {
        match self {
            Self::Record(draft) => draft.press(app, key),
            Self::Field(draft) => draft.press(app, key),
            Self::Collection(draft) => draft.press(app, key),
            Self::View(draft) => draft.press(app, key),
            Self::Folder(draft) => draft.press(app, key),
            Self::Generator(draft) => {
                if key == "again" {
                    draft.make();
                }
                Next::Stay
            }
            Self::Policy(draft) => {
                if key == "reset" {
                    draft.reset();
                }
                Next::Stay
            }
            Self::Import(draft) => {
                draft.press(app, key);
                Next::Stay
            }
            Self::Vault(_) => Next::Stay,
            Self::Share(draft) => draft.press(app, key),
        }
    }

    fn check(&mut self, key: &str) {
        match self {
            Self::Record(draft) => draft.check(key),
            Self::Field(draft) => draft.check(key),
            Self::View(draft) => draft.check(key),
            Self::Share(draft) => draft.check(key),
            _ => {}
        }
    }

    fn remove(&mut self, key: &str) {
        match self {
            Self::Record(draft) => draft.remove(key),
            Self::Field(draft) => draft.remove(key),
            Self::Collection(draft) => draft.remove(key),
            Self::Folder(draft) => draft.remove(key),
            Self::Import(draft) => draft.remove(key),
            Self::Share(draft) => draft.remove(key),
            _ => {}
        }
    }

    fn edit(&mut self, app: &mut App, key: &str) -> Next {
        match self {
            Self::Record(draft) => draft.edit(app, key),
            Self::Field(draft) => draft.edit(app, key),
            Self::Collection(draft) => draft.edit(app, key),
            _ => Next::Stay,
        }
    }

    /// Where the line is now, if it moved.
    fn move_line(&mut self, key: &str, forward: bool) -> Option<String> {
        match self {
            Self::Collection(draft) => draft.move_line(key, forward),
            _ => None,
        }
    }

    fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        match self {
            Self::Record(draft) => draft.save(app),
            Self::Field(draft) => draft.save(app),
            Self::Collection(draft) => draft.save(app),
            Self::View(draft) => draft.save(app),
            Self::Folder(draft) => draft.save(app),
            Self::Generator(draft) => draft.save(app),
            Self::Policy(draft) => draft.save(app),
            Self::Import(draft) => draft.save(app),
            Self::Vault(draft) => draft.save(app),
            Self::Share(draft) => draft.save(app),
        }
    }
}
