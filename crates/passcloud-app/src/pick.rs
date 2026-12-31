//! A searchable list to pick from: templates, field types, folders, records, views and collections.

use std::collections::BTreeSet;

use passcloud_core::{
    AppIcon, ColorMode, ColorTheme, FieldVisibility, Finding, FindingKind, Id, RecordAction, Report, builtin, builtins,
    field_types,
};

use crate::{
    Action, App, Choice, Focus,
    builder::{FieldDraft, SchemaDraft},
    dialogs::{
        AUTO_LOCK_LABEL, COLOR_MODE_LABEL, COLOR_MODES, COLOR_THEME_LABEL, COLOR_THEMES, Confirm, Dialog,
        auto_lock_choices, auto_lock_label,
    },
    did::{ContextTarget, Did, FieldOp},
    input::Input,
    key::Key,
    keymap,
    layout::TAG_COLORS,
    organize::{FolderDraft, Scope, folder_tree},
    present::Linked,
    records::FIELD_VISIBILITIES,
    sharing::Job,
    sheet::{Body, Control, Sheet},
    show::{Look, kind_of},
    sync::Direction,
    transfer::Export,
    vaults::VaultDraft,
};

pub(crate) enum Purpose {
    NewRecord,
    CloneTemplate,
    /// What the open record leads to.
    Links,
    /// A new field of the sheet underneath.
    FieldType,
    /// Another type for the field form underneath.
    SheetType {
        key: String,
    },
    Choice {
        key: String,
        title: String,
        options: Vec<String>,
    },
    SheetFolder {
        key: String,
    },
    Link {
        key: String,
        many: bool,
        schemas: Vec<String>,
        chosen: Vec<Id>,
        own: Id,
    },
    Targets {
        key: String,
        chosen: Vec<String>,
    },
    MoveTo(Id),
    ManageFolders(BTreeSet<Id>),
    FolderActions(Id, BTreeSet<Id>),
    BulkRecords(BTreeSet<Id>),
    BulkDestination(BTreeSet<Id>),
    Browse,
    Views,
    Collections,
    Collection(String),
    /// What can be done with the open record.
    Actions,
    RecordContext,
    FieldContext {
        id: String,
        label: String,
    },
    PasswordContext,
    VisibilityFields,
    Visibility(String),
    /// What enter does with the open record.
    Default,
    /// The fields of the open record, to copy one.
    Fields,
    Vaults,
    /// What can be written out.
    Export,
    /// The security dashboard.
    Health(Box<Report>),
    /// The shortcuts, to change one.
    Shortcuts,
    /// A value looked at closely: the field, or the password block without one.
    Look(Look, Option<String>),
    /// An earlier version against the record now.
    Compare(usize),
    TagColors,
    TagColor(String),
    /// Another record for a share, besides these.
    ShareRecord(Vec<Id>),
    AutoLock,
    Clipboard,
    ColorTheme,
    GoghCatalog,
    Header,
    AppIcon,
    ColorMode,
    Sync {
        note: String,
        /// The vault is a folder, so what a sync service delivers can be merged.
        folder: bool,
        git: bool,
        repository: bool,
        can_clone: bool,
    },
}

pub struct Pick {
    pub filter: Input,
    pub pick: usize,
    pub(crate) purpose: Purpose,
    pub(crate) context: bool,
}

pub struct PickLine {
    pub label: String,
    pub side: String,
    /// The heading it is under, empty for none.
    pub group: String,
    /// For lists where several can be chosen.
    pub on: Option<bool>,
    /// More about the line, shown while it is the picked one.
    pub note: String,
    /// What `ctrl+d` does to the line, for a button on it.
    pub tool: Option<&'static str>,
    /// The command that does the same, so that its key is shown beside it.
    pub shortcut: Option<Action>,
    /// `add` or `del`, for a line of a comparison.
    pub tone: &'static str,
    /// A tag color to show beside it.
    pub color: Option<&'static str>,
    does: Does,
}

impl PickLine {
    pub(crate) fn theme(&self) -> Option<ColorTheme> {
        match &self.does {
            Does::ColorTheme(theme) => Some(theme.clone()),
            _ => None,
        }
    }

    pub(crate) fn icon(&self) -> Option<AppIcon> {
        match self.does {
            Does::AppIcon(icon) => Some(icon),
            _ => None,
        }
    }

    pub(crate) fn context_folder(&self) -> Option<&Id> {
        match &self.does {
            Does::FolderActions(id) | Does::Scope(Scope::Folder(id)) => Some(id),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Does {
    Schema(String),
    PasteOnePassword,
    ManageFolders(BTreeSet<Id>),
    FolderActions(Id),
    ToggleFolder(Id),
    BulkRecords,
    BulkToggle(Id),
    BulkDestination,
    Value(String),
    Folder(Option<Id>),
    Record(Id),
    /// Goes to a record.
    Open(Id),
    /// Saves a copy of a file of a field.
    SaveFile(String, String),
    /// Follows the address of a field.
    Follow(String),
    Field(String, FieldOp),
    Scope(Scope),
    Search(&'static str),
    Act(Action),
    View(Id),
    Collection(String),
    CopyTemplate(String),
    OfCollection(OfCollection),
    Perform(RecordAction),
    /// Sets the default action, of the record or of every one of its collection.
    SetDefault(Option<RecordAction>, bool),
    CopyField(String),
    VisibilityFields,
    Visibility(String),
    SetVisibility(String, FieldVisibility),
    Vault(String),
    NewVault,
    Export(Export),
    Finding(Finding, bool),
    Shortcut(Action),
    QuickAccess,
    AutoLock(Option<u32>),
    Clipboard(u64),
    ColorTheme(ColorTheme),
    GoghCatalog,
    NewTheme,
    Header(passcloud_core::HeaderStyle),
    AppIcon(AppIcon),
    ColorMode(ColorMode),
    ResetShortcuts,
    Job(Direction),
    Settle,
    Connect,
    CreateGithub,
    SignInGithub,
    Clone,
    /// A line that only says something.
    Nothing,
}

#[derive(Clone, Copy)]
enum OfCollection {
    New,
    Edit,
    Copy,
    Export,
    Delete,
}

fn action_lines(app: &App, actions: &[(Action, &str)]) -> Vec<PickLine> {
    actions
        .iter()
        .filter(|(action, _)| app.can(*action))
        .map(|&(action, label)| line(label, "", "", Does::Act(action)))
        .collect()
}

fn line(label: impl Into<String>, side: impl Into<String>, group: impl Into<String>, does: Does) -> PickLine {
    let (label, side, group) = (label.into(), side.into(), group.into());
    PickLine {
        label,
        side,
        group,
        on: None,
        note: String::new(),
        tool: None,
        shortcut: None,
        tone: "",
        color: None,
        does,
    }
}

/// The records of the dashboard: each kind of finding, worst first, then what was dismissed.
fn findings(app: &App, report: &Report) -> Vec<PickLine> {
    let Some(session) = &app.session else { return Vec::new() };
    let title = |finding: &Finding| session.get(&finding.record).map_or_else(String::new, |item| item.title.clone());
    let mut all = vec![line("Policy settings…", "", "", Does::Act(Action::Policy))];
    // The findings come worst first, so that is the order the kinds are first seen in.
    let mut kinds: Vec<FindingKind> = Vec::new();
    for finding in &report.findings {
        if !kinds.contains(&finding.kind) {
            kinds.push(finding.kind);
        }
    }
    for kind in kinds {
        let of: Vec<&Finding> = report.findings.iter().filter(|f| f.kind == kind).collect();
        let group = format!("{} ({})", kind.label(), of.len());
        for finding in of {
            let severity = match finding.severity {
                passcloud_core::Severity::Critical => "critical",
                passcloud_core::Severity::High => "high",
                passcloud_core::Severity::Medium => "medium",
                passcloud_core::Severity::Low => "low",
            };
            let mut row = line(title(finding), severity, &*group, Does::Finding(finding.clone(), false));
            row.note.clone_from(&finding.message);
            row.tool = Some("dismiss");
            all.push(row);
        }
    }
    let group = format!("Dismissed ({})", report.excepted.len());
    for finding in &report.excepted {
        let does = Does::Finding(finding.clone(), true);
        let mut row = line(title(finding), finding.kind.label(), &*group, does);
        row.note.clone_from(&finding.message);
        row.tool = Some("restore");
        all.push(row);
    }
    all
}

impl Dialog {
    /// The options of a control, to choose one.
    pub(crate) fn choice(control: &Control) -> Self {
        let mut pick = Pick::new(Purpose::Choice {
            key: control.key.clone(),
            title: control.label.clone(),
            options: control.options.clone(),
        });
        pick.pick = control.options.iter().position(|o| *o == control.value).unwrap_or(0);
        Self::Pick(pick)
    }
}

impl Pick {
    pub(crate) fn new(purpose: Purpose) -> Self {
        Self { filter: Input::default(), pick: 0, purpose, context: false }
    }

    pub fn title(&self, app: &App) -> String {
        match &self.purpose {
            Purpose::NewRecord => "New record".into(),
            Purpose::Links => "Open or save".into(),
            Purpose::CloneTemplate => "Copy a template".into(),
            Purpose::FieldType | Purpose::SheetType { .. } => "Field type".into(),
            Purpose::Choice { title, .. } => title.clone(),
            Purpose::SheetFolder { .. } => "Folder".into(),
            Purpose::Link { many, .. } => if *many { "Records" } else { "Record" }.into(),
            Purpose::Targets { .. } => "Records of".into(),
            Purpose::MoveTo(_) => "Move to folder".into(),
            Purpose::Browse => "Folders".into(),
            Purpose::ManageFolders(_) => "Manage folders".into(),
            Purpose::FolderActions(id, _) => app
                .session
                .as_ref()
                .map_or_else(|| "Folder".into(), |session| crate::organize::folder_label(session, id)),
            Purpose::BulkRecords(ids) => format!("Move records ({} selected)", ids.len()),
            Purpose::BulkDestination(ids) => format!("Move {} records to", ids.len()),
            Purpose::Views => "Saved views".into(),
            Purpose::Collections => "Collections".into(),
            Purpose::Collection(id) => app
                .session
                .as_ref()
                .and_then(|s| s.schema(id))
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "Collection".into()),
            Purpose::Actions => "Actions".into(),
            Purpose::RecordContext => app.title(),
            Purpose::FieldContext { label, .. } => label.clone(),
            Purpose::PasswordContext => "Password".into(),
            Purpose::VisibilityFields => "Field visibility".into(),
            Purpose::Visibility(id) => {
                app.field(id).map_or_else(|| "Field visibility".into(), |def| format!("Visibility · {}", def.label))
            }
            Purpose::Default => "What enter does".into(),
            Purpose::Fields if app.in_palette() => format!("{} · Copy a field", app.title()),
            Purpose::Fields => "Copy a field".into(),
            Purpose::Vaults => "Vaults".into(),
            Purpose::Export => "Export".into(),
            Purpose::Health(report) => format!("Security score {} of 100", report.score),
            Purpose::Shortcuts => "Keyboard shortcuts".into(),
            Purpose::AutoLock => AUTO_LOCK_LABEL.into(),
            Purpose::Clipboard => crate::dialogs::CLIPBOARD_LABEL.into(),
            Purpose::ColorTheme => COLOR_THEME_LABEL.into(),
            Purpose::GoghCatalog => "Gogh themes".into(),
            Purpose::Header => crate::dialogs::HEADER_LABEL.into(),
            Purpose::AppIcon => crate::dialogs::ICON_LABEL.into(),
            Purpose::ColorMode => COLOR_MODE_LABEL.into(),
            Purpose::Sync { .. } => "Sync".into(),
            Purpose::Look(look, _) => look.title().into(),
            Purpose::Compare(at) => format!("Changes since {}", app.version_day(*at)),
            Purpose::TagColors => "Tag colors".into(),
            Purpose::TagColor(tag) => format!("Color of #{tag}"),
            Purpose::ShareRecord(_) => "Share another record".into(),
        }
    }

    /// What is said above the list: about the picked line, or else about the whole.
    pub fn note(&self, app: &App) -> String {
        let report = match &self.purpose {
            Purpose::Health(report) => report,
            Purpose::Sync { note, .. } => return note.clone(),
            Purpose::Shortcuts => return "Pick one to change its keys.".into(),
            Purpose::Visibility(_) => {
                return "Always show displays the value when this unlocked record is open. Restricted fields still ask for the master password.".into();
            }
            Purpose::AutoLock if app.system_lock_available => {
                return "The timer uses Mac activity. Never turns off just this timer. System events only turns off \
                        the timer and turns on device locking. Set either separately in Settings."
                    .into();
            }
            Purpose::AutoLock if app.session.as_ref().is_some_and(passcloud_core::Session::locks_on_system_event) => {
                return "This client cannot watch device events. With no idle timer, it uses 15 minutes instead."
                    .into();
            }
            Purpose::AutoLock => {
                return "Never keeps this vault unlocked while idle. Use Lock before stepping away.".into();
            }
            Purpose::ColorTheme => return "Preview with ↑/↓ or hover. Enter saves. d removes a Gogh or custom theme. Pre-installed themes stay.".into(),
            Purpose::GoghCatalog => return "Every Gogh theme. Search by name, or paste a https://gogh.website/ URL. Enter installs and saves.".into(),
            Purpose::Header => return "Logo is the big mark. One line keeps the header short.".into(),
            Purpose::AppIcon => return "An installed web app and the Finder keep the first icon.".into(),
            Purpose::ColorMode => return "System uses this client's default. Light and Dark override it.".into(),
            Purpose::Look(look, field) => {
                let name = app.looked_at(*look, field.as_deref()).map(|(name, _)| name).unwrap_or_default();
                return match look {
                    Look::Large => format!("{name}, each character with its place."),
                    _ => format!("{name}. Anyone who sees the code can read it."),
                };
            }
            Purpose::Compare(_) => {
                return "− as it was, + as it is now. Hidden values stay hidden unless the versions are shown.".into();
            }
            _ => return String::new(),
        };
        let picked = self.lines(app).into_iter().nth(self.pick).map(|line| line.note);
        picked.filter(|note| !note.is_empty()).unwrap_or_else(|| {
            let found = report.findings.len();
            let records = report.records;
            format!("{records} records checked, {found} findings.")
        })
    }

    /// Whether several can be chosen, so that choosing leaves it open.
    pub fn many(&self) -> bool {
        matches!(&self.purpose, Purpose::Link { many: true, .. } | Purpose::Targets { .. })
    }

    fn all(&self, app: &App) -> Vec<PickLine> {
        let Some(session) = &app.session else { return Vec::new() };
        let paths = !self.filter.text().trim().is_empty();
        match &self.purpose {
            Purpose::Links => links(app),
            Purpose::NewRecord => {
                let mut all: Vec<PickLine> =
                    builtin("login").iter().map(|s| line(&s.name, "", "Common", Does::Schema(s.id.clone()))).collect();
                all.push(line("Import 1Password JSON…", "paste one item", "Common", Does::PasteOnePassword));
                for schema in session.custom_schemas() {
                    let group = if schema.group.is_empty() { "Your collections" } else { &schema.group };
                    all.push(line(&schema.name, "yours", group, Does::Schema(schema.id.clone())));
                }
                all.extend(
                    builtins()
                        .iter()
                        .filter(|s| s.id != "login")
                        .map(|s| line(&s.name, "", &s.group, Does::Schema(s.id.clone()))),
                );
                all
            }
            Purpose::CloneTemplate => {
                builtins().iter().map(|s| line(&s.name, "", &s.group, Does::CopyTemplate(s.id.clone()))).collect()
            }
            Purpose::FieldType | Purpose::SheetType { .. } => {
                field_types().iter().map(|t| line(t.label, "", t.group, Does::Value(t.id.into()))).collect()
            }
            Purpose::Choice { options, .. } => options
                .iter()
                .map(|o| line(if o.is_empty() { "none" } else { o }, "", "", Does::Value(o.clone())))
                .collect(),
            Purpose::SheetFolder { .. } => folders(session, paths),
            Purpose::Link { schemas, chosen, own, many, .. } => session
                .items()
                .into_iter()
                .filter(|item| item.id != *own && (schemas.is_empty() || schemas.contains(&item.schema)))
                .map(|item| {
                    let kind = session.schema(&item.schema).map(|s| s.name.clone()).unwrap_or_default();
                    let mut row = line(&item.title, kind, "", Does::Record(item.id.clone()));
                    row.on = many.then(|| chosen.contains(&item.id));
                    row
                })
                .collect(),
            Purpose::Targets { chosen, .. } => session
                .schemas()
                .into_iter()
                .map(|s| {
                    let mut row = line(&s.name, "", &s.group, Does::Value(s.id.clone()));
                    row.on = Some(chosen.contains(&s.id));
                    row
                })
                .collect(),
            Purpose::MoveTo(_) => {
                let mut all = folders(session, paths);
                all.push(line("New folder…", "", "", Does::Act(Action::NewFolder)));
                all
            }
            Purpose::ManageFolders(closed) => {
                let mut all = vec![
                    line("New folder…", "", "", Does::Act(Action::NewFolder)),
                    line("Move multiple records…", "", "", Does::BulkRecords),
                ];
                let tree = folder_tree(session);
                let records = session.items();
                for (index, (depth, folder)) in tree.iter().enumerate() {
                    if self.filter.text().trim().is_empty()
                        && session
                            .folder_path(&folder.id)
                            .iter()
                            .any(|part| part.id != folder.id && closed.contains(&part.id))
                    {
                        continue;
                    }
                    let label = crate::organize::folder_label(session, &folder.id);
                    let count = records.iter().filter(|item| item.folder.as_ref() == Some(&folder.id)).count();
                    let group = "Folders";
                    all.push(line(label, format!("{count} records"), group, Does::FolderActions(folder.id.clone())));
                    if tree.get(index + 1).is_some_and(|(next, _)| next > depth) {
                        let verb = if closed.contains(&folder.id) { "Expand" } else { "Collapse" };
                        let path = crate::organize::folder_label(session, &folder.id);
                        all.push(line(format!("{verb} {path}"), "", group, Does::ToggleFolder(folder.id.clone())));
                    }
                }
                all
            }
            Purpose::FolderActions(id, closed) => {
                let mut all = vec![
                    line("Open folder", "", "", Does::Scope(Scope::Folder(id.clone()))),
                    line("Rename or move folder…", "", "", Does::Act(Action::EditFolder)),
                    line("New subfolder…", "", "", Does::Act(Action::NewFolder)),
                    line("Delete folder…", "", "", Does::Act(Action::DeleteFolder)),
                ];
                if !self.context {
                    all.push(line("Back to folder manager", "", "", Does::ManageFolders(closed.clone())));
                }
                all
            }
            Purpose::BulkRecords(ids) => {
                let mut all = Vec::new();
                if !ids.is_empty() {
                    all.push(line("Choose destination…", format!("{} selected", ids.len()), "", Does::BulkDestination));
                }
                for item in session.items() {
                    let path = item.folder.as_ref().map(|id| crate::organize::folder_label(session, id));
                    let mut row =
                        line(&item.title, path.unwrap_or_default(), "Records", Does::BulkToggle(item.id.clone()));
                    row.on = Some(ids.contains(&item.id));
                    all.push(row);
                }
                all
            }
            Purpose::BulkDestination(_) => folders(session, paths),
            Purpose::Browse if app.in_palette() => {
                let mut all = vec![line("All records", "", "", Does::Scope(Scope::All))];
                all.extend(folder_tree(session).into_iter().map(|(_, folder)| {
                    let path = crate::organize::folder_label(session, &folder.id);
                    line(path, "", "Folders", Does::Scope(Scope::Folder(folder.id.clone())))
                }));
                all
            }
            Purpose::Browse => {
                let records = session.items();
                let archived = records.iter().filter(|i| i.archived).count();
                let favorites = records.iter().filter(|i| i.favorite && !i.archived).count();
                let trashed = session.trashed().len();
                let mut all = vec![
                    line("All records", (records.len() - archived).to_string(), "", Does::Scope(Scope::All)),
                    line("Favorites", favorites.to_string(), "", Does::Search("is:favorite")),
                    line("Archive", archived.to_string(), "", Does::Scope(Scope::Archive)),
                    line("Trash", trashed.to_string(), "", Does::Scope(Scope::Trash)),
                ];
                for (depth, folder) in folder_tree(session) {
                    let count = records.iter().filter(|i| i.folder.as_ref() == Some(&folder.id)).count();
                    let label = folder_pick_label(session, depth, folder, paths);
                    all.push(line(label, count.to_string(), "Folders", Does::Scope(Scope::Folder(folder.id.clone()))));
                }
                all.push(line("New folder…", "", "Folders", Does::Act(Action::NewFolder)));
                all.push(line("Manage folders…", "", "", Does::ManageFolders(BTreeSet::new())));
                // A smart folder is a saved view: a filter that keeps itself up to date.
                for view in session.views() {
                    let layout = view.view.as_ref().map_or("list", |v| &v.layout);
                    all.push(line(&view.title, layout, "Smart folders", Does::View(view.id.clone())));
                }
                all.push(line("New smart folder…", "", "Smart folders", Does::Act(Action::SaveView)));
                all
            }
            Purpose::Views => {
                let mut all = vec![line("Save this search as a view…", "", "", Does::Act(Action::SaveView))];
                all.extend(session.views().into_iter().map(|item| {
                    let layout = item.view.as_ref().map_or("list", |v| &v.layout);
                    line(&item.title, layout, "Views", Does::View(item.id.clone()))
                }));
                all
            }
            Purpose::Collections => {
                let mut all = vec![
                    line("New collection…", "", "", Does::Value("new".into())),
                    line("Copy a built-in template…", "", "", Does::Value("copy".into())),
                    line("Import a definition…", "", "", Does::Act(Action::ImportSchema)),
                ];
                for schema in session.custom_schemas() {
                    let count = session.items().iter().filter(|i| i.schema == schema.id).count();
                    let does = Does::Collection(schema.id.clone());
                    all.push(line(&schema.name, count.to_string(), "Your collections", does));
                }
                all
            }
            Purpose::Collection(_) => vec![
                line("New record", "", "", Does::OfCollection(OfCollection::New)),
                line("Edit", "", "", Does::OfCollection(OfCollection::Edit)),
                line("Make a copy", "", "", Does::OfCollection(OfCollection::Copy)),
                line("Export definition", "", "", Does::OfCollection(OfCollection::Export)),
                line("Delete collection", "", "", Does::OfCollection(OfCollection::Delete)),
            ],
            Purpose::RecordContext => {
                let archived = app.item().is_some_and(|item| item.archived);
                action_lines(
                    app,
                    &[
                        (Action::OpenRecord, "Open record"),
                        (Action::Edit, "Edit record…"),
                        (Action::CopyPassword, "Copy password"),
                        (Action::CopyUsername, "Copy username"),
                        (Action::CopyCode, "Copy one-time code"),
                        (Action::OpenSite, "Open website"),
                        (Action::Save, "Save recipe"),
                        (Action::Move, "Move to folder…"),
                        (Action::Archive, if archived { "Unarchive" } else { "Archive" }),
                        (Action::Delete, "Move to trash…"),
                        (Action::Untrash, "Restore from trash"),
                        (Action::Purge, "Delete forever…"),
                        (Action::Actions, "More actions…"),
                    ],
                )
            }
            Purpose::PasswordContext => {
                let mut all = action_lines(
                    app,
                    &[
                        (Action::CopyPassword, "Copy password"),
                        (Action::Reveal, if app.password_is_visible() { "Hide password" } else { "Show password" }),
                        (Action::Magnify, "Show in large type"),
                    ],
                );
                if app.visibility_fields().iter().any(|def| def.id == "password") {
                    all.push(line("Field visibility…", "", "", Does::Visibility("password".into())));
                }
                all
            }
            Purpose::FieldContext { id, .. } => {
                let Some(field) = app.fields().into_iter().find(|field| field.id == *id) else { return Vec::new() };
                let mut all = Vec::new();
                let option = |label, op| line(label, "", "", Does::Field(id.clone(), op));
                if field.copy {
                    all.push(option("Copy field", FieldOp::Copy));
                }
                if let Some(shown) = field.reveal {
                    all.push(option(if shown { "Hide field" } else { "Show field" }, FieldOp::Reveal));
                }
                if field.href.is_some() {
                    all.push(option("Open link", FieldOp::Follow));
                }
                all.extend(field.links.into_iter().filter_map(|link| {
                    let id = link.id.parse().ok()?;
                    Some(line(format!("Open {}", link.title), "", "", Does::Open(id)))
                }));
                all.extend(field.files.into_iter().filter(|file| !file.missing).map(|file| {
                    line(format!("Save a copy of {}", file.about), "", "", Does::SaveFile(id.clone(), file.id))
                }));
                if app.visibility_fields().iter().any(|def| def.id == *id) {
                    all.push(line("Field visibility…", "", "", Does::Visibility(id.clone())));
                }
                all
            }
            Purpose::VisibilityFields => app
                .visibility_fields()
                .into_iter()
                .map(|def| line(def.label, "", "", Does::Visibility(def.id)))
                .collect(),
            Purpose::Visibility(id) => {
                let current = app.visibility_override(id);
                FIELD_VISIBILITIES
                    .into_iter()
                    .map(|(label, mode)| {
                        line(
                            label,
                            if current == mode { "current" } else { "" },
                            "",
                            Does::SetVisibility(id.clone(), mode),
                        )
                    })
                    .collect()
            }
            Purpose::Actions => {
                let mut all: Vec<PickLine> = app
                    .record_actions()
                    .into_iter()
                    .enumerate()
                    .map(|(at, choice)| {
                        let shortcut = if at == 0 { Some(Action::Default) } else { App::action_shortcut(&choice) };
                        let mut row = line(app.action_label(&choice), "", "", Does::Perform(choice));
                        row.shortcut = shortcut;
                        row
                    })
                    .collect();
                all.push(line("Choose what enter does…", "", "", Does::Act(Action::SelectDefault)));
                if !app.in_palette() && !app.visibility_fields().is_empty() {
                    all.push(line("Field visibility…", "", "", Does::VisibilityFields));
                }
                all
            }
            Purpose::Default => {
                let Some(item) = app.item() else { return Vec::new() };
                let schema = session.schema(&item.schema);
                let actions = app.record_actions();
                let choices = |group: &str, set: Option<RecordAction>, collection: bool| {
                    let mut all = vec![line("The usual", "", group, Does::SetDefault(None, collection))];
                    all[0].on = Some(set.is_none());
                    for choice in &actions {
                        let does = Does::SetDefault(Some(choice.clone()), collection);
                        let mut row = line(app.action_label(choice), "", group, does);
                        row.on = Some(set.as_ref() == Some(choice));
                        all.push(row);
                    }
                    all
                };
                let mut all = choices("This record", item.default_action_override(), false);
                // Only a collection of the user's own can be changed.
                if session.schema_item(&item.schema).is_some()
                    && let Some(schema) = schema
                {
                    let group = format!("Every {}", schema.name);
                    all.extend(choices(&group, schema.default_action_override(), true));
                }
                all
            }
            Purpose::Fields => {
                let mut all = Vec::new();
                if app.has_password_block() && app.field("password").is_some_and(|def| !def.hidden && def.copyable()) {
                    all.push(line("Password", "", "", Does::CopyField("password".into())));
                }
                if app.recipe().is_some_and(|r| !r.config.login.is_empty())
                    && app.field("username").is_some_and(|def| !def.hidden && def.copyable())
                {
                    all.push(line("Login", "", "", Does::CopyField("username".into())));
                }
                all.extend(
                    app.fields()
                        .into_iter()
                        .filter(|field| field.copy)
                        .map(|field| line(field.label, field.section, "", Does::CopyField(field.id))),
                );
                all
            }
            Purpose::Vaults => {
                let mut all: Vec<PickLine> = app
                    .vault_names()
                    .into_iter()
                    .map(|name| {
                        let side = if name == app.vault_name() {
                            "current"
                        } else if app.is_unlocked(name) {
                            "unlocked"
                        } else {
                            "locked"
                        };
                        line(name, side, "", Does::Vault(name.to_owned()))
                    })
                    .collect();
                all.push(line("New vault…", "", "", Does::NewVault));
                all.push(line("Lock all vaults", "", "", Does::Act(Action::Lock)));
                all
            }
            Purpose::Export => {
                let other = "For other programs, not encrypted";
                let mut all = vec![
                    line("Encrypted backup", ".passcloud", "", Does::Export(Export::Backup)),
                    line("Recovery profile", ".json", "", Does::Export(Export::Profile)),
                    line("Emergency kit", ".txt", "", Does::Export(Export::Kit)),
                    line("Everything as JSON", ".json", other, Does::Export(Export::Json)),
                    line("Passwords as CSV", ".csv", other, Does::Export(Export::Csv)),
                    line("KeePass database", ".kdbx", other, Does::Export(Export::Kdbx(Default::default()))),
                    line("SSH config", "text", other, Does::Export(Export::SshConfig)),
                    line("One-time password addresses", "otpauth", other, Does::Export(Export::OtpUris)),
                ];
                if let Some(item) = app.item().filter(|item| item.schema == "environment-configuration") {
                    let does = Does::Export(Export::Env(item.id.clone()));
                    all.push(line(format!("{} as .env", item.title), ".env", other, does));
                }
                for schema in session.custom_schemas() {
                    let does = Does::Export(Export::Schema(schema.id.clone()));
                    all.push(line(&schema.name, "definition", "Collection definitions, without records", does));
                }
                all
            }
            Purpose::Health(report) => findings(app, report),
            Purpose::Shortcuts => {
                let mut all = Vec::new();
                if app.palette_available {
                    let keys = keymap::pretty(&app.shortcut);
                    all.push(line("Quick access from any app", keys, "", Does::QuickAccess));
                }
                all.extend(keymap::BINDINGS.iter().map(|&(action, label, _)| {
                    let keys = app.keymap.keys(action).map(keymap::written).unwrap_or_default();
                    line(label, keys, "In Passcloud", Does::Shortcut(action))
                }));
                all.push(line("Put all shortcuts back", "", "In Passcloud", Does::ResetShortcuts));
                all
            }
            Purpose::Look(look, field) => {
                let Ok((_, value)) = app.looked_at(*look, field.as_deref()) else { return Vec::new() };
                match app.code_of(*look, &value) {
                    Some(code) => code.lines().into_iter().map(|l| line(l, "", "", Does::Nothing)).collect(),
                    None => value
                        .chars()
                        .enumerate()
                        .map(|(at, c)| line(format!("{:>3}   {c}", at + 1), kind_of(c), "", Does::Nothing))
                        .collect(),
                }
            }
            Purpose::Compare(at) => {
                let mut all: Vec<PickLine> = app
                    .differences(*at)
                    .into_iter()
                    .map(|difference| {
                        let mut row = line(difference.text, "", difference.field, Does::Nothing);
                        row.tone = difference.tone;
                        row
                    })
                    .collect();
                if all.is_empty() {
                    all.push(line("Only its folder, tags or other filing changed.", "", "", Does::Nothing));
                }
                all
            }
            Purpose::TagColors => {
                let colors = app.tag_colors();
                let tags: BTreeSet<&String> = session.items().into_iter().flat_map(|item| &item.tags).collect();
                tags.into_iter()
                    .map(|tag| {
                        let color = colors.get(tag).copied();
                        let mut row = line(format!("#{tag}"), color.unwrap_or_default(), "", Does::Value(tag.clone()));
                        row.color = color;
                        row
                    })
                    .collect()
            }
            Purpose::TagColor(tag) => {
                let now = app.tag_colors().get(tag).copied();
                std::iter::once("")
                    .chain(TAG_COLORS)
                    .map(|color| {
                        let label = if color.is_empty() { "none" } else { color };
                        let mut row = line(label, "", "", Does::Value(color.into()));
                        row.on = Some(now.unwrap_or_default() == color);
                        row.color = (!color.is_empty()).then_some(color);
                        row
                    })
                    .collect()
            }
            Purpose::ShareRecord(taken) => session
                .items()
                .into_iter()
                .filter(|item| !taken.contains(&item.id))
                .map(|item| {
                    let kind = session.schema(&item.schema).map(|s| s.name.clone()).unwrap_or_default();
                    line(&item.title, kind, "", Does::Record(item.id.clone()))
                })
                .collect(),
            Purpose::Clipboard => crate::dialogs::CLIPBOARD_TIMES
                .into_iter()
                .map(|seconds| line(crate::dialogs::clipboard_label(seconds), "", "", Does::Clipboard(seconds)))
                .collect(),
            Purpose::AutoLock => auto_lock_choices(app)
                .map(|minutes| line(auto_lock_label(minutes), "", "", Does::AutoLock(minutes)))
                .collect(),
            Purpose::ColorTheme => {
                let settings = session.settings();
                let current = settings.theme;
                let mut themes: Vec<_> = COLOR_THEMES
                    .into_iter()
                    .map(|(theme, label)| {
                        line(label, if theme == current { "current" } else { "" }, "", Does::ColorTheme(theme))
                    })
                    .collect();
                for (id, palette) in &settings.custom_themes {
                    let theme = ColorTheme::Custom { custom: id.clone() };
                    themes.push(line(
                        &palette.name,
                        if theme == current { "current" } else { "" },
                        "Custom",
                        Does::ColorTheme(theme),
                    ));
                }
                let input = self.filter.text().trim();
                let typed = input.to_ascii_lowercase();
                let url = url::Url::parse(input).ok();
                for (slug, palette) in ColorTheme::gogh_catalog() {
                    let installed = settings.installed_themes.contains(slug);
                    let name = palette.name.to_lowercase();
                    let matches = url.as_ref().map_or_else(
                        || typed.split_whitespace().all(|word| name.contains(word) || slug.contains(word)),
                        |url| {
                            url.scheme() == "https"
                                && url.host_str() == Some("gogh.website")
                                && url.username().is_empty()
                                && url.password().is_none()
                                && url.port().is_none()
                                && url.path().strip_prefix('/').is_some_and(|path| path.trim_end_matches('/') == slug)
                        },
                    );
                    if (typed.is_empty() && installed) || (!typed.is_empty() && matches) {
                        let theme = ColorTheme::Gogh { gogh: slug.clone() };
                        themes.push(line(
                            &palette.name,
                            if theme == current { "current" } else { "" },
                            "Gogh",
                            Does::ColorTheme(theme),
                        ));
                    }
                }
                if typed.is_empty() {
                    themes.push(line("Browse Gogh themes", "all", "", Does::GoghCatalog));
                    themes.push(line("New theme", "custom colors", "", Does::NewTheme));
                }
                themes
            }
            Purpose::GoghCatalog => {
                let current = session.appearance().theme;
                let input = self.filter.text().trim();
                let typed = input.to_ascii_lowercase();
                let url = url::Url::parse(input).ok();
                ColorTheme::gogh_catalog()
                    .iter()
                    .filter(|(slug, palette)| {
                        url.as_ref().map_or_else(
                            || {
                                typed.is_empty()
                                    || typed
                                        .split_whitespace()
                                        .all(|word| palette.name.to_lowercase().contains(word) || slug.contains(word))
                            },
                            |url| {
                                url.scheme() == "https"
                                    && url.host_str() == Some("gogh.website")
                                    && url.username().is_empty()
                                    && url.password().is_none()
                                    && url.port().is_none()
                                    && url
                                        .path()
                                        .strip_prefix('/')
                                        .is_some_and(|path| path.trim_end_matches('/') == slug.as_str())
                            },
                        )
                    })
                    .map(|(slug, palette)| {
                        let theme = ColorTheme::Gogh { gogh: slug.clone() };
                        line(
                            &palette.name,
                            if theme == current { "current" } else { "" },
                            "Gogh",
                            Does::ColorTheme(theme),
                        )
                    })
                    .collect()
            }
            Purpose::Header => {
                let current = session.appearance().header;
                [(passcloud_core::HeaderStyle::Logo, "Logo"), (passcloud_core::HeaderStyle::Compact, "One line")]
                    .into_iter()
                    .map(|(header, label)| {
                        line(label, if header == current { "current" } else { "" }, "", Does::Header(header))
                    })
                    .collect()
            }
            Purpose::AppIcon => {
                let current = session.appearance().icon;
                AppIcon::ALL
                    .into_iter()
                    .map(|(icon, label)| {
                        line(label, if icon == current { "current" } else { "" }, "", Does::AppIcon(icon))
                    })
                    .collect()
            }
            Purpose::ColorMode => {
                let current = session.appearance().mode;
                COLOR_MODES
                    .into_iter()
                    .map(|(mode, label)| {
                        line(label, if mode == current { "current" } else { "" }, "", Does::ColorMode(mode))
                    })
                    .collect()
            }
            &Purpose::Sync { folder, git, repository, can_clone, .. } => {
                let mut all = Vec::new();
                if repository {
                    all.push(line("Sync now", "take in, then send", "", Does::Job(Direction::Both)));
                    all.push(line("Only take in changes", "pull", "", Does::Job(Direction::Pull)));
                    all.push(line("Only send changes", "push", "", Does::Job(Direction::Push)));
                }
                if folder {
                    all.push(line("Merge what a sync service left", "folder", "", Does::Settle));
                }
                if git {
                    let label = if repository { "Change the repository…" } else { "Connect a git repository…" };
                    all.push(line(label, "git", "", Does::Connect));
                    all.push(line("Sign in to GitHub…", "git", "", Does::SignInGithub));
                    if !repository {
                        all.push(line("Create a private GitHub repository…", "git", "", Does::CreateGithub));
                    }
                }
                if can_clone {
                    all.push(line("New vault from a git repository…", "git", "", Does::Clone));
                }
                // Where there is no folder, a backup is how records move.
                if !folder {
                    all.push(line("Export a backup", ".passcloud", "", Does::Act(Action::Export)));
                    all.push(line("Import a backup", ".passcloud", "", Does::Act(Action::Import)));
                }
                all
            }
        }
    }

    /// The lines that match the filter.
    pub fn lines(&self, app: &App) -> Vec<PickLine> {
        let filter = self.filter.text().trim().to_lowercase();
        let mut all = self.all(app);
        if !filter.is_empty() {
            all.retain(|l| {
                matches!(l.does, Does::BulkDestination | Does::ColorTheme(ColorTheme::Gogh { .. }))
                    || l.label.to_lowercase().contains(&filter)
                    || l.group.to_lowercase().contains(&filter)
                    || matches!(self.purpose, Purpose::Fields) && l.side.to_lowercase().contains(&filter)
            });
            // Names that start with what was typed come first.
            all.sort_by_key(|l| !l.label.trim_start().to_lowercase().starts_with(&filter));
        }
        all
    }

    pub fn keys(&self, app: &App) -> Vec<(&'static str, &'static str)> {
        let health = matches!(self.purpose, Purpose::Health(_));
        let enter = if self.many() {
            "select"
        } else if matches!(self.purpose, Purpose::Fields) {
            "copy"
        } else if health || matches!(self.purpose, Purpose::Browse) {
            "open"
        } else {
            "pick"
        };
        let esc = if self.many() {
            "done"
        } else if app.in_palette() {
            "back"
        } else {
            "close"
        };
        let mut all = vec![("↑/↓", "choose"), ("enter", enter)];
        // A closer look and a comparison are only read.
        if matches!(self.purpose, Purpose::Look(..) | Purpose::Compare(_)) {
            all.pop();
        }
        if health && let Some(tool) = self.lines(app).get(self.pick).and_then(|line| line.tool) {
            all.push(("ctrl+d", tool));
        }
        if matches!(self.purpose, Purpose::ColorTheme) {
            all.push(("d", "remove"));
        }
        all.push(("esc", esc));
        all
    }

    fn remove_theme(mut self, app: &mut App) {
        let theme = self.lines(app).get(self.pick).and_then(PickLine::theme);
        let now = app.now_ms();
        let Some(session) = &mut app.session else {
            app.dialog = Some(Dialog::Pick(self));
            return;
        };
        let saved = match theme {
            Some(ColorTheme::Gogh { gogh }) if session.settings().installed_themes.contains(&gogh) => {
                app.dir.save_settings(
                    session,
                    |settings| {
                        settings.installed_themes.remove(&gogh);
                        if settings.theme == (ColorTheme::Gogh { gogh: gogh.clone() }) {
                            settings.theme = ColorTheme::Passcloud;
                        }
                    },
                    now,
                )
            }
            Some(ColorTheme::Custom { custom }) => app.dir.save_settings(
                session,
                |settings| {
                    settings.custom_themes.remove(&custom);
                    if settings.theme == (ColorTheme::Custom { custom: custom.clone() }) {
                        settings.theme = ColorTheme::Passcloud;
                    }
                },
                now,
            ),
            _ => {
                app.complain("Pre-installed themes stay.".to_owned());
                app.dialog = Some(Dialog::Pick(self));
                return;
            }
        };
        if let Err(e) = saved {
            app.complain(e.to_string());
        }
        self.pick = self.pick.min(self.lines(app).len().saturating_sub(1));
        app.dialog = Some(Dialog::Pick(self));
    }

    pub(crate) fn key(mut self, app: &mut App, key: Key) {
        match key {
            Key::Esc => {
                app.dialog = app.below.pop();
                return;
            }
            Key::Enter => return self.choose(app),
            Key::Char('d') if matches!(self.purpose, Purpose::ColorTheme) && self.filter.text().is_empty() => {
                self.remove_theme(app);
                return;
            }
            Key::Ctrl('d') if matches!(self.purpose, Purpose::Health(_)) => {
                if let Some(Does::Finding(finding, dismissed)) =
                    self.lines(app).into_iter().nth(self.pick).map(|line| line.does)
                {
                    app.dismiss(&finding, !dismissed);
                    if let Some(report) = app.report() {
                        self.purpose = Purpose::Health(Box::new(report));
                        self.pick = self.pick.min(self.lines(app).len().saturating_sub(1));
                    }
                }
            }
            Key::Up | Key::BackTab | Key::Down | Key::Tab => {
                let count = self.lines(app).len().max(1);
                let by = if matches!(key, Key::Down | Key::Tab) { 1 } else { count - 1 };
                self.pick = (self.pick + by) % count;
            }
            _ => {
                if !self.context && self.filter.key(key) {
                    self.pick = 0;
                }
            }
        }
        app.dialog = Some(Dialog::Pick(self));
    }

    pub(crate) fn choose(mut self, app: &mut App) {
        let Some(chosen) = self.lines(app).into_iter().nth(self.pick) else {
            app.dialog = Some(Dialog::Pick(self));
            return;
        };
        match (&mut self.purpose, &chosen.does) {
            (Purpose::BulkRecords(ids), Does::BulkToggle(id))
            | (Purpose::ManageFolders(ids), Does::ToggleFolder(id)) => {
                if !ids.remove(id) {
                    ids.insert(id.clone());
                }
                if matches!(chosen.does, Does::ToggleFolder(_)) {
                    self.filter.clear();
                }
                self.pick =
                    self.lines(app)
                        .iter()
                        .position(|row| match (&row.does, &chosen.does) {
                            (Does::BulkToggle(a), Does::BulkToggle(b))
                            | (Does::ToggleFolder(a), Does::ToggleFolder(b)) => a == b,
                            _ => false,
                        })
                        .unwrap_or(0);
                app.dialog = Some(Dialog::Pick(self));
                return;
            }
            _ => {}
        }
        // Several at once: the list stays, and the sheet underneath follows.
        if self.many() {
            let (key, value) = match (&mut self.purpose, chosen.does) {
                (Purpose::Link { key, chosen, .. }, Does::Record(id)) => {
                    if let Some(at) = chosen.iter().position(|c| *c == id) {
                        chosen.remove(at);
                    } else {
                        chosen.push(id);
                    }
                    (key.clone(), chosen.iter().map(Id::to_string).collect::<Vec<_>>().join(","))
                }
                (Purpose::Targets { key, chosen }, Does::Value(id)) => {
                    if let Some(at) = chosen.iter().position(|c| *c == id) {
                        chosen.remove(at);
                    } else {
                        chosen.push(id);
                    }
                    (key.clone(), chosen.join(","))
                }
                _ => return,
            };
            apply(app, &key, &value);
            app.dialog = Some(Dialog::Pick(self));
            return;
        }
        app.dialog = app.below.pop();
        match (self.purpose, chosen.does) {
            (_, Does::ManageFolders(closed)) => {
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::ManageFolders(closed))));
            }
            (Purpose::ManageFolders(closed), Does::FolderActions(id)) => {
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::FolderActions(id, closed))));
            }
            (Purpose::FolderActions(..), Does::Scope(scope)) if self.context => {
                app.close_dialogs();
                app.go_to(scope);
            }
            (Purpose::FolderActions(id, closed), Does::Act(action)) => {
                if self.context {
                    app.close_dialogs();
                }
                app.go_to(Scope::Folder(id));
                app.act(action);
                if !self.context && app.dialog.is_some() {
                    app.below.push(Dialog::Pick(Pick::new(Purpose::ManageFolders(closed))));
                }
            }
            (_, Does::BulkRecords) => {
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::BulkRecords(BTreeSet::new()))));
            }
            (Purpose::BulkRecords(ids), Does::BulkDestination) => {
                app.below.push(Dialog::Pick(Pick::new(Purpose::BulkRecords(ids.clone()))));
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::BulkDestination(ids))));
            }
            (Purpose::BulkDestination(ids), Does::Folder(folder)) => {
                app.close_dialogs();
                app.move_records(&ids, folder);
            }
            (_, Does::Open(id)) => app.show_record(&id),
            (_, Does::SaveFile(field, file)) => app.save_file(&field, Some(&file)),
            (_, Does::Follow(field)) => app.follow(&field),
            (_, Does::Field(id, op)) => app.apply(Did::Field { id, op }),
            (Purpose::Choice { key, .. }, Does::Value(value)) | (Purpose::SheetType { key }, Does::Value(value)) => {
                sheet_picked(app, &key, &value);
            }
            (Purpose::SheetFolder { key }, Does::Folder(folder)) => {
                sheet_picked(app, &key, &folder.map(|f| f.to_string()).unwrap_or_default());
            }
            (Purpose::Link { key, .. }, Does::Record(id)) => sheet_picked(app, &key, id.as_str()),
            (Purpose::ShareRecord(_), Does::Record(id)) => {
                if let Some(Dialog::Sheet(mut sheet)) = app.dialog.take() {
                    if let (Body::Share(draft), Some(item)) =
                        (&mut sheet.body, app.session.as_ref().and_then(|s| s.get(&id)))
                    {
                        draft.add(item);
                        sheet.touched(app, "add");
                    }
                    app.dialog = Some(Dialog::Sheet(sheet));
                }
            }
            (Purpose::TagColors, Does::Value(tag)) => {
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::TagColor(tag))));
            }
            (Purpose::TagColor(tag), Does::Value(color)) => {
                app.set_tag_color(&tag, &color);
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::TagColors)));
            }
            (Purpose::FieldType, Does::Value(kind)) => new_field(app, &kind),
            (Purpose::MoveTo(record), Does::Folder(folder)) => app.move_to(&record, folder),
            (Purpose::MoveTo(record), Does::Act(_)) => {
                let draft = FolderDraft::new(None).then_move(record);
                app.open_sheet(Body::Folder(draft));
            }
            (_, Does::Schema(id)) => app.new_record(&id),
            (_, Does::PasteOnePassword) => {
                app.open_sheet(Body::Import(Box::new(crate::transfer::ImportDraft::pasted())))
            }
            (_, Does::CopyTemplate(id)) => {
                if let Some(schema) = builtin(&id) {
                    app.open_sheet(Body::Collection(Box::new(SchemaDraft::copy(schema))));
                }
            }
            (_, Does::Scope(scope)) => app.go_to(scope),
            (_, Does::Search(query)) => {
                app.go_to(Scope::All);
                app.prompt = Input::new(query);
                app.search_changed();
            }
            (Purpose::Health(report), Does::Act(Action::Policy)) => {
                // The dashboard stays underneath, to show what the new policy finds.
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::Health(report))));
                app.act(Action::Policy);
            }
            (_, Does::Act(action)) => app.act(action),
            (_, Does::Perform(choice)) => app.perform(&choice),
            (_, Does::SetDefault(choice, collection)) => app.set_default(choice.as_ref(), collection),
            (_, Does::CopyField(id)) => app.copy_listed(&id),
            (_, Does::VisibilityFields) => app.dialog = Some(Dialog::Pick(Pick::new(Purpose::VisibilityFields))),
            (_, Does::Visibility(id)) => {
                let mode = app.visibility_override(&id);
                let mut picker = Pick::new(Purpose::Visibility(id));
                picker.pick = FIELD_VISIBILITIES.iter().position(|(_, value)| *value == mode).unwrap_or_default();
                app.dialog = Some(Dialog::Pick(picker));
            }
            (_, Does::SetVisibility(id, mode)) => app.set_visibility(&id, mode),
            (_, Does::Vault(name)) => app.switch_vault(&name),
            (_, Does::NewVault) => app.open_sheet(Body::Vault(VaultDraft::default())),
            (_, Does::Export(what)) => app.begin_export(what),
            (_, Does::Finding(finding, _)) => app.open_finding(&finding.record, finding.field.as_deref()),
            (_, Does::Shortcut(action)) => {
                let keys = app.keymap.keys(action).map(keymap::written).unwrap_or_default();
                app.below.extend(app.dialog.take());
                app.below.push(Dialog::Pick(Pick::new(Purpose::Shortcuts)));
                app.dialog = Some(Dialog::shortcut(action, &keys));
            }
            (_, Does::QuickAccess) => {
                app.below.extend(app.dialog.take());
                app.below.push(Dialog::Pick(Pick::new(Purpose::Shortcuts)));
                app.dialog = Some(Dialog::quick_access(&app.shortcut));
            }
            (_, Does::ResetShortcuts) => match app.set_shortcut(None, "") {
                Ok(()) => app.say("The shortcuts are the usual ones again."),
                Err(problem) => app.complain(problem),
            },
            (_, Does::Clipboard(seconds)) => {
                let now = app.now_ms();
                if let Some(session) = app.session.as_mut()
                    && let Err(error) =
                        app.dir.save_settings(session, |settings| settings.clipboard_seconds = seconds, now)
                {
                    app.complain(error.to_string());
                }
            }
            (_, Does::AutoLock(minutes)) => {
                let now = app.now_ms();
                if let Some(session) = &mut app.session
                    && let Err(e) = app.dir.save_settings(
                        session,
                        |s| match minutes {
                            Some(minutes) => s.set_idle_lock(minutes),
                            None => {
                                s.set_idle_lock(0);
                                s.set_device_lock(true);
                            }
                        },
                        now,
                    )
                {
                    app.complain(e.to_string());
                }
            }
            (_, Does::GoghCatalog) => {
                app.below.extend(app.dialog.take());
                app.below.push(Dialog::Pick(Pick::new(Purpose::ColorTheme)));
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::GoghCatalog)));
            }
            (_, Does::NewTheme) => {
                app.below.extend(app.dialog.take());
                app.below.push(Dialog::Pick(Pick::new(Purpose::ColorTheme)));
                app.dialog = Some(Dialog::new_theme());
            }
            (_, Does::Header(header)) => {
                let now = app.now_ms();
                if let Some(session) = &mut app.session
                    && let Err(e) = app.dir.save_settings(session, |settings| settings.header = header, now)
                {
                    app.complain(e.to_string());
                }
            }
            (_, Does::AppIcon(icon)) => {
                let now = app.now_ms();
                if let Some(session) = &mut app.session
                    && let Err(e) = app.dir.save_settings(session, |settings| settings.app_icon = icon, now)
                {
                    app.complain(e.to_string());
                }
            }
            (_, choice @ (Does::ColorTheme(_) | Does::ColorMode(_))) => {
                let now = app.now_ms();
                if let Some(session) = &mut app.session
                    && let Err(e) = app.dir.save_settings(
                        session,
                        |settings| match choice {
                            Does::ColorTheme(theme) => {
                                if let ColorTheme::Gogh { gogh } = &theme {
                                    settings.installed_themes.insert(gogh.clone());
                                }
                                settings.theme = theme;
                            }
                            Does::ColorMode(mode) => settings.color_mode = mode,
                            _ => unreachable!(),
                        },
                        now,
                    )
                {
                    app.complain(e.to_string());
                }
            }
            (_, Does::Job(direction)) => app.queue(Job::Sync(direction)),
            (_, Does::Settle) => app.queue(Job::Settle),
            (_, Does::Connect) => app.dialog = Some(Dialog::connect()),
            (_, Does::CreateGithub) => app.dialog = Some(Dialog::create_github()),
            (_, Does::SignInGithub) => app.start_github_login(),
            (_, Does::Clone) => app.dialog = Some(Dialog::clone_vault()),
            (_, Does::View(id)) => app.open_view(&id),
            (Purpose::Collections, Does::Collection(id)) => {
                app.dialog = Some(Dialog::Pick(Pick::new(Purpose::Collection(id))));
            }
            (Purpose::Collections, Does::Value(what)) => match what.as_str() {
                "new" => app.open_sheet(Body::Collection(Box::new(SchemaDraft::new()))),
                _ => app.dialog = Some(Dialog::Pick(Pick::new(Purpose::CloneTemplate))),
            },
            (Purpose::Collection(id), Does::OfCollection(what)) => of_collection(app, &id, what),
            _ => {}
        }
    }
}

/// The records a record links to and that link to it, its files and its addresses. A concealed one is only
/// listed once it is on show.
fn links(app: &App) -> Vec<PickLine> {
    let (mut all, mut files, mut addresses) = (Vec::new(), Vec::new(), Vec::new());
    let open = |linked: &Linked, side: &str, group: &str| {
        let id = linked.id.parse().ok()?;
        Some(line(&linked.title, side, group, Does::Open(id)))
    };
    for field in app.fields() {
        all.extend(field.links.iter().filter_map(|linked| open(linked, &field.label, "Linked records")));
        files.extend(field.files.iter().filter(|file| !file.missing).map(|file| {
            let does = Does::SaveFile(field.id.clone(), file.id.clone());
            line(&file.about, &field.label, "Files, to save a copy", does)
        }));
        if let Some(href) = field.href {
            addresses.push(line(href, &field.label, "Addresses", Does::Follow(field.id)));
        }
    }
    all.extend(app.referrers().iter().filter_map(|linked| open(linked, &linked.side, "Referenced by")));
    all.append(&mut files);
    all.append(&mut addresses);
    all
}

impl App {
    pub(crate) fn open_context(&mut self, target: ContextTarget) {
        if self.session.is_none() {
            return;
        }
        let purpose = match target {
            ContextTarget::Folder { at } => {
                let Some(Dialog::Pick(picker)) = &self.dialog else { return };
                if !matches!(picker.purpose, Purpose::Browse | Purpose::ManageFolders(_)) {
                    return;
                }
                let Some(id) = picker.lines(self).get(at).and_then(PickLine::context_folder).cloned() else { return };
                Purpose::FolderActions(id, BTreeSet::new())
            }
            _ if self.dialog.is_some() => return,
            ContextTarget::ActiveFolder => {
                let Some(id) = self.active_folder() else { return };
                Purpose::FolderActions(id, BTreeSet::new())
            }
            ContextTarget::Row { id } => {
                let choice = if id == "new" { Some(Choice::New) } else { id.parse().ok().map(Choice::Saved) };
                if !self.rows().iter().any(|row| Some(&row.choice) == choice.as_ref()) {
                    return;
                }
                self.select(choice);
                self.focus = Focus::List;
                Purpose::RecordContext
            }
            ContextTarget::Password if self.password().is_some() => {
                self.line = None;
                Purpose::PasswordContext
            }
            ContextTarget::Password => return,
            ContextTarget::Field { id } => {
                let Some(field) = self.fields().into_iter().find(|field| field.id == id) else { return };
                Purpose::FieldContext { id, label: field.label }
            }
        };
        let picker = Pick { context: true, ..Pick::new(purpose) };
        if !picker.lines(self).is_empty() {
            self.below.extend(self.dialog.take());
            self.dialog = Some(Dialog::Pick(picker));
        }
    }

    /// Whether [`Action::Links`] would list anything.
    pub(crate) fn has_links(&self) -> bool {
        !self.referrers().is_empty()
            || self
                .fields()
                .iter()
                .any(|f| !f.links.is_empty() || f.href.is_some() || f.files.iter().any(|file| !file.missing))
    }
}

fn folder_pick_label(
    session: &passcloud_core::Session,
    depth: usize,
    folder: &passcloud_core::Item,
    paths: bool,
) -> String {
    if depth == 0 {
        folder.title.clone()
    } else if paths {
        crate::organize::folder_label(session, &folder.id)
    } else {
        // Nonbreaking spaces keep each indentation level in both HTML and terminal pickers.
        format!("{}↳ {}", "\u{a0}\u{a0}".repeat(depth), folder.title)
    }
}

fn folders(session: &passcloud_core::Session, paths: bool) -> Vec<PickLine> {
    let mut all = vec![line("No folder", "", "", Does::Folder(None))];
    all.extend(folder_tree(session).into_iter().map(|(depth, folder)| {
        let label = folder_pick_label(session, depth, folder, paths);
        line(label, "", "Folders", Does::Folder(Some(folder.id.clone())))
    }));
    all
}

/// Gives the sheet on top what was picked for one of its controls.
fn sheet_picked(app: &mut App, key: &str, value: &str) {
    match app.dialog.take() {
        Some(Dialog::Sheet(mut sheet)) => {
            sheet.picked(app, key, value);
            app.dialog = Some(Dialog::Sheet(sheet));
        }
        other => app.dialog = other,
    }
}

/// As [`sheet_picked`], with a list still open over the sheet.
fn apply(app: &mut App, key: &str, value: &str) {
    match app.below.pop() {
        Some(Dialog::Sheet(mut sheet)) => {
            sheet.picked(app, key, value);
            app.below.push(Dialog::Sheet(sheet));
        }
        Some(other) => app.below.push(other),
        None => {}
    }
}

/// Opens the form for a new field of the sheet on top.
fn new_field(app: &mut App, kind: &str) {
    let draft = match &app.dialog {
        Some(Dialog::Sheet(sheet)) => match &sheet.body {
            Body::Record(record) => FieldDraft::new(app, kind, record.taken(), None),
            Body::Collection(schema) => schema.new_field(app, kind),
            Body::Field(field) => FieldDraft::new(app, kind, field.taken_parts(), None).part(),
            _ => return,
        },
        _ => return,
    };
    let sheet = Sheet::new(app, Body::Field(Box::new(draft)));
    if let Some(under) = app.dialog.replace(Dialog::Sheet(sheet)) {
        app.below.push(under);
    }
}

fn of_collection(app: &mut App, id: &str, what: OfCollection) {
    let Some(session) = &app.session else { return };
    let item = session.schema_item(id).cloned();
    match what {
        OfCollection::New => app.new_record(id),
        OfCollection::Edit => {
            if let Some(draft) = item.as_ref().and_then(SchemaDraft::of) {
                app.open_sheet(Body::Collection(Box::new(draft)));
            }
        }
        OfCollection::Copy => {
            if let Some(schema) = session.schema(id) {
                let draft = SchemaDraft::copy(schema);
                app.open_sheet(Body::Collection(Box::new(draft)));
            }
        }
        OfCollection::Export => app.begin_export(Export::Schema(id.to_owned())),
        OfCollection::Delete => {
            let used = session.items().iter().chain(&session.trashed()).filter(|i| i.schema == id).count();
            let Some(item) = item else { return };
            if used > 0 {
                let records = if used == 1 { "record is".to_owned() } else { "records are".to_owned() };
                app.complain(format!("{used} {records} still in {}. Delete them first.", item.title));
            } else {
                app.dialog = Some(Dialog::Confirm(Confirm::remove_entry(&item, "collection")));
            }
        }
    }
}
