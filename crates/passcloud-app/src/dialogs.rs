use std::path::{Path, PathBuf};

use passcloud_core::{
    Credentials, Error, FieldValue, Id, Item, RecoverySecret, Secret, SecurityMode, Settings, read_backup,
    write_private,
};
use zeroize::Zeroizing;

use crate::{
    app::{Action, App, Choice},
    describe,
    input::Input,
    key::Key,
    name,
};

pub enum Dialog {
    Settings { pick: usize },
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
    /// The text of a backup that needs the master password. Not its path: a phone's copy of the file is
    /// gone by the time the password is typed.
    ImportWith(String),
    Export(What),
}

/// What an export writes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum What {
    Backup,
    Profile,
}

pub struct Confirm {
    pub title: &'static str,
    pub question: String,
    /// What `enter` does, for the hint.
    pub verb: &'static str,
    /// What `esc` does.
    pub cancel: &'static str,
    does: ConfirmDoes,
}

enum ConfirmDoes {
    Leave(Action),
    Delete(Id),
    Replace(PathBuf, What),
    SaveProfile,
    Fill,
    Nothing,
}

/// One on or off setting of the vault.
pub struct Toggle {
    pub label: &'static str,
    pub on: bool,
}

pub const SETTINGS_NOTE: &str = "Kept in your vault, so every device and backup has them. Accounts already \
                                  saved keep their rule, so no password changes.";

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
    (Action::ExportProfile, "Export recovery profile", ""),
    (Action::Back, "Clear search", "esc"),
    (Action::Hints, "More or fewer key hints", "ctrl+g"),
    (Action::Fill, "Fill into the page", ""),
    (Action::Settings, "Settings", ""),
    (Action::Lock, "Lock", "ctrl+l"),
    (Action::Quit, "Quit", "ctrl+c"),
];

/// The key for an action in an app that takes the terminal's keys, for it to show.
pub fn key_name(action: Action) -> &'static str {
    match action {
        Action::Commands => "ctrl+p",
        Action::Focus => "tab",
        _ => COMMANDS.iter().find(|(listed, ..)| *listed == action).map_or("", |(.., key)| key),
    }
}

/// The commands that apply now and match the filter.
pub fn commands(app: &App, filter: &str) -> Vec<(Action, &'static str, &'static str)> {
    let filter = filter.trim().to_lowercase();
    let fits = |(action, label, _): &&(Action, &str, &str)| app.can(*action) && label.to_lowercase().contains(&filter);
    COMMANDS.iter().filter(fits).copied().collect()
}

/// Earlier versions whose password differs from the one after it, newest first.
pub fn history(app: &App) -> Vec<Past> {
    let (Some(item), Some(session)) = (app.item(), &app.session) else { return Vec::new() };
    let resolve = |value: Option<&FieldValue>| value.and_then(|v| v.resolve(session.root(), app.this_year).ok());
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

/// The settings that apply to the open vault, in order.
pub fn toggles(app: &App) -> Vec<Toggle> {
    let Some(session) = &app.session else { return Vec::new() };
    let settings = session.settings();
    let mut all = vec![
        Toggle { label: "Logins ignore capitals", on: settings.login_ignores_case },
        Toggle { label: "Ignore www. in site names", on: settings.ignore_www },
    ];
    if session.header().profile.security_mode == SecurityMode::HighSecurity {
        all.push(Toggle { label: "Ask for the recovery secret every time", on: settings.ask_for_secret });
    }
    all
}

/// Turns one setting of [`toggles`] over, and saves.
fn toggle(app: &mut App, at: usize) {
    let now = app.now_ms();
    let Some(session) = &mut app.session else { return };
    fn choice(settings: &mut Settings, at: usize) -> &mut bool {
        match at {
            0 => &mut settings.login_ignores_case,
            1 => &mut settings.ignore_www,
            _ => &mut settings.ask_for_secret,
        }
    }
    // The opposite of what is on screen, whatever has been saved since.
    let on = !*choice(&mut session.settings(), at);
    let profile = session.header().profile.profile_id.clone();
    if let Err(e) = app.dir.save_settings(session, |settings| *choice(settings, at) = on, now) {
        return app.complain(e.to_string());
    }
    let ask = on;
    if at == 2 {
        if ask {
            app.keeper.forget(&profile);
        } else {
            app.say("It will be kept on this device after you next type it.");
        }
    }
    // An unsaved account is made by the rules that are on now.
    app.search_changed();
}

fn field(label: &'static str, hint: &'static str, text: &str) -> FormField {
    FormField { label, hint, input: Input::new(text), hidden: false }
}

fn secret(hint: &'static str) -> FormField {
    FormField { label: "secret", hint, input: Input::default(), hidden: true }
}

impl Dialog {
    pub fn settings() -> Self {
        Self::Settings { pick: 0 }
    }

    /// Shown until the profile or a backup has been saved somewhere.
    pub fn save_profile() -> Self {
        Self::Confirm(Confirm {
            title: "Save your recovery profile",
            question: "If this device is lost, your passwords can only be made again with your recovery profile or \
                       a backup. Save the file somewhere that is not this device."
                .into(),
            verb: "save it",
            cancel: "later",
            does: ConfirmDoes::SaveProfile,
        })
    }

    pub fn fill_elsewhere(page: &str, account: &str) -> Self {
        Self::Confirm(Confirm {
            title: "Different site",
            question: format!("This page is {page}. Fill in the password for {account} anyway?"),
            verb: "fill",
            cancel: "cancel",
            does: ConfirmDoes::Fill,
        })
    }

    pub fn healed() -> Self {
        Self::Confirm(Confirm {
            title: "Older copy found",
            question: "An older copy of your vault had replaced newer changes, as a sync tool or a restored folder \
                       can do. Passcloud kept the newer ones; the older versions are in each account's history."
                .into(),
            verb: "ok",
            cancel: "close",
            does: ConfirmDoes::Nothing,
        })
    }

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
        let note = "A .passcloud backup made with this derivation profile.";
        Self::form(
            "Import a backup",
            note,
            vec![field("file", "~/Downloads/passcloud-backup.json", "")],
            FormDoes::Import,
        )
    }

    pub fn export() -> Self {
        let note = "Everything in one file, encrypted with your master password.";
        let path = field("file", "", "~/passcloud-backup.passcloud");
        Self::form("Export a backup", note, vec![path], FormDoes::Export(What::Backup))
    }

    pub fn export_profile() -> Self {
        let note = "Not secret, but needed: without it or a backup, your passwords cannot be made again.";
        let path = field("file", "", "~/passcloud-profile.json");
        Self::form("Export recovery profile", note, vec![path], FormDoes::Export(What::Profile))
    }

    fn backup_password(text: String, high: bool) -> Self {
        let mut fields = vec![FormField { label: "master", hint: "", input: Input::default(), hidden: true }];
        if high {
            fields.push(secret("recovery secret"));
        }
        let note = "This backup was locked with other settings. Type your master password again.";
        Self::form("Open the backup", note, fields, FormDoes::ImportWith(text))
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
            cancel: "cancel",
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
            cancel: "cancel",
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
            Self::Settings { .. } | Self::History { .. } | Self::Confirm(_) => {}
        }
    }

    /// Goes to a row, for a click.
    pub fn point(&mut self, at: usize) {
        match self {
            Self::Commands { pick, .. } | Self::History { pick } | Self::Settings { pick } => *pick = at,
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
            Self::Settings { pick } => {
                let count = toggles(app).len();
                if matches!(key, Key::Enter | Key::Left | Key::Right | Key::Char(' ')) {
                    toggle(app, (*pick).min(count.saturating_sub(1)));
                } else if by != 0 {
                    *pick = turn(*pick, count);
                }
            }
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
                let path = expand_home(self.text(0))?;
                import(app, &path)
            }
            FormDoes::ImportWith(text) => {
                let master = self.fields[0].input.text();
                let secret = match self.fields.get(1) {
                    Some(field) => Some(RecoverySecret::parse(field.input.text()).map_err(|e| e.to_string())?),
                    None => None,
                };
                import_text(app, text.clone(), Some(Credentials { master, secret: secret.as_ref() }))
            }
            FormDoes::Export(what) => {
                let path = expand_home(self.text(0))?;
                if path.exists() {
                    app.dialog = Some(Dialog::Confirm(Confirm {
                        title: "Replace file",
                        question: format!("{} exists. Replace it?", path.display()),
                        verb: "replace",
                        cancel: "cancel",
                        does: ConfirmDoes::Replace(path, *what),
                    }));
                    return Ok(());
                }
                export(app, &path, *what)
            }
        }
    }

    fn title_text(&self) -> Result<String, String> {
        match self.text(0) {
            "" => Err("Give it a title.".into()),
            title => Ok(title.to_owned()),
        }
    }

    fn store(app: &mut App, item: Item) -> Result<(), String> {
        let (id, name) = (item.id.clone(), item.title.clone());
        if !app.store(item) {
            // The form stays open, with what was typed.
            return Err(app.status().map(|status| status.text.clone()).unwrap_or_default());
        }
        app.prompt.clear();
        app.search_changed();
        app.select(Some(Choice::Saved(id)));
        app.say(format!("Saved {name}."));
        Ok(())
    }
}

impl Confirm {
    fn go(&self, app: &mut App) {
        match &self.does {
            ConfirmDoes::Nothing => {}
            ConfirmDoes::Fill => app.fill(),
            ConfirmDoes::SaveProfile => app.act(Action::ExportProfile),
            ConfirmDoes::Leave(action) => {
                app.lock_now();
                app.quit = *action == Action::Quit;
            }
            ConfirmDoes::Replace(path, what) => {
                if let Err(e) = export(app, path, *what) {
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
    /// Restores or imports the text of a file the user picked, where there are no paths.
    pub fn use_text(&mut self, action: Action, text: String) {
        self.active();
        match action {
            Action::Restore if self.session.is_none() => self.restore_text(text),
            Action::Import if self.session.is_some() => {
                if let Err(problem) = import_text(self, text, None) {
                    self.complain(problem);
                }
            }
            _ => {}
        }
    }

    /// Restores, imports or exports with a file the user picked in a panel. The panel has asked about
    /// replacing.
    pub fn use_file(&mut self, action: Action, path: &Path) {
        self.active();
        let done = match action {
            Action::Restore => {
                if self.session.is_none() {
                    self.restore_from(path);
                }
                Ok(())
            }
            Action::Import => import(self, path),
            Action::Export => export(self, path, What::Backup),
            Action::ExportProfile => export(self, path, What::Profile),
            _ => Ok(()),
        };
        if let Err(problem) = done {
            self.complain(problem);
        }
    }
}

/// A typed path. Dropping a file on a terminal pastes its path, sometimes quoted or escaped.
pub(crate) fn expand_home(typed: &str) -> Result<PathBuf, String> {
    let typed = typed.trim().trim_matches(['\'', '"']).replace("\\ ", " ");
    if typed.is_empty() {
        return Err("Type the path of a file.".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let home = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned());
    #[cfg(target_arch = "wasm32")]
    let home: Option<PathBuf> = None;
    Ok(match (typed.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => typed.into(),
    })
}

fn import(app: &mut App, path: &Path) -> Result<(), String> {
    let text = read_backup(path).map_err(|e| e.to_string())?;
    import_text(app, text, None)
}

fn import_text(app: &mut App, text: String, credentials: Option<Credentials>) -> Result<(), String> {
    let now = app.now_ms();
    let session = app.session.as_mut().ok_or("Locked.")?;
    let high = session.header().profile.security_mode == SecurityMode::HighSecurity;
    match app.dir.import(session, &text, now, credentials) {
        Ok(report) => {
            app.search_changed();
            app.say(describe(&report));
            Ok(())
        }
        Err(Error::NeedsPassword) => {
            app.dialog = Some(Dialog::backup_password(text, high));
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

impl App {
    /// The text of an export, after making sure the folder still holds the vault that is open: one locked
    /// again elsewhere would give old vault key settings.
    pub fn export_text(&mut self, action: Action) -> Result<String, String> {
        let session = self.session.as_mut().ok_or("Locked.")?;
        self.dir.reload(session).map_err(|e| e.to_string())?;
        Ok(match action {
            Action::ExportProfile => session.profile_file().to_json(),
            _ => session.export(),
        })
    }
}

fn export(app: &mut App, path: &Path, what: What) -> Result<(), String> {
    let text = app.export_text(if what == What::Profile { Action::ExportProfile } else { Action::Export })?;
    write_private(path, text.as_bytes()).map_err(|e| e.to_string())?;
    let accounts = app.session.as_ref().map_or(0, |session| session.items().len());
    app.say(match what {
        What::Backup => format!("Wrote {accounts} accounts to {}.", path.display()),
        What::Profile => format!("Wrote your profile to {}.", path.display()),
    });
    app.exported();
    Ok(())
}
