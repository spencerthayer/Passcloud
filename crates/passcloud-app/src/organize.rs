//! Folders, the archive, the trash, and saved views: the sheet that sets one up and the columns of a table.

use passcloud_core::{Display, Id, Item, ItemKind, Session, View};

use crate::{
    App,
    dialogs::{Confirm, Dialog},
    layout::LAYOUTS,
    present::{Ctx, concealed, field_view, has_value, readable, stored},
    sheet::{Body, Control, Failed, Kind, Next, Sheet},
};

/// Which records the list is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Archive,
    Trash,
    Folder(Id),
}

/// `Work/Servers`.
pub(crate) fn folder_label(session: &Session, folder: &Id) -> String {
    session.folder_path(folder).iter().map(|f| f.title.as_str()).collect::<Vec<_>>().join("/")
}

/// Every folder under its parent, with how deep it is.
pub(crate) fn folder_tree(session: &Session) -> Vec<(usize, &Item)> {
    let mut all: Vec<(Vec<String>, usize, &Item)> = session
        .folders()
        .into_iter()
        .map(|folder| {
            let path = session.folder_path(&folder.id);
            let names = path.iter().map(|f| format!("{}\u{0}{}", f.title.to_lowercase(), f.id)).collect();
            (names, path.len().saturating_sub(1), folder)
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all.into_iter().map(|(_, depth, folder)| (depth, folder)).collect()
}

pub(crate) struct FolderDraft {
    item: Option<Id>,
    name: String,
    parent: Option<Id>,
    /// A record to put in the new folder.
    then: Option<Id>,
}

impl FolderDraft {
    pub(crate) fn new(parent: Option<Id>) -> Self {
        Self { item: None, name: String::new(), parent, then: None }
    }

    pub(crate) fn edit(folder: &Item) -> Self {
        let parent = folder.folder.clone();
        Self { item: Some(folder.id.clone()), name: folder.title.clone(), parent, then: None }
    }

    pub(crate) fn then_move(mut self, record: Id) -> Self {
        self.then = Some(record);
        self
    }

    pub(crate) fn heading(&self) -> String {
        if self.item.is_some() { "Folder".into() } else { "New folder".into() }
    }

    pub(crate) fn controls(&self, app: &App) -> Vec<Control> {
        let mut name = Control::new("name", Kind::Text, "Name").value(&*self.name);
        if self.item.is_none() {
            name.hint = "e.g. Work/Projects".into();
            name.help = "Use / to create subfolders relative to Inside.".into();
        }
        let parent = app.session.as_ref().and_then(|s| self.parent.as_ref().map(|p| folder_label(s, p)));
        let mut inside = Control::new("parent", Kind::Open, "Inside").value(parent.unwrap_or_default());
        inside.hint = "no folder".into();
        inside.remove = self.parent.is_some();
        vec![name, inside, Control::new("save", Kind::Button, "Save")]
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match key {
            "name" => self.name = value.into(),
            "parent" => self.parent = value.parse().ok(),
            _ => {}
        }
    }

    pub(crate) fn remove(&mut self, key: &str) {
        if key == "parent" {
            self.parent = None;
        }
    }

    pub(crate) fn press(&mut self, _: &mut App, key: &str) -> Next {
        if key == "parent" {
            let purpose = crate::pick::Purpose::SheetFolder { key: key.into() };
            return Next::over(Dialog::Pick(crate::pick::Pick::new(purpose)));
        }
        Next::Stay
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the folder a name.".into());
        }
        let session = app.session.as_ref().ok_or("Locked.")?;
        if let (Some(own), Some(parent)) = (&self.item, &self.parent)
            && session.folder_path(parent).iter().any(|f| f.id == *own)
        {
            return Err("A folder can't be inside itself.".into());
        }
        let failure = |app: &App| Failed::from(app.status().map(|s| s.text.clone()).unwrap_or_default());
        let id = if let Some(own) = &self.item {
            let mut folder = session.entry(own).ok_or("That folder is gone.")?.clone();
            if name.contains('/') && name != folder.title {
                return Err("Use Inside to move an existing folder, and enter just its name.".into());
            }
            folder.title = name.into();
            folder.folder.clone_from(&self.parent);
            if !app.store(folder) {
                return Err(failure(app));
            }
            own.clone()
        } else {
            let parts = name.split('/').map(str::trim);
            if parts.clone().any(|part| matches!(part, "" | "." | "..")) {
                return Err("A folder path cannot contain empty, . or .. segments.".into());
            }
            let mut parent = self.parent.clone();
            for part in parts {
                // Persist each path component as a folder linked to its parent. Renaming a parent
                // then changes every descendant path without rewriting records or their links.
                let existing = app.session.as_ref().and_then(|s| {
                    s.folders().into_iter().find(|f| f.folder == parent && f.title == part).map(|f| f.id.clone())
                });
                parent = if let Some(id) = existing {
                    Some(id)
                } else {
                    let mut folder = Item::of_kind(ItemKind::Folder, part);
                    folder.folder = parent;
                    let id = folder.id.clone();
                    if !app.store(folder) {
                        return Err(failure(app));
                    }
                    Some(id)
                };
            }
            parent.expect("a nonempty folder path has a leaf")
        };
        match &self.then {
            Some(record) => app.move_to(record, Some(id)),
            None if self.item.is_none() => {
                app.go_to(Scope::Folder(id));
                app.say("Made the folder.");
            }
            None => app.say("Saved the folder."),
        }
        Ok(())
    }
}

/// What a table can show besides fields: an ID, and its heading.
const COLUMNS: [(&str, &str); 7] = [
    ("title", "Title"),
    ("type", "Type"),
    ("login", "Login"),
    ("folder", "Folder"),
    ("tags", "Tags"),
    ("favorite", "Favorite"),
    ("updated", "Updated"),
];

const SORTS: [&str; 4] = ["title", "updated", "created", "type"];
const GROUPS: [&str; 4] = ["tag", "folder", "type", "none"];

pub(crate) struct ViewDraft {
    item: Option<Id>,
    name: String,
    view: View,
}

impl ViewDraft {
    pub(crate) fn new(query: String) -> Self {
        let columns = ["title", "type", "updated"].map(str::to_owned).into();
        let view = View { query, layout: "list".into(), columns, sort: "title".into(), group: "tag".into() };
        Self { item: None, name: String::new(), view }
    }

    pub(crate) fn edit(item: &Item, query: String) -> Option<Self> {
        let mut view = item.view.clone()?;
        view.query = query;
        Some(Self { item: Some(item.id.clone()), name: item.title.clone(), view })
    }

    pub(crate) fn heading(&self) -> String {
        if self.item.is_some() { "View".into() } else { "Save view".into() }
    }

    pub(crate) fn controls(&self, app: &App) -> Vec<Control> {
        let view = &self.view;
        let mut query = Control::new("query", Kind::Text, "Search").value(&*view.query);
        query.hint = "everything".into();
        query.help = "Words and filters: type:server, tag:work, folder:name, is:favorite, has:password.".into();
        let pick = |key: &str, kind: Kind, label: &str, value: &str, options: Vec<String>| {
            let mut c = Control::new(key, kind, label).value(value);
            c.options = options;
            c
        };
        let owned = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut name = Control::new("name", Kind::Text, "Name").value(&*self.name);
        name.hint = "Servers".into();
        let layout = view.layout.as_str();
        let layouts = LAYOUTS.iter().map(|(id, _)| (*id).to_owned()).collect();
        let mut all = vec![name, query, pick("layout", Kind::Radio, "Layout", layout, layouts)];
        if let Some((_, about)) = LAYOUTS.iter().find(|(id, about)| *id == layout && !about.is_empty()) {
            all.push(Control::new("note/layout", Kind::Note, *about));
        }
        if layout == "table" {
            all.push(Control::new("columns", Kind::Heading, "Columns"));
            let fields = app.columns_for(&view.query);
            let known = COLUMNS.iter().map(|(id, label)| ((*id).to_owned(), (*label).to_owned()));
            for (id, label) in known.chain(fields) {
                let mut c = Control::new(format!("column/{id}"), Kind::Check, label);
                c.on = Some(view.columns.contains(&id));
                c.depth = 1;
                all.push(c);
            }
        }
        // A calendar, a timeline and a graph have an order of their own.
        if !matches!(layout, "calendar" | "timeline" | "graph") {
            let (reverse, sort) = view.sort.strip_prefix('-').map_or((false, view.sort.as_str()), |s| (true, s));
            let sorts = app.sorts(&view.query);
            let shown = sorts.iter().find(|(id, _)| id == sort).map_or("title", |(_, label)| label.as_str());
            let labels = sorts.iter().map(|(_, label)| label.clone()).collect();
            all.push(pick("sort", Kind::Select, "Sort by", shown, labels));
            let mut c =
                Control::new("reverse", Kind::Toggle, "Back to front").value(if reverse { "yes" } else { "no" });
            c.on = Some(reverse);
            all.push(c);
        }
        match layout {
            "kanban" => {
                let fields = app.choice_fields(&view.query);
                let chosen = view.group.strip_prefix("field/");
                let shown = fields.iter().find(|f| Some(f.id.as_str()) == chosen).map_or("", |f| &f.label);
                if fields.is_empty() {
                    let none = "None of these records has a choice field to make columns of.";
                    all.push(Control::new("note/lanes", Kind::Note, none));
                } else {
                    let labels = fields.iter().map(|f| f.label.clone()).collect();
                    all.push(pick("lanes", Kind::Select, "Columns by", shown, labels));
                }
            }
            "list" | "table" | "gallery" => {
                let mut options = owned(&GROUPS);
                let fields = app.choice_fields(&view.query);
                let chosen = view.group.strip_prefix("field/");
                let shown = fields
                    .iter()
                    .find(|f| Some(f.id.as_str()) == chosen)
                    .map_or(view.group.as_str(), |f| &f.label)
                    .to_owned();
                options.extend(fields.iter().map(|f| f.label.clone()));
                all.push(pick("group", Kind::Radio, "Group by", &shown, options));
            }
            _ => {}
        }
        all.push(Control::new("save", Kind::Button, "Save view"));
        all
    }

    pub(crate) fn set(&mut self, app: &App, key: &str, value: &str) {
        match key {
            "name" => self.name = value.into(),
            "query" => self.view.query = value.into(),
            "layout" => {
                self.view.layout = value.into();
                let fielded = self.view.group.starts_with("field/");
                if value == "kanban" && !fielded {
                    let first = app.choice_fields(&self.view.query).into_iter().next();
                    if let Some(field) = first {
                        self.view.group = format!("field/{}", field.id);
                    }
                }
            }
            "sort" | "reverse" => {
                let (mut reverse, mut sort) = match self.view.sort.strip_prefix('-') {
                    Some(sort) => (true, sort.to_owned()),
                    None => (false, self.view.sort.clone()),
                };
                if key == "reverse" {
                    reverse = value == "true";
                } else if let Some((id, _)) = app.sorts(&self.view.query).into_iter().find(|(_, l)| l == value) {
                    sort = id;
                }
                self.view.sort = if reverse { format!("-{sort}") } else { sort };
            }
            "group" | "lanes" => {
                let field = app.choice_fields(&self.view.query).into_iter().find(|f| f.label == value);
                match field {
                    Some(field) => self.view.group = format!("field/{}", field.id),
                    None => self.view.group = value.into(),
                }
            }
            _ => {
                let on = self.controls(app).iter().any(|c| c.key == key && c.on == Some(true));
                if on.to_string() != value {
                    self.check(key);
                }
            }
        }
    }

    pub(crate) fn check(&mut self, key: &str) {
        let Some(column) = key.strip_prefix("column/") else { return };
        match self.view.columns.iter().position(|c| c == column) {
            Some(at) => {
                self.view.columns.remove(at);
            }
            None => self.view.columns.push(column.into()),
        }
    }

    pub(crate) fn press(&mut self, _: &mut App, _: &str) -> Next {
        Next::Stay
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the view a name.".into());
        }
        if self.view.layout == "table" && self.view.columns.is_empty() {
            return Err("Choose at least one column.".into());
        }
        let mut view = self.view.clone();
        if view.layout == "kanban" {
            let fields = app.choice_fields(&view.query);
            let chosen = view.group.strip_prefix("field/");
            if !fields.iter().any(|f| Some(f.id.as_str()) == chosen) {
                let first = fields.first().ok_or("None of these records has a choice field to make columns of.")?;
                view.group = format!("field/{}", first.id);
            }
        }
        let session = app.session.as_ref().ok_or("Locked.")?;
        let mut item = match &self.item {
            Some(id) => session.entry(id).ok_or("That view is gone.")?.clone(),
            None => Item::of_kind(ItemKind::View, ""),
        };
        item.title = name.into();
        item.view = Some(view);
        let id = item.id.clone();
        if !app.store(item) {
            return Err(app.status().map(|s| s.text.clone()).unwrap_or_default().into());
        }
        app.open_view(&id);
        app.say("Saved the view.");
        Ok(())
    }
}

impl App {
    pub(crate) fn open_sheet(&mut self, body: Body) {
        let sheet = Sheet::new(self, body);
        self.dialog = Some(Dialog::Sheet(sheet));
    }

    /// The view on screen.
    pub fn current_view(&self) -> Option<(&Item, &View)> {
        let item = self.session.as_ref()?.entry(self.view.as_ref()?)?;
        Some((item, item.view.as_ref()?))
    }

    /// Shows the records of a folder, the archive, the trash, or everything.
    pub fn go_to(&mut self, scope: Scope) {
        self.scope = scope;
        self.view = None;
        self.prompt.clear();
        self.focus = if self.in_palette() { crate::Focus::Prompt } else { crate::Focus::List };
        self.search_changed();
        let first = self.rows().into_iter().next().map(|row| row.choice);
        self.select(first);
    }

    pub(crate) fn open_view(&mut self, id: &Id) {
        let Some(view) = self.session.as_ref().and_then(|s| s.entry(id)?.view.clone()) else { return };
        self.go_to(Scope::All);
        self.view = Some(id.clone());
        self.prompt = crate::Input::new(&view.query);
        self.search_changed();
        let first = self.rows().into_iter().next().map(|row| row.choice);
        self.select(first);
    }

    pub(crate) fn active_folder(&self) -> Option<Id> {
        match &self.scope {
            Scope::Folder(id) => Some(id.clone()),
            _ => None,
        }
    }

    pub(crate) fn move_to(&mut self, record: &Id, folder: Option<Id>) {
        let Some(mut item) = self.session.as_ref().and_then(|s| s.get(record)).cloned() else { return };
        let name = match (&self.session, &folder) {
            (Some(session), Some(folder)) => format!("to {}", folder_label(session, folder)),
            _ => "out of its folder".into(),
        };
        item.folder = folder;
        let said = format!("Moved {} {name}.", item.title);
        if self.store(item) {
            self.say(said);
            self.keep_selection();
        }
    }

    pub(crate) fn move_records(&mut self, ids: &std::collections::BTreeSet<Id>, folder: Option<Id>) {
        let mut moved = 0;
        for id in ids {
            let Some(mut item) = self.session.as_ref().and_then(|s| s.get(id)).cloned() else { continue };
            if item.folder == folder {
                continue;
            }
            item.folder.clone_from(&folder);
            if !self.store(item) {
                let problem = self.status().map_or("", |s| s.text.as_str());
                self.complain(format!("Moved {moved} records before stopping. {problem}"));
                self.keep_selection();
                return;
            }
            moved += 1;
        }
        self.keep_selection();
        self.say(format!("Moved {moved} records."));
    }

    pub(crate) fn edit_folder(&mut self) {
        let Scope::Folder(id) = &self.scope else { return };
        if let Some(folder) = self.session.as_ref().and_then(|s| s.entry(id)) {
            let draft = FolderDraft::edit(folder);
            self.open_sheet(Body::Folder(draft));
        }
    }

    pub(crate) fn ask_delete_folder(&mut self) {
        let Scope::Folder(id) = &self.scope else { return };
        if let Some(session) = &self.session
            && let Some(folder) = session.entry(id)
        {
            let destination =
                folder.folder.as_ref().map_or_else(|| "the vault root".into(), |id| folder_label(session, id));
            self.dialog = Some(Dialog::Confirm(Confirm::delete_folder(folder, &destination)));
        }
    }

    /// Removes a folder. What is in it moves to where the folder was.
    pub(crate) fn delete_folder(&mut self, id: &Id) {
        let Some(session) = &self.session else { return };
        let Some(folder) = session.entry(id) else { return };
        let (parent, name) = (folder.folder.clone(), folder.title.clone());
        let inside: Vec<Item> = session
            .items()
            .into_iter()
            .chain(session.trashed())
            .chain(session.folders())
            .filter(|item| item.folder.as_ref() == Some(id))
            .cloned()
            .collect();
        for mut item in inside {
            item.folder.clone_from(&parent);
            if !self.store(item) {
                return;
            }
        }
        if self.remove_entry(id) {
            self.go_to(parent.map_or(Scope::All, Scope::Folder));
            self.say(format!("Deleted the folder {name}."));
        }
    }

    /// Deletes a folder, view or collection for good.
    pub(crate) fn remove_entry(&mut self, id: &Id) -> bool {
        let now = self.now_ms();
        let Some(session) = &mut self.session else { return false };
        match self.dir.remove(session, id, now) {
            Ok(()) => {
                if self.view.as_ref() == Some(id) {
                    self.view = None;
                    self.prompt.clear();
                    self.search_changed();
                }
                true
            }
            Err(e) => {
                self.complain(e.to_string());
                false
            }
        }
    }

    /// The fields a table of these search results could show: those that are never concealed.
    pub(crate) fn columns_for(&self, query: &str) -> Vec<(String, String)> {
        let Some(session) = &self.session else { return Vec::new() };
        let schemas = self.schemas();
        let mut seen: Vec<&str> = Vec::new();
        let mut all: Vec<(String, String)> = Vec::new();
        for hit in session.search(query, &self.context(&self.vault), &self.usage) {
            let Some(item) = session.get(&hit.item) else { continue };
            if seen.contains(&item.schema.as_str()) {
                continue;
            }
            seen.push(&item.schema);
            for def in schemas.get(item.schema.as_str()).map(|s| s.fields.as_slice()).unwrap_or_default() {
                let open = !def.hidden && !crate::present::concealed(def) && !def.is_secret();
                if open && !all.iter().any(|(id, _)| *id == def.id) && !COLUMNS.iter().any(|(id, _)| *id == def.id) {
                    all.push((def.id.clone(), def.label.clone()));
                }
            }
        }
        all
    }

    /// What a view of these search results can be sorted by: how it is kept, and its name.
    pub(crate) fn sorts(&self, query: &str) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = SORTS.iter().map(|s| ((*s).to_owned(), (*s).to_owned())).collect();
        all.extend(self.columns_for(query).into_iter().map(|(id, label)| (format!("field/{id}"), label)));
        all
    }

    /// The columns of the table on screen: ID and heading. Empty for a list.
    pub fn columns(&self) -> Vec<(String, String)> {
        let Some((_, view)) = self.current_view().filter(|(_, view)| view.layout == "table") else {
            return Vec::new();
        };
        let fields = self.columns_for(&view.query);
        view.columns
            .iter()
            .filter_map(|column| {
                let known = COLUMNS.iter().find(|(id, _)| id == column);
                known
                    .map(|(id, label)| ((*id).to_owned(), (*label).to_owned()))
                    .or_else(|| fields.iter().find(|(id, _)| id == column).cloned())
            })
            .collect()
    }

    /// What a record shows in a column. Nothing concealed gets here.
    pub fn cell(&self, id: &Id, column: &str) -> String {
        let Some(session) = &self.session else { return String::new() };
        let Some(item) = session.get(id) else { return String::new() };
        match column {
            "title" => item.title.clone(),
            "type" => session.schema(&item.schema).map(|s| s.name.clone()).unwrap_or_default(),
            "login" => item.login().to_owned(),
            "folder" => item.folder.as_ref().map(|f| folder_label(session, f)).unwrap_or_default(),
            "tags" => item.tags.join(", "),
            "favorite" => if item.favorite { "★" } else { "" }.into(),
            "updated" => date_of(item.updated.ms),
            field => {
                let defs = session.defs(item);
                let def = defs.iter().find(|d| d.id == field);
                let Some(def) = def.filter(|d| !d.is_secret() && has_value(item, d)) else { return String::new() };
                // What is drawn on the record reads as its value in a line.
                use Display as D;
                if matches!(def.display(), D::QrCode | D::Barcode | D::Sparkline | D::Chart | D::Diff | D::Strength)
                    && !concealed(def)
                    && let Some(value) = stored(item, field)
                {
                    return readable(value);
                }
                let ctx = Ctx { session, item, today: self.today(), now_ms: self.now_ms(), this_year: self.this_year };
                field_view(&ctx, def, false, false).lines.join(" ")
            }
        }
    }
}

/// `2027-03-01`, where this device is.
pub(crate) fn date_of(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms as i64)
        .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}
