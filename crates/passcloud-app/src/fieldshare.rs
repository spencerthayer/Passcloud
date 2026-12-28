//! Field-selective sharing (data architecture 13): the sheet where records and their fields are ticked, the
//! file it makes, and taking one in. The projection and its encryption are the core's.

use std::collections::BTreeSet;

use passcloud_core::{Chosen, Id, Item, MIN_SHARE_PASSPHRASE, Sensitivity, ShareError, open_share, passphrase};
use zeroize::Zeroizing;

use crate::{
    App,
    dialogs::Dialog,
    organize::date_of,
    pick::{Pick, Purpose},
    records::Pending,
    sheet::{Body, Control, Failed, Kind, Next},
    transfer::Export,
};

/// Words in a passphrase Passcloud makes: about 77 bits.
const WORDS: usize = 6;
const DAY_MS: u64 = 86_400_000;
const EXPIRY: [(&str, u64); 4] = [("never", 0), ("after 1 day", 1), ("after 7 days", 7), ("after 30 days", 30)];

struct Picked {
    record: Id,
    title: String,
    fields: BTreeSet<String>,
}

#[derive(Default)]
pub(crate) struct ShareDraft {
    records: Vec<Picked>,
    /// Typed by the user. Empty to have one made.
    passphrase: Zeroizing<String>,
    expires: usize,
}

/// A share that is ready to be made.
pub(crate) struct SharePlan {
    chosen: Vec<Chosen>,
    passphrase: Option<Zeroizing<String>>,
    days: u64,
}

impl ShareDraft {
    pub(crate) fn add(&mut self, item: &Item) {
        if !self.records.iter().any(|r| r.record == item.id) {
            self.records.push(Picked { record: item.id.clone(), title: item.title.clone(), fields: BTreeSet::new() });
        }
    }

    pub(crate) fn controls(&self, app: &App) -> Vec<Control> {
        let Some(session) = &app.session else { return Vec::new() };
        let note = |key: &str, text: &str| Control::new(key, Kind::Note, text);
        let mut all = vec![note(
            "note/top",
            "A separate file that holds only the fields you tick, locked with a passphrase. Send the two apart.",
        )];
        for (at, picked) in self.records.iter().enumerate() {
            let Some(item) = session.get(&picked.record) else { continue };
            let mut heading = Control::new(format!("record/{at}"), Kind::Heading, item.title.clone());
            heading.remove = self.records.len() > 1;
            all.push(heading);
            let mut name = Control::new(format!("name/{at}"), Kind::Text, "Called").value(&*picked.title);
            name.help = "The title in the share. Titles can hold details you have not ticked.".into();
            all.push(name);
            let defs = session.shareable(item);
            if defs.is_empty() {
                all.push(note(&format!("note/{at}"), "Nothing in this record can be shared. Files are not included."));
            }
            for def in defs {
                let mut c = Control::new(format!("field/{at}/{}", def.id), Kind::Check, def.label.clone());
                c.on = Some(picked.fields.contains(&def.id));
                c.depth = 1;
                all.push(c);
            }
        }
        all.push(Control::new("add", Kind::Button, "Add another record"));
        all.push(Control::new("lock", Kind::Heading, "Lock"));
        let mut typed = Control::new("passphrase", Kind::Text, "Passphrase").value(self.passphrase.as_str());
        typed.secret = true;
        typed.hint = "made for you".into();
        typed.help = format!("Leave it empty for {WORDS} random words, or type at least {MIN_SHARE_PASSPHRASE}.");
        all.push(typed);
        let mut expires = Control::new("expires", Kind::Select, "Expires").value(EXPIRY[self.expires].0);
        expires.options = EXPIRY.iter().map(|e| e.0.to_owned()).collect();
        all.push(expires);
        if self.expires > 0 {
            all.push(note(
                "note/expiry",
                "Advisory: Passcloud refuses to open it after that, but whoever has the passphrase and other \
                 software still can.",
            ));
        }
        all.push(Control::new("save", Kind::Button, "Create the share"));
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match key {
            "passphrase" => self.passphrase = Zeroizing::new(value.to_owned()),
            "expires" => self.expires = EXPIRY.iter().position(|e| e.0 == value).unwrap_or(0),
            _ => {
                if let Some(picked) =
                    key.strip_prefix("name/").and_then(|at| self.records.get_mut(at.parse::<usize>().ok()?))
                {
                    picked.title = value.into();
                }
            }
        }
    }

    pub(crate) fn check(&mut self, key: &str) {
        let Some((at, field)) = key.strip_prefix("field/").and_then(|rest| rest.split_once('/')) else { return };
        let Some(picked) = at.parse::<usize>().ok().and_then(|at| self.records.get_mut(at)) else { return };
        if !picked.fields.remove(field) {
            picked.fields.insert(field.to_owned());
        }
    }

    pub(crate) fn remove(&mut self, key: &str) {
        if let Some(at) = key.strip_prefix("record/").and_then(|at| at.parse::<usize>().ok())
            && at < self.records.len()
        {
            self.records.remove(at);
        }
    }

    pub(crate) fn press(&mut self, _: &mut App, key: &str) -> Next {
        if key == "add" {
            let taken = self.records.iter().map(|r| r.record.clone()).collect();
            return Next::over(Dialog::Pick(Pick::new(Purpose::ShareRecord(taken))));
        }
        Next::Stay
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let chosen: Vec<Chosen> = self
            .records
            .iter()
            .filter(|picked| !picked.fields.is_empty())
            .map(|picked| Chosen {
                record: picked.record.clone(),
                title: picked.title.clone(),
                fields: picked.fields.iter().cloned().collect(),
            })
            .collect();
        if chosen.is_empty() {
            return Err(ShareError::Nothing.to_string().into());
        }
        let typed = self.passphrase.as_str();
        if !typed.is_empty() && typed.chars().count() < MIN_SHARE_PASSPHRASE {
            return Err(ShareError::ShortPassphrase.to_string().into());
        }
        let plan = SharePlan {
            passphrase: (!typed.is_empty()).then(|| self.passphrase.clone()),
            days: EXPIRY[self.expires].1,
            chosen,
        };
        let session = app.session.as_ref().ok_or("Locked.")?;
        let asks = plan.chosen.iter().any(|choice| {
            session.get(&choice.record).is_some_and(|item| {
                let defs = session.shareable(item);
                defs.iter().any(|d| d.sensitivity() >= Sensitivity::Restricted && choice.fields.contains(&d.id))
            })
        });
        if asks {
            app.ask_again(Pending::Share(Box::new(plan)));
            return Ok(());
        }
        app.make_share(plan).map_err(Into::into)
    }
}

impl App {
    /// The share sheet, with the open record in it.
    pub(crate) fn open_share_sheet(&mut self) {
        let Some(item) = self.item() else { return };
        let mut draft = ShareDraft::default();
        draft.add(item);
        self.open_sheet(Body::Share(Box::new(draft)));
    }

    /// Makes the file, shows the passphrase once, and writes the file out.
    pub(crate) fn make_share(&mut self, plan: SharePlan) -> Result<(), String> {
        let (now, today) = (self.now_ms(), self.today());
        let secret = match plan.passphrase {
            Some(typed) => typed,
            None => passphrase(WORDS, "-", false).map_err(|e| e.to_string())?,
        };
        let session = self.session.as_ref().ok_or("Locked.")?;
        let expires = (plan.days > 0).then(|| now + plan.days * DAY_MS);
        let text =
            session.share(&plan.chosen, &secret, expires, now, self.this_year, today).map_err(|e| e.to_string())?;
        for choice in &plan.chosen {
            self.used(&choice.record, None, passcloud_core::Action::Export);
        }
        self.dialog = Some(Dialog::share_passphrase(secret));
        self.deliver(Export::Share(Zeroizing::new(text)));
        Ok(())
    }

    /// Opens a share with its passphrase, and asks before adding what it holds.
    pub(crate) fn read_share(&mut self, text: &str, secret: &str) -> Result<(), String> {
        let share = open_share(text, secret, self.now_ms()).map_err(|e| match e {
            ShareError::Expired(until) => format!("That share expired on {}.", date_of(until)),
            other => other.to_string(),
        })?;
        let mut lines: Vec<String> = share
            .records
            .iter()
            .map(|record| {
                let fields: Vec<&str> = record.fields.iter().map(|f| f.def.label.as_str()).collect();
                format!("{}: {}", record.title, fields.join(", "))
            })
            .collect();
        if let Some(until) = share.expires {
            lines.push(format!("The sender meant it to lapse on {}. What you add stays.", date_of(until)));
        }
        let items = share.records.iter().map(passcloud_core::SharedRecord::to_item).collect();
        self.dialog = Some(Dialog::add_shared(lines.join("\n"), items));
        Ok(())
    }

    pub(crate) fn add_shared(&mut self, items: &[Item]) {
        for item in items {
            if !self.store(item.clone()) {
                return;
            }
        }
        self.search_changed();
        if let Some(item) = items.first() {
            self.show_record(&item.id);
        }
        let n = items.len();
        self.say(format!("Added {n} shared {}.", if n == 1 { "record" } else { "records" }));
    }
}
