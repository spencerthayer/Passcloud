//! The wording both apps share, and the whole screen as data for an app that paints with HTML.

use passcloud_core::{Item, V3Recipe, normalize_site};
use serde::{Deserialize, Serialize};

use crate::{
    Action, App, Choice, Dialog, Focus, Setting, Side,
    dialogs::{commands, history},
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
        None => "Kept in the vault, encrypted. Back it up.".into(),
        Some(recipe) => format!("Made for {}, never stored.", normalize_site(&recipe.config.site)),
    }
}

pub fn empty_list(app: &App) -> &'static str {
    if app.prompt.text().is_empty() {
        "Nothing saved yet. Type a site, like example.com, to make its password."
    } else {
        "No account matches."
    }
}

pub fn lock_title(app: &App) -> &'static str {
    if app.is_new_vault() { "New vault" } else { "Unlock" }
}

/// What the lock screen says, and whether it is a problem.
pub fn lock_note(app: &App) -> Option<(&str, bool)> {
    match &app.lock.problem {
        Some(problem) => Some((problem, true)),
        None if app.is_new_vault() => {
            Some(("Every password comes from this one, and nobody can reset it. Use five or more random words.", false))
        }
        None => None,
    }
}

/// `None` if the open account has no unsaved change. The passwords are only in it while they are shown.
pub fn changes(app: &App) -> Option<Changes> {
    let (draft, saved) = (app.draft()?, app.item()?.recipe()?);
    let (before, after) = (Setting::of(saved), Setting::of(draft));
    let year = app.this_year;
    let changed = |s: &Setting| before.contains(s) != after.contains(s) || s.show(saved, year) != s.show(draft, year);
    let make = |recipe: &V3Recipe| app.make(recipe).and_then(Result::ok);
    let (was, will) = (make(saved), make(draft));
    let lines = |settings: &[Setting], recipe: &V3Recipe, secret: Option<&str>| {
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
    version: &'static str,
    folder: String,
    touch: bool,
    lock: Option<LockScreen>,
    vault: Option<VaultScreen>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LockScreen {
    title: &'static str,
    hint: &'static str,
    enter: &'static str,
    note: Option<String>,
    bad: bool,
    deriving: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VaultScreen {
    fingerprint: String,
    made: usize,
    kept: usize,
    prompt: String,
    focus: Focus,
    rows: Vec<RowScreen>,
    empty: &'static str,
    item: Option<ItemScreen>,
    hints: Vec<Hint>,
    status: Option<StatusScreen>,
    dialog: Option<DialogScreen>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowScreen {
    id: String,
    group: String,
    title: String,
    side: String,
    /// `login`, `kept` or `edited`.
    kind: &'static str,
    selected: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemScreen {
    title: String,
    favorite: bool,
    origin: String,
    /// The password while it is shown.
    value: Option<String>,
    /// Why there is no password.
    problem: Option<String>,
    changes: Option<ChangesScreen>,
    settings: Vec<SettingScreen>,
    /// For a kept secret, which has no recipe to show it in.
    login: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangesScreen {
    old: Vec<(&'static str, String)>,
    new: Vec<(&'static str, String)>,
    note: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingScreen {
    id: Setting,
    label: &'static str,
    value: String,
    /// For settings that are on or off.
    on: Option<bool>,
    live: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Hint {
    key: &'static str,
    label: &'static str,
    action: Action,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusScreen {
    text: String,
    bad: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum DialogScreen {
    Commands { filter: String, rows: Vec<PickRow>, pick: usize },
    History { rows: Vec<PickRow>, pick: usize, shown: bool },
    Form { title: &'static str, note: &'static str, fields: Vec<FieldScreen>, at: usize, problem: Option<String> },
    Confirm { title: &'static str, question: String, verb: &'static str },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PickRow {
    label: String,
    side: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FieldScreen {
    label: &'static str,
    hint: &'static str,
    /// Empty for a secret. What the user types stays in the field, and nothing sends it back.
    text: String,
    hidden: bool,
}

/// The name of a choice, for a click to send back.
fn choice_id(choice: &Choice) -> String {
    match choice {
        Choice::Saved(id) => id.to_string(),
        Choice::New => "new".into(),
    }
}

impl App {
    /// `keys` names the shortcut for an action, in the way of the system the app runs on.
    pub fn screen(&self, keys: fn(Action) -> &'static str) -> Screen {
        Screen {
            version: concat!("v", env!("CARGO_PKG_VERSION")),
            folder: self.dir.path().file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            touch: self.touch,
            lock: self.session.is_none().then(|| self.lock_screen()),
            vault: self.vault_screen(keys),
        }
    }

    fn lock_screen(&self) -> LockScreen {
        let note = lock_note(self);
        LockScreen {
            title: lock_title(self),
            hint: if self.asks_again() { "Type it again" } else { "Master password" },
            enter: if self.is_new_vault() { "continue" } else { "unlock" },
            bad: note.is_some_and(|(_, bad)| bad),
            note: note.map(|(text, _)| text.to_owned()),
            deriving: self.is_deriving(),
        }
    }

    fn vault_screen(&self, keys: fn(Action) -> &'static str) -> Option<VaultScreen> {
        let session = self.session.as_ref()?;
        let items = session.items();
        let kept = items.iter().filter(|item| item.is_kept()).count();
        let rows = self.rows().into_iter().map(|row| {
            let (side, kind) = match row.side {
                Side::Login(login) => (login, "login"),
                Side::Kept => ("kept".into(), "kept"),
                Side::Edited => ("edited".into(), "edited"),
            };
            let selected = self.selected.as_ref() == Some(&row.choice);
            RowScreen { id: choice_id(&row.choice), group: row.group, title: row.title, side, kind, selected }
        });
        Some(VaultScreen {
            fingerprint: session.fingerprint(),
            made: items.len() - kept,
            kept,
            prompt: self.prompt.text().to_owned(),
            focus: self.focus,
            rows: rows.collect(),
            empty: empty_list(self),
            item: self.item_screen(),
            hints: self.hints(keys),
            status: self.status().map(|status| StatusScreen { text: status.text.clone(), bad: status.bad }),
            dialog: self.dialog.as_ref().map(|dialog| self.dialog_screen(dialog, keys)),
        })
    }

    fn item_screen(&self) -> Option<ItemScreen> {
        let selected = self.selected.as_ref()?;
        let (title, origin) = match (selected, self.item()) {
            (_, Some(item)) => (item.title.clone(), origin(item)),
            (Choice::New, _) => {
                (normalize_site(&self.fresh.as_ref()?.config.site), "Made just now, not saved.".to_owned())
            }
            _ => return None,
        };
        let password = self.password();
        let settings = self.recipe().map(|recipe| {
            let screen = |id: Setting| SettingScreen {
                id,
                label: id.label(),
                value: if id == Setting::Login { recipe.config.login.clone() } else { id.show(recipe, self.this_year) },
                on: id.switch(recipe),
                live: self.focus == Focus::Recipe && self.setting == id,
            };
            Setting::of(recipe).into_iter().map(screen).collect()
        });
        Some(ItemScreen {
            title,
            origin,
            favorite: self.item().is_some_and(|item| item.favorite),
            value: match &password {
                Some(Ok(secret)) if self.shown => Some(secret.to_string()),
                _ => None,
            },
            problem: match &password {
                Some(Err(e)) => Some(e.to_string()),
                Some(Ok(_)) => None,
                None => Some("No password".into()),
            },
            changes: changes(self).map(|Changes { old, new, note }| ChangesScreen { old, new, note }),
            login: if settings.is_none() { self.item().map(|item| item.login().to_owned()) } else { None },
            settings: settings.unwrap_or_default(),
        })
    }

    fn hints(&self, keys: fn(Action) -> &'static str) -> Vec<Hint> {
        let mut all = Vec::new();
        if self.focus == Focus::Recipe {
            all.push((Action::Back, "back"));
        }
        all.extend([(Action::Copy, "copy"), (Action::Reveal, if self.shown { "hide" } else { "show" })]);
        all.extend([(Action::Save, "save"), (Action::CopyOld, "copy old"), (Action::Undo, "undo")]);
        if self.all_hints {
            all.extend([(Action::NewVersion, "new version"), (Action::Focus, "change focus"), (Action::Lock, "lock")]);
        }
        all.extend([(Action::Commands, "commands"), (Action::Hints, if self.all_hints { "less" } else { "more" })]);
        all.retain(|(action, _)| self.can(*action));
        let enter = |action| action == Action::Copy && self.focus != Focus::Recipe && !self.touch;
        let key = |action| if enter(action) { "enter" } else { keys(action) };
        all.into_iter().map(|(action, label)| Hint { key: key(action), label, action }).collect()
    }

    fn dialog_screen(&self, dialog: &Dialog, keys: fn(Action) -> &'static str) -> DialogScreen {
        match dialog {
            Dialog::Commands { filter, pick } => DialogScreen::Commands {
                filter: filter.text().to_owned(),
                rows: commands(self, filter.text())
                    .into_iter()
                    .map(|(action, label, _)| PickRow { label: label.into(), side: keys(action).into() })
                    .collect(),
                pick: *pick,
            },
            Dialog::History { pick } => DialogScreen::History {
                rows: history(self)
                    .into_iter()
                    .map(|past| PickRow {
                        label: match &past.value {
                            Some(value) if self.shown => value.to_string(),
                            Some(_) => past.what,
                            None => "Can't be made".into(),
                        },
                        side: past.when,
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
            Dialog::Confirm(confirm) => {
                DialogScreen::Confirm { title: confirm.title, question: confirm.question.clone(), verb: confirm.verb }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use passcloud_core::{MasterKey, Secret, SiteConfig, V3Recipe, VaultDir};

    use super::*;
    use crate::Key;

    const NOW: u64 = 1_766_500_000_000;

    fn key() -> MasterKey {
        MasterKey::from_bytes([7; 32])
    }

    fn app(dir: &std::path::Path) -> App {
        let mut app = App::new(VaultDir::new(dir), Box::new(|_| Ok(())));
        app.tick(NOW, 2026);
        app.unlock(key());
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
        // Both start before there is a vault, so one of them has to join the other's.
        let (mut a, mut b) = (app(tmp.path()), app(tmp.path()));
        a.store(Item::derived(V3Recipe::new(SiteConfig::new("github.com", "spencer"))));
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
