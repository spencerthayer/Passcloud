use std::{
    fs,
    path::{Path, PathBuf},
};

use passcloud_core::{FieldValue, Id, Item, Secret, write_private};
use zeroize::Zeroizing;

use crate::{
    app::{Action, App, Choice},
    describe,
    input::Input,
    key::Key,
    name,
};

pub enum Dialog {
    Commands { filter: Input, pick: usize },
    History { pick: usize },
    Form(Form),
    Confirm(Confirm),
}

pub struct Form {
    pub title: &'static str,
    pub note: &'static str,
    pub fields: Vec<FormField>,
    pub at: usize,
    pub problem: Option<String>,
    does: FormDoes,
}

pub struct FormField {
    pub label: &'static str,
    pub hint: &'static str,
    pub input: Input,
    pub hidden: bool,
}

enum FormDoes {
    Details(Id),
    Keep,
    Import,
    Export,
}

pub struct Confirm {
    pub title: &'static str,
    pub question: String,
    /// What `enter` does, for the hint.
    pub verb: &'static str,
    does: ConfirmDoes,
}

enum ConfirmDoes {
    Leave(Action),
    Delete(Id),
    Replace(PathBuf),
}

/// An earlier password of the open account.
pub struct Past {
    pub when: String,
    pub what: String,
    pub value: Option<Zeroizing<String>>,
}

const COMMANDS: &[(Action, &str, &str)] = &[
    (Action::Copy, "Copy password", "c"),
    (Action::Reveal, "Show or hide password", "ctrl+o"),
    (Action::Save, "Save recipe", "ctrl+s"),
    (Action::Undo, "Undo recipe change", "u"),
    (Action::CopyOld, "Copy old password", "o"),
    (Action::NewVersion, "New version", "v"),
    (Action::History, "Earlier passwords", ""),
    (Action::Details, "Edit details", ""),
    (Action::Favorite, "Favorite, or not", ""),
    (Action::AnotherLogin, "Another login for this site", ""),
    (Action::Delete, "Delete account", ""),
    (Action::Keep, "Keep a secret", ""),
    (Action::Import, "Import a backup", ""),
    (Action::Export, "Export a backup", ""),
    (Action::Back, "Clear search", "esc"),
    (Action::Hints, "More or fewer key hints", "ctrl+g"),
    (Action::Lock, "Lock", "ctrl+l"),
    (Action::Quit, "Quit", "ctrl+c"),
];

/// The commands that apply now and match the filter.
pub fn commands(app: &App, filter: &str) -> Vec<(Action, &'static str, &'static str)> {
    let filter = filter.trim().to_lowercase();
    let fits = |(action, label, _): &&(Action, &str, &str)| app.can(*action) && label.to_lowercase().contains(&filter);
    COMMANDS.iter().filter(fits).copied().collect()
}

/// Earlier versions whose password differs from the one after it, newest first.
pub fn history(app: &App) -> Vec<Past> {
    let (Some(item), Some(session)) = (app.item(), &app.session) else { return Vec::new() };
    let resolve = |value: Option<&FieldValue>| value.and_then(|v| v.resolve(session.master(), app.this_year).ok());
    let mut after = resolve(item.password());
    let mut all = Vec::new();
    for revision in &item.history {
        let value = resolve(revision.password());
        if value == after {
            continue;
        }
        let what = match revision.recipe() {
            Some(recipe) => format!("version {}, {}", recipe.config.counter, recipe.summary()),
            None => "kept".into(),
        };
        let when = jiff::Timestamp::from_millisecond(revision.updated.ms as i64)
            .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d").to_string())
            .unwrap_or_default();
        after.clone_from(&value);
        all.push(Past { when, what, value });
    }
    all
}

fn field(label: &'static str, hint: &'static str, text: &str) -> FormField {
    FormField { label, hint, input: Input::new(text), hidden: false }
}

fn secret(hint: &'static str) -> FormField {
    FormField { label: "secret", hint, input: Input::default(), hidden: true }
}

impl Dialog {
    pub fn commands() -> Self {
        Self::Commands { filter: Input::default(), pick: 0 }
    }

    pub fn history() -> Self {
        Self::History { pick: 0 }
    }

    pub fn details(item: &Item) -> Self {
        let mut fields = vec![field("title", "", &item.title), field("tags", "work, email", &item.tags.join(", "))];
        if item.is_kept() {
            fields.extend([field("login", "none", item.login()), secret("leave empty to keep it")]);
        }
        Self::form(
            "Edit details",
            "The first tag is the group in the list.",
            fields,
            FormDoes::Details(item.id.clone()),
        )
    }

    pub fn keep(title: &str) -> Self {
        Self::form(
            "Keep a secret",
            "For a password someone else chose. It cannot be made again, so export a backup.",
            vec![field("title", "Home Wi-Fi", title), field("login", "none", ""), secret("")],
            FormDoes::Keep,
        )
    }

    pub fn import() -> Self {
        let note = "A .passcloud file, or a backup from Passcloud v3, with this same master password.";
        Self::form(
            "Import a backup",
            note,
            vec![field("file", "~/Downloads/passcloud-backup.json", "")],
            FormDoes::Import,
        )
    }

    pub fn export() -> Self {
        let note = "Everything in one file, encrypted with your master password.";
        Self::form("Export a backup", note, vec![field("file", "", "~/passcloud-backup.passcloud")], FormDoes::Export)
    }

    fn form(title: &'static str, note: &'static str, fields: Vec<FormField>, does: FormDoes) -> Self {
        Self::Form(Form { title, note, fields, at: 0, problem: None, does })
    }

    pub fn delete(item: &Item) -> Self {
        let after = if item.is_kept() {
            "Its password cannot be made again."
        } else {
            "You can make the same password again from the same settings."
        };
        Self::Confirm(Confirm {
            title: "Delete account",
            question: format!("Delete {}? {after}", name(item)),
            verb: "delete",
            does: ConfirmDoes::Delete(item.id.clone()),
        })
    }

    pub fn leave(app: &App, action: Action) -> Self {
        let changes = match app.unsaved() {
            1 => "One recipe change is".to_owned(),
            n => format!("{n} recipe changes are"),
        };
        Self::Confirm(Confirm {
            title: "Unsaved changes",
            question: format!("{changes} not saved. Leave without saving?"),
            verb: "leave",
            does: ConfirmDoes::Leave(action),
        })
    }

    pub fn paste(&mut self, text: &str) {
        match self {
            Self::Commands { filter, pick } => {
                filter.insert(text);
                *pick = 0;
            }
            Self::Form(form) => form.fields[form.at].input.insert(text),
            Self::History { .. } | Self::Confirm(_) => {}
        }
    }

    /// Goes to a row, for a click.
    pub fn point(&mut self, at: usize) {
        match self {
            Self::Commands { pick, .. } | Self::History { pick } => *pick = at,
            Self::Form(form) => form.at = at.min(form.fields.len() - 1),
            Self::Confirm(_) => {}
        }
    }

    /// Handles a key. The dialog has been taken out of the app, and goes back unless it is done.
    pub fn key(mut self, app: &mut App, key: Key) {
        if key == Key::Esc {
            return;
        }
        let by = match key {
            Key::Down | Key::Tab => 1,
            Key::Up | Key::BackTab => -1,
            _ => 0,
        };
        let turn = |at: usize, count: usize| (at as isize + by).rem_euclid(count.max(1) as isize) as usize;
        match &mut self {
            Self::Commands { filter, pick } => {
                let found = commands(app, filter.text());
                if key == Key::Enter {
                    if let Some((action, ..)) = found.get(*pick) {
                        return app.act(*action);
                    }
                } else if by != 0 {
                    *pick = turn(*pick, found.len());
                } else if filter.key(key) {
                    *pick = 0;
                }
            }
            Self::History { pick } => {
                let past = history(app);
                if matches!(key, Key::Enter | Key::Char('c')) {
                    if let Some(Past { value: Some(value), when, .. }) = past.get(*pick) {
                        return app.copy_text(value, &format!("the password from {when}"));
                    }
                } else if matches!(key, Key::Char('r' | 'o') | Key::Ctrl('o')) {
                    app.shown ^= true;
                }
                *pick = turn(*pick, past.len());
            }
            Self::Form(form) => {
                if key == Key::Enter && form.at + 1 == form.fields.len() {
                    match form.submit(app) {
                        Ok(()) => return,
                        Err(problem) => form.problem = Some(problem),
                    }
                } else if key == Key::Enter {
                    form.at += 1;
                } else if by != 0 {
                    form.at = turn(form.at, form.fields.len());
                } else {
                    form.fields[form.at].input.key(key);
                }
            }
            Self::Confirm(confirm) => {
                if key == Key::Enter {
                    return confirm.go(app);
                }
            }
        }
        app.dialog = Some(self);
    }
}

impl Form {
    fn text(&self, i: usize) -> &str {
        self.fields[i].input.text().trim()
    }

    fn submit(&mut self, app: &mut App) -> Result<(), String> {
        match &self.does {
            FormDoes::Details(id) => {
                let mut item = app
                    .session
                    .as_ref()
                    .and_then(|s| s.get(id))
                    .ok_or("That account is no longer in the vault.")?
                    .clone();
                item.title = self.title_text()?;
                item.tags = self.text(1).split(',').map(|t| t.trim().trim_start_matches('#').to_owned()).collect();
                item.tags.retain(|tag| !tag.is_empty());
                if item.is_kept() {
                    item.set_login(self.text(2));
                    let new = self.fields[3].input.text();
                    if !new.is_empty() {
                        item.set_password(FieldValue::Stored { text: Secret::new(new), secret: true });
                    }
                }
                Self::store(app, item)
            }
            FormDoes::Keep => {
                let title = self.title_text()?;
                let value = self.fields[2].input.text();
                if value.is_empty() {
                    return Err("Type the secret to keep.".into());
                }
                Self::store(app, Item::kept(title, self.text(1), Secret::new(value)))
            }
            FormDoes::Import => {
                let path = self.path()?;
                import(app, &path)
            }
            FormDoes::Export => {
                let path = self.path()?;
                if path.exists() {
                    app.dialog = Some(Dialog::Confirm(Confirm {
                        title: "Replace file",
                        question: format!("{} exists. Replace it?", path.display()),
                        verb: "replace",
                        does: ConfirmDoes::Replace(path),
                    }));
                    return Ok(());
                }
                export(app, &path)
            }
        }
    }

    fn title_text(&self) -> Result<String, String> {
        match self.text(0) {
            "" => Err("Give it a title.".into()),
            title => Ok(title.to_owned()),
        }
    }

    fn path(&self) -> Result<PathBuf, String> {
        // Dropping a file on a terminal pastes its path, sometimes quoted or escaped.
        let typed = self.text(0).trim_matches(['\'', '"']).replace("\\ ", " ");
        if typed.is_empty() {
            return Err("Type the path of a file.".into());
        }
        let home = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned());
        Ok(match (typed.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => typed.into(),
        })
    }

    fn store(app: &mut App, item: Item) -> Result<(), String> {
        let (id, name) = (item.id.clone(), item.title.clone());
        if app.store(item) {
            app.prompt.clear();
            app.search_changed();
            app.select(Some(Choice::Saved(id)));
            app.say(format!("Saved {name}."));
        }
        Ok(())
    }
}

impl Confirm {
    fn go(&self, app: &mut App) {
        match &self.does {
            ConfirmDoes::Leave(action) => {
                app.lock_now();
                app.quit = *action == Action::Quit;
            }
            ConfirmDoes::Replace(path) => {
                if let Err(e) = export(app, path) {
                    app.complain(e);
                }
            }
            ConfirmDoes::Delete(id) => {
                let now = app.now_ms();
                let Some(session) = &mut app.session else { return };
                match app.dir.remove(session, id, now) {
                    Ok(()) => {
                        app.drafts.remove(id);
                        app.search_changed();
                        app.say("Deleted it.");
                    }
                    Err(e) => app.complain(e.to_string()),
                }
            }
        }
    }
}

impl App {
    /// Imports from, or exports to, a file the user picked in a panel. The panel has asked about replacing.
    pub fn use_file(&mut self, action: Action, path: &Path) {
        self.active();
        let done = if action == Action::Import { import(self, path) } else { export(self, path) };
        if let Err(problem) = done {
            self.complain(problem);
        }
    }
}

fn import(app: &mut App, path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("Could not read it: {e}"))?;
    let now = app.now_ms();
    let session = app.session.as_mut().ok_or("Locked.")?;
    let report = app.dir.import(session, &text, now).map_err(|e| e.to_string())?;
    app.search_changed();
    app.say(describe(&report));
    Ok(())
}

fn export(app: &mut App, path: &Path) -> Result<(), String> {
    let session = app.session.as_ref().ok_or("Locked.")?;
    write_private(path, session.export().as_bytes()).map_err(|e| e.to_string())?;
    let said = format!("Wrote {} accounts to {}.", session.items().len(), path.display());
    app.say(said);
    Ok(())
}
