use std::path::{Path, PathBuf};

use passcloud_core::{
    AppIcon, ColorMode, ColorTheme, Credentials, Error, FieldValue, Id, Item, RecoverySecret, Secret, SecurityMode,
    Settings, read_backup, write_private,
};
use zeroize::Zeroizing;

use crate::{
    app::{Action, App},
    describe,
    input::Input,
    key::Key,
    keymap, name,
    organize::date_of,
    pick::{Pick, Purpose},
    records::{Pending, Reauth},
    sharing::Job,
    sheet::Sheet,
    transfer::{Export, read_bytes},
};

pub enum Dialog {
    Settings { pick: usize },
    Commands { filter: Input, pick: usize },
    History { pick: usize },
    Form(Form),
    Confirm(Confirm),
    Pick(Pick),
    Sheet(Sheet),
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
    /// Checks the master password again before something.
    Verify(Option<Pending>),
    Keep,
    Import,
    ImportSchema,
    ExportSchema,
    /// The text of a backup that needs the master password. Not its path: a phone's copy of the file is
    /// gone by the time the password is typed.
    ImportWith(String),
    /// Writes the export under way to a typed path.
    Export,
    KdbxPassword,
    /// A typed path of a file to attach.
    Attach,
    /// The new shortcut of an action.
    Shortcut(Action),
    QuickAccess,
    Connect,
    CreateGithub,
    Clone,
    /// The master password, for keys another device changed, before the sync goes on.
    SyncMaster(Option<Job>),
    /// The passphrase of a share, with its text.
    OpenShare(String),
    NewTheme,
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
    /// Closes the sheet underneath without saving it.
    Discard,
    Purge(Id),
    /// A view or collection.
    Remove(Id),
    DeleteFolder(Id),
    Restore(usize),
    Replace(PathBuf),
    /// Goes on with an export that can be read by anyone who gets it.
    InTheClear(Export),
    SaveProfile,
    CreateGithub {
        name: String,
    },
    Fill,
    Nothing,
    GithubWaiting,
    GithubDevice(String),
    /// The passphrase of a share just made.
    CopySecret(Zeroizing<String>),
    AddShared(Vec<Item>),
}

/// One on or off setting of the vault.
pub struct Toggle {
    pub label: &'static str,
    pub on: bool,
}

pub const SETTINGS_NOTE: &str = "Kept in your vault, so every device and backup has them. Accounts already \
                                  saved keep their rule, so no password changes.";

/// An earlier version of the open record.
pub struct Past {
    pub when: String,
    /// The recipe of its password, or what has changed since.
    pub what: String,
    /// Its password, where that differs from the one after it.
    pub value: Option<Zeroizing<String>>,
}

const COMMANDS: &[(Action, &str, &str)] = &[
    (Action::Copy, "Copy password", "c"),
    (Action::Actions, "Actions for this record", "alt+a"),
    (Action::CopyUsername, "Copy username", "alt+u"),
    (Action::CopyCode, "Copy one-time code", "alt+t"),
    (Action::OpenSite, "Open website", "alt+o"),
    (Action::SelectField, "Copy one field", "alt+f"),
    (Action::OpenRecord, "Open the full record", "shift+enter"),
    (Action::Links, "Open a link or save a file", ""),
    (Action::Reveal, "Show or hide password", "ctrl+o"),
    (Action::Save, "Save recipe", "ctrl+s"),
    (Action::Undo, "Undo recipe change", "u"),
    (Action::CopyOld, "Copy old password", "o"),
    (Action::NewVersion, "New version", "v"),
    (Action::Edit, "Edit record", "ctrl+e"),
    (Action::AddField, "Add a field", ""),
    (Action::History, "Earlier versions", ""),
    (Action::Favorite, "Favorite, or not", ""),
    (Action::Pin, "Pin, or not", ""),
    (Action::Archive, "Archive, or not", ""),
    (Action::Move, "Move to folder", ""),
    (Action::AnotherLogin, "Another login for this site", ""),
    (Action::Delete, "Delete (move to trash)", ""),
    (Action::Untrash, "Restore from trash", ""),
    (Action::Purge, "Delete forever", ""),
    (Action::New, "New record", "ctrl+n"),
    (Action::Keep, "Keep a secret", ""),
    (Action::Folders, "Folders, archive and trash", ""),
    (Action::NewFolder, "New folder", ""),
    (Action::EditFolder, "Rename or move this folder", ""),
    (Action::DeleteFolder, "Delete this folder", ""),
    (Action::Views, "Saved views", ""),
    (Action::SaveView, "Save search as a view", ""),
    (Action::EditView, "Edit this view", ""),
    (Action::DeleteView, "Delete this view", ""),
    (Action::Collections, "Collections and templates", ""),
    (Action::ImportSchema, "Import a collection definition", ""),
    (Action::Dashboard, "Security dashboard", ""),
    (Action::Policy, "Security policy", ""),
    (Action::Vaults, "Vaults", ""),
    (Action::Import, "Import a file or backup", ""),
    (Action::Export, "Export a backup", ""),
    (Action::ExportProfile, "Export recovery profile", ""),
    (Action::ExportAs, "Export as…", ""),
    (Action::Back, "Clear search", "esc"),
    (Action::Hints, "More or fewer key hints", "ctrl+g"),
    (Action::Fill, "Fill into the page", ""),
    (Action::Settings, "Settings", ""),
    (Action::Shortcuts, "Keyboard shortcuts", ""),
    (Action::Sync, "Sync", ""),
    (Action::Pair, "Pair an iPhone or iPad", ""),
    (Action::Share, "Share fields of records", ""),
    (Action::Magnify, "Show in large type", ""),
    (Action::ShowQr, "Show as QR code", ""),
    (Action::ShowBarcode, "Show as barcode", ""),
    (Action::CardBack, "Move card to the column before", ""),
    (Action::CardNext, "Move card to the next column", ""),
    (Action::TagColors, "Tag colors", ""),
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

/// Earlier versions of the open record, newest first.
pub fn history(app: &App) -> Vec<Past> {
    let (Some(item), Some(session)) = (app.item(), &app.session) else { return Vec::new() };
    let resolve = |value: Option<&FieldValue>| value.and_then(|v| v.resolve(session.root(), app.this_year).ok());
    let password =
        |fields: &[passcloud_core::Field]| resolve(fields.iter().find(|f| f.id == "password").map(|f| &f.value));
    let defs = session.defs(item);
    let label = |id: &str| defs.iter().find(|d| d.id == id).map_or_else(|| id.to_owned(), |d| d.label.to_lowercase());
    let (mut after_title, mut after) = (&item.title, &item.fields);
    let mut all = Vec::new();
    for revision in &item.history {
        let value = password(&revision.fields);
        let new_password = value != password(after);
        let what = match revision.recipe() {
            Some(recipe) if new_password => format!("version {}, {}", recipe.config.counter, recipe.summary()),
            _ if new_password && value.is_some() => "kept".into(),
            _ => {
                let mut changed: Vec<String> = Vec::new();
                if revision.title != *after_title {
                    changed.push("title".into());
                }
                let ids = after.iter().chain(&revision.fields).map(|f| &f.id);
                for id in ids {
                    let held = |fields: &[passcloud_core::Field]| fields.iter().find(|f| f.id == *id).cloned();
                    let name = label(id);
                    if held(after) != held(&revision.fields) && !changed.contains(&name) {
                        changed.push(name);
                    }
                }
                if changed.is_empty() { "organized".into() } else { format!("changed {}", changed.join(", ")) }
            }
        };
        let when = date_of(revision.updated.ms);
        (after_title, after) = (&revision.title, &revision.fields);
        all.push(Past { when, what, value: value.filter(|_| new_password) });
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
    if app.system_lock_available {
        all.push(Toggle { label: "Lock when device locks or sleeps", on: session.locks_on_system_event() });
    }
    all
}

pub(crate) const AUTO_LOCK_LABEL: &str = "Auto-lock when idle";
pub(crate) fn auto_lock_choices(app: &App) -> impl Iterator<Item = Option<u32>> + use<> {
    [1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 120, 240, 480, 0]
        .into_iter()
        .map(Some)
        .chain(app.system_lock_available.then_some(None))
}

pub(crate) fn auto_lock_label(minutes: Option<u32>) -> String {
    match minutes {
        None => "System events only".into(),
        Some(0) => "Never".into(),
        Some(1) => "1 minute".into(),
        Some(60) => "1 hour".into(),
        Some(minutes) if minutes.is_multiple_of(60) => format!("{} hours", minutes / 60),
        Some(minutes) => format!("{minutes} minutes"),
    }
}

pub(crate) const CLIPBOARD_LABEL: &str = "Clear clipboard after";
pub(crate) const CLIPBOARD_TIMES: [u64; 5] = [30, 60, 120, 240, 0];

pub(crate) fn clipboard_label(seconds: u64) -> String {
    if seconds == 0 { "Never".into() } else { format!("{seconds} seconds") }
}

pub(crate) const COLOR_THEME_LABEL: &str = "Color theme";
pub(crate) const COLOR_MODE_LABEL: &str = "Light / dark";
pub(crate) const HEADER_LABEL: &str = "Header";
pub(crate) const ICON_LABEL: &str = "App icon";
pub(crate) fn icon_label(icon: AppIcon) -> &'static str {
    AppIcon::ALL.iter().find(|(each, _)| *each == icon).map_or("", |(_, label)| label)
}
pub(crate) const COLOR_THEMES: [(ColorTheme, &str); 3] =
    [(ColorTheme::Passcloud, "Passcloud"), (ColorTheme::DosBios, "DOS / BIOS"), (ColorTheme::C64, "Commodore 64")];
pub(crate) const COLOR_MODES: [(ColorMode, &str); 3] =
    [(ColorMode::System, "System"), (ColorMode::Light, "Light"), (ColorMode::Dark, "Dark")];

/// A line of the settings that leads somewhere rather than turning on or off: its label and what it is now.
pub(crate) fn setting_links(app: &App) -> Vec<(&'static str, String)> {
    let Some(session) = &app.session else { return Vec::new() };
    let appearance = session.appearance();
    let theme = appearance
        .theme
        .gogh_palette()
        .map(|palette| palette.name.as_str())
        .or_else(|| appearance.palette.as_ref().map(|palette| palette.name.as_str()))
        .or_else(|| COLOR_THEMES.iter().find(|(theme, _)| *theme == appearance.theme).map(|(_, label)| *label))
        .unwrap_or("Passcloud");
    let mode = COLOR_MODES.iter().find(|(mode, _)| *mode == appearance.mode).unwrap().1;
    let mut all = vec![
        (AUTO_LOCK_LABEL, auto_lock_label(Some(app.idle_lock_minutes(session)))),
        (COLOR_THEME_LABEL, theme.into()),
        (COLOR_MODE_LABEL, mode.into()),
        (
            HEADER_LABEL,
            if appearance.header == passcloud_core::HeaderStyle::Compact { "One line".into() } else { "Logo".into() },
        ),
    ];
    if app.has_icon {
        all.push((ICON_LABEL, icon_label(appearance.icon).into()));
    }
    // Where the app paints the settings itself; the terminal has these as commands.
    if app.file_panels {
        if app.palette_available {
            all.push(("Quick access from any app", keymap::pretty(&app.shortcut)));
        }
        // A finger has no keys.
        if !app.touch {
            all.push(("Keyboard shortcuts", String::new()));
        }
        if crate::sync::folder_support().is_ok() {
            all.push(("Sync", String::new()));
        }
    }
    all.push((CLIPBOARD_LABEL, clipboard_label(app.clipboard_seconds())));
    all
}

/// Opens what a line of [`setting_links`] leads to, over the settings.
fn follow_setting(app: &mut App, at: usize) {
    let Some((label, _)) = setting_links(app).into_iter().nth(at) else { return };
    app.below.push(Dialog::Settings { pick: toggles(app).len() + at });
    match label {
        CLIPBOARD_LABEL => {
            let mut picker = Pick::new(Purpose::Clipboard);
            picker.pick = CLIPBOARD_TIMES.iter().position(|&seconds| seconds == app.clipboard_seconds()).unwrap_or(0);
            app.dialog = Some(Dialog::Pick(picker));
        }
        AUTO_LOCK_LABEL => {
            let Some(session) = &app.session else { return };
            let minutes = Some(app.idle_lock_minutes(session));
            let mut picker = Pick::new(Purpose::AutoLock);
            picker.pick = auto_lock_choices(app).position(|choice| choice == minutes).unwrap_or(0);
            app.dialog = Some(Dialog::Pick(picker));
        }
        HEADER_LABEL => {
            let Some(session) = &app.session else { return };
            let mut picker = Pick::new(Purpose::Header);
            picker.pick = usize::from(session.appearance().header == passcloud_core::HeaderStyle::Compact);
            app.dialog = Some(Dialog::Pick(picker));
        }
        ICON_LABEL => {
            let Some(session) = &app.session else { return };
            let icon = session.appearance().icon;
            let mut picker = Pick::new(Purpose::AppIcon);
            picker.pick = AppIcon::ALL.iter().position(|(each, _)| *each == icon).unwrap_or(0);
            app.dialog = Some(Dialog::Pick(picker));
        }
        COLOR_THEME_LABEL | COLOR_MODE_LABEL => {
            let Some(session) = &app.session else { return };
            let appearance = session.appearance();
            let (purpose, pick) = if label == COLOR_THEME_LABEL {
                let at = Pick::new(Purpose::ColorTheme)
                    .lines(app)
                    .iter()
                    .position(|line| line.theme().as_ref() == Some(&appearance.theme));
                (Purpose::ColorTheme, at)
            } else {
                (Purpose::ColorMode, COLOR_MODES.iter().position(|(mode, _)| *mode == appearance.mode))
            };
            let mut picker = Pick::new(purpose);
            picker.pick = pick.unwrap_or(0);
            app.dialog = Some(Dialog::Pick(picker));
        }
        "Quick access from any app" => app.dialog = Some(Dialog::quick_access(&app.shortcut)),
        "Sync" => app.open_sync(),
        _ => app.act(Action::Shortcuts),
    }
}

/// Turns one setting of [`toggles`] over, and saves.
fn toggle(app: &mut App, at: usize) {
    let now = app.now_ms();
    let Some(session) = &mut app.session else { return };
    let high = session.header().profile.security_mode == SecurityMode::HighSecurity;
    if app.system_lock_available && at == 2 + usize::from(high) {
        let on = !session.locks_on_system_event();
        if let Err(e) = app.dir.save_settings(session, |settings| settings.set_device_lock(on), now) {
            app.complain(e.to_string());
        }
        return;
    }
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

const THEME_COLORS: [&str; 16] = [
    "color 1", "color 2", "color 3", "color 4", "color 5", "color 6", "color 7", "color 8", "color 9", "color 10",
    "color 11", "color 12", "color 13", "color 14", "color 15", "color 16",
];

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
            question: format!("This page is {page}. Fill it with {account} anyway?"),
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

    /// The master password, typed again for something that needs it.
    pub(crate) fn verify(then: Pending, needs_secret: bool) -> Self {
        let mut fields = vec![FormField { label: "master", hint: "", input: Input::default(), hidden: true }];
        if needs_secret {
            fields.push(secret("recovery secret"));
        }
        let note = "This one asks for your master password again.";
        Self::form("Unlock again", note, fields, FormDoes::Verify(Some(then)))
    }

    pub fn import_schema() -> Self {
        let note = "A collection definition someone exported. It holds no records.";
        let path = field("file", "~/Downloads/server.passcloud-template.json", "");
        Self::form("Import a definition", note, vec![path], FormDoes::ImportSchema)
    }

    pub fn export_schema() -> Self {
        let note = "The collection's fields, without any record. Safe to share.";
        let path = field("file", "", "~/collection.passcloud-template.json");
        Self::form("Export definition", note, vec![path], FormDoes::ExportSchema)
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
        let note = "A .passcloud backup of this profile, or another program's export.";
        Self::form("Import", note, vec![field("file", "~/Downloads/export.csv", "")], FormDoes::Import)
    }

    pub fn export() -> Self {
        let note = "Everything in one file, encrypted with your master password.";
        let path = field("file", "", "~/passcloud-backup.passcloud");
        Self::form("Export a backup", note, vec![path], FormDoes::Export)
    }

    pub fn export_profile() -> Self {
        let note = "Not secret, but needed: without it or a backup, your passwords cannot be made again.";
        let path = field("file", "", "~/passcloud-profile.json");
        Self::form("Export recovery profile", note, vec![path], FormDoes::Export)
    }

    /// Where to write an export, in an app without file panels.
    pub(crate) fn export_to(path: &str) -> Self {
        Self::form("Export", "Keep it where only you can read it.", vec![field("file", "", path)], FormDoes::Export)
    }

    pub(crate) fn attach() -> Self {
        let path = field("file", "~/Downloads/scan.pdf", "");
        Self::form("Attach a file", "Encrypted into the vault. At most 32 MiB.", vec![path], FormDoes::Attach)
    }

    pub(crate) fn shortcut(action: Action, keys: &str) -> Self {
        let note = "Keys such as alt+p, or several in turn such as ctrl+k p. Empty puts the usual one back.";
        Self::form("Shortcut", note, vec![field("keys", "alt+p", keys)], FormDoes::Shortcut(action))
    }

    pub(crate) fn quick_access(now: &str) -> Self {
        let note = "Summons the palette from any program. MEH means Ctrl+Alt+Shift. Empty turns it off.";
        let typed = field("keys", "MEH+Space", now);
        Self::form("Quick access", note, vec![typed], FormDoes::QuickAccess)
    }

    pub(crate) fn connect() -> Self {
        let note = "Use an empty private repository or one that holds this vault. Git signs in through SSH or its \
                    credential helper. For GitHub HTTPS, run `gh auth login` and `gh auth setup-git` first.";
        let fields = vec![field("url", "git@host:me/vault.git", ""), field("branch", "main", "main")];
        Self::form("Connect a repository", note, fields, FormDoes::Connect)
    }

    pub(crate) fn create_github() -> Self {
        let note = "Use Sign in to GitHub in Sync first if this device is not signed in. Enter your GitHub user \
                    or organization and a new repository name. Passcloud creates it private and asks before uploading.";
        Self::form(
            "Create a private GitHub repository",
            note,
            vec![field("repository", "alice/passcloud-vault", "")],
            FormDoes::CreateGithub,
        )
    }

    pub(crate) fn github_waiting() -> Self {
        Self::Confirm(Confirm {
            title: "Sign in to GitHub",
            question: "Requesting a one-time code from GitHub…".into(),
            verb: "cancel",
            cancel: "cancel",
            does: ConfirmDoes::GithubWaiting,
        })
    }

    pub(crate) fn github_device(code: String) -> Self {
        Self::Confirm(Confirm {
            title: "Sign in to GitHub",
            question: format!("Enter {code} on GitHub's device sign-in page. After approving GitHub CLI, return here."),
            verb: "copy code and open GitHub",
            cancel: "cancel sign-in",
            does: ConfirmDoes::GithubDevice(code),
        })
    }

    pub(crate) fn clone_vault() -> Self {
        let note = "A new vault on this device from a repository that holds one. It keeps its master password.";
        let fields = vec![field("url", "git@host:me/vault.git", ""), field("name", "work", "")];
        Self::form("Vault from a repository", note, fields, FormDoes::Clone)
    }

    pub(crate) fn sync_master(job: Job, needs_secret: bool) -> Self {
        let mut fields = vec![FormField { label: "master", hint: "", input: Input::default(), hidden: true }];
        if needs_secret {
            fields.push(secret("recovery secret"));
        }
        let note = "The vault's keys were changed on another device. Type the master password to take the change.";
        Self::form("Sync", note, fields, FormDoes::SyncMaster(Some(job)))
    }

    /// The one time the passphrase of a share is on screen.
    pub(crate) fn share_passphrase(passphrase: Zeroizing<String>) -> Self {
        let question = format!(
            "{}\n\nSend it apart from the file. It is not kept and not shown again: without it the share can't \
             be opened.",
            *passphrase
        );
        let does = ConfirmDoes::CopySecret(passphrase);
        Self::Confirm(Confirm { title: "Share passphrase", question, verb: "copy", cancel: "done", does })
    }

    pub(crate) fn open_share(text: String) -> Self {
        let passphrase = FormField { label: "phrase", hint: "", input: Input::default(), hidden: true };
        let note = "A share of chosen fields. Type the passphrase it was sent with.";
        Self::form("Open a share", note, vec![passphrase], FormDoes::OpenShare(text))
    }

    pub fn new_theme() -> Self {
        let mut fields = vec![
            field("name", "Night", ""),
            field("background", "#201f26", ""),
            field("foreground", "#ecebf0", ""),
            field("cursor", "#ff60ff", ""),
        ];
        fields.extend((1..=16).map(|n| field(THEME_COLORS[n - 1], "#888888", "")));
        Self::form("New theme", "Use # and six hex digits for each color.", fields, FormDoes::NewTheme)
    }

    pub(crate) fn add_shared(question: String, items: Vec<Item>) -> Self {
        let does = ConfirmDoes::AddShared(items);
        Self::Confirm(Confirm { title: "Add shared records", question, verb: "add", cancel: "cancel", does })
    }

    pub(crate) fn kdbx_password() -> Self {
        let hidden = |label| FormField { label, hint: "", input: Input::default(), hidden: true };
        let note = "A password for the KeePass file. Anyone who has both can read what is in it.";
        Self::form("KeePass password", note, vec![hidden("new"), hidden("again")], FormDoes::KdbxPassword)
    }

    pub(crate) fn in_the_clear(what: Export) -> Self {
        let question = if what == Export::Kit {
            "The emergency kit is for paper. In High Security it holds your recovery secret. Print it, then \
             delete the file."
        } else {
            "This file is not encrypted: anyone who gets it can read what is in it. Delete it once you have \
             used it."
        };
        Self::Confirm(Confirm {
            title: "Not encrypted",
            question: question.into(),
            verb: "export",
            cancel: "cancel",
            does: ConfirmDoes::InTheClear(what),
        })
    }

    pub(crate) fn notice(title: &'static str, text: String) -> Self {
        Self::Confirm(Confirm { title, question: text, verb: "ok", cancel: "close", does: ConfirmDoes::Nothing })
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

    pub(crate) fn restore(at: usize, when: &str) -> Self {
        Self::Confirm(Confirm {
            title: "Restore version",
            question: format!("Put back the version from {when}? What is there now stays in the history."),
            verb: "restore",
            cancel: "cancel",
            does: ConfirmDoes::Restore(at),
        })
    }

    pub(crate) fn leave_editing(action: Action) -> Self {
        Self::Confirm(Confirm {
            title: "Unsaved changes",
            question: "What you are editing is not saved. Leave without saving?".into(),
            verb: "leave",
            cancel: "cancel",
            does: ConfirmDoes::Leave(action),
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

    pub fn paste(mut self, app: &mut App, text: &str) {
        match &mut self {
            Self::Commands { filter, pick } => {
                filter.insert(text);
                *pick = 0;
            }
            Self::Pick(list) => {
                list.filter.insert(text);
                list.pick = 0;
            }
            Self::Form(form) => form.fields[form.at].input.insert(text),
            Self::Sheet(sheet) => sheet.paste(app, text),
            Self::Settings { .. } | Self::History { .. } | Self::Confirm(_) => {}
        }
        app.dialog = Some(self);
    }

    /// Goes to a row, for a click.
    pub fn point(&mut self, at: usize) {
        match self {
            Self::Commands { pick, .. } | Self::History { pick } | Self::Settings { pick } => *pick = at,
            Self::Pick(list) => list.pick = at,
            Self::Form(form) => form.at = at.min(form.fields.len() - 1),
            Self::Confirm(_) | Self::Sheet(_) => {}
        }
    }

    /// Handles a key. The dialog has been taken out of the app, and goes back unless it is done.
    pub fn key(mut self, app: &mut App, key: Key) {
        match self {
            Self::Pick(list) => return list.key(app, key),
            Self::Sheet(sheet) => return sheet.key(app, key),
            _ => {}
        }
        if key == Key::Esc {
            if matches!(
                &self,
                Self::Confirm(Confirm { does: ConfirmDoes::GithubWaiting | ConfirmDoes::GithubDevice(_), .. })
            ) {
                app.github_login = None;
            }
            app.dialog = app.below.pop();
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
                let switches = toggles(app).len();
                let count = switches + setting_links(app).len();
                if key == Key::Enter && *pick >= switches {
                    return follow_setting(app, *pick - switches);
                } else if matches!(key, Key::Enter | Key::Left | Key::Right | Key::Char(' ')) {
                    if *pick < switches {
                        toggle(app, *pick);
                    }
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
                        app.copy_text(value, &format!("the password from {when}"));
                        return;
                    }
                } else if matches!(key, Key::Char('r' | 'o') | Key::Ctrl('o')) {
                    app.shown ^= true;
                } else if matches!(key, Key::Char('d')) && !past.is_empty() {
                    let at = *pick;
                    app.below.push(self);
                    app.dialog = Some(Dialog::Pick(Pick::new(crate::pick::Purpose::Compare(at))));
                    return;
                } else if matches!(key, Key::Char('s') | Key::Ctrl('s'))
                    && let Some(version) = past.get(*pick)
                {
                    app.dialog = Some(Dialog::restore(*pick, &version.when));
                    return;
                }
                *pick = turn(*pick, past.len());
            }
            Self::Form(form) => {
                if key == Key::Enter && form.at + 1 == form.fields.len() {
                    match form.submit(app) {
                        Ok(()) => {
                            if app.dialog.is_none() {
                                app.dialog = app.below.pop();
                            }
                            return;
                        }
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
            Self::Pick(_) | Self::Sheet(_) => {}
        }
        app.dialog = Some(self);
    }
}

impl Confirm {
    pub(crate) fn discard() -> Self {
        Self {
            title: "Discard changes",
            question: "What you changed is not saved. Discard it?".into(),
            verb: "discard",
            cancel: "keep editing",
            does: ConfirmDoes::Discard,
        }
    }

    pub(crate) fn purge(item: &Item) -> Self {
        let after = match item.recipe() {
            Some(_) => "You can make the same password again from the same settings.",
            None => "What it holds cannot be made again.",
        };
        Self {
            title: "Delete forever",
            question: format!("Delete {} and its history for good? {after}", name(item)),
            verb: "delete",
            cancel: "cancel",
            does: ConfirmDoes::Purge(item.id.clone()),
        }
    }

    pub(crate) fn remove_entry(item: &Item, what: &str) -> Self {
        Self {
            title: "Delete",
            question: format!("Delete the {what} {}? No record is touched.", item.title),
            verb: "delete",
            cancel: "cancel",
            does: ConfirmDoes::Remove(item.id.clone()),
        }
    }

    pub(crate) fn delete_folder(folder: &Item, destination: &str) -> Self {
        Self {
            title: "Delete folder",
            question: format!("Delete {}? Its records and subfolders move to {destination}.", folder.title),
            verb: "delete",
            cancel: "cancel",
            does: ConfirmDoes::DeleteFolder(folder.id.clone()),
        }
    }
}

impl Form {
    fn submit(&mut self, app: &mut App) -> Result<(), String> {
        let text = |i: usize| self.fields[i].input.text().trim();
        match &mut self.does {
            FormDoes::Verify(then) => {
                let master = Zeroizing::new(self.fields[0].input.text().to_owned());
                let secret = match self.fields.get(1) {
                    Some(field) => Some(RecoverySecret::parse(field.input.text()).map_err(|e| e.to_string())?),
                    None => None,
                };
                if let Some(then) = then.take() {
                    app.reauth = Some(Reauth { master, secret, then });
                }
                Ok(())
            }
            FormDoes::ImportSchema => {
                let path = expand_home(text(0))?;
                import_schema(app, &path)
            }
            FormDoes::ExportSchema => {
                let path = expand_home(text(0))?;
                export(app, &path)
            }
            FormDoes::Keep => {
                let title = text(0).to_owned();
                if title.is_empty() {
                    return Err("Give it a title.".into());
                }
                let value = self.fields[2].input.text();
                if value.is_empty() {
                    return Err("Type the secret to keep.".into());
                }
                let mut item = Item::kept(title, text(1), Secret::new(value));
                item.folder = app.active_folder();
                Self::store(app, item)
            }
            FormDoes::Import => {
                let path = expand_home(text(0))?;
                // The import sheet takes this form's place.
                app.below.clear();
                import(app, &path)
            }
            FormDoes::Attach => {
                let path = expand_home(text(0))?;
                app.attach_path(&path)
            }
            FormDoes::Shortcut(action) => app.set_shortcut(Some(*action), text(0)),
            FormDoes::QuickAccess => app.set_quick_access(text(0)),
            FormDoes::Connect => {
                let (url, branch) = (text(0).to_owned(), text(1));
                if url.is_empty() {
                    return Err("Type the address of the repository.".into());
                }
                let branch = if branch.is_empty() { "main" } else { branch }.to_owned();
                app.below.clear();
                app.job = Some((Job::Connect { url, branch }, None));
                app.say("Syncing…");
                Ok(())
            }
            FormDoes::CreateGithub => {
                let name = text(0);
                crate::sync::github_repository(name).map_err(|e| e.to_string())?;
                app.dialog = Some(Dialog::Confirm(Confirm {
                    title: "Create a private GitHub repository",
                    question: format!(
                        "Create github.com/{name} and upload this encrypted vault? Git keeps earlier versions of synced files."
                    ),
                    verb: "create and sync",
                    cancel: "cancel",
                    does: ConfirmDoes::CreateGithub { name: name.into() },
                }));
                Ok(())
            }
            FormDoes::Clone => {
                let (url, vault) = (text(0).to_owned(), text(1).to_owned());
                if url.is_empty() {
                    return Err("Type the address of the repository.".into());
                }
                let taken: Vec<String> = app.vault_names().into_iter().map(str::to_owned).collect();
                crate::vaults::check_name(&vault, &taken)?;
                app.below.clear();
                app.job = Some((Job::Clone { url, vault }, None));
                app.say("Cloning…");
                Ok(())
            }
            FormDoes::SyncMaster(job) => {
                let password = Zeroizing::new(self.fields[0].input.text().to_owned());
                let secret = match self.fields.get(1) {
                    Some(field) => Some(RecoverySecret::parse(field.input.text()).map_err(|e| e.to_string())?),
                    None => None,
                };
                if let Some(job) = job.take() {
                    app.job = Some((job, Some((password, secret))));
                    app.say("Syncing…");
                }
                Ok(())
            }
            FormDoes::KdbxPassword => {
                let password = self.fields[0].input.text();
                if password.chars().count() < 8 {
                    return Err("Use at least 8 characters.".into());
                }
                if password != self.fields[1].input.text() {
                    return Err("Those two don't match.".into());
                }
                app.confirmed_export(Export::Kdbx(Zeroizing::new(password.to_owned())));
                Ok(())
            }
            FormDoes::NewTheme => {
                let colors: [String; 16] = std::array::from_fn(|at| text(at + 4).to_owned());
                let palette = passcloud_core::ThemePalette {
                    name: text(0).to_owned(),
                    background: text(1).to_owned(),
                    foreground: text(2).to_owned(),
                    cursor: text(3).to_owned(),
                    colors,
                };
                if !palette.valid() {
                    return Err("Each color needs # and six hex digits.".into());
                }
                let id = palette
                    .name
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join("-")
                    .to_ascii_lowercase();
                if id.is_empty() {
                    return Err("Give the theme a name.".into());
                }
                let now = app.now_ms();
                let Some(session) = &mut app.session else { return Err("Locked.".into()) };
                app.dir
                    .save_settings(
                        session,
                        |settings| {
                            settings.custom_themes.insert(id.clone(), palette);
                            settings.theme = ColorTheme::Custom { custom: id };
                        },
                        now,
                    )
                    .map_err(|e| e.to_string())?;
                app.below.clear();
                Ok(())
            }
            FormDoes::OpenShare(text) => {
                let passphrase = self.fields[0].input.text();
                if passphrase.is_empty() {
                    return Err("Type the passphrase.".into());
                }
                app.read_share(text, passphrase)
            }
            FormDoes::ImportWith(text) => {
                let master = self.fields[0].input.text();
                let secret = match self.fields.get(1) {
                    Some(field) => Some(RecoverySecret::parse(field.input.text()).map_err(|e| e.to_string())?),
                    None => None,
                };
                import_text(app, text.clone(), Some(Credentials { master, secret: secret.as_ref() }))
            }
            FormDoes::Export => {
                let path = expand_home(text(0))?;
                if path.exists() {
                    app.dialog = Some(Dialog::Confirm(Confirm {
                        title: "Replace file",
                        question: format!("{} exists. Replace it?", path.display()),
                        verb: "replace",
                        cancel: "cancel",
                        does: ConfirmDoes::Replace(path),
                    }));
                    return Ok(());
                }
                export(app, &path)
            }
        }
    }

    fn store(app: &mut App, item: Item) -> Result<(), String> {
        let (id, name) = (item.id.clone(), item.title.clone());
        if !app.store(item) {
            // The form stays open, with what was typed.
            return Err(app.status().map(|status| status.text.clone()).unwrap_or_default());
        }
        app.show_record(&id);
        app.focus = crate::Focus::Prompt;
        app.say(format!("Saved {name}."));
        Ok(())
    }
}

impl Confirm {
    fn go(&self, app: &mut App) {
        match &self.does {
            ConfirmDoes::Nothing => {}
            ConfirmDoes::CopySecret(secret) => {
                app.copy_text(secret, "the passphrase");
                // It stays until it is put away: this is the only time it is shown.
                app.dialog = Some(Dialog::share_passphrase(secret.clone()));
            }
            ConfirmDoes::AddShared(items) => app.add_shared(items),
            ConfirmDoes::Fill => app.fill(),
            ConfirmDoes::SaveProfile => app.act(Action::ExportProfile),
            ConfirmDoes::CreateGithub { name } => app.queue(Job::CreateGithub { name: name.clone() }),
            ConfirmDoes::GithubWaiting => app.github_login = None,
            ConfirmDoes::GithubDevice(code) => {
                app.copy_text(code, "the GitHub device code");
                app.wants_open = Some(crate::sharing::GITHUB_DEVICE_URL.into());
                app.dialog = Some(Dialog::github_device(code.clone()));
            }
            ConfirmDoes::Leave(action) => {
                app.lock_now();
                app.quit = *action == Action::Quit;
            }
            ConfirmDoes::Replace(path) => {
                if let Err(e) = export(app, path) {
                    app.complain(e);
                }
            }
            ConfirmDoes::InTheClear(what) => app.confirmed_export(what.clone()),
            ConfirmDoes::Discard => {
                app.below.pop();
                app.dialog = app.below.pop();
            }
            ConfirmDoes::Purge(id) => app.purge(id),
            ConfirmDoes::Remove(id) => {
                if app.remove_entry(id) {
                    app.say("Deleted it.");
                }
            }
            ConfirmDoes::DeleteFolder(id) => app.delete_folder(id),
            ConfirmDoes::Restore(at) => app.restore_version(*at),
        }
    }
}

impl App {
    /// Restores or imports the text of a file the user picked, where there are no paths.
    pub fn use_text(&mut self, action: Action, text: String) {
        self.active();
        match action {
            Action::Restore if self.session.is_none() => self.restore_text(text),
            Action::ImportSchema if self.session.is_some() => {
                if let Err(problem) = self.add_schema(&text) {
                    self.complain(problem);
                }
            }
            _ => {}
        }
    }

    /// Takes the bytes of a file the user picked to import, or to unlock one with.
    pub fn use_bytes(&mut self, action: Action, name: &str, bytes: Vec<u8>) {
        self.active();
        let bytes = Zeroizing::new(bytes);
        match action {
            Action::Import if self.session.is_some() => {
                if let Err(problem) = self.import_bytes(name, bytes) {
                    self.complain(problem);
                }
            }
            Action::ImportKeyfile => self.use_keyfile(name, bytes),
            Action::Attach if self.session.is_some() => {
                if let Err(problem) = self.attach(name, &mut bytes.as_slice(), bytes.len() as u64) {
                    self.complain(problem);
                }
            }
            _ => {}
        }
    }

    /// Restores, imports or exports with a file the user picked in a panel. The panel has asked about
    /// replacing.
    pub fn use_file(&mut self, action: Action, path: &Path) {
        if self.session.is_none() && action != Action::Restore {
            return;
        }
        self.active();
        let done = match action {
            Action::Restore => {
                if self.session.is_none() {
                    self.restore_from(path);
                }
                Ok(())
            }
            Action::Import => import(self, path),
            Action::ImportKeyfile => read_bytes(path).map(|bytes| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.use_keyfile(&name, bytes);
            }),
            Action::Export | Action::ExportProfile | Action::ExportSchema | Action::ExportAs => export(self, path),
            Action::ImportSchema => import_schema(self, path),
            Action::Attach => self.attach_path(path),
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

fn import_schema(app: &mut App, path: &Path) -> Result<(), String> {
    let text = read_backup(path).map_err(|e| e.to_string())?;
    app.add_schema(&text)
}

fn import(app: &mut App, path: &Path) -> Result<(), String> {
    // Native backups include attachments and have their own, larger read limit.
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("passcloud")) {
        let text = read_backup(path).map_err(|e| e.to_string())?;
        return import_text(app, text, None);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    app.import_bytes(&name, read_bytes(path)?)
}

pub(crate) fn import_text(app: &mut App, text: String, credentials: Option<Credentials>) -> Result<(), String> {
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

/// Writes the export under way.
fn export(app: &mut App, path: &Path) -> Result<(), String> {
    let bytes = app.export_file()?;
    write_private(path, &bytes).map_err(|e| e.to_string())?;
    let accounts = app.session.as_ref().map_or(0, |session| session.items().len());
    app.say(match app.export {
        None | Some(Export::Backup) => format!("Wrote {accounts} accounts to {}.", path.display()),
        Some(Export::Profile) => format!("Wrote your profile to {}.", path.display()),
        Some(Export::Schema(_)) => format!("Wrote the definition to {}.", path.display()),
        _ => format!("Wrote {}.", path.display()),
    });
    app.exported();
    Ok(())
}
