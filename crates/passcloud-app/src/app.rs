use std::{collections::HashMap, mem, time::SystemTime};

use passcloud_core::{
    Error, GenerateError, Id, Item, MasterKey, Session, SiteConfig, V3Recipe, VaultDir, derive_master_key, fingerprint,
    is_site_like, normalize_site,
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{CLEAR_SECONDS, TextField, dialogs::Dialog, input::Input, key::Key, recipe::Setting};

const IDLE_MS: u64 = 5 * 60 * 1000;
const STATUS_MS: u64 = 3000;

pub type Copy = Box<dyn FnMut(&str) -> Result<(), String> + Send>;

pub struct App {
    pub dir: VaultDir,
    copy: Copy,
    pub lock: Lock,
    /// Set while unlocked.
    pub session: Option<Session>,
    pub prompt: Input,
    pub focus: Focus,
    pub selected: Option<Choice>,
    /// The unsaved account that `Choice::New` stands for.
    pub fresh: Option<V3Recipe>,
    /// Asked for by command, so it stays without a search that calls for it.
    fresh_wanted: bool,
    /// Unsaved recipe changes. Looking at another account keeps them.
    pub drafts: HashMap<Id, V3Recipe>,
    pub setting: Setting,
    pub login: Input,
    pub shown: bool,
    pub all_hints: bool,
    pub dialog: Option<Dialog>,
    /// Set by an app that has its own panels for choosing a file, instead of typing a path.
    pub file_panels: bool,
    /// Import or export, once it needs such a panel. The app takes it and shows one.
    pub wants_file: Option<Action>,
    /// Set on a phone, which has no keys to hint at and no way to quit.
    pub touch: bool,
    status: Option<Status>,
    pub quit: bool,
    /// When the vault folder last changed, as far as this app has read it.
    read_at: Option<SystemTime>,
    now_ms: u64,
    last_key_ms: u64,
    pub this_year: i32,
}

#[derive(Default)]
pub struct Lock {
    pub input: Input,
    /// The first entry, while a new vault asks for the master password again.
    first: Option<Input>,
    deriving: bool,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Focus {
    Prompt,
    List,
    Recipe,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Saved(Id),
    New,
}

pub struct Row {
    pub choice: Choice,
    pub group: String,
    pub title: String,
    pub side: Side,
}

pub enum Side {
    Login(String),
    Kept,
    Edited,
}

pub struct Status {
    pub text: String,
    pub bad: bool,
    until_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Copy,
    Reveal,
    NewVersion,
    Save,
    Undo,
    CopyOld,
    History,
    Details,
    Favorite,
    AnotherLogin,
    Delete,
    Keep,
    Import,
    Export,
    Focus,
    Commands,
    Back,
    Hints,
    Lock,
    Quit,
}

impl App {
    pub fn new(dir: VaultDir, copy: Copy) -> Self {
        Self {
            dir,
            copy,
            lock: Lock::default(),
            session: None,
            prompt: Input::default(),
            focus: Focus::Prompt,
            selected: None,
            fresh: None,
            fresh_wanted: false,
            drafts: HashMap::new(),
            setting: Setting::Type,
            login: Input::default(),
            shown: false,
            all_hints: false,
            dialog: None,
            file_panels: false,
            wants_file: None,
            touch: false,
            status: None,
            quit: false,
            read_at: None,
            now_ms: 0,
            last_key_ms: 0,
            this_year: 0,
        }
    }

    // ── Time ────────────────────────────────────────────────────────────────────────────

    /// Call this about twice a second. Says whether anything on screen changed.
    pub fn tick(&mut self, now_ms: u64, this_year: i32) -> bool {
        let before = (self.session.is_some(), self.status().is_some(), self.this_year);
        self.now_ms = now_ms;
        self.this_year = this_year;
        if self.last_key_ms == 0 {
            self.last_key_ms = now_ms;
        }
        // Also when the clock jumps, as it does when a laptop wakes up.
        if now_ms.abs_diff(self.last_key_ms) >= IDLE_MS {
            self.last_key_ms = now_ms;
            if self.session.is_some() {
                self.lock_now();
                self.lock.problem = Some("Locked after 5 minutes without use.".into());
            } else {
                self.lock = Lock { problem: self.lock.problem.take(), ..Lock::default() };
            }
        }
        let read = self.read_changes();
        read || before != (self.session.is_some(), self.status().is_some(), self.this_year)
    }

    /// Takes in what another program saved to this vault. Unsaved changes here stay.
    fn read_changes(&mut self) -> bool {
        let Some(session) = &mut self.session else { return false };
        let changed_at = self.dir.changed_at();
        if changed_at.is_none() || changed_at == self.read_at {
            return false;
        }
        self.read_at = changed_at;
        if let Err(e) = self.dir.reload(session) {
            self.complain(e.to_string());
            return true;
        }
        self.drafts.retain(|id, _| session.get(id).is_some());
        if let Some(Choice::Saved(id)) = &self.selected
            && session.get(id).is_none()
        {
            self.dialog = None;
            self.selected = None;
        }
        if self.selected.is_none() {
            self.search_changed();
        }
        true
    }

    /// The user is here. Keys say so themselves.
    pub fn active(&mut self) {
        self.last_key_ms = self.now_ms;
    }

    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref().filter(|status| self.now_ms < status.until_ms)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.status = Some(Status { text: text.into(), bad: false, until_ms: self.now_ms + STATUS_MS });
    }

    pub fn complain(&mut self, text: impl Into<String>) {
        self.status = Some(Status { text: text.into(), bad: true, until_ms: self.now_ms + 2 * STATUS_MS });
    }

    // ── Lock ────────────────────────────────────────────────────────────────────────────

    pub fn is_deriving(&self) -> bool {
        self.lock.deriving
    }

    pub fn is_new_vault(&self) -> bool {
        !self.dir.exists()
    }

    pub fn asks_again(&self) -> bool {
        self.lock.first.is_some()
    }

    fn submit_master(&mut self) {
        self.lock.problem = None;
        if self.lock.input.text().is_empty() {
            return;
        }
        match self.lock.first.take() {
            None if self.is_new_vault() => self.lock.first = Some(mem::take(&mut self.lock.input)),
            Some(first) if first.text() != self.lock.input.text() => {
                self.lock.input.clear();
                self.lock.problem = Some("Those two don't match. Start again.".into());
            }
            _ => self.lock.deriving = true,
        }
    }

    /// The slow part of unlocking.
    pub fn derive(&mut self) {
        self.lock.deriving = false;
        let typed = mem::take(&mut self.lock.input);
        if let Some(key) = derive_master_key(typed.text()) {
            self.unlock(key);
        }
        // Time spent here is not time away.
        self.last_key_ms = 0;
    }

    pub fn unlock(&mut self, key: MasterKey) {
        let words = fingerprint(&key);
        self.read_at = self.dir.changed_at();
        match self.dir.open(key) {
            Err(Error::WrongMaster) => {
                self.lock.problem =
                    Some(format!("This vault belongs to a different master password. Yours gives \"{words}\"."));
            }
            Err(e) => self.lock.problem = Some(e.to_string()),
            Ok(session) => {
                let damaged = session.unreadable().len();
                self.lock = Lock::default();
                self.session = Some(session);
                self.focus = Focus::Prompt;
                self.search_changed();
                if damaged > 0 {
                    self.complain(format!("{damaged} damaged or newer files were left out."));
                } else {
                    self.say(format!("Unlocked. Your fingerprint is {words}."));
                }
            }
        }
    }

    /// Forgets the key and everything that came from it.
    pub fn lock_now(&mut self) {
        self.session = None;
        self.drafts.clear();
        self.fresh = None;
        self.fresh_wanted = false;
        self.selected = None;
        self.shown = false;
        self.dialog = None;
        self.wants_file = None;
        self.status = None;
        self.prompt.clear();
        self.login.clear();
        self.lock = Lock::default();
    }

    // ── What is on screen ───────────────────────────────────────────────────────────────

    /// Accounts that match the search, grouped by first tag. An unsaved one comes last.
    pub fn rows(&self) -> Vec<Row> {
        let Some(session) = &self.session else { return Vec::new() };
        let search = Search::new(self.prompt.text());
        let mut rows: Vec<Row> = session
            .items()
            .into_iter()
            .filter(|item| search.matches(item))
            .map(|item| Row {
                choice: Choice::Saved(item.id.clone()),
                group: item.tags.first().cloned().unwrap_or_else(|| "Other".into()),
                title: item.title.clone(),
                side: if self.drafts.contains_key(&item.id) {
                    Side::Edited
                } else if item.is_kept() {
                    Side::Kept
                } else {
                    Side::Login(item.login().to_owned())
                },
            })
            .collect();
        rows.sort_by_cached_key(|row| (row.group == "Other", row.group.to_lowercase()));
        if let Some(fresh) = &self.fresh {
            rows.push(Row {
                choice: Choice::New,
                group: "Not saved".into(),
                title: normalize_site(&fresh.config.site),
                side: Side::Login(fresh.config.login.clone()),
            });
        }
        rows
    }

    pub fn item(&self) -> Option<&Item> {
        match self.selected.as_ref()? {
            Choice::Saved(id) => self.session.as_ref()?.get(id),
            Choice::New => None,
        }
    }

    /// The recipe on screen, with unsaved changes.
    pub fn recipe(&self) -> Option<&V3Recipe> {
        match self.selected.as_ref()? {
            Choice::New => self.fresh.as_ref(),
            Choice::Saved(id) => self.drafts.get(id).or_else(|| self.item()?.recipe()),
        }
    }

    pub fn draft(&self) -> Option<&V3Recipe> {
        match self.selected.as_ref()? {
            Choice::Saved(id) => self.drafts.get(id),
            Choice::New => None,
        }
    }

    /// The password on screen.
    pub fn password(&self) -> Option<Result<Zeroizing<String>, GenerateError>> {
        match self.recipe() {
            Some(recipe) => self.make(recipe),
            None => Some(self.item()?.password()?.resolve(self.session.as_ref()?.master(), self.this_year)),
        }
    }

    pub fn make(&self, recipe: &V3Recipe) -> Option<Result<Zeroizing<String>, GenerateError>> {
        Some(recipe.resolve(self.session.as_ref()?.master(), self.this_year))
    }

    // ── Choosing ────────────────────────────────────────────────────────────────────────

    /// Picks what Enter should copy: the exact site, then names that start with the search, then a new
    /// password for that site, and only then accounts that merely contain it.
    pub fn search_changed(&mut self) {
        let text = self.prompt.text().trim().to_owned();
        self.fresh_wanted = false;
        let search = Search::new(&text);
        let site = normalize_site(&text);
        let Some(session) = &self.session else { return };
        let found: Vec<&Item> = session.items().into_iter().filter(|item| search.matches(item)).collect();
        let exact = found.iter().find(|item| item.site.as_ref() == Some(&site)).copied();
        let close = found.iter().find(|item| search.starts(item)).copied();
        let offer = search.is_plain() && exact.is_none() && (is_site_like(&text) || found.is_empty());
        self.fresh = (offer && !site.is_empty()).then(|| V3Recipe::new(SiteConfig::new(text, "")));

        let first = self.rows().into_iter().next().map(|row| row.choice);
        let still_there = |choice: &Choice| match choice {
            Choice::New => false,
            Choice::Saved(id) => found.iter().any(|item| item.id == *id),
        };
        let choice = if search.is_plain() && !search.text.is_empty() {
            exact
                .or(close)
                .map(|item| Choice::Saved(item.id.clone()))
                .or(self.fresh.is_some().then_some(Choice::New))
                .or(first)
        } else {
            self.selected.clone().filter(still_there).or(first)
        };
        self.select(choice);
    }

    pub fn select(&mut self, choice: Option<Choice>) {
        if self.selected != choice || choice == Some(Choice::New) {
            self.shown = false;
            self.setting = Setting::Type;
        }
        self.selected = choice;
    }

    fn move_selection(&mut self, down: bool) {
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let at = rows.iter().position(|row| Some(&row.choice) == self.selected.as_ref()).unwrap_or(0);
        let next = (at + if down { 1 } else { rows.len() - 1 }) % rows.len();
        if next != at {
            self.select(Some(rows[next].choice.clone()));
        }
    }

    fn move_setting(&mut self, down: bool) {
        let Some(recipe) = self.recipe() else { return };
        let all = Setting::of(recipe);
        let at = all.iter().position(|s| *s == self.setting).unwrap_or(0);
        self.pick_setting(all[(at + if down { 1 } else { all.len() - 1 }) % all.len()], None);
    }

    /// Goes to a setting, and also changes it if given a direction.
    pub fn pick_setting(&mut self, setting: Setting, forward: Option<bool>) {
        let Some(recipe) = self.recipe().filter(|recipe| Setting::of(recipe).contains(&setting)) else { return };
        self.login = Input::new(&recipe.config.login);
        self.setting = setting;
        self.focus = Focus::Recipe;
        if let Some(forward) = forward {
            self.step(setting, forward);
        }
    }

    // ── Changing ────────────────────────────────────────────────────────────────────────

    fn edit(&mut self, change: impl FnOnce(&mut V3Recipe)) {
        let Some(mut recipe) = self.recipe().cloned() else { return };
        change(&mut recipe);
        match self.selected.clone() {
            Some(Choice::Saved(id)) if self.item().and_then(Item::recipe) == Some(&recipe) => {
                self.drafts.remove(&id);
            }
            Some(Choice::Saved(id)) => {
                self.drafts.insert(id, recipe);
            }
            Some(Choice::New) => self.fresh = Some(recipe),
            None => {}
        }
    }

    fn step(&mut self, setting: Setting, forward: bool) {
        let year = self.this_year;
        self.edit(|recipe| setting.step(recipe, forward, year));
    }

    fn save(&mut self) {
        let Some(recipe) = self.recipe().cloned() else { return };
        if let Some(Err(e)) = self.make(&recipe) {
            return self.complain(e.to_string());
        }
        let item = match self.item() {
            None => Item::derived(recipe),
            Some(item) => {
                let mut item = item.clone();
                item.set_recipe(recipe);
                item
            }
        };
        let (id, title) = (item.id.clone(), item.title.clone());
        if self.store(item) {
            self.drafts.remove(&id);
            self.fresh = None;
            self.fresh_wanted = false;
            self.prompt.clear();
            self.selected = Some(Choice::Saved(id));
            self.say(format!("Saved the recipe for {title}."));
        }
    }

    /// Writes an item to the vault, and says so if that fails.
    pub fn store(&mut self, item: Item) -> bool {
        let now = self.now_ms;
        let Some(session) = &mut self.session else { return false };
        match self.dir.save(session, item, now) {
            Ok(()) => true,
            Err(e) => {
                self.complain(e.to_string());
                false
            }
        }
    }

    pub fn copy_text(&mut self, secret: &str, what: &str) {
        match (self.copy)(secret) {
            Ok(()) => self.say(format!("Copied {what}. It clears in {CLEAR_SECONDS} seconds.")),
            Err(e) => self.complain(e),
        }
    }

    /// What the account is called in messages.
    fn title(&self) -> String {
        match (self.item(), self.recipe()) {
            (Some(item), _) => item.title.clone(),
            (None, Some(recipe)) => normalize_site(&recipe.config.site),
            (None, None) => String::new(),
        }
    }

    // ── Actions ─────────────────────────────────────────────────────────────────────────

    pub fn can(&self, action: Action) -> bool {
        if self.touch && matches!(action, Action::Quit | Action::Hints | Action::Focus) {
            return false;
        }
        if self.session.is_none() {
            return action == Action::Quit;
        }
        let saved = self.item().is_some();
        match action {
            Action::Copy | Action::Reveal => self.selected.is_some(),
            Action::NewVersion => self.recipe().is_some(),
            Action::Save => self.draft().is_some() || self.selected == Some(Choice::New),
            Action::Undo | Action::CopyOld => self.draft().is_some(),
            Action::History => self.item().is_some_and(|item| !item.history.is_empty()),
            Action::Details | Action::Favorite | Action::Delete => saved,
            Action::AnotherLogin => self.item().is_some_and(|item| item.recipe().is_some()),
            Action::Back => !self.prompt.text().is_empty() || self.focus != Focus::Prompt,
            _ => true,
        }
    }

    pub fn act(&mut self, action: Action) {
        if !self.can(action) {
            return;
        }
        match action {
            Action::Copy => match self.password() {
                Some(Ok(secret)) => self.copy_text(&secret, &format!("the password for {}", self.title())),
                Some(Err(e)) => self.complain(e.to_string()),
                None => {}
            },
            Action::CopyOld => {
                let old = self.item().and_then(Item::recipe).and_then(|recipe| self.make(recipe));
                if let Some(Ok(secret)) = old {
                    self.copy_text(&secret, &format!("the old password for {}", self.title()));
                }
            }
            Action::Reveal => self.shown ^= true,
            Action::NewVersion => self.step(Setting::Version, true),
            Action::Save => self.save(),
            Action::Undo => {
                if let Some(Choice::Saved(id)) = &self.selected {
                    self.drafts.remove(id);
                    self.setting = Setting::Type;
                    self.say(format!("Put back the saved recipe for {}.", self.title()));
                }
            }
            Action::Favorite => {
                if let Some(mut item) = self.item().cloned() {
                    item.favorite ^= true;
                    let now = if item.favorite { "is now a favorite" } else { "is no longer a favorite" };
                    let said = format!("{} {now}.", item.title);
                    if self.store(item) {
                        self.say(said);
                    }
                }
            }
            Action::AnotherLogin => {
                if let Some(site) = self.item().and_then(|item| item.site.clone()) {
                    self.fresh = Some(V3Recipe::new(SiteConfig::new(site, "")));
                    self.fresh_wanted = true;
                    self.select(Some(Choice::New));
                    self.focus = Focus::Recipe;
                    self.setting = Setting::Login;
                    self.login.clear();
                }
            }
            Action::Focus => {
                self.focus = match self.focus {
                    Focus::Prompt => Focus::List,
                    Focus::List if self.selected.is_some() => Focus::Recipe,
                    _ => Focus::Prompt,
                };
            }
            Action::Back => {
                if self.focus == Focus::Recipe {
                    self.focus = Focus::List;
                } else {
                    self.focus = Focus::Prompt;
                    self.prompt.clear();
                    self.search_changed();
                }
            }
            Action::Hints => self.all_hints ^= true,
            Action::Lock | Action::Quit if self.unsaved() > 0 => self.dialog = Some(Dialog::leave(self, action)),
            Action::Lock => self.lock_now(),
            Action::Quit => {
                self.lock_now();
                self.quit = true;
            }
            Action::Commands => self.dialog = Some(Dialog::commands()),
            Action::History => self.dialog = Some(Dialog::history()),
            Action::Details => self.dialog = self.item().map(Dialog::details),
            Action::Delete => self.dialog = self.item().map(Dialog::delete),
            Action::Keep => self.dialog = Some(Dialog::keep(self.prompt.text())),
            Action::Import | Action::Export if self.file_panels => self.wants_file = Some(action),
            Action::Import => self.dialog = Some(Dialog::import()),
            Action::Export => self.dialog = Some(Dialog::export()),
        }
    }

    pub fn unsaved(&self) -> usize {
        self.drafts.len()
    }

    // ── Keys ────────────────────────────────────────────────────────────────────────────

    pub fn key(&mut self, key: Key) {
        self.active();
        if self.session.is_none() {
            match key {
                Key::Ctrl('c') => self.quit = true,
                Key::Enter => self.submit_master(),
                Key::Esc => self.lock = Lock::default(),
                _ => {
                    self.lock.input.key(key);
                }
            }
            return;
        }
        if key == Key::Ctrl('c') {
            // A second ctrl+c means it.
            if matches!(self.dialog, Some(Dialog::Confirm(_))) {
                self.lock_now();
                self.quit = true;
            } else {
                self.dialog = None;
                self.act(Action::Quit);
            }
            return;
        }
        if let Some(dialog) = self.dialog.take() {
            return dialog.key(self, key);
        }
        self.status = None;
        match key {
            Key::Ctrl('p') => return self.act(Action::Commands),
            Key::Ctrl('o') => return self.act(Action::Reveal),
            Key::Ctrl('s') => return self.act(Action::Save),
            Key::Ctrl('g') => return self.act(Action::Hints),
            Key::Ctrl('l') => return self.act(Action::Lock),
            Key::Ctrl(_) => return self.type_key(key),
            Key::Esc => return self.act(Action::Back),
            Key::Tab => return self.act(Action::Focus),
            Key::BackTab => {
                self.focus = match self.focus {
                    Focus::Recipe => Focus::List,
                    Focus::List => Focus::Prompt,
                    Focus::Prompt if self.selected.is_some() => Focus::Recipe,
                    Focus::Prompt => Focus::List,
                };
                return;
            }
            _ => {}
        }
        if self.is_typing() {
            if self.focus == Focus::Prompt && self.prompt.text().is_empty() && key == Key::Char('/') {
                return self.act(Action::Commands);
            }
        } else if let Key::Char(c) = key {
            let action = match c {
                'c' => Action::Copy,
                'r' => Action::Reveal,
                'v' => Action::NewVersion,
                'o' => Action::CopyOld,
                'u' => Action::Undo,
                '/' => Action::Commands,
                ' ' if self.focus == Focus::Recipe => return self.step(self.setting, true),
                _ => return,
            };
            return self.act(action);
        }
        match (self.focus, key) {
            (Focus::Recipe, Key::Up | Key::Down) => self.move_setting(key == Key::Down),
            (Focus::Recipe, Key::Enter) if self.setting == Setting::Login => self.move_setting(true),
            (Focus::Recipe, Key::Enter) => self.step(self.setting, true),
            (Focus::Recipe, Key::Left | Key::Right) if self.setting != Setting::Login => {
                self.step(self.setting, key == Key::Right);
            }
            (Focus::Prompt | Focus::List, Key::Up | Key::Down) => self.move_selection(key == Key::Down),
            (Focus::Prompt | Focus::List, Key::Enter) => self.act(Action::Copy),
            (Focus::List, Key::Right) => self.act(Action::Focus),
            _ => self.type_key(key),
        }
    }

    /// Whether letters go into a text field.
    pub fn is_typing(&self) -> bool {
        match self.focus {
            Focus::Prompt => true,
            Focus::List => false,
            Focus::Recipe => self.setting == Setting::Login && self.recipe().is_some(),
        }
    }

    /// Replaces the text of a field, for an app whose fields do their own editing.
    pub fn type_text(&mut self, field: TextField, text: &str) {
        self.active();
        match (field, &mut self.dialog) {
            (TextField::Master, _) => self.lock.input = Input::new(text),
            _ if self.session.is_none() => {}
            (TextField::Prompt, _) => {
                self.status = None;
                self.focus = Focus::Prompt;
                self.prompt = Input::new(text);
                self.search_changed();
            }
            (TextField::Login, _) => {
                self.pick_setting(Setting::Login, None);
                self.login = Input::new(text);
                self.login_changed();
            }
            (TextField::Filter, Some(Dialog::Commands { filter, pick })) => {
                *filter = Input::new(text);
                *pick = 0;
            }
            (TextField::Form(at), Some(Dialog::Form(form))) if at < form.fields.len() => {
                form.at = at;
                form.fields[at].input = Input::new(text);
            }
            // The dialog it was in has closed.
            (TextField::Filter | TextField::Form(_), _) => {}
        }
    }

    fn type_key(&mut self, key: Key) {
        if !self.is_typing() {
            return;
        }
        if self.focus == Focus::Prompt {
            let before = self.prompt.text().to_owned();
            if self.prompt.key(key) && self.prompt.text() != before {
                self.search_changed();
            }
        } else if self.login.key(key) {
            self.login_changed();
        }
    }

    fn login_changed(&mut self) {
        let login = self.login.text().to_owned();
        self.edit(|recipe| recipe.config.login = login);
    }

    /// Pasted text goes where typing would, and never triggers a key.
    pub fn paste(&mut self, text: &str) {
        self.last_key_ms = self.now_ms;
        if self.session.is_none() {
            self.lock.input.insert(text);
        } else if let Some(dialog) = &mut self.dialog {
            dialog.paste(text);
        } else if self.focus == Focus::Recipe && self.is_typing() {
            self.login.insert(text);
            self.login_changed();
        } else {
            self.focus = Focus::Prompt;
            self.prompt.insert(text);
            self.search_changed();
        }
    }
}

/// `#work`, `is:favorite`, `is:kept`, and any other words, all of which have to match.
struct Search {
    text: String,
    site: String,
    tags: Vec<String>,
    favorite: bool,
    kept: bool,
}

impl Search {
    fn new(typed: &str) -> Self {
        let mut search =
            Self { text: String::new(), site: String::new(), tags: Vec::new(), favorite: false, kept: false };
        let mut words = Vec::new();
        for word in typed.split_whitespace() {
            match word.to_lowercase().as_str() {
                "is:favorite" => search.favorite = true,
                "is:kept" => search.kept = true,
                word => match word.strip_prefix('#') {
                    Some(tag) => search.tags.push(tag.to_owned()),
                    None => words.push(word.to_owned()),
                },
            }
        }
        search.text = words.join(" ");
        // A pasted address should find its site.
        search.site = if is_site_like(&search.text) { normalize_site(&search.text) } else { search.text.clone() };
        search
    }

    /// Only words, no filters.
    fn is_plain(&self) -> bool {
        self.tags.is_empty() && !self.favorite && !self.kept
    }

    fn matches(&self, item: &Item) -> bool {
        let has = |text: &str| text.to_lowercase().contains(&self.text);
        let site = item.site.as_deref().unwrap_or_default();
        (!self.favorite || item.favorite)
            && (!self.kept || item.is_kept())
            && self.tags.iter().all(|tag| item.tags.iter().any(|t| t.to_lowercase().starts_with(tag)))
            && (site.contains(&self.site) || has(&item.title) || has(item.login()) || item.tags.iter().any(|t| has(t)))
    }

    fn starts(&self, item: &Item) -> bool {
        let starts = |text: &str| text.to_lowercase().starts_with(&self.text);
        starts(&item.title)
            || item.site.as_deref().is_some_and(|site| site.starts_with(&self.site))
            || starts(item.login())
    }
}
