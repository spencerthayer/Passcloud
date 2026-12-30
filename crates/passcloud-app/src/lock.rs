//! The lock screen: one question at a time, to open a vault, make one, restore one from a file, or bring
//! back one that went missing.

use std::{cell::OnceCell, mem, path::Path};

use passcloud_core::{
    Error, Header, Keys, Memory, ProfileFile, RecoverySecret, SecurityMode, Session, Settings, Source, read_backup,
};
use zeroize::Zeroizing;

use crate::{Action, App, CLEAR_SECONDS, dialogs::Dialog, input::Input, key::Key, sync};

/// A new master password is at least this long. There is no other rule to get wrong.
pub const MIN_MASTER: usize = 12;

#[derive(Default)]
pub struct Lock {
    /// What is being typed.
    pub input: Input,
    step: Step,
    /// Kept from its step until the key is made.
    master: Option<Input>,
    /// For a new vault.
    pub high: bool,
    pub memory: Memory,
    /// For a new High Security vault: never keep the recovery secret on a device.
    pub ask_every_time: bool,
    /// The recovery secret of the vault being made, on show until it has been typed back.
    made: Option<RecoverySecret>,
    /// Whether that secret was just put on the clipboard.
    copied: bool,
    /// Set once a new vault has had its password twice. Unlocking never turns into making one.
    making: bool,
    /// The profile file or backup to restore from.
    restore: Option<Restore>,
    /// The recovery secret this device kept, on its way into the key.
    kept: Option<RecoverySecret>,
    /// Ask for the recovery secret although one is kept.
    type_secret: bool,
    /// The line picked where there are lines to pick from.
    pub pick: usize,
    deriving: bool,
    pub problem: Option<String>,
    /// The copy `vault.json` can be put back from, when it is missing or damaged. Looked for once per screen.
    copy: OnceCell<Option<Header>>,
}

struct Restore {
    text: String,
    setup: ProfileFile,
    profile_only: bool,
    paired_secret: Option<RecoverySecret>,
}

/// What the lock screen is asking for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Step {
    /// New to Passcloud, or already using it.
    #[default]
    Welcome,
    /// Standard or High Security.
    Security,
    /// The path of a file to restore from, in an app without file panels.
    File,
    Master,
    /// The master password again, where nothing else can tell it is mistyped.
    Again,
    /// A new recovery secret, to be typed back.
    Record,
    Secret,
    /// The word that confirms deleting the vault.
    Discard,
}

/// Which of the things the lock screen is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Open,
    New,
    Restore,
    /// This device remembers a vault that is gone.
    Recover,
}

/// A line to pick: what it is, and what picking it means.
pub type Choice = (&'static str, &'static str);

const DISCARD_WORD: &str = "delete";

impl App {
    pub fn flow(&self) -> Flow {
        if self.lock.restore.is_some() || self.lock.step == Step::File {
            Flow::Restore
        } else if self.dir.exists() || self.header_copy().is_some() {
            Flow::Open
        } else if self.dir.remembered() {
            Flow::Recover
        } else {
            Flow::New
        }
    }

    /// The header a sync service kept under another name, when `vault.json` itself is missing or damaged.
    /// Unlocking puts it back.
    pub(crate) fn header_copy(&self) -> Option<&Header> {
        let find = || sync::missing_header(Path::new(&self.dir.location()));
        self.lock.copy.get_or_init(find).as_ref()
    }

    /// The first two questions are only for someone with no vault here.
    pub fn lock_step(&self) -> Step {
        match self.lock.step {
            Step::Welcome | Step::Security if self.flow() != Flow::New => Step::Master,
            step => step,
        }
    }

    /// The lines to pick from, on the steps that have them.
    pub fn lock_options(&self) -> &'static [Choice] {
        match self.lock_step() {
            Step::Welcome if self.pair_receive => &[
                ("I'm new to Passcloud", "Make a new vault"),
                ("Pair with a Mac", "Scan the code shown on the Mac"),
                ("I already use Passcloud", "Restore from your recovery profile or a backup"),
            ],
            Step::Welcome => &[
                ("I'm new to Passcloud", "Make a new vault"),
                ("I already use Passcloud", "Restore from your recovery profile or a backup"),
            ],
            Step::Security => &[
                ("Standard", "Recommended. Your master password opens the vault"),
                ("High Security", "Also a recovery secret. Lose it and everything is lost"),
            ],
            _ => &[],
        }
    }

    /// Whether this step has a field to type in.
    pub fn lock_types(&self) -> bool {
        self.lock_options().is_empty()
    }

    /// Whether [`App::derive`] is due: to unlock, or to check the master password again.
    pub fn is_deriving(&self) -> bool {
        self.lock.deriving || self.reauth.is_some() || self.job.is_some()
    }

    /// Whether `esc` goes back to an earlier question, for an app to offer it where there is no such key.
    pub fn lock_goes_back(&self) -> bool {
        match self.lock_step() {
            Step::Again | Step::Secret | Step::Discard => true,
            Step::Welcome => false,
            _ => matches!(self.flow(), Flow::New | Flow::Restore),
        }
    }

    /// The new recovery secret, while it has to be written down.
    pub fn new_secret(&self) -> Option<Zeroizing<String>> {
        self.lock.made.as_ref().filter(|_| self.lock.step == Step::Record).map(RecoverySecret::reveal)
    }

    /// What else the keys do here: key and label.
    pub fn lock_choices(&self) -> Vec<(&'static str, String)> {
        if self.lock_step() == Step::Welcome {
            let next = self.next_vault().map(|_| ("ctrl+o", format!("vault {} · go to the next", self.vault)));
            return next.into_iter().collect();
        }
        if self.lock_step() == Step::Record {
            let label = if self.lock.copied {
                let open = if self.clears_while_open { " while Passcloud stays open" } else { "" };
                format!("copied, clears in {CLEAR_SECONDS} seconds{open}")
            } else {
                "copy the recovery secret".into()
            };
            return vec![("ctrl+k", label)];
        }
        if self.lock_step() != Step::Master {
            return Vec::new();
        }
        let mut all = Vec::new();
        if self.next_vault().is_some() {
            all.push(("ctrl+o", format!("vault {} · go to the next", self.vault)));
        }
        let flow = self.flow();
        // Reading the Keychain can show a system prompt. Offer manual entry without touching it.
        if flow != Flow::New
            && self.setup().is_ok_and(|setup| setup.profile.security_mode == SecurityMode::HighSecurity)
        {
            let label =
                if self.lock.type_secret { "use the saved recovery secret" } else { "type the recovery secret" };
            all.push(("ctrl+t", label.into()));
        }
        match flow {
            Flow::New => {
                if self.lock.high {
                    let kept = if self.lock.ask_every_time { "asked every time" } else { "kept on this device" };
                    all.push(("ctrl+e", format!("recovery secret: {kept}")));
                }
                all.push(("ctrl+y", format!("memory: {} MiB", self.lock.memory.mib())));
            }
            Flow::Open if self.can_discard => all.push(("ctrl+d", "delete this vault".into())),
            Flow::Open => {}
            Flow::Recover => all.push(("ctrl+b", "start over instead".into())),
            Flow::Restore => {}
        }
        all
    }

    pub(crate) fn lock_key(&mut self, key: Key) {
        let offered = self.lock_choices();
        let offers = |name: &str| offered.iter().any(|(key, _)| *key == name);
        let options = self.lock_options().len();
        match key {
            Key::Ctrl('c') => self.quit = !self.no_quit,
            Key::Enter | Key::ShiftEnter => self.submit_lock(),
            Key::Ctrl('o') if offers("ctrl+o") => {
                if let Some(next) = self.next_vault() {
                    self.switch_vault(&next);
                }
            }
            Key::Esc => {
                let back = self.lock.step == Step::Master && self.flow() == Flow::New;
                self.lock = Lock::default();
                if back {
                    self.lock.step = Step::Security;
                }
            }
            Key::Ctrl('e') if offers("ctrl+e") => self.lock.ask_every_time ^= true,
            Key::Ctrl('y') if offers("ctrl+y") => {
                let at = Memory::ALL.iter().position(|m| *m == self.lock.memory).unwrap_or(0);
                self.lock.memory = Memory::ALL[(at + 1) % Memory::ALL.len()];
            }
            Key::Ctrl('k') if offers("ctrl+k") => {
                if let Some(secret) = self.new_secret() {
                    match (self.copy)(&secret, CLEAR_SECONDS) {
                        Ok(()) => (self.lock.copied, self.lock.problem) = (true, None),
                        Err(e) => self.lock.problem = Some(e),
                    }
                }
            }
            Key::Ctrl('t') if offers("ctrl+t") => self.lock.type_secret ^= true,
            Key::Ctrl('d') if offers("ctrl+d") => {
                self.lock = Lock { step: Step::Discard, ..Lock::default() };
            }
            Key::Ctrl('b') if offers("ctrl+b") => {
                if let Err(e) = self.dir.forget() {
                    self.lock.problem = Some(e.to_string());
                } else {
                    self.lock = Lock::default();
                }
            }
            Key::Up | Key::Down | Key::Tab | Key::BackTab if options > 0 => {
                let by = if matches!(key, Key::Down | Key::Tab) { 1 } else { options - 1 };
                self.lock.pick = (self.lock.pick + by) % options;
            }
            Key::Char(c @ '1'..='9') if options > 0 => self.point_lock(c as usize - '1' as usize),
            _ if options > 0 => {}
            _ => {
                self.lock.input.key(key);
            }
        }
    }

    /// Picks a line and goes on, for a click or its number.
    pub(crate) fn point_lock(&mut self, at: usize) {
        if at < self.lock_options().len() {
            self.lock.pick = at;
            self.submit_lock();
        }
    }

    /// Reads the file to restore from.
    pub(crate) fn restore_from(&mut self, path: &Path) {
        match read_backup(path) {
            Ok(text) => self.restore_text(text),
            Err(e) => self.lock.problem = Some(e.to_string()),
        }
    }

    pub(crate) fn restore_text(&mut self, text: String) {
        match Source::parse(&text) {
            Ok(source) => {
                let restore = Restore {
                    text,
                    setup: source.setup(),
                    profile_only: matches!(source, Source::Profile(_)),
                    paired_secret: None,
                };
                self.lock = Lock { step: Step::Master, restore: Some(restore), ..Lock::default() };
            }
            Err(e) => self.lock.problem = Some(e.to_string()),
        }
    }

    /// Only first-run onboarding can receive a paired vault. Never replaces an existing vault.
    pub fn can_pair_from_mac(&self) -> bool {
        self.session.is_none() && self.flow() == Flow::New && self.lock_step() == Step::Welcome
    }

    /// Uses the same restore flow as a backup file, with the optional second factor supplied in memory.
    pub fn receive_pairing(
        &mut self,
        backup: String,
        secret: Option<RecoverySecret>,
    ) -> std::result::Result<(), String> {
        if !self.can_pair_from_mac() {
            return Err("Return to first-run setup to pair with a Mac.".into());
        }
        let source = Source::parse(&backup).map_err(|e| e.to_string())?;
        if !matches!(source, Source::Backup(_)) {
            return Err("The Mac did not send a vault backup.".into());
        }
        let setup = source.setup();
        if (setup.profile.security_mode == SecurityMode::HighSecurity) != secret.is_some() {
            return Err("The transfer is missing the recovery secret or does not match this vault.".into());
        }
        let restore = Restore { text: backup, setup, profile_only: false, paired_secret: secret };
        self.lock = Lock { step: Step::Master, restore: Some(restore), ..Lock::default() };
        Ok(())
    }

    /// The profile and security mode of the vault being opened, restored or recovered.
    fn setup(&self) -> Result<ProfileFile, Error> {
        Ok(match &self.lock.restore {
            Some(restore) => restore.setup.clone(),
            None => match self.header_copy() {
                Some(copy) => copy.setup(),
                None => match self.dir.header()? {
                    Some(header) => header.setup(),
                    None => self.dir.remembered_header().ok_or(Error::NoVault)?.setup(),
                },
            },
        })
    }

    fn submit_lock(&mut self) {
        self.lock.problem = None;
        let step = self.lock_step();
        if self.lock_types() && self.lock.input.text().is_empty() {
            return;
        }
        match step {
            Step::Welcome if self.lock.pick == 0 => self.lock = Lock { step: Step::Security, ..Lock::default() },
            Step::Welcome if self.pair_receive && self.lock.pick == 1 => self.wants_pair = true,
            Step::Welcome if self.file_panels => self.wants_file = Some(Action::Restore),
            Step::Welcome => self.lock = Lock { step: Step::File, ..Lock::default() },
            Step::Security => {
                self.lock = Lock { step: Step::Master, high: self.lock.pick == 1, ..Lock::default() };
            }
            Step::File => match crate::dialogs::expand_home(self.lock.input.text()) {
                Ok(path) => self.restore_from(&path),
                Err(problem) => self.lock.problem = Some(problem),
            },
            Step::Master => {
                let flow = self.flow();
                if flow == Flow::New && self.lock.input.text().chars().count() < MIN_MASTER {
                    self.fail(format!("Use at least {MIN_MASTER} characters. Five or more random words is best."));
                    return;
                }
                self.lock.step = Step::Master;
                self.lock.master = Some(mem::take(&mut self.lock.input));
                // A profile file holds nothing to check the password against, and neither does a new vault.
                let unchecked = match (flow, &self.lock.restore) {
                    (Flow::New, _) => true,
                    (_, Some(restore)) => restore.profile_only,
                    _ => false,
                };
                if unchecked { self.lock.step = Step::Again } else { self.ask_secret_or_derive() }
            }
            Step::Again => {
                if self.lock.master.as_ref().is_none_or(|first| first.text() != self.lock.input.text()) {
                    self.fail("Those two don't match. Start again.".into());
                } else if self.flow() == Flow::Restore {
                    self.lock.input.clear();
                    self.ask_secret_or_derive();
                } else if self.lock.high {
                    self.lock.making = true;
                    self.lock.input.clear();
                    self.lock.made = Some(RecoverySecret::generate());
                    self.lock.step = Step::Record;
                } else {
                    self.lock.making = true;
                    self.lock.deriving = true;
                }
            }
            Step::Record => match RecoverySecret::parse(self.lock.input.text()) {
                Ok(typed) if Some(typed.reveal()) == self.lock.made.as_ref().map(RecoverySecret::reveal) => {
                    self.lock.deriving = true;
                }
                _ => {
                    self.lock.input.clear();
                    self.lock.problem = Some("That is not the secret above. Check what you wrote down.".into());
                }
            },
            Step::Secret => match RecoverySecret::parse(self.lock.input.text()) {
                Ok(_) => self.lock.deriving = true,
                Err(e) => {
                    self.lock.input.clear();
                    self.lock.problem = Some(e.to_string());
                }
            },
            Step::Discard => {
                if self.lock.input.text().trim() != DISCARD_WORD {
                    self.fail("Nothing was deleted.".into());
                    return;
                }
                // A damaged vault file must not leave the secret behind.
                let header = self.setup().ok().or_else(|| self.dir.remembered_header().map(|header| header.setup()));
                let profile = header.map(|setup| setup.profile.profile_id);
                let alone = self.next_vault().is_none();
                match self.dir.discard() {
                    Ok(()) => {
                        match profile {
                            Some(profile) => self.keeper.forget(&profile),
                            // Too damaged to say which was this vault's. With others here, none can go.
                            None if alone => self.keeper.forget_all(),
                            None => {}
                        }
                        self.device.forget(&self.vault);
                        self.lock = Lock::default();
                        self.refresh_vaults();
                        let gone = self.vault.clone();
                        if let Some(next) = self.known.iter().find(|name| **name != gone).cloned() {
                            self.switch_vault(&next);
                        }
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
        }
    }

    fn ask_secret_or_derive(&mut self) {
        if self.lock.restore.as_ref().is_some_and(|r| r.paired_secret.is_some()) {
            self.lock.deriving = true;
            return;
        }
        match self.setup().map(|setup| setup.profile) {
            Ok(profile) if profile.security_mode == SecurityMode::Standard => self.lock.deriving = true,
            Ok(_) if self.lock.type_secret => self.lock.step = Step::Secret,
            Ok(profile) => match self.keeper.load(&profile.profile_id) {
                Some(secret) => (self.lock.kept, self.lock.deriving) = (Some(secret), true),
                None => self.lock.step = Step::Secret,
            },
            Err(e) => self.fail(e.to_string()),
        }
    }

    /// Forgets a half-done entry after too long away, keeping what was chosen. Says whether there was one.
    pub(crate) fn restart_entry(&mut self) -> bool {
        let begun = matches!(self.lock.step, Step::Again | Step::Record | Step::Secret | Step::Discard)
            || self.lock.master.is_some()
            || !self.lock.input.text().is_empty();
        if begun {
            self.fail("Started again after 5 minutes without use.".into());
        }
        begun
    }

    /// Back to the password, keeping what was chosen.
    fn fail(&mut self, problem: String) {
        let Lock { high, memory, ask_every_time, restore, type_secret, .. } = mem::take(&mut self.lock);
        let step = Step::Master;
        let problem = Some(problem);
        self.lock = Lock { step, high, memory, ask_every_time, restore, type_secret, problem, ..Lock::default() };
    }

    /// The slow part of unlocking, and of anything else the screen says is being done.
    pub fn derive(&mut self) {
        self.derive_now();
        self.settle_palette();
    }

    fn derive_now(&mut self) {
        if let Some((job, master)) = self.job.take() {
            self.run_job(job, master);
            // Time spent here is not time away.
            self.last_key_ms = 0;
            return;
        }
        if let Some(reauth) = self.reauth.take() {
            self.verify(reauth);
            // Time spent here is not time away.
            self.last_key_ms = 0;
            return;
        }
        self.lock.deriving = false;
        // Anything written from here on is read again.
        self.read_at = Default::default();
        let typed = mem::take(&mut self.lock.input);
        let master = self.lock.master.take().unwrap_or_default();
        let secret = match self.lock.step {
            Step::Record => self.lock.made.take(),
            Step::Secret => RecoverySecret::parse(typed.text()).ok(),
            _ => self.lock.kept.take(),
        };
        let master = master.text();
        let flow = self.flow();
        match (self.lock.restore.take(), self.lock.making, flow) {
            (Some(restore), ..) => self.restore_now(restore, master, secret),
            (None, true, _) => self.make_vault(master, secret),
            (None, false, flow) => {
                if flow == Flow::Open && self.header_copy().is_some() {
                    let folder = self.dir.location();
                    if let Err(e) = sync::repair_header(Path::new(&folder), master, secret.as_ref()) {
                        return self.fail(format!("Could not put vault.json back: {e}"));
                    }
                }
                let keys = self.setup().and_then(|setup| Keys::derive(master, secret.as_ref(), &setup));
                match keys {
                    Ok(keys) if flow == Flow::Recover => match self.dir.recover(keys) {
                        Ok(session) => self.opened(session, "Brought back the vault this device kept", secret),
                        Err(e) => self.fail(e.to_string()),
                    },
                    Ok(keys) => self.unlock_with(keys, secret),
                    Err(e) => self.fail(e.to_string()),
                }
            }
        }
        // Time spent here is not time away.
        self.last_key_ms = 0;
    }

    fn restore_now(&mut self, restore: Restore, master: &str, secret: Option<RecoverySecret>) {
        let restored = Keys::derive(master, restore.paired_secret.as_ref().or(secret.as_ref()), &restore.setup)
            .and_then(|keys| {
                let source = Source::parse(&restore.text)?;
                let mut session = Session::restore(source, keys)?;
                // They have the file, so there is nothing to remind them of.
                let settings = Settings { profile_saved: true, ..session.settings() };
                session.set_settings(settings, self.now_ms())?;
                self.dir.create(&mut session)?;
                Ok(session)
            });
        match restored {
            Ok(session) => {
                if restore.paired_secret.is_some() {
                    self.lock.step = Step::Secret; // Treat a transferred secret like one entered during restore.
                }
                self.opened(session, "Restored", restore.paired_secret.or(secret));
            }
            Err(e) => {
                self.lock.restore = Some(restore);
                self.fail(e.to_string());
            }
        }
    }

    fn make_vault(&mut self, master: &str, secret: Option<RecoverySecret>) {
        let mode = if self.lock.high { SecurityMode::HighSecurity } else { SecurityMode::Standard };
        let setup = ProfileFile::new(mode, self.lock.memory);
        let settings = Settings { ask_for_secret: self.lock.high && self.lock.ask_every_time, ..Settings::default() };
        let made = Session::create(master, secret.as_ref(), &setup).and_then(|mut session| {
            session.set_settings(settings, self.now_ms())?;
            self.dir.create(&mut session)?;
            Ok(session)
        });
        match made {
            Ok(session) => self.opened(session, "Created", secret),
            Err(e) => self.fail(e.to_string()),
        }
    }

    pub fn unlock(&mut self, keys: Keys) {
        self.unlock_with(keys, None);
    }

    fn unlock_with(&mut self, keys: Keys, secret: Option<RecoverySecret>) {
        let words = keys.fingerprint();
        self.read_at = self.dir.stamp();
        match self.dir.open(keys) {
            Err(Error::WrongMaster) => {
                let kept = match &secret {
                    Some(_) => " or the recovery secret is not this vault's",
                    None => "",
                };
                self.fail(format!(
                    "Could not open the vault: wrong master password{kept}. What you typed gives \"{words}\"; if \
                     those are your words, the vault file was changed."
                ));
            }
            Err(e) => self.fail(e.to_string()),
            Ok(session) => self.opened(session, "Unlocked", secret),
        }
    }

    fn opened(&mut self, mut session: Session, how: &str, secret: Option<RecoverySecret>) {
        let (damaged, words) = (session.unreadable().len(), session.fingerprint());
        let (profile, settings) = (session.header().profile.profile_id.clone(), session.settings());
        let healed = session.take_restored() > 0;
        let manual = self.lock.type_secret;
        // Only a newly entered secret needs saving. A secret read from the store is already there.
        let entered = matches!(self.lock.step, Step::Secret | Step::Record);
        self.lock = Lock::default();
        self.session = Some(session);
        self.load_usage();
        self.device.remember(&self.vault);
        self.refresh_vaults();
        self.focus = crate::Focus::Prompt;
        if let Some(site) = &self.start_search {
            self.prompt = Input::new(site);
        }
        self.search_changed();
        if damaged > 0 {
            self.complain(format!("{damaged} damaged or newer files were left out."));
        } else {
            self.say(format!("{how}. Your fingerprint is {words}."));
        }
        if !manual {
            if settings.ask_for_secret {
                self.keeper.forget(&profile);
            } else if entered
                && let Some(secret) = secret
                && let Err(problem) = self.keeper.save(&profile, &secret)
            {
                self.complain(problem);
            }
        }
        if healed {
            self.dialog = Some(Dialog::healed());
        } else if !settings.profile_saved {
            self.dialog = Some(Dialog::save_profile());
        }
        self.sweep_files();
        self.settle_folder();
        // A palette that was unlocked shows its search; what the window would say waits for the window.
        if self.palette.is_some() {
            self.set_aside();
        }
    }
}
