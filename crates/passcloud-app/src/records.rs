//! What can be done with the open record: reading its fields, copying and revealing them, filing it away
//! and bringing back an earlier version.

use passcloud_core::{
    Action as Verb, Attachment, Display, Factor, FieldDef, FieldValue, FieldVisibility, Id, Item, RecoverySecret,
    SecurityMode, Sensitivity, holds, site_name,
};
use serde::Deserialize;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{
    App, CLEAR_SECONDS, Choice, Focus,
    dialogs::{Confirm, Dialog},
    fieldshare::SharePlan,
    organize::{Scope, date_of},
    present::{Ctx, FieldView, Linked, copy_value, field_view, has_value, otp, safe_href, stored},
    record::RecordDraft,
    shape::{self, Shape},
    sheet::Body,
    show::Look,
    transfer::Export,
};

const FIELD_VISIBILITY: &str = "fieldVisibility";

pub(crate) const FIELD_VISIBILITIES: [(&str, FieldVisibility); 3] = [
    ("Use default", FieldVisibility::Default),
    ("Hide until shown", FieldVisibility::Hidden),
    ("Always show", FieldVisibility::AlwaysShow),
];

fn visibility_override(item: &Item, field: &str) -> FieldVisibility {
    item.extra
        .get(FIELD_VISIBILITY)
        .and_then(|m| m.get(field))
        .and_then(|v| FieldVisibility::deserialize(v).ok())
        .unwrap_or_default()
}

fn result_visibility(item: &Item, field: &FieldDef) -> FieldVisibility {
    match visibility_override(item, &field.id) {
        FieldVisibility::Default => field.visibility,
        mode => mode,
    }
}

/// What waits for the master password to be typed again.
pub(crate) enum Pending {
    Copy(String),
    Reveal(String),
    /// Reveals a control of the sheet on screen.
    Sheet(String),
    Export(Export),
    /// Filling the page with something restricted.
    Fill,
    /// Looking closely at a restricted field.
    Look(Look, Option<String>),
    /// Sharing something restricted.
    Share(Box<SharePlan>),
}

pub(crate) struct Reauth {
    pub master: Zeroizing<String>,
    pub secret: Option<RecoverySecret>,
    pub then: Pending,
}

impl App {
    /// Days since 1970, where this device is.
    pub fn today(&self) -> i64 {
        passcloud_core::day(&date_of(self.now_ms())).unwrap_or_default()
    }

    /// The fields of a record that its collection defines, in the order they are listed, with their heading.
    pub(crate) fn listed(&self, item: &Item) -> Vec<(String, FieldDef)> {
        let Some(session) = &self.session else { return Vec::new() };
        let schema = session.schema(&item.schema);
        let mut all: Vec<(String, FieldDef)> = Vec::new();
        let defs = session.defs(item);
        let in_schema = |id: &str| schema.and_then(|s| s.field(id));
        let sections = schema.map(|s| s.sections.as_slice()).unwrap_or_default();
        let unsectioned = |def: &FieldDef| !sections.iter().any(|s| s.id == def.section);
        all.extend(
            defs.iter().filter(|d| in_schema(&d.id).is_some() && unsectioned(d)).map(|d| (String::new(), d.clone())),
        );
        for section in sections {
            all.extend(
                defs.iter()
                    .filter(|d| in_schema(&d.id).is_some() && d.section == section.id)
                    .map(|d| (section.label.clone(), d.clone())),
            );
        }
        for def in defs.iter().filter(|d| in_schema(&d.id).is_none()) {
            let custom = item.custom.iter().any(|c| c.id == def.id);
            all.push((if custom { "Custom fields" } else { "Other" }.into(), def.clone()));
        }
        all
    }

    /// Whether a field has a place of its own on screen: the password block and the recipe.
    fn has_own_place(&self, item: &Item, def: &FieldDef) -> bool {
        item.schema == "login" && (def.id == "password" || def.id == "username" && self.recipe().is_some())
    }

    /// The fields of the open record that hold something, or that something is wrong with.
    pub fn fields(&self) -> Vec<FieldView> {
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return Vec::new() };
        let today = self.today();
        let ctx = Ctx { session, item, today, now_ms: self.now_ms(), this_year: self.this_year };
        let problems = session.problems(item, today);
        let lookup = |name: &str| stored(item, name).cloned();
        // With no password block, showing the record shows all of it.
        let all_shown = self.shown && !self.has_password_block();
        self.listed(item)
            .into_iter()
            .filter(|(_, def)| !def.hidden && !self.has_own_place(item, def))
            .filter(|(_, def)| def.visible_when.as_ref().is_none_or(|c| holds(c, &lookup)))
            .filter_map(|(section, def)| {
                let problem =
                    problems.iter().find(|p| p.field == def.id || p.field.starts_with(&format!("{}[", def.id)));
                if !has_value(item, &def) && problem.is_none() {
                    return None;
                }
                let visibility = result_visibility(item, &def);
                let revealed = self.result_revealed(&def, visibility, all_shown);
                let mut view = field_view(&ctx, &def, revealed, visibility != FieldVisibility::Default);
                if matches!(shape::shape(&def), Shape::Files { .. }) {
                    let files = stored(item, &def.id).map(Attachment::all_in).unwrap_or_default();
                    view.copy = false;
                    if !files.is_empty() && def.highest() < Sensitivity::OperationOnly && view.reveal != Some(false) {
                        view.files = files.iter().map(|file| self.file_view(file)).collect();
                        view.lines = view.files.iter().map(|file| file.about.clone()).collect();
                        (view.href, view.swatch, view.block, view.tone) = (None, None, false, "");
                    }
                }
                view.section = section;
                view.problem = problem
                    .map(|p| p.message.strip_prefix(&format!("{}: ", def.label)).unwrap_or(&p.message).to_owned());
                view.live = self.focus == Focus::Recipe && self.line.as_ref() == Some(&def.id);
                Some(view)
            })
            .collect()
    }

    /// The records that point at the open one, with the field that does.
    pub fn referrers(&self) -> Vec<Linked> {
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return Vec::new() };
        session
            .referrers(&item.id)
            .into_iter()
            .map(|other| {
                let fields: Vec<String> = session
                    .defs(other)
                    .into_iter()
                    .filter(|def| {
                        matches!(other.value(&def.id), Some(FieldValue::Reference { to }) if to.iter().any(|l| l.item == item.id))
                    })
                    .map(|def| def.label)
                    .collect();
                Linked { id: other.id.to_string(), title: other.title.clone(), side: fields.join(", ") }
            })
            .collect()
    }

    /// The field of the open record and its definition.
    pub(crate) fn field(&self, id: &str) -> Option<FieldDef> {
        let (session, item) = (self.session.as_ref()?, self.item()?);
        session.defs(item).into_iter().find(|d| d.id == id)
    }

    fn result_revealed(&self, def: &FieldDef, mode: FieldVisibility, show_all: bool) -> bool {
        let level = def.highest();
        if level == Sensitivity::OperationOnly || level == Sensitivity::Restricted && !self.is_verified() {
            return false;
        }
        self.revealed.get(&def.id).copied().unwrap_or_else(|| {
            (show_all && level < Sensitivity::Restricted) || mode == FieldVisibility::AlwaysShow && !self.in_palette()
        })
    }

    pub(crate) fn password_is_visible(&self) -> bool {
        if self.password_flash_until > self.now_ms() && !self.in_palette() {
            return true;
        }
        let Some((session, item)) = self.session.as_ref().zip(self.item()) else { return self.shown };
        let def = session
            .schema(&item.schema)
            .and_then(|schema| schema.field("password"))
            .or_else(|| item.custom.iter().find(|def| def.id == "password"));
        def.is_some_and(|def| !def.hidden && self.result_revealed(def, result_visibility(item, def), self.shown))
    }

    /// The per-record setting; Default falls back to the definition (and then the field type).
    pub(crate) fn visibility_override(&self, field: &str) -> FieldVisibility {
        self.item().map(|item| visibility_override(item, field)).unwrap_or_default()
    }

    pub(crate) fn visibility_fields(&self) -> Vec<FieldDef> {
        let Some(item) = self.item() else { return Vec::new() };
        let lookup = |name: &str| stored(item, name).cloned();
        self.listed(item)
            .into_iter()
            .map(|(_, def)| def)
            .filter(|def| !def.hidden && def.highest() < Sensitivity::OperationOnly)
            .filter(|def| def.visible_when.as_ref().is_none_or(|c| holds(c, &lookup)))
            .filter(|def| !self.has_own_place(item, def) || def.id == "password")
            .filter(|def| has_value(item, def))
            .collect()
    }

    pub(crate) fn set_visibility(&mut self, field: &str, mode: FieldVisibility) {
        if !self.visibility_fields().iter().any(|def| def.id == field) {
            return;
        }
        let Some(item) = self.item() else { return };
        if visibility_override(item, field) != mode {
            let mut item = item.clone();
            let mut map = item
                .extra
                .remove(FIELD_VISIBILITY)
                .and_then(|value| match value {
                    Value::Object(map) => Some(map),
                    _ => None,
                })
                .unwrap_or_default();
            if mode == FieldVisibility::Default {
                map.remove(field);
            } else {
                map.insert(field.into(), serde_json::to_value(mode).expect("field visibility is a string"));
            }
            if !map.is_empty() {
                item.extra.insert(FIELD_VISIBILITY.into(), Value::Object(map));
            }
            if !self.store(item) {
                return;
            }
        }
        if field == "password" && self.has_password_block() {
            self.shown = false;
        }
        self.revealed.remove(field);
    }

    pub(crate) fn is_verified(&self) -> bool {
        matches!(&self.selected, Some(Choice::Saved(id)) if self.verified.as_ref() == Some(id))
    }

    /// Asks for the master password before something that needs it again.
    pub(crate) fn ask_again(&mut self, then: Pending) {
        let Some(session) = &self.session else { return };
        let profile = &session.header().profile;
        let needs_secret =
            profile.security_mode == SecurityMode::HighSecurity && self.keeper.load(&profile.profile_id).is_none();
        self.dialog = Some(Dialog::verify(then, needs_secret));
    }

    /// Checks what was typed again, and then does what waited for it. As slow as unlocking.
    pub(crate) fn verify(&mut self, reauth: Reauth) {
        let Reauth { master, secret, then } = reauth;
        let Some(session) = &self.session else { return };
        let secret = secret.or_else(|| self.keeper.load(&session.header().profile.profile_id));
        if session.verify(&master, secret.as_ref()).is_err() {
            return self.complain("That is not the master password.");
        }
        if let Some(Choice::Saved(id)) = &self.selected {
            self.verified = Some(id.clone());
        }
        match then {
            Pending::Copy(field) => self.copy_field(&field),
            Pending::Reveal(field) => self.show_field(&field),
            Pending::Sheet(key) => match self.dialog.take() {
                Some(Dialog::Sheet(mut sheet)) => {
                    sheet.show(self, &key);
                    self.dialog = Some(Dialog::Sheet(sheet));
                }
                other => self.dialog = other,
            },
            Pending::Export(what) => self.deliver(what),
            Pending::Fill => self.fill(),
            Pending::Look(look, field) => self.look_at(look, field),
            Pending::Share(plan) => {
                if let Err(problem) = self.make_share(*plan) {
                    self.complain(problem);
                }
            }
        }
    }

    /// Copies what Enter means for a record with no password of its own: its first secret, or else its first
    /// value.
    pub(crate) fn copy_first(&mut self) {
        let Some(item) = self.item() else { return };
        let usable: Vec<FieldDef> = self
            .listed(item)
            .into_iter()
            .map(|(_, def)| def)
            .filter(|def| def.copyable() && !def.hidden && def.formula.is_none() && has_value(item, def))
            .filter(|def| !matches!(shape::shape(def), Shape::Files { .. }))
            .collect();
        let first = usable.iter().find(|def| def.is_secret()).or_else(|| usable.first()).map(|def| def.id.clone());
        match first {
            Some(field) => self.copy_field(&field),
            None => self.complain("There is nothing to copy."),
        }
    }

    pub(crate) fn check_entry(&mut self, id: &str, at: usize, done: bool) {
        let Some(item) = self.item().filter(|item| item.trashed.is_none()) else { return };
        let Some(def) = self.field(id).filter(|def| shape::shape(def) == Shape::Checklist) else { return };
        if !self.fields().iter().any(|field| field.id == id && field.checks.get(at) == Some(&!done)) {
            return;
        }
        let Some(value) = stored(item, id) else { return };
        let mut draft = shape::to_draft(&Shape::Checklist, value);
        draft[at]["done"] = Value::Bool(done);
        let mut item = item.clone();
        item.set_value(id, Some(FieldValue::stored(shape::from_draft(&Shape::Checklist, &def, &draft))));
        self.store(item);
    }

    pub fn copy_field(&mut self, id: &str) {
        let (Some(def), Some(session), Some(item)) = (self.field(id), &self.session, self.item()) else { return };
        // A file is saved, not copied.
        if matches!(shape::shape(&def), Shape::Files { .. }) {
            return self.save_file(id, None);
        }
        if !def.copyable() {
            let label = def.label;
            return self.complain(format!("{label} can't be copied."));
        }
        if def.highest() >= Sensitivity::Restricted && !self.is_verified() {
            return self.ask_again(Pending::Copy(id.to_owned()));
        }
        let ctx = Ctx { session, item, today: self.today(), now_ms: self.now_ms(), this_year: self.this_year };
        let what = format!("the {} of {}", def.label.to_lowercase(), item.title);
        let used = item.clone();
        let code = def.display() == Display::Otp;
        // A code is not kept past the moment it stops working.
        let timeout = self.clipboard_seconds();
        let seconds = otp(item, &def)
            .filter(|_| code)
            .and_then(|otp| otp.code(self.now_ms() / 1000).seconds_left)
            .map_or(timeout, |left| u64::from(left).min(if timeout == 0 { CLEAR_SECONDS } else { timeout }));
        match copy_value(&ctx, &def) {
            Ok(value) => {
                if !self.copy_for(&value, &what, seconds) {
                    return;
                }
                let verb = if code { Verb::CopyCode } else { Verb::Copy };
                self.used(&used.id, Some(id), verb);
                if code {
                    self.used_code(used, &def);
                }
            }
            Err(problem) => self.complain(problem),
        }
    }

    /// Moves a counter-based code on, once one has been taken, and saves that.
    fn used_code(&mut self, mut item: Item, def: &FieldDef) {
        let Some(mut otp) = otp(&item, def) else { return };
        let Factor::Hotp { .. } = otp.factor() else { return };
        otp.advance();
        let Factor::Hotp { counter } = otp.factor() else { return };
        let uri = stored(&item, &def.id)
            .and_then(Value::as_str)
            .is_some_and(|text| text.trim_start().to_ascii_lowercase().starts_with("otpauth:"));
        // A secret typed on its own counts in the field beside it, where the collection has one.
        let beside = self.session.as_ref().is_some_and(|s| s.defs(&item).iter().any(|d| d.id == "counter"));
        if !uri && beside {
            item.set_value("counter", Some(FieldValue::stored(counter)));
        } else {
            item.set_value(&def.id, Some(FieldValue::stored(otp.to_uri().as_str())));
        }
        self.store(item);
    }

    /// Toggles the open result for now, without changing its saved visibility.
    pub fn reveal_field(&mut self, id: &str) {
        // A password not saved yet has no record to ask.
        if id == "password" && self.selected == Some(Choice::New) {
            self.shown ^= true;
            return;
        }
        let Some((item, def)) = self.item().zip(self.field(id)) else { return };
        let show_all = self.shown && (id == "password" || !self.has_password_block());
        if self.result_revealed(&def, result_visibility(item, &def), show_all) {
            self.revealed.insert(id.to_owned(), false);
            if id == "password" && self.has_password_block() {
                self.shown = false;
            }
        } else {
            self.show_field(id);
        }
    }

    pub(crate) fn show_field(&mut self, id: &str) {
        let Some(def) = self.field(id).filter(|d| !d.hidden) else { return };
        match def.highest() {
            Sensitivity::OperationOnly => return,
            Sensitivity::Restricted if !self.is_verified() => return self.ask_again(Pending::Reveal(id.to_owned())),
            _ => {}
        }
        self.revealed.insert(id.to_owned(), true);
        if id == "password" && self.has_password_block() {
            self.shown = true;
        }
        if let Some(record) = self.item().map(|item| item.id.clone()) {
            self.used(&record, Some(id), Verb::Reveal);
        }
    }

    /// Follows a link: to a record, or out to an address.
    pub fn follow(&mut self, id: &str) {
        let Some(view) = self.fields().into_iter().find(|f| f.id == id) else { return };
        if let Some(href) = view.href.filter(|href| safe_href(href)) {
            self.wants_open = Some(href);
            self.retrieved = true;
            if let Some(record) = self.item().map(|item| item.id.clone()) {
                self.used(&record, Some(id), Verb::OpenUrl);
            }
        } else if let Some(Ok(target)) = view.links.first().map(|link| link.id.parse::<Id>()) {
            self.show_record(&target);
        }
    }

    /// Opens a record wherever it is, clearing what would leave it out of the list.
    pub fn show_record(&mut self, id: &Id) {
        let Some(item) = self.session.as_ref().and_then(|s| s.get(id)) else { return };
        let (trashed, archived) = (item.trashed.is_some(), item.archived);
        let choice = Some(Choice::Saved(id.clone()));
        if !self.rows().iter().any(|row| Some(&row.choice) == choice.as_ref()) {
            self.scope = match (trashed, archived) {
                (true, _) => Scope::Trash,
                (_, true) => Scope::Archive,
                _ => Scope::All,
            };
            self.view = None;
            self.prompt.clear();
            self.search_changed();
        }
        self.select(choice);
        self.enter_record();
    }

    /// Picks a record again after it may have left the list. Then the list has the focus: the record that was
    /// open is not replaced by another in front of the user.
    pub(crate) fn keep_selection(&mut self) {
        let rows = self.rows();
        if !rows.iter().any(|row| Some(&row.choice) == self.selected.as_ref()) {
            let first = rows.into_iter().next().map(|row| row.choice);
            self.select(first);
            if self.focus == Focus::Recipe {
                self.focus = Focus::List;
            }
        }
    }

    pub fn new_record(&mut self, schema: &str) {
        let Some(schema) = self.session.as_ref().and_then(|s| s.schema(schema)).cloned() else { return };
        let mut draft = RecordDraft::blank(&schema, self.active_folder());
        let typed = self.prompt.text().trim();
        if passcloud_core::is_site_like(typed) {
            draft.prefill(&site_name(typed, true));
        }
        self.below.clear();
        self.open_sheet(Body::Record(Box::new(draft)));
    }

    pub(crate) fn edit_record(&mut self) {
        let Some(item) = self.item() else { return };
        let draft = RecordDraft::of(self, item);
        self.open_sheet(Body::Record(Box::new(draft)));
    }

    /// Loads the live control of a sheet again, after another changed it.
    pub(crate) fn refocus(&mut self) {
        match self.below.pop() {
            Some(Dialog::Sheet(mut sheet)) => {
                let at = sheet.at.clone();
                sheet.touched(self, &at);
                self.below.push(Dialog::Sheet(sheet));
            }
            Some(other) => self.below.push(other),
            None => {}
        }
    }

    pub(crate) fn update_record(&mut self, change: impl FnOnce(&mut Item) -> &'static str) {
        let Some(mut item) = self.item().cloned() else { return };
        let done = change(&mut item);
        let said = format!("{} {done}.", item.title);
        if self.store(item) {
            self.say(said);
            self.keep_selection();
        }
    }

    pub(crate) fn trash_record(&mut self, restore: bool) {
        let Some(item) = self.item() else { return };
        let (id, title) = (item.id.clone(), item.title.clone());
        let now = self.now_ms();
        let Some(session) = &mut self.session else { return };
        let done = if restore { self.dir.untrash(session, &id, now) } else { self.dir.trash(session, &id, now) };
        if let Err(e) = done {
            return self.complain(e.to_string());
        }
        self.drafts.remove(&id);
        if restore {
            self.go_to(Scope::All);
            self.show_record(&id);
            self.say(format!("Restored {title}."));
        } else {
            self.keep_selection();
            self.say(format!("Moved {title} to the trash."));
        }
    }

    pub(crate) fn ask_purge(&mut self) {
        if let Some(item) = self.item() {
            self.dialog = Some(Dialog::Confirm(Confirm::purge(item)));
        }
    }

    pub(crate) fn purge(&mut self, id: &Id) {
        if self.remove_entry(id) {
            self.drafts.remove(id);
            self.forget_use(id);
            self.keep_selection();
            self.say("Deleted it for good.");
        }
    }

    /// Puts an earlier version back. What is there now goes into the history.
    pub(crate) fn restore_version(&mut self, at: usize) {
        let Some(mut item) = self.item().cloned() else { return };
        let Some(version) = item.history.get(at).cloned() else { return };
        item.title = version.title;
        item.fields = version.fields;
        if let Some(recipe) = item.recipe() {
            item.site = Some(site_name(&recipe.config.site, recipe.config.keep_www));
        }
        let id = item.id.clone();
        let when = date_of(version.updated.ms);
        if self.store(item) {
            self.drafts.remove(&id);
            self.say(format!("Restored the version from {when}."));
        }
    }

    /// Whether the open record shows a code that changes with time.
    pub(crate) fn shows_code(&self) -> bool {
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return false };
        session.defs(item).iter().any(|d| d.display() == Display::Otp && has_value(item, d))
    }

    /// The lines of the open record that the keys walk through, after the recipe's.
    pub(crate) fn line_ids(&self) -> Vec<String> {
        self.fields().into_iter().map(|f| f.id).collect()
    }

    /// Whether a field points at other records rather than holding something.
    pub(crate) fn is_link(&self, id: &str) -> bool {
        self.field(id).is_some_and(|def| matches!(shape::shape(&def), Shape::Links { .. }))
    }
}
