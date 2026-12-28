//! The security dashboard over [`passcloud_core::Session::health`], and the sheet that sets what counts as a
//! problem. The policy and the approved findings are in the vault, so every device agrees.

use passcloud_core::{Exception, Finding, Id, Policy, Report};

use crate::{
    App,
    dialogs::Dialog,
    pick::{Pick, Purpose},
    sheet::{Body, Control, Failed, Kind},
};

impl App {
    pub(crate) fn report(&self) -> Option<Report> {
        let session = self.session.as_ref()?;
        Some(session.health(&session.policy(), &self.usage.last_uses(), self.now_ms()))
    }

    pub(crate) fn open_dashboard(&mut self) {
        // Other programs may have noted uses since unlocking.
        self.load_usage();
        if let Some(report) = self.report() {
            self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Health(Box::new(report)))));
        }
    }

    /// Approves a finding, or takes the approval back.
    pub(crate) fn dismiss(&mut self, finding: &Finding, dismissed: bool) {
        let now = self.now_ms();
        let Some(session) = &mut self.session else { return };
        let exact = Exception { record: finding.record.clone(), field: finding.field.clone(), kind: finding.kind };
        // Taking it back means every approval that covers it, the whole record's too.
        let all: Vec<Exception> = if dismissed {
            vec![exact]
        } else {
            let covers = |e: &Exception| {
                e.record == exact.record && e.kind == exact.kind && (e.field.is_none() || e.field == exact.field)
            };
            session.policy().exceptions.into_iter().filter(covers).collect()
        };
        let change =
            |settings: &mut passcloud_core::Settings| all.iter().for_each(|e| settings.set_exception(e, dismissed));
        if let Err(e) = self.dir.save_settings(session, change, now) {
            return self.complain(e.to_string());
        }
        self.say(if dismissed { "Dismissed it." } else { "It counts again." });
    }

    /// Opens the record a finding is about, on the field it names.
    pub(crate) fn open_finding(&mut self, record: &Id, field: Option<&str>) {
        self.close_dialogs();
        self.show_record(record);
        // `servers[1].password` is in the field `servers`.
        if let Some(top) = field.and_then(|path| path.split(['.', '[']).next())
            && self.line_ids().iter().any(|id| id == top)
        {
            self.line = Some(top.to_owned());
        }
    }

    pub(crate) fn open_policy(&mut self) {
        let Some(session) = &self.session else { return };
        let draft = PolicyDraft::new(&session.policy());
        if let Some(open) = self.dialog.take() {
            self.below.push(open);
        }
        self.open_sheet(Body::Policy(Box::new(draft)));
    }
}

/// What a number of the policy is, what it says, and how to get and set it.
struct Number {
    key: &'static str,
    label: &'static str,
    get: fn(&Policy) -> Option<u32>,
    set: fn(&mut Policy, Option<u32>),
}

const NUMBERS: [Number; 8] = [
    Number {
        key: "minPasswordBits",
        label: "Weak below (bits)",
        get: |p| Some(p.min_password_bits),
        set: |p, n| p.min_password_bits = n.unwrap_or(0),
    },
    Number {
        key: "passwordMaxAgeDays",
        label: "Old after (days)",
        get: |p| p.password_max_age_days,
        set: |p, n| p.password_max_age_days = n,
    },
    Number {
        key: "expiryWarningDays",
        label: "Warn of expiry (days)",
        get: |p| Some(p.expiry_warning_days),
        set: |p, n| p.expiry_warning_days = n.unwrap_or(0),
    },
    Number {
        key: "certificateWarningDays",
        label: "Certificates (days)",
        get: |p| Some(p.certificate_warning_days),
        set: |p, n| p.certificate_warning_days = n.unwrap_or(0),
    },
    Number {
        key: "unusedDays",
        label: "Unused after (days)",
        get: |p| Some(p.unused_days),
        set: |p, n| p.unused_days = n.unwrap_or(0),
    },
    Number {
        key: "minRsaBits",
        label: "Least RSA bits",
        get: |p| Some(p.min_rsa_bits),
        set: |p, n| p.min_rsa_bits = n.unwrap_or(0),
    },
    Number {
        key: "minEcBits",
        label: "Least EC bits",
        get: |p| Some(p.min_ec_bits),
        set: |p, n| p.min_ec_bits = n.unwrap_or(0),
    },
    Number {
        key: "maxScopes",
        label: "Most token scopes",
        get: |p| Some(p.max_scopes),
        set: |p, n| p.max_scopes = n.unwrap_or(0),
    },
];

/// A list of the policy, typed with commas between.
struct Words {
    key: &'static str,
    label: &'static str,
    of: fn(&mut Policy) -> &mut Vec<String>,
}

const WORDS: [Words; 5] = [
    Words { key: "weakAlgorithms", label: "Weak algorithms", of: |p| &mut p.weak_algorithms },
    Words { key: "insecureSchemes", label: "Insecure schemes", of: |p| &mut p.insecure_schemes },
    Words { key: "orphanSchemas", label: "Orphan if unlinked", of: |p| &mut p.orphan_schemas },
    Words { key: "passkeySites", label: "Passkey sites", of: |p| &mut p.passkey_sites },
    Words { key: "broadScopes", label: "Broad scopes", of: |p| &mut p.broad_scopes },
];

/// The policy as typed.
pub(crate) struct PolicyDraft {
    numbers: [String; NUMBERS.len()],
    words: [String; WORDS.len()],
    /// `api-credential=90, ssh-key=365`.
    rotation: String,
}

impl PolicyDraft {
    fn new(policy: &Policy) -> Self {
        let mut held = policy.clone();
        Self {
            numbers: NUMBERS.map(|n| (n.get)(policy).map(|v| v.to_string()).unwrap_or_default()),
            words: WORDS.map(|w| (w.of)(&mut held).join(", ")),
            rotation: policy
                .rotation_days
                .iter()
                .map(|(schema, days)| format!("{schema}={days}"))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    pub(crate) fn controls(&self) -> Vec<Control> {
        let mut all = Vec::new();
        for (number, typed) in NUMBERS.iter().zip(&self.numbers) {
            let mut c = Control::new(number.key, Kind::Number, number.label).value(&**typed);
            if number.key == "passwordMaxAgeDays" {
                c.hint = "never".into();
            }
            all.push(c);
        }
        let mut rotation = Control::new("rotation", Kind::Text, "Rotate every (days)").value(&*self.rotation);
        rotation.hint = "api-credential=90".into();
        rotation.help = "A collection's ID and its days, with commas between.".into();
        all.push(rotation);
        for (words, typed) in WORDS.iter().zip(&self.words) {
            all.push(Control::new(words.key, Kind::Area, words.label).value(&**typed));
        }
        all.extend([
            Control::new("reset", Kind::Button, "Use the defaults"),
            Control::new("save", Kind::Button, "Save policy"),
        ]);
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        if let Some(at) = NUMBERS.iter().position(|n| n.key == key) {
            self.numbers[at] = value.into();
        } else if let Some(at) = WORDS.iter().position(|w| w.key == key) {
            self.words[at] = value.into();
        } else if key == "rotation" {
            self.rotation = value.into();
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new(&Policy::default());
    }

    fn build(&self) -> Result<Policy, Failed> {
        let mut policy = Policy::default();
        let wrong = |key: &str, why: &str| Failed {
            problem: why.to_owned(),
            fields: [(key.to_owned(), why.to_owned())].into(),
        };
        for (number, typed) in NUMBERS.iter().zip(&self.numbers) {
            let typed = typed.trim();
            let value = (!typed.is_empty())
                .then(|| typed.parse::<u32>())
                .transpose()
                .map_err(|_| wrong(number.key, "Type a whole number."))?;
            if value.is_none() && number.key != "passwordMaxAgeDays" {
                return Err(wrong(number.key, "Type a whole number."));
            }
            (number.set)(&mut policy, value);
        }
        let split = |typed: &str| {
            typed.split([',', '\n']).map(str::trim).filter(|w| !w.is_empty()).map(str::to_owned).collect()
        };
        for (words, typed) in WORDS.iter().zip(&self.words) {
            *(words.of)(&mut policy) = split(typed);
        }
        policy.rotation_days.clear();
        for entry in self.rotation.split([',', '\n']).map(str::trim).filter(|e| !e.is_empty()) {
            let parsed =
                entry.split_once('=').and_then(|(schema, days)| Some((schema.trim(), days.trim().parse().ok()?)));
            let Some((schema, days)) = parsed else {
                return Err(wrong("rotation", "Write each as collection=days."));
            };
            policy.rotation_days.insert(schema.to_owned(), days);
        }
        Ok(policy)
    }

    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        let policy = self.build()?;
        let now = app.now_ms();
        let session = app.session.as_mut().ok_or("Locked.")?;
        app.dir.save_settings(session, |settings| settings.set_policy(&policy), now).map_err(|e| e.to_string())?;
        // The dashboard underneath judges by the new policy.
        let report = app.report();
        if let (Some(Dialog::Pick(list)), Some(report)) = (app.below.last_mut(), report) {
            list.purpose = Purpose::Health(Box::new(report));
            list.pick = 0;
        }
        app.say("Saved the security policy.");
        Ok(())
    }
}
