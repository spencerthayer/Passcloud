//! What can be done with the open record: what enter does, the shortcuts, and the menu that lists the rest.

use passcloud_core::{Action as Verb, Attachment, Display, FieldDef, Filter, Item, Query, RecordAction, is_site_like};
use serde_json::Value;

use crate::{
    Action, App, Choice,
    present::{has_value, safe_href, stored},
};

const PASSWORDS: [&str; 4] = ["password", "passphrase", "application-password", "wi-fi-credential"];
const USERNAMES: [&str; 3] = ["username", "email-username", "email-address"];
const ADDRESSES: [&str; 3] = ["url", "uri", "domain"];

/// `API key` in the middle of a sentence, `Password` as `password`.
fn mid(label: &str) -> String {
    let mut chars = label.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if second.is_lowercase() => {
            first.to_lowercase().chain(std::iter::once(second)).chain(chars).collect()
        }
        _ => label.to_owned(),
    }
}

/// The first web address a field holds.
fn address(value: &Value) -> Option<String> {
    let text = match value {
        Value::Array(all) => return all.iter().find_map(address),
        other => other.as_str()?.trim(),
    };
    let href = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    (!text.is_empty() && safe_href(&href)).then_some(href)
}

impl App {
    /// The first field of the open record that `test` picks and holds something to copy.
    fn first_field(&self, test: impl Fn(&FieldDef) -> bool) -> Option<String> {
        let item = self.item()?;
        self.listed(item)
            .into_iter()
            .map(|(_, def)| def)
            .find(|def| !def.hidden && def.copyable() && test(def) && has_value(item, def))
            .map(|def| def.id)
    }

    /// The field a password is copied from. A login's password block counts as `password`.
    pub(crate) fn password_field(&self) -> Option<String> {
        if self.password().is_some() {
            return Some("password".into());
        }
        self.first_field(|def| PASSWORDS.contains(&def.kind.as_str()))
    }

    pub(crate) fn username_field(&self) -> Option<String> {
        if self.recipe().is_some_and(|recipe| !recipe.config.login.is_empty()) {
            return Some("username".into());
        }
        self.first_field(|def| USERNAMES.contains(&def.kind.as_str()))
    }

    pub(crate) fn code_field(&self) -> Option<String> {
        self.first_field(|def| def.display() == Display::Otp)
    }

    /// The web address of a field of the open record.
    fn field_address(&self, id: &str) -> Option<String> {
        address(stored(self.item()?, id)?)
    }

    /// The website of the open record.
    pub(crate) fn site_address(&self) -> Option<String> {
        let item = self.item()?;
        self.listed(item)
            .into_iter()
            .filter(|(_, def)| !def.hidden && ADDRESSES.contains(&def.kind.as_str()))
            .find_map(|(_, def)| address(stored(item, &def.id)?))
            .or_else(|| item.site.as_deref().filter(|site| is_site_like(site)).map(|site| format!("https://{site}")))
    }

    pub(crate) fn flash_password(&mut self) {
        if let Some(def) = self.field("password")
            && (def.hidden || !def.copyable() || def.highest() >= passcloud_core::Sensitivity::Restricted)
        {
            self.copy_field("password");
            return;
        }
        if let Some(Ok(secret)) = self.password() {
            let what = format!("the password for {}", self.title());
            if self.copy_text(&secret, &what) {
                self.password_flash_until = self.now_ms().saturating_add(1000);
                if let Some(Choice::Saved(id)) = self.selected.clone() {
                    self.used(&id, Some("password"), Verb::Copy);
                }
            }
        }
    }

    pub(crate) fn copy_password(&mut self) {
        match self.password() {
            Some(Ok(secret)) => {
                let what = format!("the password for {}", self.title());
                if self.copy_text(&secret, &what)
                    && let Some(Choice::Saved(id)) = self.selected.clone()
                {
                    self.used(&id, Some("password"), Verb::Copy);
                }
            }
            Some(Err(e)) => self.complain(e.to_string()),
            None => match self.password_field() {
                Some(field) => self.copy_field(&field),
                None => self.complain("There is no password to copy."),
            },
        }
    }

    pub(crate) fn copy_username(&mut self) {
        match self.username_field() {
            // An unsaved account has its login only in its recipe.
            Some(_) if self.selected == Some(Choice::New) => {
                if let Some(login) = self.recipe().map(|recipe| recipe.config.login.clone()) {
                    self.copy_text(&login, "the login");
                }
            }
            Some(field) => self.copy_field(&field),
            None => self.complain("There is no username to copy."),
        }
    }

    pub(crate) fn copy_code(&mut self) {
        match self.code_field() {
            Some(field) => self.copy_field(&field),
            None => self.complain("There is no one-time code here."),
        }
    }

    fn open_address(&mut self, address: String, field: Option<&str>) {
        self.wants_open = Some(address);
        self.retrieved = true;
        if let Some(id) = self.item().map(|item| item.id.clone()) {
            self.used(&id, field, Verb::OpenUrl);
        }
    }

    pub(crate) fn open_site(&mut self) {
        match self.site_address() {
            Some(address) => self.open_address(address, None),
            None => self.complain("There is no website here."),
        }
    }

    /// Whether these apps can do it. They cannot sign with keys, connect to servers, run programs, draw QR
    /// codes or show files, so those are not offered.
    fn runnable(&self, item: &Item, choice: &RecordAction) -> bool {
        let field = choice.field.as_deref();
        let holds = |id: &str| {
            let session = self.session.as_ref();
            session.is_some_and(|s| s.defs(item).iter().any(|def| def.id == id && has_value(item, def)))
        };
        let files = |id: &str| stored(item, id).map(Attachment::all_in).unwrap_or_default();
        match choice.action {
            Verb::Autofill => self.can_fill && self.fillable(),
            Verb::Copy | Verb::Reveal | Verb::CopyCode | Verb::Inspect => field.is_some_and(holds),
            Verb::Regenerate => field == Some("password") && item.recipe().is_some(),
            Verb::OpenUrl => field.is_some_and(|id| self.field_address(id).is_some()),
            Verb::Open => true,
            Verb::Export => match field {
                Some(id) => !files(id).is_empty(),
                None => item.schema == "environment-configuration",
            },
            Verb::Preview => field.is_some_and(|id| files(id).iter().any(crate::attach::is_image)),
            Verb::Authenticate | Verb::Connect | Verb::Inject | Verb::DisplayQr => false,
        }
    }

    /// Everything that can be done with the open record, what enter does first.
    pub fn record_actions(&self) -> Vec<RecordAction> {
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return Vec::new() };
        session.actions_where(item, &self.context(&self.vault), &self.usage, |choice| self.runnable(item, choice))
    }

    /// What enter does: the field the search asks for, as in `github otp`, or else the record's default.
    pub fn enter_action(&self) -> Option<RecordAction> {
        let item = self.item()?;
        let query = Query::parse(self.prompt.text());
        let asked =
            query.hint.is_some() || query.filters.iter().any(|f| matches!(f, Filter::Field(_) | Filter::Action(_)));
        if asked
            && let Some(found) = self.found(&query).into_iter().find(|f| f.vault == self.vault && f.hit.item == item.id)
        {
            let choice = RecordAction { action: found.hit.action, field: found.hit.field };
            if self.runnable(item, &choice) {
                return Some(choice);
            }
        }
        self.record_actions().into_iter().next()
    }

    /// Copies the field picked from the list of fields.
    pub(crate) fn copy_listed(&mut self, id: &str) {
        match id {
            "password"
                if self.has_password_block()
                    && self.field(id).is_some_and(|def| def.highest() < passcloud_core::Sensitivity::Restricted) =>
            {
                self.copy_password()
            }
            _ => self.copy_field(id),
        }
    }

    pub(crate) fn run_enter(&mut self) {
        match self.enter_action() {
            Some(choice) => self.perform(&choice),
            // The unsaved account.
            None => self.act(Action::Copy),
        }
    }

    pub(crate) fn perform(&mut self, choice: &RecordAction) {
        let Some(id) = self.item().map(|item| item.id.clone()) else { return };
        let field = choice.field.as_deref();
        match (choice.action, field) {
            (Verb::Autofill, _) => self.act(Action::Fill),
            (Verb::Copy, Some("password") | None) => self.copy_password(),
            (Verb::Copy, Some("username")) => self.copy_username(),
            (Verb::Copy | Verb::CopyCode, Some(field)) => self.copy_field(field),
            (Verb::CopyCode, None) => self.copy_code(),
            (Verb::Reveal, Some("password")) if self.has_password_block() => {
                self.enter_record();
                self.show_field("password");
            }
            (Verb::Reveal | Verb::Inspect, Some(line)) => {
                self.enter_record();
                self.line = Some(line.to_owned());
                self.show_field(line);
            }
            (Verb::Regenerate, _) => {
                self.enter_record();
                self.act(Action::NewVersion);
                self.used(&id, field, Verb::Regenerate);
            }
            (Verb::OpenUrl, Some(line)) => {
                if let Some(address) = self.field_address(line) {
                    self.open_address(address, field);
                }
            }
            (Verb::OpenUrl, None) => self.open_site(),
            (Verb::Open, _) => {
                self.enter_record();
                self.used(&id, None, Verb::Open);
            }
            (Verb::Export, Some(field)) => self.save_file(field, None),
            (Verb::Export, None) => self.begin_export(crate::transfer::Export::Env(id)),
            (Verb::Preview, Some(line)) => {
                self.enter_record();
                self.line = Some(line.to_owned());
                // Shown already, unless it is concealed.
                if self.fields().iter().any(|f| f.id == line && f.reveal == Some(false)) {
                    self.reveal_field(line);
                }
            }
            _ => {}
        }
    }

    /// How an action on the open record reads.
    pub(crate) fn action_label(&self, choice: &RecordAction) -> String {
        let label = || {
            let (Some(session), Some(item), Some(field)) = (&self.session, self.item(), &choice.field) else {
                return String::new();
            };
            let def = session.defs(item).into_iter().find(|def| def.id == *field);
            def.map_or_else(|| field.clone(), |def| mid(&def.label))
        };
        match choice.action {
            Verb::Autofill => "Fill into the page".into(),
            Verb::Copy if choice.field.is_none() => "Copy password".into(),
            Verb::Copy => format!("Copy {}", label()),
            Verb::CopyCode => "Copy one-time code".into(),
            Verb::Reveal => format!("Show {}", label()),
            Verb::Regenerate => "New password version".into(),
            Verb::OpenUrl => "Open website".into(),
            Verb::Open => "Open the record".into(),
            Verb::Inspect => format!("Inspect {}", label()),
            Verb::Export if choice.field.is_none() => "Export as a .env file".into(),
            Verb::Export => format!("Save {}", label()),
            Verb::Authenticate => "Authenticate".into(),
            Verb::Connect => "Connect".into(),
            Verb::Inject => "Inject".into(),
            Verb::DisplayQr => "Show QR code".into(),
            Verb::Preview => format!("Preview {}", label()),
        }
    }

    /// The command with a shortcut that does the same, for the menu to show its key.
    pub(crate) fn action_shortcut(choice: &RecordAction) -> Option<Action> {
        match (choice.action, choice.field.as_deref()) {
            (Verb::Copy, Some("password") | None) => Some(Action::CopyPassword),
            (Verb::Copy, Some("username")) => Some(Action::CopyUsername),
            (Verb::CopyCode, _) => Some(Action::CopyCode),
            (Verb::OpenUrl, _) => Some(Action::OpenSite),
            (Verb::Open, _) => Some(Action::OpenRecord),
            _ => None,
        }
    }

    /// Sets what enter does with the open record, or with every record of its collection. `None` leaves it
    /// to the kind of record again.
    pub(crate) fn set_default(&mut self, choice: Option<&RecordAction>, collection: bool) {
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return };
        let changed = if collection {
            session.schema_item(&item.schema).cloned().and_then(|mut entry| {
                entry.definition.as_mut()?.set_default_action(choice);
                Some(entry)
            })
        } else {
            let mut item = item.clone();
            item.set_default_action(choice);
            Some(item)
        };
        let Some(changed) = changed else { return };
        let what = choice.map_or_else(|| "the usual".into(), |c| mid(&self.action_label(c)));
        if self.store(changed) {
            self.say(format!("Enter now does {what}."));
        }
    }
}
