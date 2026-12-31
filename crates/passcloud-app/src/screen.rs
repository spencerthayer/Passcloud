//! The wording both apps share, and the whole screen as data for an app that paints with HTML.
//!
//! The contract is [`Screen`] out and [`Did`](crate::Did) back. A painter draws what it is told and decides
//! nothing:
//!
//! - `vault.rows` are the list, or a table when `vault.columns` is not empty (each row then has `cells`), or
//!   another layout when `vault.layout` says so: a row then also has its [`Card`], and a board takes
//!   [`Did::Card`](crate::Did) back. `vault.scope` heads it when it shows a folder, the archive, the trash or
//!   a saved view.
//! - `vault.item` is the open record: the password block (`password`), the recipe (`settings`), its `fields`
//!   ([`FieldView`]), the records that point at it (`referrers`) and what can be done with it (`actions`).
//! - `vault.dialog` is the one dialog on top. `pick` is a searchable list; `sheet` is a column of
//!   [`Control`]s with the live one marked, and `keys` says which keys act on it. The record editor, the
//!   collection builder, a field definition, a view, a folder and a share are all sheets. `show` is a value
//!   looked at closely.
//! - `vault.deriving` or `lock.deriving`: call [`App::derive`] once the screen is painted.
//! - [`App::wants_file`] and [`App::wants_open`] ask the host for a file panel or to open an address.
//!
//! A concealed value is in none of these unless the user asked to see it.
//!
//! The terminal app paints the same [`Screen`], reading its fields instead of its JSON.

use std::borrow::Cow;
use std::collections::BTreeMap;

use passcloud_core::{Appearance, Item, Session, SiteRecipe};
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::{
    Action, App, Card, Choice, Code, Dialog, FieldView, Flow, Focus, Layout, Linked, Scope, Setting, Side, Step,
    dialogs::{SETTINGS_NOTE, commands, history, setting_links, toggles},
    organize::folder_label,
    pick::{Pick, Purpose},
    sheet::Control,
    show::{Look, kind_of},
};

/// A text field on screen that the user can type in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextField {
    Master,
    Prompt,
    Login,
    Filter,
    /// A line of the open form.
    Form(usize),
}

/// What an unsaved recipe change does: the lines that go, the lines that come, and what it means.
pub struct Changes {
    pub old: Vec<(&'static str, String)>,
    pub new: Vec<(&'static str, String)>,
    pub note: &'static str,
}

pub fn origin(item: &Item) -> String {
    match item.recipe() {
        None if item.schema != "login" => "Kept in the vault, encrypted.".into(),
        None => "Kept in the vault, encrypted. Back it up.".into(),
        Some(recipe) => format!("Made for {}, never stored.", recipe.config.site_name()),
    }
}

pub fn empty_list(app: &App) -> &'static str {
    if app.scope == Scope::Trash {
        "The trash is empty."
    } else if app.scope == Scope::Archive {
        "Nothing is archived."
    } else if matches!(app.scope, Scope::Folder(_)) && app.prompt.text().is_empty() {
        "This folder is empty."
    } else if app.prompt.text().is_empty() {
        "Nothing saved yet. Type a site, like example.com, to make its password."
    } else {
        "No account matches."
    }
}

pub fn lock_title(app: &App) -> &'static str {
    match (app.lock_step(), app.flow()) {
        (Step::Welcome, _) => "Welcome",
        (Step::Discard, _) => "Delete this vault",
        (_, Flow::Open) => "Unlock",
        (_, Flow::New) => "New vault",
        (_, Flow::Restore) => "Restore",
        (_, Flow::Recover) => "Your vault is missing",
    }
}

/// What the lock screen's field asks for.
pub fn lock_hint(app: &App) -> &'static str {
    match app.lock_step() {
        Step::Welcome => "Have you used Passcloud before?",
        Step::Security => "Choose how it is protected",
        Step::Discard => "Type delete to confirm",
        Step::File => "Path to a profile file or a backup",
        Step::Master => "Master password",
        Step::Again => "Type it again",
        Step::Record => "Type or paste it back",
        Step::Secret => "Recovery secret",
    }
}

/// What the lock screen says, and whether it is a problem.
pub fn lock_note(app: &App) -> Option<(&str, bool)> {
    if let Some(problem) = &app.lock.problem {
        return Some((problem, true));
    }
    let note = match (app.flow(), app.lock_step()) {
        (_, Step::Welcome) => {
            "If you use Passcloud on another device, restore from it: a new vault would make different passwords."
        }
        (_, Step::Security) => return None,
        (_, Step::Discard) => {
            "Without its recovery profile or a backup, this vault's passwords can never be made again."
        }
        (Flow::Recover, Step::Master) => {
            "This device kept a copy of a vault that is no longer here. Type its master password to bring it back."
        }
        (_, Step::Record) => {
            "Write this down and keep it apart from your backups. Without it, or your master \
             password, every password is lost. It is not shown again."
        }
        (Flow::New, _) => "Every password comes from this one, and nobody can reset it. Use five or more random words.",
        (Flow::Restore, Step::Master) => "Type the master password this file was made with.",
        (Flow::Open, Step::Master) if app.header_copy().is_some() => {
            "vault.json is missing or damaged, but a copy a sync service made is here. Unlock to put it back."
        }
        _ => return None,
    };
    Some((note, false))
}

/// `None` if the open account has no unsaved change. The passwords are only in it while they are shown.
pub fn changes(app: &App) -> Option<Changes> {
    let (draft, saved) = (app.draft()?, app.item()?.recipe()?);
    let (before, after) = (Setting::of(saved), Setting::of(draft));
    let year = app.this_year;
    let changed = |s: &Setting| before.contains(s) != after.contains(s) || s.show(saved, year) != s.show(draft, year);
    let make = |recipe: &SiteRecipe| app.make(recipe).and_then(Result::ok);
    let (was, will) = (make(saved), make(draft));
    let lines = |settings: &[Setting], recipe: &SiteRecipe, secret: Option<&str>| {
        let shown = settings.iter().filter(|s| changed(s)).map(|s| (s.label(), s.show(recipe, year)));
        shown.chain(secret.filter(|_| app.shown).map(|secret| ("password", secret.to_owned()))).collect()
    };
    Some(Changes {
        old: lines(&before, saved, was.as_ref().map(|s| s.as_str())),
        new: lines(&after, draft, will.as_ref().map(|s| s.as_str())),
        note: match (&was, &will) {
            (Some(was), Some(will)) if was == will => "The password stays the same.",
            (_, None) => "These settings can't make a password.",
            _ => "This makes a different password. Change it on the site, then save.",
        },
    })
}

/// Everything to paint. Holds no hidden password: one is only here while the user has it on show.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub version: &'static str,
    pub place: String,
    pub touch: bool,
    /// This is the quick-access palette rather than the window.
    pub palette: bool,
    pub lock: Option<LockScreen>,
    pub appearance: Appearance,
    pub vault: Option<VaultScreen>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockScreen {
    pub title: &'static str,
    /// Which vault, once there is more than one.
    pub vault: Option<String>,
    pub hint: &'static str,
    pub enter: &'static str,
    /// Whether there is an earlier question to go back to.
    pub back: bool,
    pub note: Option<String>,
    pub bad: bool,
    pub deriving: bool,
    /// Whether there is a field to type in.
    pub field: bool,
    /// Whether the field hides what is typed.
    pub hidden: bool,
    /// Lines to pick from, on the first questions.
    pub options: Vec<LockOption>,
    /// A new recovery secret, to write down.
    pub reveal: Option<String>,
    pub keys: Vec<LockKey>,
}

impl Drop for LockScreen {
    fn drop(&mut self) {
        self.reveal.zeroize();
    }
}

#[derive(Serialize)]
pub struct LockOption {
    pub label: &'static str,
    pub detail: &'static str,
    pub selected: bool,
}

#[derive(Serialize)]
pub struct LockKey {
    pub key: &'static str,
    pub label: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultScreen {
    pub fingerprint: String,
    pub made: usize,
    pub kept: usize,
    /// Records of other collections.
    pub other: usize,
    pub prompt: String,
    pub focus: Focus,
    /// What the list is narrowed to, other than by the search.
    pub scope: Option<ScopeScreen>,
    /// Ways to narrow the list, each a search that can be typed. None where there is nothing to narrow by.
    pub filters: Vec<FilterScreen>,
    /// The headings of a table. None for a list.
    pub columns: Vec<String>,
    /// What goes around the rows of a gallery, a board, a calendar and the other layouts.
    pub layout: Option<Layout>,
    pub rows: Vec<RowScreen>,
    pub empty: &'static str,
    /// Set while the master password is being checked again.
    pub deriving: bool,
    pub item: Option<ItemScreen>,
    pub hints: Vec<Hint>,
    pub status: Option<StatusScreen>,
    pub dialog: Option<DialogScreen>,
    /// The first keys of the changed shortcuts, for a page to hand over from its fields.
    pub shortcuts: Vec<String>,
    /// A shortcut of several keys is half typed, so every key is its next one.
    pub pending: bool,
}

#[derive(Serialize)]
pub struct FilterScreen {
    pub query: String,
    pub label: String,
    pub count: usize,
}

#[derive(Serialize)]
pub struct ScopeScreen {
    pub label: String,
    pub actions: Vec<Hint>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowScreen {
    pub id: String,
    pub group: String,
    pub title: String,
    pub side: String,
    /// `login`, `kept`, `edited` or `record`.
    pub kind: &'static str,
    /// The username of a kept login, whose `side` says only that it is kept.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub login: String,
    pub selected: bool,
    /// One for each column of a table.
    pub cells: Vec<String>,
    #[serde(flatten)]
    pub card: Card,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemScreen {
    pub title: String,
    pub favorite: bool,
    pub origin: String,
    /// The collection, folder and tags, for a saved record.
    pub about: String,
    /// Its tags that have a color.
    pub tags: Vec<TagScreen>,
    /// Whether there is a password block.
    pub password: bool,
    /// The password while it is shown.
    pub value: Option<String>,
    /// Why there is no password.
    pub problem: Option<String>,
    pub changes: Option<ChangesScreen>,
    pub settings: Vec<SettingScreen>,
    pub fields: Vec<FieldView>,
    /// The records that point at this one.
    pub referrers: Vec<Linked>,
    /// What can be done with it.
    pub actions: Vec<Hint>,
}

#[derive(Serialize)]
pub struct TagScreen {
    pub name: String,
    pub color: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangesScreen {
    pub old: Vec<(&'static str, String)>,
    pub new: Vec<(&'static str, String)>,
    pub note: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingScreen {
    pub id: Setting,
    pub label: &'static str,
    pub value: String,
    /// For settings that are on or off.
    pub on: Option<bool>,
    pub live: bool,
    /// Whether it can be copied.
    pub copy: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hint {
    pub key: Cow<'static, str>,
    pub label: Cow<'static, str>,
    pub action: Action,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusScreen {
    pub text: String,
    pub bad: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum DialogScreen {
    Settings {
        note: &'static str,
        rows: Vec<SwitchRow>,
        pick: usize,
    },
    Commands {
        filter: String,
        rows: Vec<PickRow>,
        pick: usize,
    },
    History {
        rows: Vec<PickRow>,
        pick: usize,
        shown: bool,
    },
    Form {
        title: &'static str,
        note: &'static str,
        fields: Vec<FieldScreen>,
        at: usize,
        problem: Option<String>,
    },
    Confirm {
        title: &'static str,
        question: String,
        verb: &'static str,
        cancel: &'static str,
    },
    Pick {
        title: String,
        context: bool,
        note: String,
        filter: String,
        rows: Vec<PickRow>,
        pick: usize,
        keys: Vec<LockKey>,
    },
    Sheet {
        title: String,
        note: &'static str,
        problem: Option<String>,
        controls: Vec<Control>,
        keys: Vec<LockKey>,
    },
    /// A value in large type, or as a QR code or barcode.
    Show {
        title: &'static str,
        note: String,
        characters: Vec<Character>,
        code: Option<Code>,
        keys: Vec<LockKey>,
    },
}

#[derive(Serialize)]
pub struct Character {
    pub text: String,
    /// What it is: `digit`, `upper case`, `symbol` and so on.
    pub kind: &'static str,
}

#[derive(Serialize)]
pub struct SwitchRow {
    pub label: &'static str,
    pub on: bool,
    /// For a line that leads somewhere instead: what it is set to now.
    pub value: Option<String>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PickRow {
    pub label: String,
    pub folder_context: bool,
    pub side: String,
    pub group: String,
    pub on: Option<bool>,
    /// What `ctrl+d` does to the line, for a button on it.
    pub tool: Option<&'static str>,
    /// `add` or `del`, for a line of a comparison.
    pub tone: &'static str,
    pub color: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<passcloud_core::ColorTheme>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<passcloud_core::AppIcon>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldScreen {
    pub label: &'static str,
    pub hint: &'static str,
    /// Empty for a secret. What the user types stays in the field, and nothing sends it back.
    pub text: String,
    pub hidden: bool,
}

fn key_hints(all: Vec<(&'static str, &'static str)>) -> Vec<LockKey> {
    all.into_iter().map(|(key, label)| LockKey { key, label: label.into() }).collect()
}

/// The name of a choice, for a click to send back.
fn choice_id(choice: &Choice) -> String {
    match choice {
        Choice::Saved(id) => id.to_string(),
        Choice::New => "new".into(),
    }
}

impl App {
    pub fn preview_appearance(&self) -> passcloud_core::Appearance {
        let mut appearance = self.session.as_ref().map(Session::appearance).unwrap_or_default();
        if let Some(Dialog::Pick(picker)) = &self.dialog
            && matches!(picker.purpose, Purpose::ColorTheme | Purpose::GoghCatalog)
            && let Some(theme) = picker.lines(self).get(picker.pick).and_then(crate::PickLine::theme)
        {
            appearance.palette =
                self.session.as_ref().and_then(|session| theme.palette(&session.settings().custom_themes));
            appearance.theme = theme;
        }
        appearance
    }

    /// `keys` names the shortcut for an action, in the way of the system the app runs on.
    pub fn screen(&self, keys: fn(Action) -> &'static str) -> Screen {
        Screen {
            version: concat!("v", env!("CARGO_PKG_VERSION")),
            place: if self.known.len() > 1 { self.vault.clone() } else { self.place.clone() },
            touch: self.touch,
            palette: self.in_palette(),
            lock: self.session.is_none().then(|| self.lock_screen()),
            appearance: self.preview_appearance(),
            vault: self.vault_screen(keys),
        }
    }

    fn lock_screen(&self) -> LockScreen {
        let note = lock_note(self);
        LockScreen {
            title: lock_title(self),
            vault: (self.vault_names().len() > 1).then(|| self.vault.clone()),
            hint: lock_hint(self),
            enter: match (self.lock_step(), self.flow()) {
                (Step::Discard, _) => "delete",
                (_, Flow::Open) => "unlock",
                _ => "continue",
            },
            back: self.lock_goes_back(),
            bad: note.is_some_and(|(_, bad)| bad),
            note: note.map(|(text, _)| text.to_owned()),
            deriving: self.is_deriving(),
            field: self.lock_types(),
            hidden: !matches!(self.lock_step(), Step::File | Step::Record | Step::Discard),
            options: self
                .lock_options()
                .iter()
                .enumerate()
                .map(|(at, &(label, detail))| LockOption { label, detail, selected: at == self.lock.pick })
                .collect(),
            reveal: self.new_secret().map(|secret| secret.to_string()),
            keys: self.lock_choices().into_iter().map(|(key, label)| LockKey { key, label }).collect(),
        }
    }

    /// Counts what each filter would leave of the whole list. A folder or a view is already narrowed.
    fn filters(&self, items: &[&Item]) -> Vec<FilterScreen> {
        if self.in_palette() || self.view.is_some() || self.scope != Scope::All {
            return Vec::new();
        }
        let (mut all, mut favorites, mut kept, mut tags) = (0, 0, 0, BTreeMap::<String, usize>::new());
        for item in items.iter().filter(|item| !item.archived) {
            all += 1;
            favorites += usize::from(item.favorite);
            kept += usize::from(item.is_kept());
            for tag in &item.tags {
                *tags.entry(tag.to_lowercase()).or_default() += 1;
            }
        }
        if favorites == 0 && kept == 0 && tags.is_empty() {
            return Vec::new();
        }
        let chip = |query: String, label: String, count| FilterScreen { query, label, count };
        let mut filters = vec![chip(String::new(), "all".into(), all)];
        if favorites > 0 {
            filters.push(chip("is:favorite".into(), "favorites".into(), favorites));
        }
        if kept > 0 {
            filters.push(chip("is:kept".into(), "kept".into(), kept));
        }
        // A tag with a quote in it can't be typed as a search.
        filters.extend(tags.into_iter().filter(|(tag, _)| !tag.contains('"')).map(|(tag, count)| {
            let query = if tag.contains(char::is_whitespace) { format!("tag:\"{tag}\"") } else { format!("#{tag}") };
            chip(query, format!("#{tag}"), count)
        }));
        filters
    }

    fn vault_screen(&self, keys: fn(Action) -> &'static str) -> Option<VaultScreen> {
        let session = self.session.as_ref()?;
        let items = session.items();
        let kept = items.iter().filter(|item| item.schema == "login" && item.is_kept()).count();
        let made = items.iter().filter(|item| item.recipe().is_some()).count();
        let columns = self.columns();
        let all = self.rows();
        let layout = self.layout_screen(&all);
        let rows = all.into_iter().map(|row| {
            let login = match (&row.side, &row.choice) {
                (Side::Kept, Choice::Saved(id)) => {
                    session.get(id).map(|item| item.login().to_owned()).unwrap_or_default()
                }
                _ => String::new(),
            };
            let (side, kind) = match row.side {
                Side::Login(login) => (login, "login"),
                Side::Kept => ("kept".into(), "kept"),
                Side::Edited => ("edited".into(), "edited"),
                Side::Of(name) => (name, "record"),
            };
            let selected = self.selected.as_ref() == Some(&row.choice);
            let card = row.card;
            let cells = columns
                .iter()
                .map(|(column, _)| match &row.choice {
                    Choice::Saved(id) => self.cell(id, column),
                    Choice::New if column == "title" => row.title.clone(),
                    Choice::New => String::new(),
                })
                .collect();
            RowScreen {
                id: choice_id(&row.choice),
                group: row.group,
                title: row.title,
                side,
                kind,
                login,
                selected,
                cells,
                card,
            }
        });
        let rows: Vec<RowScreen> = rows.collect();
        Some(VaultScreen {
            fingerprint: session.fingerprint(),
            made,
            kept,
            other: items.len() - made - kept,
            prompt: self.prompt.text().to_owned(),
            focus: self.focus,
            scope: self.scope_screen(keys),
            filters: self.filters(&items),
            columns: columns.into_iter().map(|(_, label)| label).collect(),
            layout,
            rows,
            empty: empty_list(self),
            deriving: self.is_deriving(),
            // A palette shows no record, so nothing of one is sent to it.
            item: (!self.in_palette()).then(|| self.item_screen(keys)).flatten(),
            hints: self.hints(keys),
            status: self.status().map(|status| StatusScreen { text: status.text.clone(), bad: status.bad }),
            dialog: self.dialog.as_ref().map(|dialog| self.dialog_screen(dialog, keys)),
            shortcuts: if self.touch { Vec::new() } else { self.keymap.changed_firsts() },
            pending: !self.pending.is_empty(),
        })
    }

    /// The key of an action: the user's, where it was changed.
    fn key_label(&self, keys: fn(Action) -> &'static str, action: Action) -> Cow<'static, str> {
        match self.keymap.changed(action).filter(|_| !self.touch) {
            Some(changed) => changed.into(),
            None => keys(action).into(),
        }
    }

    fn buttons(&self, keys: fn(Action) -> &'static str, all: &[(Action, &'static str)]) -> Vec<Hint> {
        all.iter()
            .filter(|(action, _)| self.can(*action))
            .map(|&(action, label)| Hint { key: self.key_label(keys, action), label: label.into(), action })
            .collect()
    }

    fn scope_screen(&self, keys: fn(Action) -> &'static str) -> Option<ScopeScreen> {
        let session = self.session.as_ref()?;
        let (label, actions): (String, &[(Action, &str)]) = match (&self.view, &self.scope) {
            (Some(_), _) => (
                format!("View: {}", self.current_view()?.0.title),
                &[(Action::EditView, "edit"), (Action::DeleteView, "delete"), (Action::Back, "close")],
            ),
            (None, Scope::All) => return None,
            (None, Scope::Archive) => ("Archive".into(), &[(Action::Back, "close")]),
            (None, Scope::Trash) => ("Trash".into(), &[(Action::Back, "close")]),
            (None, Scope::Folder(id)) if self.in_palette() => {
                (format!("Folder: {}", folder_label(session, id)), &[(Action::Back, "up")])
            }
            (None, Scope::Folder(id)) => (
                format!("Folder: {}", folder_label(session, id)),
                &[
                    (Action::EditFolder, "rename"),
                    (Action::NewFolder, "new inside"),
                    (Action::DeleteFolder, "delete"),
                    (Action::Back, "close"),
                ],
            ),
        };
        Some(ScopeScreen { label, actions: self.buttons(keys, actions) })
    }

    fn item_screen(&self, keys: fn(Action) -> &'static str) -> Option<ItemScreen> {
        let selected = self.selected.as_ref()?;
        let item = self.item();
        let (title, origin) = match (selected, item) {
            (_, Some(item)) => (item.title.clone(), origin(item)),
            (Choice::New, _) => (self.fresh.as_ref()?.config.site_name(), "Made just now, not saved.".to_owned()),
            _ => return None,
        };
        let password = self.password();
        let settings = self.recipe().map(|recipe| {
            let screen = |id: Setting| SettingScreen {
                id,
                label: id.label(),
                value: if id == Setting::Login { recipe.config.login.clone() } else { id.show(recipe, self.this_year) },
                on: id.switch(recipe),
                live: self.focus == Focus::Recipe && self.line.is_none() && self.setting == id,
                copy: id == Setting::Login && !recipe.config.login.is_empty() && item.is_some(),
            };
            Setting::of(recipe).into_iter().map(screen).collect()
        });
        let about = item.zip(self.session.as_ref()).map(|(item, session)| {
            let mut about = vec![session.schema(&item.schema).map_or("Record", |s| &s.name).to_owned()];
            about.extend(item.folder.as_ref().map(|f| folder_label(session, f)));
            about.extend(item.tags.iter().map(|t| format!("#{t}")));
            for (on, word) in
                [(item.pinned, "pinned"), (item.archived, "archived"), (item.trashed.is_some(), "in the trash")]
            {
                if on {
                    about.push(word.into());
                }
            }
            about.join(" · ")
        });
        let colors = self.tag_colors();
        let tags = item
            .map(|item| {
                item.tags.iter().filter_map(|t| Some(TagScreen { name: t.clone(), color: colors.get(t)? })).collect()
            })
            .unwrap_or_default();
        let favorite = item.is_some_and(|item| item.favorite);
        let pinned = item.is_some_and(|item| item.pinned);
        let archived = item.is_some_and(|item| item.archived);
        let actions = self.buttons(
            keys,
            &[
                (Action::Actions, "actions"),
                (Action::Edit, "edit"),
                (Action::Favorite, if favorite { "unfavorite" } else { "favorite" }),
                (Action::Pin, if pinned { "unpin" } else { "pin" }),
                (Action::Move, "folder"),
                (Action::Archive, if archived { "unarchive" } else { "archive" }),
                (Action::History, "history"),
                (Action::Magnify, "large"),
                (Action::ShowQr, "QR"),
                (Action::Share, "share"),
                (Action::CardBack, "← column"),
                (Action::CardNext, "column →"),
                (Action::Delete, "trash"),
                (Action::Untrash, "restore"),
                (Action::Purge, "delete forever"),
            ],
        );
        Some(ItemScreen {
            title,
            origin,
            about: about.unwrap_or_default(),
            tags,
            favorite,
            password: password.is_some(),
            value: match &password {
                Some(Ok(secret)) if self.password_is_visible() => Some(secret.to_string()),
                _ => None,
            },
            problem: match &password {
                Some(Err(e)) => Some(e.to_string()),
                _ => None,
            },
            changes: changes(self).map(|Changes { old, new, note }| ChangesScreen { old, new, note }),
            settings: settings.unwrap_or_default(),
            fields: self.fields(),
            referrers: self.referrers(),
            actions,
        })
    }

    fn hints(&self, keys: fn(Action) -> &'static str) -> Vec<Hint> {
        if self.in_palette() {
            return self.palette_hints(keys);
        }
        let mut all = Vec::new();
        if self.focus == Focus::Recipe {
            all.push((Action::Back, "back"));
        }
        all.push((Action::New, "new"));
        all.extend([(Action::Fill, "fill"), (Action::Copy, "copy")]);
        let has_password = self.has_password_block();
        let shown = if has_password { self.password_is_visible() } else { self.shown };
        if !self.touch || has_password {
            all.push((Action::Reveal, if shown { "hide" } else { "show" }));
        }
        all.extend([(Action::Save, "save"), (Action::CopyOld, "copy old"), (Action::Undo, "undo")]);
        if self.all_hints {
            all.extend([(Action::NewVersion, "new version"), (Action::Focus, "change focus"), (Action::Lock, "lock")]);
        }
        all.extend([(Action::Edit, "edit"), (Action::Folders, "folders")]);
        if self.all_hints {
            all.extend([(Action::Dashboard, "security"), (Action::Vaults, "vaults"), (Action::Import, "import")]);
        }
        all.extend([(Action::Commands, "commands"), (Action::Hints, if self.all_hints { "less" } else { "more" })]);
        all.retain(|(action, _)| self.can(*action));
        // What enter does, where that is not copying the password.
        let other = (self.focus != Focus::Recipe).then(|| self.enter_action()).flatten().filter(|choice| {
            let password = choice.field.as_deref().is_none_or(|field| field == "password");
            !(choice.action == passcloud_core::Action::Copy && password && self.password().is_some())
        });
        let enter = |action| action == Action::Copy && other.is_none() && self.focus != Focus::Recipe && !self.touch;
        let key = |action| if enter(action) { Cow::Borrowed("enter") } else { self.key_label(keys, action) };
        let mut hints: Vec<Hint> =
            all.into_iter().map(|(action, label)| Hint { key: key(action), label: label.into(), action }).collect();
        if let Some(choice) = other {
            let label = self.action_label(&choice);
            let label = if label == "Fill into the page" { "fill".into() } else { label.to_lowercase().into() };
            let key = if self.touch { "" } else { "enter" }.into();
            // The command that does the same would be a second button for it.
            let same = App::action_shortcut(&choice);
            hints.retain(|hint| Some(hint.action) != same && !(label == "fill" && hint.action == Action::Fill));
            hints.insert(0, Hint { key, label, action: Action::Default });
        }
        hints
    }

    /// What the keys of the palette do (quick access 21.1).
    fn palette_hints(&self, keys: fn(Action) -> &'static str) -> Vec<Hint> {
        let enter = match self.enter_action() {
            Some(choice) => self.action_label(&choice).to_lowercase(),
            None => "copy password".into(),
        };
        let hint = |key: &'static str, label: String, action| Hint { key: key.into(), label: label.into(), action };
        let mut all = Vec::new();
        if self.selected.is_some() {
            all.push(hint("enter", enter, Action::Default));
        }
        if self.can(Action::SelectField) {
            all.push(hint("→", "fields".into(), Action::SelectField));
        }
        all.push(hint("shift+tab", "folders".into(), Action::Folders));
        if self.can(Action::Actions) {
            all.push(hint("tab", "actions".into(), Action::Actions));
            let key = self.key_label(keys, Action::OpenRecord);
            all.push(Hint { key, label: "open".into(), action: Action::OpenRecord });
        }
        let key = self.key_label(keys, Action::New);
        all.push(Hint { key, label: "new".into(), action: Action::New });
        let back = if matches!(self.scope, Scope::Folder(_)) { "up" } else { "close" };
        all.push(hint("esc", back.into(), Action::Back));
        all
    }

    fn dialog_screen(&self, dialog: &Dialog, keys: fn(Action) -> &'static str) -> DialogScreen {
        match dialog {
            Dialog::Settings { pick } => DialogScreen::Settings {
                note: SETTINGS_NOTE,
                rows: toggles(self)
                    .into_iter()
                    .map(|t| SwitchRow { label: t.label, on: t.on, value: None })
                    .chain(setting_links(self).into_iter().map(|(label, value)| SwitchRow {
                        label,
                        on: false,
                        value: Some(value),
                    }))
                    .collect(),
                pick: *pick,
            },
            Dialog::Commands { filter, pick } => DialogScreen::Commands {
                filter: filter.text().to_owned(),
                rows: commands(self, filter.text())
                    .into_iter()
                    .map(|(action, label, _)| PickRow {
                        label: label.into(),
                        side: self.key_label(keys, action).into(),
                        ..PickRow::default()
                    })
                    .collect(),
                pick: *pick,
            },
            Dialog::History { pick } => DialogScreen::History {
                rows: history(self)
                    .into_iter()
                    .map(|past| PickRow {
                        label: match &past.value {
                            Some(value) if self.shown => value.to_string(),
                            _ => past.what,
                        },
                        side: past.when,
                        ..PickRow::default()
                    })
                    .collect(),
                pick: *pick,
                shown: self.shown,
            },
            Dialog::Form(form) => DialogScreen::Form {
                title: form.title,
                note: form.note,
                fields: form
                    .fields
                    .iter()
                    .map(|field| FieldScreen {
                        label: field.label,
                        hint: field.hint,
                        text: if field.hidden { String::new() } else { field.input.text().to_owned() },
                        hidden: field.hidden,
                    })
                    .collect(),
                at: form.at,
                problem: form.problem.clone(),
            },
            Dialog::Confirm(confirm) => DialogScreen::Confirm {
                title: confirm.title,
                question: confirm.question.clone(),
                verb: confirm.verb,
                cancel: confirm.cancel,
            },
            Dialog::Pick(list @ Pick { purpose: Purpose::Look(look, field), .. }) => {
                let value = self.looked_at(*look, field.as_deref()).map(|(_, value)| value).unwrap_or_default();
                DialogScreen::Show {
                    title: look.title(),
                    note: list.note(self),
                    characters: match look {
                        Look::Large => {
                            value.chars().map(|c| Character { text: c.to_string(), kind: kind_of(c) }).collect()
                        }
                        _ => Vec::new(),
                    },
                    code: self.code_of(*look, &value),
                    keys: key_hints(vec![("esc", "close")]),
                }
            }
            Dialog::Pick(list) => DialogScreen::Pick {
                title: list.title(self),
                context: list.context,
                note: list.note(self),
                filter: list.filter.text().to_owned(),
                rows: list
                    .lines(self)
                    .into_iter()
                    .map(|line| {
                        let folder_context = matches!(list.purpose, Purpose::Browse | Purpose::ManageFolders(_))
                            && line.context_folder().is_some();
                        let (theme, icon) = (line.theme(), line.icon());
                        let side = line.shortcut.map_or(line.side, |action| {
                            // Enter is the key of the first action, whatever the menu calls it.
                            if action == Action::Default && !self.touch {
                                "enter".into()
                            } else {
                                self.key_label(keys, action).into()
                            }
                        });
                        PickRow {
                            icon,
                            theme,
                            label: line.label,
                            folder_context,
                            side,
                            group: line.group,
                            on: line.on,
                            tool: line.tool,
                            tone: line.tone,
                            color: line.color,
                        }
                    })
                    .collect(),
                pick: list.pick,
                keys: key_hints(list.keys(self)),
            },
            Dialog::Sheet(sheet) => DialogScreen::Sheet {
                title: sheet.title(),
                note: sheet.note(),
                problem: sheet.problem.clone(),
                controls: sheet.controls(self),
                keys: key_hints(sheet.keys(self)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use passcloud_core::{
        Id, Keys, Memory, ProfileFile, RecoverySecret, Secret, SecurityMode, Session, SiteConfig, VaultStore,
    };

    use super::*;
    use crate::{Flow, Keeper, Key, MemoryKeeper, Nowhere};

    const NOW: u64 = 1_766_500_000_000;

    fn setup() -> ProfileFile {
        let mut setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
        setup.profile.profile_id = "a".repeat(26).parse::<Id>().unwrap();
        setup
    }

    /// Unlocked, with keys given rather than derived. The first one makes the vault.
    fn app(dir: &std::path::Path) -> App {
        let setup = setup();
        let keys = || Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
        let dir = VaultStore::folder(dir);
        if !dir.exists() {
            dir.create(&mut Session::create_with(keys(), &setup).unwrap()).unwrap();
        }
        let mut app = App::new(dir, Box::new(|_, _| Ok(())), Box::new(Nowhere));
        app.tick(NOW, 2026);
        app.unlock(keys());
        // Past the reminder to save a recovery profile.
        app.exported();
        app.dialog = None;
        app
    }

    fn press(app: &mut App, keys: &[&str]) {
        keys.iter().for_each(|key| app.key(key.parse().unwrap()));
    }

    fn json(app: &App) -> String {
        serde_json::to_string(&app.screen(|_| "")).unwrap()
    }

    #[test]
    fn a_hidden_password_never_leaves_the_app() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = app(tmp.path());
        app.type_text(TextField::Prompt, "github.com");
        press(&mut app, &["ctrl+s"]);
        app.pick_setting(Setting::Version, Some(true));
        let new = app.password().unwrap().unwrap();
        let old = app.make(app.item().unwrap().recipe().unwrap()).unwrap().unwrap();
        // Quotes and backslashes are escaped in JSON.
        let has = |text: &str, secret: &str| text.contains(serde_json::to_string(secret).unwrap().trim_matches('"'));
        let hidden = json(&app);
        assert!(!has(&hidden, &new) && !has(&hidden, &old) && hidden.contains("different password"));
        app.act(Action::Reveal);
        let shown = json(&app);
        assert!(has(&shown, &new) && has(&shown, &old));

        app.act(Action::Keep);
        app.type_text(TextField::Form(2), "hunter2-hunter2");
        assert!(!json(&app).contains("hunter2"));
        app.lock_now();
        assert!(!json(&app).contains("github"));
    }

    #[test]
    fn two_open_apps_see_each_other() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (app(tmp.path()), app(tmp.path()));
        let item = Item::derived(a.session.as_ref().unwrap().recipe(SiteConfig::new("github.com", "spencer")));
        a.store(item);
        assert!(b.tick(NOW + 500, 2026));
        assert_eq!(b.rows().iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["github.com"]);

        b.store(Item::kept("Wi-Fi", "", Secret::new("hunter2")));
        a.tick(NOW + 500, 2026);
        assert_eq!(a.rows().len(), 2);

        // Deleted in one while the other has it open with a change.
        a.type_text(TextField::Prompt, "github.com");
        a.pick_setting(Setting::Version, Some(true));
        let id = a.item().unwrap().id.clone();
        let session = b.session.as_mut().unwrap();
        b.dir.remove(session, &id, NOW + 600).unwrap();
        a.tick(NOW + 1000, 2026);
        assert!(a.item().is_none() && a.unsaved() == 0);
    }

    #[test]
    fn a_phone_is_not_told_about_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = app(tmp.path());
        app.touch = true;
        app.type_text(TextField::Prompt, "github.com");
        app.act(Action::Commands);
        let screen = json(&app);
        assert!(screen.contains(r#"{"key":"","label":"copy","action":"copy"}"#));
        for wrong in ["enter", "Quit", "key hints", "change focus"] {
            assert!(!screen.contains(wrong), "{wrong}");
        }
        app.key(Key::Ctrl('c'));
        assert!(!app.quit);
    }

    /// An app with no vault, keeping secrets in `keeper`.
    fn fresh(dir: &std::path::Path, keeper: &MemoryKeeper) -> App {
        let mut app = App::new(VaultStore::folder(dir), Box::new(|_, _| Ok(())), Box::new(keeper.clone()));
        app.tick(NOW, 2026);
        app
    }

    fn enter(app: &mut App, text: &str) {
        app.type_text(TextField::Master, text);
        app.key(Key::Enter);
        if app.is_deriving() {
            app.derive();
            app.tick(NOW, 2026);
        }
    }

    const MASTER: &str = "correct horse battery staple";

    #[test]
    fn unlocking_with_a_saved_recovery_secret_does_not_write_it_back() {
        struct ReadOnly(RecoverySecret);
        impl Keeper for ReadOnly {
            fn load(&self, _: &Id) -> Option<RecoverySecret> {
                RecoverySecret::parse(&self.0.reveal()).ok()
            }
            fn save(&self, _: &Id, _: &RecoverySecret) -> Result<(), String> {
                panic!("rewrote an existing recovery secret")
            }
            fn forget(&self, _: &Id) {
                panic!("deleted a recovery secret")
            }
        }

        let tmp = tempfile::tempdir().unwrap();
        let dir = VaultStore::folder(tmp.path());
        let setup = ProfileFile::new(SecurityMode::HighSecurity, Memory::Mib64);
        let secret = RecoverySecret::generate();
        dir.create(&mut Session::create(MASTER, Some(&secret), &setup).unwrap()).unwrap();
        let mut app = App::new(dir, Box::new(|_, _| Ok(())), Box::new(ReadOnly(secret)));
        enter(&mut app, MASTER);
        assert!(app.session.is_some());
    }

    #[test]
    fn manual_unlock_never_touches_the_keychain() {
        struct Unavailable;
        impl Keeper for Unavailable {
            fn load(&self, _: &Id) -> Option<RecoverySecret> {
                panic!("unexpected Keychain read")
            }
            fn save(&self, _: &Id, _: &RecoverySecret) -> Result<(), String> {
                panic!("unexpected Keychain write")
            }
            fn forget(&self, _: &Id) {
                panic!("unexpected Keychain delete")
            }
        }

        let tmp = tempfile::tempdir().unwrap();
        let dir = VaultStore::folder(tmp.path());
        let setup = ProfileFile::new(SecurityMode::HighSecurity, Memory::Mib64);
        let secret = RecoverySecret::generate();
        let mut session = Session::create(MASTER, Some(&secret), &setup).unwrap();
        dir.create(&mut session).unwrap();
        let mut app = App::new(dir, Box::new(|_, _| Ok(())), Box::new(Unavailable));
        assert!(json(&app).contains("type the recovery secret"));
        press(&mut app, &["ctrl+t"]);
        enter(&mut app, MASTER);
        assert_eq!(app.lock_step(), Step::Secret);
        enter(&mut app, &secret.reveal());
        assert!(app.session.is_some());
    }

    /// A new High Security vault asks what it must, keeps the secret, and reminds about the profile until
    /// one is saved. The next unlock asks only for the master password.
    #[test]
    fn onboarding_keeps_the_recovery_secret_and_asks_for_it_once() {
        let tmp = tempfile::tempdir().unwrap();
        let keeper = MemoryKeeper::default();
        let mut app = fresh(&tmp.path().join("vault"), &keeper);
        assert!(app.lock_step() == Step::Welcome && json(&app).contains("I already use Passcloud"));
        press(&mut app, &["1", "down", "enter"]);
        assert!(app.lock_step() == Step::Master && app.lock.high);

        enter(&mut app, "too short");
        assert!(app.lock.problem.as_deref().unwrap().contains("at least 12"));
        enter(&mut app, MASTER);
        enter(&mut app, MASTER);
        let secret = app.new_secret().unwrap();
        press(&mut app, &["ctrl+k"]);
        assert!(app.lock_step() == Step::Record && json(&app).contains("copied, clears in 30 seconds"));
        enter(&mut app, &secret);
        assert!(app.session.is_some());
        assert!(json(&app).contains("Save your recovery profile"));
        press(&mut app, &["esc"]);
        app.lock_now();

        // Kept, so unlocking is the master password alone, and the reminder is still due.
        enter(&mut app, MASTER);
        assert!(app.session.is_some() && json(&app).contains("Save your recovery profile"));
        press(&mut app, &["enter"]);
        let file = tmp.path().join("profile.json");
        app.type_text(TextField::Form(0), file.to_str().unwrap());
        press(&mut app, &["enter"]);
        assert!(file.exists());
        assert!(!std::fs::read_to_string(&file).unwrap().contains(secret.as_str()));
        app.lock_now();
        enter(&mut app, MASTER);
        assert!(app.dialog.is_none());

        // Asking every time forgets it at once.
        app.act(Action::Settings);
        press(&mut app, &["down", "down", "enter", "esc"]);
        app.lock_now();
        enter(&mut app, MASTER);
        assert!(app.lock_step() == Step::Secret);
        enter(&mut app, &secret);
        app.lock_now();
        enter(&mut app, MASTER);
        assert!(app.lock_step() == Step::Secret, "nothing was kept again");
    }

    /// Someone with Passcloud elsewhere restores from their profile and gets the same passwords.
    #[test]
    fn restoring_gives_the_same_passwords_and_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let keeper = MemoryKeeper::default();
        let mut first = fresh(&tmp.path().join("one"), &keeper);
        press(&mut first, &["enter", "enter"]);
        enter(&mut first, MASTER);
        enter(&mut first, MASTER);
        press(&mut first, &["esc"]);
        first.act(Action::Settings);
        press(&mut first, &["enter", "esc"]);
        first.type_text(TextField::Prompt, "github.com");
        first.pick_setting(Setting::Login, None);
        first.type_text(TextField::Login, "Spencer");
        let password = first.password().unwrap().unwrap();
        first.export = Some(crate::transfer::Export::Profile);
        let profile = String::from_utf8(first.export_file().unwrap().to_vec()).unwrap();

        let mut second = fresh(&tmp.path().join("two"), &keeper);
        second.file_panels = true;
        press(&mut second, &["2"]);
        assert_eq!(second.wants_file, Some(Action::Restore));
        second.use_text(Action::Restore, profile);
        enter(&mut second, MASTER);
        enter(&mut second, MASTER);
        assert!(second.session.is_some() && second.dialog.is_none(), "they have the file already");
        second.type_text(TextField::Prompt, "github.com");
        second.pick_setting(Setting::Login, None);
        second.type_text(TextField::Login, "Spencer");
        assert_eq!(second.password().unwrap().unwrap(), password);
        assert!(!second.session.as_ref().unwrap().settings().login_ignores_case);
    }

    #[test]
    fn a_browser_can_start_over_and_nothing_else_can() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = app(tmp.path());
        app.lock_now();
        press(&mut app, &["ctrl+d"]);
        assert!(app.lock_step() == Step::Master);
        app.can_discard = true;
        press(&mut app, &["ctrl+d"]);
        enter(&mut app, "no");
        assert!(app.dir.exists());
        press(&mut app, &["ctrl+d"]);
        enter(&mut app, "delete");
        assert!(!app.dir.exists() && app.lock_step() == Step::Welcome);
    }

    /// Fill puts a password only into its own site's page without asking.
    #[test]
    fn a_lookalike_page_gets_no_password_unasked() {
        let tmp = tempfile::tempdir().unwrap();
        let mut first = app(tmp.path());
        first.type_text(TextField::Prompt, "github.com");
        press(&mut first, &["ctrl+s"]);

        let open = |page: &str| {
            let mut app = app(tmp.path());
            app.lock_now();
            (app.can_fill, app.start_search) = (true, Some(page.to_owned()));
            let setup = setup();
            app.unlock(Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]));
            app.dialog = None;
            app
        };
        let mut own = open("https://www.github.com/login");
        own.act(Action::Fill);
        assert!(own.wants_fill.is_some() && own.dialog.is_none());

        let mut other = open("https://github.co/login");
        assert_eq!(other.selected, Some(Choice::New), "the lookalike picks no saved account");
        let saved = other.rows().iter().find(|row| row.choice != Choice::New).unwrap().choice.clone();
        other.select(Some(saved));
        other.act(Action::Fill);
        assert!(other.wants_fill.is_none() && json(&other).contains("This page is github.co."));
        press(&mut other, &["esc"]);
        assert!(other.wants_fill.is_none());
        other.act(Action::Fill);
        press(&mut other, &["enter"]);
        assert!(other.wants_fill.is_some());
    }

    /// A secret kept for the wrong vault can always be typed over, and deleting a vault leaves none behind.
    #[test]
    fn a_kept_secret_can_be_overridden_and_is_deleted_with_its_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let keeper = MemoryKeeper::default();
        let store =
            || VaultStore::folder(tmp.path().join("vault")).mirrored(passcloud_core::Folder(tmp.path().join("seen")));
        let open = || {
            let mut app = App::new(store(), Box::new(|_, _| Ok(())), Box::new(keeper.clone()));
            app.tick(NOW, 2026);
            app
        };
        let mut app = open();
        press(&mut app, &["enter", "2"]);
        enter(&mut app, MASTER);
        enter(&mut app, MASTER);
        let secret = app.new_secret().unwrap();
        enter(&mut app, &secret);
        let profile = app.session.as_ref().unwrap().header().profile.profile_id.clone();
        app.lock_now();
        let stale = RecoverySecret::generate();
        keeper.save(&profile, &stale).unwrap();

        std::fs::remove_dir_all(tmp.path().join("vault")).unwrap();
        let mut app = open();
        assert!(app.flow() == Flow::Recover);
        enter(&mut app, MASTER);
        assert!(app.session.is_none() && app.lock.problem.is_some());
        press(&mut app, &["ctrl+t"]);
        enter(&mut app, MASTER);
        enter(&mut app, &secret);
        assert!(app.session.is_some(), "{:?}", app.lock.problem);
        assert_eq!(keeper.load(&profile).unwrap().reveal(), stale.reveal(), "manual mode leaves the store alone");

        app.lock_now();
        app.can_discard = true;
        std::fs::write(tmp.path().join("vault/vault.json"), "damaged").unwrap();
        press(&mut app, &["ctrl+d"]);
        enter(&mut app, "delete");
        assert!(!app.dir.exists() && keeper.load(&profile).is_none());

        // A browser keeps no mirror to ask which vault a damaged one was.
        let alone = VaultStore::folder(tmp.path().join("alone"));
        std::fs::create_dir_all(tmp.path().join("alone")).unwrap();
        std::fs::write(tmp.path().join("alone/vault.json"), "damaged").unwrap();
        keeper.save(&profile, &RecoverySecret::generate()).unwrap();
        let mut app = App::new(alone, Box::new(|_, _| Ok(())), Box::new(keeper.clone()));
        app.can_discard = true;
        app.tick(NOW, 2026);
        press(&mut app, &["ctrl+d"]);
        enter(&mut app, "delete");
        assert!(!app.dir.exists() && keeper.load(&profile).is_none());
    }

    #[test]
    fn nothing_works_while_locked() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = app(tmp.path());
        app.lock_now();
        for action in [Action::Commands, Action::Import, Action::Export, Action::Keep, Action::Copy] {
            app.act(action);
        }
        assert!(app.dialog.is_none() && app.wants_file.is_none());
    }
}
