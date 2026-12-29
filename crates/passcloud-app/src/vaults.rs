//! Several vaults on one device: each is unlocked on its own, and they stay unlocked until one lock closes
//! them all.

use std::mem;

use passcloud_core::{Session, Stamp, UsageLog, VaultStore};

use crate::{
    App, Choice, Focus, Lock,
    device::{Device, USAGE, open_usage},
    sheet::{Control, Failed, Kind},
};

/// An unlocked vault that is not on screen.
pub(crate) struct Parked {
    pub name: String,
    pub dir: VaultStore,
    pub session: Session,
    pub usage: UsageLog,
    read_at: Stamp,
}

const LONGEST_NAME: usize = 32;

/// A name is also a folder's name, so it holds nothing a path would read.
pub(crate) fn check_name(name: &str, taken: &[String]) -> Result<(), String> {
    if name.is_empty() {
        return Err("Give the vault a name.".into());
    }
    if name.chars().count() > LONGEST_NAME {
        return Err(format!("Use at most {LONGEST_NAME} characters."));
    }
    if !name.chars().all(|c| c.is_alphanumeric() || " -_".contains(c)) {
        return Err("Use letters, numbers, spaces, - and _ only.".into());
    }
    let lower = name.to_lowercase();
    if lower == "default" || taken.iter().any(|other| other.to_lowercase() == lower) {
        return Err("There is a vault of that name already.".into());
    }
    Ok(())
}

impl App {
    /// Gives the app this device's vaults. It opens on the one used last.
    pub fn set_device(&mut self, device: Box<dyn Device>) {
        let known = device.vaults();
        let last = device.remembered().filter(|name| known.contains(name));
        self.vault = last.or_else(|| known.first().cloned()).unwrap_or_default();
        self.dir = device.store(&self.vault);
        (self.known, self.device) = (known, device);
        self.load_preferences();
    }

    /// The name of the vault on screen.
    pub fn vault_name(&self) -> &str {
        &self.vault
    }

    /// The vaults there are, the one on screen among them even before it is made.
    pub fn vault_names(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.known.iter().map(String::as_str).collect();
        if !all.contains(&self.vault.as_str()) {
            all.push(&self.vault);
        }
        all
    }

    pub(crate) fn refresh_vaults(&mut self) {
        self.known = self.device.vaults();
    }

    pub(crate) fn is_unlocked(&self, vault: &str) -> bool {
        vault == self.vault && self.session.is_some() || self.parked.iter().any(|p| p.name == vault)
    }

    /// Loads what this device has seen of the open vault's use.
    pub(crate) fn load_usage(&mut self) {
        if let Some(session) = &self.session {
            self.usage = open_usage(session, self.device.read(&self.vault, USAGE));
        }
    }

    /// Puts another vault on screen, keeping the search. An unlocked one stays unlocked behind it.
    pub(crate) fn activate(&mut self, vault: &str) {
        if vault == self.vault {
            return;
        }
        let (dir, session, usage, read_at) = match self.parked.iter().position(|p| p.name == vault) {
            Some(at) => {
                let found = self.parked.remove(at);
                (found.dir, Some(found.session), found.usage, found.read_at)
            }
            None => (self.device.store(vault), None, UsageLog::default(), Stamp::default()),
        };
        let name = mem::replace(&mut self.vault, vault.to_owned());
        let dir = mem::replace(&mut self.dir, dir);
        let usage = mem::replace(&mut self.usage, usage);
        let read_at = mem::replace(&mut self.read_at, read_at);
        if let Some(session) = mem::replace(&mut self.session, session) {
            self.parked.push(Parked { name, dir, session, usage, read_at });
        }
        self.lock = Lock::default();
        self.scope = crate::Scope::All;
        self.view = None;
        self.selected = None;
        self.shown = false;
        self.line = None;
        self.revealed.clear();
        self.password_flash_until = 0;
        self.verified = None;
        self.reauth = None;
        self.export = None;
        // An unsaved account is made by the profile of the vault it would be saved in.
        if let Some(fresh) = &self.fresh {
            self.fresh = self.session.as_ref().map(|session| session.recipe(fresh.config.clone()));
        }
    }

    /// Goes to a vault: to its records if it is unlocked, else to its lock screen.
    pub fn switch_vault(&mut self, vault: &str) {
        self.close_dialogs();
        if vault == self.vault {
            return;
        }
        self.prompt.clear();
        self.fresh = None;
        self.activate(vault);
        self.device.remember(vault);
        self.refresh_vaults();
        if self.session.is_some() {
            self.focus = Focus::Prompt;
            self.read_changes();
            self.search_changed();
            let first = self.rows().into_iter().next().map(|row| row.choice);
            let selected = self.selected.clone().filter(|choice| *choice != Choice::New);
            self.select(selected.or(first));
        }
    }

    /// The vault after this one, for the lock screen to go to.
    pub(crate) fn next_vault(&self) -> Option<String> {
        let all = self.vault_names();
        let at = all.iter().position(|name| *name == self.vault)?;
        (all.len() > 1).then(|| all[(at + 1) % all.len()].to_owned())
    }

    /// Starts a new vault of a name: its lock screen asks how to make it.
    fn add_vault(&mut self, name: &str) -> Result<(), String> {
        self.refresh_vaults();
        let taken: Vec<String> = self.vault_names().into_iter().map(str::to_owned).collect();
        check_name(name, &taken)?;
        self.switch_vault(name);
        Ok(())
    }
}

/// The sheet that names a new vault.
#[derive(Default)]
pub(crate) struct VaultDraft {
    name: String,
}

impl VaultDraft {
    pub(crate) fn controls(&self) -> Vec<Control> {
        let mut name = Control::new("name", Kind::Text, "Name").value(&*self.name);
        name.hint = "work".into();
        vec![name, Control::new("save", Kind::Button, "Make this vault")]
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        if key == "name" {
            self.name = value.into();
        }
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        Ok(app.add_vault(self.name.trim())?)
    }
}
