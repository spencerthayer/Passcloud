use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use passcloud_core::{
    Filter, GenerateError, Id, Item, Query, Schema, Session, SiteConfig, SiteRecipe, Stamp, UsageLog, VaultStore,
    is_site_like, normalize_site, site_name,
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    CLEAR_SECONDS, TextField,
    builder::SchemaDraft,
    device::{Alone, Device, USAGE, open_usage, seal_usage},
    dialogs::Dialog,
    generator::Generator,
    input::Input,
    keeper::Keeper,
    key::Key,
    keymap::{self, Keymap, QUICK_ACCESS, Typed},
    layout::Card,
    lock::Lock,
    organize::{Scope, ViewDraft},
    palette::{Leave, Palette},
    pick::{Pick, Purpose},
    present::day_of,
    recipe::Setting,
    records::Reauth,
    search::{Found, Words},
    sharing::{GithubLogin, Job, Master},
    sheet::Body,
    show::Look,
    transfer::Export,
    vaults::Parked,
};

const MINUTE_MS: u64 = 60 * 1000;
const ENTRY_IDLE_MS: u64 = 5 * MINUTE_MS;
const STATUS_MS: u64 = 3000;
/// A list longer than this puts the records used most on top.
const LONG_LIST: usize = 8;
const RECENT: usize = 5;

/// Puts a secret on the clipboard, to be cleared after the seconds given.
pub type Copy = Box<dyn FnMut(&str, u64) -> Result<(), String> + Send>;

pub struct App {
    /// Where the vault on screen is kept.
    pub dir: VaultStore,
    pub(crate) device: Box<dyn Device>,
    /// The name of the vault on screen.
    pub(crate) vault: String,
    /// The vaults there are, as last looked.
    pub(crate) known: Vec<String>,
    /// The other vaults that are unlocked.
    pub(crate) parked: Vec<Parked>,
    /// What this device has seen used of the vault on screen.
    pub(crate) usage: UsageLog,
    /// The directory the user works in, where an app knows it, for ranking searches.
    pub directory: Option<String>,
    /// How the generator was last set.
    pub(crate) generator: Generator,
    pub(crate) copy: Copy,
    pub(crate) keeper: Box<dyn Keeper>,
    pub lock: Lock,
    /// Set while unlocked.
    pub session: Option<Session>,
    pub prompt: Input,
    pub focus: Focus,
    pub selected: Option<Choice>,
    /// The unsaved account that `Choice::New` stands for.
    pub fresh: Option<SiteRecipe>,
    /// Asked for by command, so it stays without a search that calls for it.
    fresh_wanted: bool,
    /// Unsaved recipe changes. Looking at another account keeps them.
    pub drafts: HashMap<Id, SiteRecipe>,
    pub setting: Setting,
    pub login: Input,
    pub shown: bool,
    pub all_hints: bool,
    pub dialog: Option<Dialog>,
    /// The dialogs the open one was opened over.
    pub(crate) below: Vec<Dialog>,
    /// Which records the list is about.
    pub scope: Scope,
    /// The saved view on screen.
    pub view: Option<Id>,
    /// The field of the open record that the keys act on, past the recipe.
    pub line: Option<String>,
    /// Temporary show/hide overrides on the open record, cleared when it changes.
    pub(crate) revealed: HashMap<String, bool>,
    /// The record the master password was typed again for.
    pub(crate) verified: Option<Id>,
    /// What was typed to check, until it is.
    pub(crate) reauth: Option<Reauth>,
    /// What is being exported, if not a backup.
    pub(crate) export: Option<Export>,
    /// An address to open. The host takes it and opens it.
    pub wants_open: Option<String>,
    /// The second a one-time code on screen was last shown for.
    second: u64,
    /// Set by an app that has its own panels for choosing a file, instead of typing a path.
    pub file_panels: bool,
    /// Set where there is an icon to choose: not in a terminal.
    pub has_icon: bool,
    /// Import or export, once it needs such a panel. The app takes it and shows one.
    pub wants_file: Option<Action>,
    /// Set on a phone, which has no keys to hint at and no way to quit.
    pub touch: bool,
    /// Set on an iPhone or iPad that can scan a pairing code from a Mac.
    pub pair_receive: bool,
    /// Set on a Mac that can show a pairing code.
    pub pair_send: bool,
    /// The host takes this and opens pairing.
    pub wants_pair: bool,
    /// Set in a browser, where the page is closed rather than quit.
    pub no_quit: bool,
    /// Set where the app offers no other way to start over, such as in a browser.
    pub can_discard: bool,
    /// Set where the clipboard is only cleared while the app stays open, as in a web page.
    pub clears_while_open: bool,
    /// Set in a browser extension, which can put a password into the page.
    pub can_fill: bool,
    /// A password to put into the page. The host takes it and fills it in.
    pub wants_fill: Option<Zeroizing<String>>,
    /// What to search for once unlocked, such as the address of the page in front.
    pub start_search: Option<String>,
    /// The whole address of the page in front, for filling it.
    pub page: Option<String>,
    /// Whether files are missing, by content, as far as they have been looked at.
    pub(crate) missing: RefCell<HashMap<Id, bool>>,
    /// Set while the quick-access palette is up.
    pub(crate) palette: Option<Palette>,
    /// Something was fetched, so a palette is done.
    pub(crate) retrieved: bool,
    pub(crate) leave: Option<Leave>,
    pub(crate) keymap: Keymap,
    /// The start of a shortcut of several keys.
    pub(crate) pending: Vec<Key>,
    /// The key that summons the palette from any program, empty for none.
    pub shortcut: String,
    /// Set by an app that can watch for it.
    pub palette_available: bool,
    /// The host can report screen lock, screen saver and sleep.
    pub system_lock_available: bool,
    /// `shortcut` changed. The host takes it and watches for the new one.
    pub wants_shortcut: bool,
    /// Sync work to run once the screen says it is busy.
    pub(crate) job: Option<(Job, Option<Master>)>,
    pub(crate) github_login: Option<GithubLogin>,
    /// What the header calls the place the vault is in.
    pub place: String,
    status: Option<Status>,
    pub quit: bool,
    /// When the vault folder last changed, as far as this app has read it.
    pub(crate) read_at: Stamp,
    now_ms: u64,
    pub(crate) password_flash_until: u64,
    pub(crate) last_key_ms: u64,
    pub this_year: i32,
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
    pub card: Card,
}

pub enum Side {
    Login(String),
    Kept,
    Edited,
    /// The collection of a record that is not a login.
    Of(String),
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
    Edit,
    /// A new record of any collection.
    New,
    AddField,
    Favorite,
    Pin,
    Archive,
    Move,
    AnotherLogin,
    /// To the trash.
    Delete,
    Untrash,
    /// Deletes a record in the trash for good.
    Purge,
    Keep,
    /// What Enter does with the open record.
    Default,
    CopyPassword,
    FlashPassword,
    CopyUsername,
    CopyCode,
    OpenSite,
    /// Picks one field of the open record to copy.
    SelectField,
    /// Lists everything that can be done with the open record.
    Actions,
    /// Chooses what Enter does with the open record.
    SelectDefault,
    OpenRecord,
    /// Lists what the open record leads to: linked records, files and addresses.
    Links,
    /// The security dashboard.
    Dashboard,
    Policy,
    Vaults,
    /// Lists what can be written out.
    ExportAs,
    Folders,
    NewFolder,
    EditFolder,
    DeleteFolder,
    Views,
    SaveView,
    EditView,
    DeleteView,
    Collections,
    ImportSchema,
    ExportSchema,
    Import,
    Export,
    ExportProfile,
    /// Set up a vault from a file, on the lock screen.
    Restore,
    /// Shows a pairing code, or scans one.
    Pair,
    /// Asks the host for the key file of the file being imported.
    ImportKeyfile,
    Settings,
    /// Puts the open record into the page in front.
    Fill,
    /// Asks the host for a file to attach.
    Attach,
    /// Changes shortcuts.
    Shortcuts,
    Sync,
    /// Shows the live value or the password in large characters.
    Magnify,
    ShowQr,
    ShowBarcode,
    /// Makes a file of chosen fields of chosen records.
    Share,
    TagColors,
    /// Moves the selected card of a board a column back or on.
    CardBack,
    CardNext,
    Focus,
    Commands,
    Back,
    Hints,
    Lock,
    Quit,
}

impl App {
    pub fn new(dir: VaultStore, copy: Copy, keeper: Box<dyn Keeper>) -> Self {
        let folder = std::path::Path::new(&dir.location()).file_name().map(|name| name.to_string_lossy().into_owned());
        let folder = folder.unwrap_or_default();
        Self {
            place: format!("~/{folder}"),
            device: Box::new(Alone::new(folder.clone(), dir.clone())),
            known: vec![folder.clone()],
            vault: folder,
            parked: Vec::new(),
            usage: UsageLog::default(),
            directory: None,
            generator: Generator::default(),
            dir,
            copy,
            keeper,
            no_quit: false,
            can_discard: false,
            clears_while_open: false,
            can_fill: false,
            wants_fill: None,
            start_search: None,
            page: None,
            missing: RefCell::default(),
            palette: None,
            retrieved: false,
            leave: None,
            keymap: Keymap::default(),
            pending: Vec::new(),
            shortcut: QUICK_ACCESS.into(),
            palette_available: false,
            system_lock_available: false,
            wants_shortcut: false,
            job: None,
            github_login: None,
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
            below: Vec::new(),
            scope: Scope::All,
            view: None,
            line: None,
            revealed: HashMap::new(),
            verified: None,
            reauth: None,
            export: None,
            wants_open: None,
            second: 0,
            file_panels: false,
            has_icon: false,
            wants_file: None,
            touch: false,
            pair_receive: false,
            pair_send: false,
            wants_pair: false,
            status: None,
            quit: false,
            read_at: Stamp::default(),
            now_ms: 0,
            password_flash_until: 0,
            last_key_ms: 0,
            this_year: 0,
        }
    }

    // ── Time ────────────────────────────────────────────────────────────────────────────

    /// Call this about twice a second. Says whether anything on screen changed.
    pub fn tick(&mut self, now_ms: u64, this_year: i32) -> bool {
        self.tick_with_device_idle(now_ms, this_year, None)
    }

    pub fn tick_with_device_idle(&mut self, now_ms: u64, this_year: i32, device_idle_ms: Option<u64>) -> bool {
        let before = (self.status().is_some(), self.this_year);
        self.now_ms = now_ms;
        let flash_ended = self.password_flash_until != 0 && now_ms >= self.password_flash_until;
        if flash_ended {
            self.password_flash_until = 0;
        }
        self.this_year = this_year;
        if self.last_key_ms == 0 {
            self.last_key_ms = now_ms;
        }
        // Also when the clock jumps, as it does when a laptop wakes up.
        let idle = now_ms.abs_diff(self.last_key_ms);
        // The shortest enabled timeout wins when several vaults share an unlocked session.
        let minutes = self
            .unlocked_sessions()
            .map(|session| self.idle_lock_minutes(session))
            .filter(|&minutes| minutes != 0)
            .min();
        let session_idle = idle.min(device_idle_ms.unwrap_or(idle));
        let lock = minutes.filter(|&minutes| session_idle >= u64::from(minutes) * MINUTE_MS);
        let restarted = if let Some(minutes) = lock {
            self.last_key_ms = now_ms;
            self.lock_now();
            self.lock.problem = Some(format!("Locked after {minutes} minutes without use."));
            true
        } else {
            self.session.is_none() && idle >= ENTRY_IDLE_MS && self.restart_entry()
        };
        let read = self.read_changes();
        // A one-time code on screen counts down.
        let second = now_ms / 1000;
        let counting = second != self.second && self.shows_code();
        self.second = second;
        let auth_changed = self.poll_github_login();
        flash_ended
            || counting
            || read
            || restarted
            || auth_changed
            || before != (self.status().is_some(), self.this_year)
    }

    /// Takes in what another program saved to this vault. Unsaved changes here stay.
    pub(crate) fn read_changes(&mut self) -> bool {
        let Some(session) = &mut self.session else { return false };
        let stamp = self.dir.stamp();
        if stamp == Stamp::default() || stamp == self.read_at {
            return false;
        }
        self.read_at = stamp;
        if let Err(e) = self.dir.reload(session) {
            self.complain(e.to_string());
            return true;
        }
        let restored = session.take_restored() > 0;
        self.forget_files();
        self.settle_folder();
        if restored {
            self.dialog = Some(Dialog::healed());
        }
        let Some(session) = &self.session else { return true };
        let parked = &self.parked;
        self.drafts.retain(|id, _| session.get(id).is_some() || parked.iter().any(|p| p.session.get(id).is_some()));
        if self.view.as_ref().is_some_and(|id| session.entry(id).is_none()) {
            self.view = None;
        }
        if let Scope::Folder(id) = &self.scope
            && session.entry(id).is_none()
        {
            self.scope = Scope::All;
        }
        if let Some(Choice::Saved(id)) = &self.selected
            && session.get(id).is_none()
        {
            self.close_dialogs();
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

    fn unlocked_sessions(&self) -> impl Iterator<Item = &Session> {
        self.session.iter().chain(self.parked.iter().map(|p| &p.session))
    }

    /// Fall back to the default timer if the configured system-only policy is unsupported on this client.
    pub(crate) fn idle_lock_minutes(&self, session: &Session) -> u32 {
        let minutes = session.auto_lock_minutes();
        if minutes == 0 && !self.system_lock_available && session.locks_on_system_event() {
            passcloud_core::Settings::default().auto_lock_minutes
        } else {
            minutes
        }
    }

    /// Called by the host on a system event. One vault requesting it locks all open vaults.
    pub fn lock_on_system_event(&mut self) -> bool {
        if !self.system_lock_available || !self.unlocked_sessions().any(Session::locks_on_system_event) {
            return false;
        }
        self.lock_now();
        self.lock.problem = Some("Locked by a system event.".into());
        true
    }

    /// Drops temporary permission to see secrets, without discarding edits or saved visibility.
    pub fn conceal_on_background(&mut self) {
        self.shown = false;
        self.password_flash_until = 0;
        self.revealed.retain(|_, shown| !*shown);
        self.verified = None;
        if matches!(&self.dialog, Some(Dialog::Pick(Pick { purpose: Purpose::Look(..) | Purpose::Compare(_), .. }))) {
            self.dialog = self.below.pop();
        }
        for dialog in self.dialog.iter_mut().chain(&mut self.below) {
            if let Dialog::Sheet(sheet) = dialog {
                sheet.conceal();
            }
        }
    }

    /// Forgets the keys of every vault and everything that came from them.
    pub fn lock_now(&mut self) {
        self.session = None;
        self.parked.clear();
        self.usage = UsageLog::default();
        self.drafts.clear();
        self.fresh = None;
        self.fresh_wanted = false;
        self.selected = None;
        self.shown = false;
        self.close_dialogs();
        self.scope = Scope::All;
        self.view = None;
        self.line = None;
        self.revealed.clear();
        self.password_flash_until = 0;
        self.verified = None;
        self.reauth = None;
        self.export = None;
        self.wants_open = None;
        self.wants_file = None;
        self.wants_fill = None;
        self.status = None;
        self.missing.get_mut().clear();
        self.pending.clear();
        self.job = None;
        self.retrieved = false;
        self.forget_aside();
        self.prompt.clear();
        self.login.clear();
        self.lock = Lock::default();
    }

    // ── What is on screen ───────────────────────────────────────────────────────────────

    pub(crate) fn close_dialogs(&mut self) {
        self.github_login = None;
        self.dialog = None;
        self.below.clear();
    }

    /// Whether a sheet holds changes that closing it would lose.
    pub(crate) fn editing(&self) -> bool {
        self.dialog.iter().chain(&self.below).any(|d| matches!(d, Dialog::Sheet(sheet) if sheet.dirty))
    }

    /// Runs an action chosen outside the screen, such as from a menu bar. What is being edited is not thrown
    /// away without asking.
    pub fn run(&mut self, action: Action) {
        self.active();
        if action == Action::Quit {
            // Asks about unsaved changes, and choosing it again means it.
            return self.key(Key::Ctrl('c'));
        }
        if self.editing() {
            if action == Action::Lock {
                self.ask_to_leave(action);
            } else {
                self.complain("Save or cancel what you are editing first.");
            }
            return;
        }
        self.close_dialogs();
        self.act(action);
        self.settle_palette();
    }

    fn ask_to_leave(&mut self, action: Action) {
        if let Some(open) = self.dialog.take() {
            self.below.push(open);
        }
        self.dialog = Some(Dialog::leave_editing(action));
    }

    /// Every collection by its ID, gathered once for a pass over many records.
    pub(crate) fn schemas(&self) -> HashMap<&str, &Schema> {
        self.session.as_ref().map(|s| s.schemas().into_iter().map(|s| (s.id.as_str(), s)).collect()).unwrap_or_default()
    }

    /// The records the search finds. With words, best first and in no groups; else in the groups of the view
    /// or by first tag, pinned and then the most used ones first. An unsaved account comes last.
    pub fn rows(&self) -> Vec<Row> {
        let Some(session) = &self.session else { return Vec::new() };
        let query = Query::parse(self.prompt.text());
        let view = self.current_view().map(|(_, view)| view);
        // A palette is for finding: the likeliest first, whatever has been typed.
        let ranked = (self.palette.is_some() || !query.words.is_empty()) && view.is_none();
        // A layout that groups in its own way takes the records as sorted, in one group.
        let by = match view {
            Some(view) if matches!(self.layout_kind(), "list" | "table" | "gallery") => view.group.as_str(),
            Some(_) => "none",
            None => "tag",
        };
        let mut found: Vec<(Found, &Item)> =
            self.found(&query).into_iter().filter_map(|f| f.item().map(|item| (f, item))).collect();
        let across = found.iter().any(|(f, _)| f.vault != self.vault);
        if !ranked {
            found.sort_by_cached_key(|(_, item)| {
                (item.title.to_lowercase(), item.login().to_lowercase(), item.id.clone())
            });
            if let Some(view) = view {
                self.sort_as(&mut found, &view.sort);
            }
        }
        // Nothing asked for in particular, in a list too long to take in at once.
        let browsing =
            !ranked && view.is_none() && self.scope == Scope::All && query.words.is_empty() && query.filters.is_empty();
        let mut recent: Vec<(&Id, f64)> = if browsing && found.len() > LONG_LIST {
            let used = self.usage.scores(self.now_ms);
            found
                .iter()
                .filter(|(_, item)| !item.pinned)
                .filter_map(|(_, item)| Some((&item.id, *used.get(&item.id)?)))
                .collect()
        } else {
            Vec::new()
        };
        recent.sort_by(|a, b| b.1.total_cmp(&a.1));
        recent.truncate(RECENT);
        let rank = |id: &Id| recent.iter().position(|(used, _)| *used == id);
        let colors = self.tag_colors();
        let mut rows: Vec<(Option<usize>, Row)> = found
            .into_iter()
            .map(|(found, item)| {
                let kind =
                    || found.session.schema(&item.schema).map_or_else(|| "Record".to_owned(), |s| s.name.clone());
                let recent = rank(&item.id);
                let group = match by {
                    _ if ranked => String::new(),
                    _ if item.pinned => "Pinned".into(),
                    _ if recent.is_some() => "Recent".into(),
                    "folder" => item
                        .folder
                        .as_ref()
                        .map(|f| crate::organize::folder_label(session, f))
                        .unwrap_or_else(|| "No folder".into()),
                    "type" => kind(),
                    "none" => "All".into(),
                    field if field.starts_with("field/") => {
                        let value = self.cell(&item.id, &field[6..]);
                        if value.is_empty() { "Other".into() } else { value }
                    }
                    _ => item.tags.first().cloned().unwrap_or_else(|| "Other".into()),
                };
                let side = if self.drafts.contains_key(&item.id) {
                    Side::Edited
                } else if item.schema != "login" {
                    Side::Of(kind())
                } else if item.is_kept() {
                    Side::Kept
                } else {
                    Side::Login(item.login().to_owned())
                };
                // Which vault each is in, once more than one is being searched.
                let side = match side {
                    side if !across => side,
                    Side::Login(login) | Side::Of(login) => Side::Of(format!("{} · {login}", found.vault)),
                    Side::Kept => Side::Of(format!("{} · kept", found.vault)),
                    Side::Edited => Side::Edited,
                };
                let color = item.tags.iter().find_map(|tag| colors.get(tag).copied());
                let card = Card { color, ..Card::default() };
                (recent, Row { choice: Choice::Saved(item.id.clone()), group, title: item.title.clone(), side, card })
            })
            .collect();
        if !ranked {
            rows.sort_by_cached_key(|(recent, row)| {
                (
                    row.group != "Pinned",
                    recent.unwrap_or(usize::MAX),
                    row.group == "Other" || row.group == "No folder",
                    row.group.to_lowercase(),
                )
            });
        }
        let mut rows: Vec<Row> = self.arrange(rows.into_iter().map(|(_, row)| row).collect());
        if let Some(fresh) = &self.fresh {
            rows.push(Row {
                choice: Choice::New,
                group: "Not saved".into(),
                title: fresh.config.site_name(),
                side: Side::Login(fresh.config.login.clone()),
                card: Card::default(),
            });
        }
        rows
    }

    /// Orders records as a view says: by a column, or back to front with a `-` before it. They come sorted
    /// by title, which breaks ties.
    fn sort_as(&self, found: &mut [(Found, &Item)], sort: &str) {
        let (reverse, by) = sort.strip_prefix('-').map_or((false, sort), |by| (true, by));
        match by {
            "updated" => found.sort_by(|a, b| b.1.updated.cmp(&a.1.updated)),
            "created" => found.sort_by(|a, b| b.1.created.cmp(&a.1.created)),
            "type" => found.sort_by(|a, b| a.1.schema.cmp(&b.1.schema)),
            _ => {
                if let Some(field) = by.strip_prefix("field/") {
                    // Numbers and dates by what they are, other text by its letters, and the empty last.
                    found.sort_by_cached_key(|(_, item)| {
                        let value = self.cell(&item.id, field).to_lowercase();
                        let number = value
                            .parse::<f64>()
                            .ok()
                            .or_else(|| day_of(&value).map(|day| day as f64))
                            .map(|n| n.to_bits() as i64)
                            .map(|bits| bits ^ (((bits >> 63) as u64) >> 1) as i64);
                        (value.is_empty(), number.is_none(), number, value)
                    });
                }
            }
        }
        if reverse {
            found.reverse();
        }
    }

    pub fn item(&self) -> Option<&Item> {
        match self.selected.as_ref()? {
            Choice::Saved(id) => self.session.as_ref()?.get(id),
            Choice::New => None,
        }
    }

    /// The recipe on screen, with unsaved changes.
    pub fn recipe(&self) -> Option<&SiteRecipe> {
        match self.selected.as_ref()? {
            Choice::New => self.fresh.as_ref(),
            Choice::Saved(id) => self.drafts.get(id).or_else(|| self.item()?.recipe()),
        }
    }

    pub fn draft(&self) -> Option<&SiteRecipe> {
        match self.selected.as_ref()? {
            Choice::Saved(id) => self.drafts.get(id),
            Choice::New => None,
        }
    }

    pub(crate) fn has_password_block(&self) -> bool {
        self.recipe().is_some() || self.item().is_some_and(|item| item.schema == "login" && item.password().is_some())
    }

    /// The password on screen.
    pub fn password(&self) -> Option<Result<Zeroizing<String>, GenerateError>> {
        match self.recipe() {
            Some(recipe) => self.make(recipe),
            // Other collections show their passwords as fields.
            None => {
                let item = self.item().filter(|item| item.schema == "login")?;
                Some(item.password()?.resolve(self.session.as_ref()?.root(), self.this_year))
            }
        }
    }

    pub fn make(&self, recipe: &SiteRecipe) -> Option<Result<Zeroizing<String>, GenerateError>> {
        Some(recipe.resolve(self.session.as_ref()?.root(), self.this_year))
    }

    // ── Choosing ────────────────────────────────────────────────────────────────────────

    /// Picks what Enter should copy: the exact site, then names that start with the search, then a new
    /// password for that site, and only then accounts that merely contain it.
    pub fn search_changed(&mut self) {
        let text = self.prompt.text().trim().to_owned();
        self.fresh_wanted = false;
        let query = Query::parse(&text);
        let words = Words::new(&query);
        let Some(session) = &self.session else { return };
        let keep_www = !session.settings().ignore_www;
        let site = site_name(&text, keep_www);
        let found = self.found(&query);
        let any = !found.is_empty();
        // The address of the page in front picks only a record that is for it. One that merely resembles it,
        // as a lookalike site's would, has to be chosen by hand.
        let on_page = self.start_search.as_deref().is_some_and(|page| page.trim() == text);
        let for_page = self.page_url().filter(|_| on_page).and_then(|page| {
            found.iter().filter_map(Found::item).find(|item| self.for_page(item, &page)).map(|item| item.id.clone())
        });
        // The open vault's first.
        let mut found: Vec<(bool, &Item)> =
            found.iter().filter_map(|f| Some((f.vault != self.vault, f.item()?))).collect();
        found.sort_by_key(|(elsewhere, _)| *elsewhere);
        let found: Vec<&Item> = found.into_iter().map(|(_, item)| item).filter(|item| words.name(item)).collect();
        let loose = |item: &&&Item| !keep_www && item.site.as_deref().is_some_and(|s| normalize_site(s) == site);
        let exact =
            found.iter().find(|item| item.site.as_ref() == Some(&site)).or_else(|| found.iter().find(loose)).copied();
        let close = found.iter().find(|item| words.start(item)).copied();
        let plain = !query.filters.iter().any(|f| !matches!(f, Filter::Vault(_)));
        // `github otp` asks for a field of what it finds, not for a new account.
        let asks_nothing_known = found.is_empty() && (query.hint.is_none() || !any);
        let offer = self.view.is_none()
            && plain
            && exact.is_none()
            && match self.scope {
                Scope::All => is_site_like(&text) || asks_nothing_known,
                Scope::Folder(_) => is_site_like(&text),
                _ => false,
            };
        let fresh = (offer && !site.is_empty()).then(|| session.recipe(SiteConfig::new(&*text, "")));

        let exact = exact.map(|item| item.id.clone());
        let close = close.map(|item| item.id.clone());
        self.fresh = fresh;
        let rows = self.rows();
        let first = rows.first().map(|row| row.choice.clone());
        let still_there = |choice: &Choice| *choice != Choice::New && rows.iter().any(|row| row.choice == *choice);
        let choice = if on_page {
            exact.or(for_page).map(Choice::Saved).or(self.fresh.is_some().then_some(Choice::New))
        } else if !query.words.is_empty() || plain && !text.is_empty() {
            exact.or(close).map(Choice::Saved).or(self.fresh.is_some().then_some(Choice::New)).or(first.clone())
        } else {
            self.selected.clone().filter(still_there).or(first.clone())
        };
        // A layout can leave out records the search finds, such as those with no date on a calendar.
        let left_out = |c: &Choice| self.view.is_some() && !rows.iter().any(|row| row.choice == *c);
        let choice = if choice.as_ref().is_some_and(left_out) { first } else { choice };
        self.select(choice);
    }

    pub fn select(&mut self, choice: Option<Choice>) {
        if self.selected != choice || choice == Some(Choice::New) {
            self.shown = false;
            self.setting = Setting::Type;
            self.line = None;
            self.revealed.clear();
            self.password_flash_until = 0;
            self.verified = None;
        }
        // A record of another unlocked vault takes its vault with it.
        if let Some(Choice::Saved(id)) = &choice
            && self.session.as_ref().is_none_or(|s| s.get(id).is_none())
            && let Some(vault) = self.parked.iter().find(|p| p.session.get(id).is_some()).map(|p| p.name.clone())
        {
            self.activate(&vault);
        }
        self.selected = choice;
    }

    fn move_selection(&mut self, down: bool) {
        // A calendar or a timeline lists a record once for each of its dates: the keys go to each record once.
        let mut order: Vec<Choice> = Vec::new();
        let mut seen: HashSet<Id> = HashSet::new();
        for row in self.rows() {
            match &row.choice {
                Choice::Saved(id) if !seen.insert(id.clone()) => {}
                _ => order.push(row.choice),
            }
        }
        if order.is_empty() {
            return;
        }
        let at = order.iter().position(|choice| Some(choice) == self.selected.as_ref()).unwrap_or(0);
        let next = (at + if down { 1 } else { order.len() - 1 }) % order.len();
        if next != at {
            self.select(Some(order.swap_remove(next)));
        }
    }

    /// Moves through the recipe's settings and on into the record's fields.
    fn move_line(&mut self, down: bool) {
        let settings = self.recipe().map(Setting::of).unwrap_or_default();
        let fields = self.line_ids();
        let count = settings.len() + fields.len();
        if count == 0 {
            return;
        }
        let at = match &self.line {
            Some(line) => fields.iter().position(|f| f == line).map_or(0, |at| settings.len() + at),
            None => settings.iter().position(|s| *s == self.setting).unwrap_or(0),
        };
        let next = (at + if down { 1 } else { count - 1 }) % count;
        match settings.get(next) {
            Some(setting) => self.pick_setting(*setting, None),
            None => {
                self.focus = Focus::Recipe;
                self.line = Some(fields[next - settings.len()].clone());
            }
        }
    }

    /// Gives the open record the focus, on its first line if it has no recipe.
    pub(crate) fn enter_record(&mut self) {
        self.focus = Focus::Recipe;
        if self.recipe().is_none() && self.line.is_none() {
            self.line = self.line_ids().into_iter().next();
        }
    }

    /// Goes to a setting, and also changes it if given a direction.
    pub fn pick_setting(&mut self, setting: Setting, forward: Option<bool>) {
        let Some(recipe) = self.recipe().filter(|recipe| Setting::of(recipe).contains(&setting)) else { return };
        self.login = Input::new(&recipe.config.login);
        self.setting = setting;
        self.line = None;
        self.focus = Focus::Recipe;
        if let Some(forward) = forward {
            self.step(setting, forward);
        }
    }

    // ── Changing ────────────────────────────────────────────────────────────────────────

    fn edit(&mut self, change: impl FnOnce(&mut SiteRecipe)) {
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
            None => {
                let mut item = Item::derived(recipe);
                item.folder = self.active_folder();
                item
            }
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

    /// Says whether it was copied.
    pub fn copy_text(&mut self, secret: &str, what: &str) -> bool {
        self.copy_for(secret, what, self.clipboard_seconds())
    }

    pub(crate) fn clipboard_seconds(&self) -> u64 {
        self.session.as_ref().map_or(CLEAR_SECONDS, |session| session.settings().clipboard_seconds())
    }

    pub(crate) fn copy_for(&mut self, secret: &str, what: &str, seconds: u64) -> bool {
        match (self.copy)(secret, seconds) {
            Ok(()) => {
                self.retrieved = true;
                let open = if self.clears_while_open { " while Passcloud stays open" } else { "" };
                if seconds == 0 {
                    self.say(format!("Copied {what}. Automatic clearing is off."));
                } else {
                    self.say(format!("Copied {what}. It clears in {seconds} seconds{open}."));
                }
                true
            }
            Err(e) => {
                self.complain(e);
                false
            }
        }
    }

    /// Notes a use of a record, for ranking searches. The log is read again first, as another window or the
    /// command line may have added to it.
    pub(crate) fn used(&mut self, id: &Id, field: Option<&str>, action: passcloud_core::Action) {
        let Some(session) = &self.session else { return };
        let Some(item) = session.get(id) else { return };
        let mut usage = open_usage(session, self.device.read(&self.vault, USAGE));
        usage.record(item, field, action, self.now_ms);
        // Ranking is not worth interrupting anyone for.
        let _ = self.device.write(&self.vault, USAGE, &seal_usage(session, &usage));
        self.usage = usage;
    }

    /// Drops what was remembered about a record that is deleted for good.
    pub(crate) fn forget_use(&mut self, id: &Id) {
        let Some(session) = &self.session else { return };
        self.usage = open_usage(session, self.device.read(&self.vault, USAGE));
        self.usage.forget(id);
        let _ = self.device.write(&self.vault, USAGE, &seal_usage(session, &self.usage));
    }

    /// What the account is called in messages.
    pub(crate) fn title(&self) -> String {
        match (self.item(), self.recipe()) {
            (Some(item), _) => item.title.clone(),
            (None, Some(recipe)) => recipe.config.site_name(),
            (None, None) => String::new(),
        }
    }

    // ── Actions ─────────────────────────────────────────────────────────────────────────

    pub fn can(&self, action: Action) -> bool {
        use Action as A;
        if self.touch && matches!(action, A::Quit | A::Hints | A::Focus | A::Shortcuts) {
            return false;
        }
        if self.no_quit && action == A::Quit {
            return false;
        }
        if self.session.is_none() {
            return action == A::Quit;
        }
        let item = self.item();
        let saved = item.is_some_and(|item| item.trashed.is_none());
        let trashed = item.is_some_and(|item| item.trashed.is_some());
        match action {
            A::Restore | A::ImportKeyfile | A::Attach => false,
            A::Copy | A::Reveal => self.selected.is_some(),
            A::Fill => self.can_fill && self.selected.is_some() && self.fillable(),
            A::NewVersion => !trashed && self.recipe().is_some(),
            A::Save => self.draft().is_some() || self.selected == Some(Choice::New),
            A::Undo | A::CopyOld => self.draft().is_some(),
            A::History => item.is_some_and(|item| !item.history.is_empty()),
            A::Edit | A::AddField | A::Favorite | A::Pin | A::Archive | A::Move | A::Delete => saved,
            A::Untrash | A::Purge => trashed,
            A::AnotherLogin => saved && item.is_some_and(|item| item.recipe().is_some()),
            A::Default => self.selected.is_some(),
            A::CopyPassword => self.selected.is_some() && self.password_field().is_some(),
            A::FlashPassword => self.has_password_block(),
            A::CopyUsername => self.username_field().is_some(),
            A::CopyCode => self.code_field().is_some(),
            A::OpenSite => self.site_address().is_some(),
            A::SelectField | A::Actions | A::SelectDefault => item.is_some(),
            A::OpenRecord => self.selected.is_some(),
            A::Links => item.is_some() && self.has_links(),
            A::Vaults => self.device.many(),
            A::EditFolder | A::DeleteFolder => matches!(self.scope, Scope::Folder(_)),
            A::EditView | A::DeleteView => self.view.is_some(),
            A::Magnify | A::ShowQr | A::ShowBarcode => self.selected.is_some(),
            A::Share => saved,
            A::TagColors => self.session.as_ref().is_some_and(|s| s.items().iter().any(|i| !i.tags.is_empty())),
            A::CardBack | A::CardNext => item.is_some() && self.layout_kind() == "kanban",
            A::Pair => self.pair_send,
            A::ExportSchema => matches!(self.export, Some(Export::Schema(_))),
            A::Back => {
                self.in_palette()
                    || !self.prompt.text().is_empty()
                    || self.focus != Focus::Prompt
                    || self.scope != Scope::All
                    || self.view.is_some()
            }
            _ => true,
        }
    }

    pub fn act(&mut self, action: Action) {
        if !self.can(action) {
            return;
        }
        if self.palette.is_some() {
            match action {
                Action::New => return self.new_record("login"),
                Action::Back => return self.palette_back(),
                // Editing takes the window, unless something is being edited there already.
                Action::Edit | Action::AddField if !self.leave_palette(Leave::Show) => return,
                _ => {}
            }
        }
        match action {
            Action::Copy => match (&self.line, self.password()) {
                (Some(line), _) if self.focus == Focus::Recipe => self.copy_field(&line.clone()),
                (_, Some(_)) => self.copy_password(),
                (_, None) => self.copy_first(),
            },
            Action::Default => self.run_enter(),
            Action::CopyPassword => self.copy_password(),
            Action::FlashPassword => self.flash_password(),
            Action::CopyUsername => self.copy_username(),
            Action::CopyCode => self.copy_code(),
            Action::OpenSite => self.open_site(),
            Action::SelectField => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Fields))),
            Action::Actions => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Actions))),
            Action::SelectDefault => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Default))),
            Action::OpenRecord => self.enter_record(),
            Action::Links => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Links))),
            Action::Dashboard => self.open_dashboard(),
            Action::Policy => self.open_policy(),
            Action::Vaults => {
                self.refresh_vaults();
                self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Vaults)));
            }
            Action::ExportAs => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Export))),
            Action::CopyOld => {
                let old = self.item().and_then(Item::recipe).and_then(|recipe| self.make(recipe));
                if let Some(Ok(secret)) = old {
                    self.copy_text(&secret, &format!("the old password for {}", self.title()));
                }
            }
            Action::Reveal => match &self.line {
                Some(line) if self.focus == Focus::Recipe && !(self.touch && self.has_password_block()) => {
                    self.reveal_field(&line.clone());
                }
                _ if self.item().is_some() && self.has_password_block() => self.reveal_field("password"),
                _ => self.shown ^= true,
            },
            Action::Fill => self.request_fill(),
            Action::Settings => self.dialog = Some(Dialog::settings()),
            Action::NewVersion => self.step(Setting::Version, true),
            Action::Save => self.save(),
            Action::Undo => {
                if let Some(Choice::Saved(id)) = &self.selected {
                    self.drafts.remove(id);
                    self.setting = Setting::Type;
                    self.say(format!("Put back the saved recipe for {}.", self.title()));
                }
            }
            Action::Favorite => self.update_record(|item| {
                item.favorite ^= true;
                if item.favorite { "is now a favorite" } else { "is no longer a favorite" }
            }),
            Action::Pin => self.update_record(|item| {
                item.pinned ^= true;
                if item.pinned { "is pinned to the top" } else { "is no longer pinned" }
            }),
            Action::Archive => self.update_record(|item| {
                item.archived ^= true;
                if item.archived { "is in the archive" } else { "is out of the archive" }
            }),
            Action::Move => {
                if let Some(id) = self.item().map(|item| item.id.clone()) {
                    self.dialog = Some(Dialog::Pick(Pick::new(Purpose::MoveTo(id))));
                }
            }
            Action::AnotherLogin => {
                let site = self.item().and_then(|item| item.site.clone());
                if let (Some(site), Some(session)) = (site, &self.session) {
                    self.fresh = Some(session.recipe(SiteConfig::new(site, "")));
                    self.fresh_wanted = true;
                    self.select(Some(Choice::New));
                    self.focus = Focus::Recipe;
                    self.setting = Setting::Login;
                    self.login.clear();
                }
            }
            Action::Focus => match self.focus {
                Focus::Prompt => self.focus = Focus::List,
                Focus::List if self.selected.is_some() => self.enter_record(),
                _ => self.focus = Focus::Prompt,
            },
            Action::Back => {
                if self.focus == Focus::Recipe {
                    self.focus = Focus::List;
                } else {
                    self.focus = Focus::Prompt;
                    self.scope = Scope::All;
                    self.view = None;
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
            Action::New => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::NewRecord))),
            Action::Edit => self.edit_record(),
            Action::AddField => {
                self.edit_record();
                if let Some(Dialog::Sheet(mut sheet)) = self.dialog.take() {
                    sheet.focus(self, "custom/add");
                    self.below.push(Dialog::Sheet(sheet));
                    self.dialog = Some(Dialog::Pick(Pick::new(Purpose::FieldType)));
                }
            }
            Action::Delete => self.trash_record(false),
            Action::Untrash => self.trash_record(true),
            Action::Purge => self.ask_purge(),
            Action::Keep => self.dialog = Some(Dialog::keep(self.prompt.text())),
            Action::Folders => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Browse))),
            Action::NewFolder => {
                let inside = match &self.scope {
                    Scope::Folder(id) => Some(id.clone()),
                    _ => None,
                };
                self.open_sheet(Body::Folder(crate::organize::FolderDraft::new(inside)));
            }
            Action::EditFolder => self.edit_folder(),
            Action::DeleteFolder => self.ask_delete_folder(),
            Action::Views => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Views))),
            Action::SaveView => {
                let draft = ViewDraft::new(self.prompt.text().trim().to_owned());
                self.open_sheet(Body::View(Box::new(draft)));
            }
            Action::EditView => {
                let query = self.prompt.text().trim().to_owned();
                if let Some(draft) = self.current_view().and_then(|(item, _)| ViewDraft::edit(item, query)) {
                    self.open_sheet(Body::View(Box::new(draft)));
                }
            }
            Action::DeleteView => {
                if let Some((item, _)) = self.current_view() {
                    self.dialog = Some(Dialog::Confirm(crate::dialogs::Confirm::remove_entry(item, "view")));
                }
            }
            Action::Collections => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Collections))),
            Action::Export | Action::ExportProfile => {
                self.export = Some(if action == Action::Export { Export::Backup } else { Export::Profile });
                if self.file_panels {
                    self.wants_file = Some(action);
                } else if action == Action::Export {
                    self.dialog = Some(Dialog::export());
                } else {
                    self.dialog = Some(Dialog::export_profile());
                }
            }
            Action::Import | Action::ImportSchema | Action::ExportSchema if self.file_panels => {
                self.wants_file = Some(action);
            }
            Action::Import => self.dialog = Some(Dialog::import()),
            Action::ImportSchema => self.dialog = Some(Dialog::import_schema()),
            Action::ExportSchema => self.dialog = Some(Dialog::export_schema()),
            Action::Shortcuts => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Shortcuts))),
            Action::Sync => self.open_sync(),
            Action::Magnify => self.look(Look::Large),
            Action::ShowQr => self.look(Look::Qr),
            Action::ShowBarcode => self.look(Look::Barcode),
            Action::Share => self.open_share_sheet(),
            Action::TagColors => self.dialog = Some(Dialog::Pick(Pick::new(Purpose::TagColors))),
            Action::CardBack => self.shift_card(false),
            Action::CardNext => self.shift_card(true),
            Action::Pair => self.wants_pair = true,
            Action::Restore | Action::ImportKeyfile | Action::Attach => {}
        }
    }

    /// Makes a collection from a definition someone shared. It gets an ID of its own if it brings one that
    /// is taken.
    pub(crate) fn add_schema(&mut self, text: &str) -> Result<(), String> {
        let mut schema = passcloud_core::parse_schema(text)?;
        let session = self.session.as_ref().ok_or("Locked.")?;
        if session.schema(&schema.id).is_some() {
            let taken: Vec<String> = session.schemas().iter().map(|s| s.id.clone()).collect();
            schema.id = crate::builder::slug(&schema.name, &taken);
        }
        let mut item = Item::of_kind(passcloud_core::ItemKind::Schema, schema.name.clone());
        let (name, id) = (schema.name.clone(), item.id.clone());
        item.definition = Some(Box::new(schema));
        if !self.store(item) {
            return Err(self.status().map(|s| s.text.clone()).unwrap_or_default());
        }
        let draft = self.session.as_ref().and_then(|s| s.entry(&id)).and_then(SchemaDraft::of);
        if let Some(draft) = draft {
            self.open_sheet(Body::Collection(Box::new(draft)));
        }
        self.say(format!("Imported the {name} collection."));
        Ok(())
    }

    /// Notes that a profile file or backup was saved somewhere, so that the reminder stops.
    pub fn exported(&mut self) {
        if let Some(vault) = self.take_export_vault() {
            self.backup_saved(&vault);
        }
    }

    /// Takes the export request. Only a backup or a profile can bring a lost vault back.
    pub fn take_export_vault(&mut self) -> Option<Id> {
        if !matches!(self.export.take(), None | Some(Export::Backup | Export::Profile)) {
            return None;
        }
        self.session.as_ref().map(|session| session.header().vault_id.clone())
    }

    pub fn backup_saved(&mut self, vault: &Id) {
        let now = self.now_ms;
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| &session.header().vault_id == vault && !session.settings().profile_saved)
        else {
            return;
        };
        if let Err(e) = self.dir.save_settings(session, |settings| settings.profile_saved = true, now) {
            self.complain(e.to_string());
        }
    }

    pub fn unsaved(&self) -> usize {
        self.drafts.len()
    }

    // ── Keys ────────────────────────────────────────────────────────────────────────────

    pub fn key(&mut self, key: Key) {
        self.press_key(key);
        self.settle_palette();
    }

    fn press_key(&mut self, key: Key) {
        self.active();
        if self.session.is_none() {
            if !self.palette_key(key) {
                self.lock_key(key);
            }
            return;
        }
        if key == Key::Ctrl('c') && self.palette.is_none() {
            // A second ctrl+c means it.
            if matches!(self.dialog, Some(Dialog::Confirm(_))) {
                self.lock_now();
                self.quit = true;
            } else if self.editing() {
                self.ask_to_leave(Action::Quit);
            } else {
                self.close_dialogs();
                self.act(Action::Quit);
            }
            return;
        }
        if let Some(dialog) = self.dialog.take() {
            // Only the record underneath has a second thing for enter to do.
            let key = if key == Key::ShiftEnter { Key::Enter } else { key };
            return dialog.key(self, key);
        }
        if self.palette_key(key) {
            return;
        }
        self.status = None;
        if !self.pending.is_empty() || matches!(key, Key::Ctrl(_) | Key::Alt(_) | Key::ShiftEnter) {
            self.pending.push(key);
            match self.keymap.find(&self.pending) {
                Typed::Run(action) => {
                    self.pending.clear();
                    return self.shortcut_key(action);
                }
                Typed::Begun => return self.say(format!("{} …", keymap::written(&self.pending))),
                Typed::Nothing => {
                    let begun = self.pending.len() > 1;
                    self.pending.clear();
                    if begun {
                        return self.complain("That is not a shortcut.");
                    }
                }
            }
        }
        match key {
            Key::Alt(_) | Key::ShiftEnter => return,
            Key::Ctrl(_) => return self.type_key(key),
            Key::Esc => return self.act(Action::Back),
            Key::Tab => return self.act(Action::Focus),
            Key::BackTab => {
                match self.focus {
                    Focus::Recipe => self.focus = Focus::List,
                    Focus::List => self.focus = Focus::Prompt,
                    Focus::Prompt if self.selected.is_some() => self.enter_record(),
                    Focus::Prompt => self.focus = Focus::List,
                }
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
                'e' => Action::Edit,
                'n' => Action::New,
                '/' => Action::Commands,
                ' ' if self.focus == Focus::Recipe => {
                    return match &self.line {
                        Some(line) => self.reveal_field(&line.clone()),
                        None => self.step(self.setting, true),
                    };
                }
                _ => return,
            };
            return self.act(action);
        }
        match (self.focus, key) {
            (Focus::Recipe, Key::Up | Key::Down) => self.move_line(key == Key::Down),
            (Focus::Recipe, Key::Enter) if self.line.is_some() => {
                let line = self.line.clone().unwrap_or_default();
                if self.is_link(&line) { self.follow(&line) } else { self.copy_field(&line) }
            }
            (Focus::Recipe, Key::Left | Key::Right) if self.line.is_some() => {}
            (Focus::Recipe, Key::Enter) if self.setting == Setting::Login => self.move_line(true),
            (Focus::Recipe, Key::Enter) => self.step(self.setting, true),
            (Focus::Recipe, Key::Left | Key::Right) if self.setting != Setting::Login => {
                self.step(self.setting, key == Key::Right);
            }
            (Focus::Prompt | Focus::List, Key::Up | Key::Down) => self.move_selection(key == Key::Down),
            (Focus::Prompt | Focus::List, Key::Enter) => self.run_enter(),
            (Focus::List, Key::Left | Key::Right) if self.layout_kind() == "kanban" => {
                self.shift_card(key == Key::Right);
            }
            (Focus::List, Key::Right) => self.act(Action::Focus),
            _ => self.type_key(key),
        }
    }

    /// Runs what a shortcut names. The copy keys say what is missing rather than do nothing.
    fn shortcut_key(&mut self, action: Action) {
        match action {
            Action::CopyPassword => self.copy_password(),
            Action::CopyUsername => self.copy_username(),
            Action::CopyCode => self.copy_code(),
            Action::OpenSite => self.open_site(),
            action => self.act(action),
        }
    }

    /// Reads this device's shortcuts.
    pub(crate) fn load_preferences(&mut self) {
        if let Some(saved) = self.device.preference("shortcuts") {
            self.keymap = Keymap::load(&saved);
        }
        if let Some(saved) = self.device.preference("quick-access") {
            self.shortcut = saved;
        }
    }

    /// Changes a shortcut, or all of them back with no action, and keeps that on this device.
    pub(crate) fn set_shortcut(&mut self, action: Option<Action>, typed: &str) -> Result<(), String> {
        match action {
            Some(action) => self.keymap.set(action, typed)?,
            None => self.keymap.reset(),
        }
        self.device.set_preference("shortcuts", &self.keymap.save())
    }

    /// Changes the key that summons the palette. The host then watches for it.
    pub(crate) fn set_quick_access(&mut self, typed: &str) -> Result<(), String> {
        self.shortcut = keymap::accelerator(typed)?;
        self.wants_shortcut = true;
        self.device.set_preference("quick-access", &self.shortcut)
    }

    /// Whether letters go into a text field.
    pub fn is_typing(&self) -> bool {
        match self.focus {
            Focus::Prompt => true,
            Focus::List => false,
            Focus::Recipe => self.line.is_none() && self.setting == Setting::Login && self.recipe().is_some(),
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
            (TextField::Filter, Some(Dialog::Pick(list))) => {
                list.filter = Input::new(text);
                list.pick = 0;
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
        } else if let Some(dialog) = self.dialog.take() {
            dialog.paste(self, text);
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
