//! Looking closely at a value or a version: large type with the place of each character, a QR code or barcode
//! made on this device, and what differs between an earlier version and now.
//!
//! Each is a list dialog, which the terminal paints as it is and an app with a page draws properly. Asking for
//! one is asking to see the value, so it asks again for what a reveal would.

use passcloud_core::{Action as Verb, Display, FieldDef, FieldValue, Sensitivity};
use zeroize::Zeroizing;

use crate::{
    App, Focus,
    codes::Code,
    dialogs::Dialog,
    organize::date_of,
    pick::{Pick, Purpose},
    present::{Ctx, MASK, concealed, copy_value, line_diff, otp, stored, text_lines},
    records::Pending,
    shape::{self, Shape},
};

/// How a value is being looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Large,
    Qr,
    Barcode,
}

impl Look {
    pub fn title(self) -> &'static str {
        match self {
            Self::Large => "Large type",
            Self::Qr => "QR code",
            Self::Barcode => "Barcode",
        }
    }
}

/// What a character is, to tell look-alikes apart.
pub(crate) fn kind_of(c: char) -> &'static str {
    match c {
        c if c.is_numeric() => "digit",
        c if c.is_uppercase() => "upper case",
        c if c.is_lowercase() => "lower case",
        c if c.is_alphabetic() => "letter",
        ' ' => "space",
        c if c.is_whitespace() => "line break or tab",
        _ => "symbol",
    }
}

/// Characters of a Wi-Fi code that would end a part of it.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One line of a comparison: the field it is of, the text, and `add`, `del` or neither.
pub(crate) struct Difference {
    pub field: String,
    pub text: String,
    pub tone: &'static str,
}

impl App {
    /// The field to look at: the live line, else the password, else the first secret or value there is. `None`
    /// is the password of the password block.
    fn target(&self) -> Option<Option<String>> {
        if self.focus == Focus::Recipe
            && let Some(line) = &self.line
        {
            return Some(Some(line.clone()));
        }
        if self.password().is_some() {
            return Some(None);
        }
        let item = self.item()?;
        let shown = self.fields();
        let defs = self.session.as_ref()?.defs(item);
        let usable: Vec<&FieldDef> = shown
            .iter()
            .filter(|view| view.copy)
            .filter_map(|view| defs.iter().find(|d| d.id == view.id))
            .filter(|def| !matches!(shape::shape(def), Shape::Files { .. }))
            .collect();
        usable.iter().find(|d| d.is_secret()).or_else(|| usable.first()).map(|d| Some(d.id.clone()))
    }

    fn definition(&self, id: &str) -> Option<FieldDef> {
        self.session.as_ref()?.defs(self.item()?).into_iter().find(|d| d.id == id)
    }

    /// The text to look at, and what it is called.
    pub(crate) fn looked_at(&self, look: Look, field: Option<&str>) -> Result<(String, Zeroizing<String>), String> {
        let Some(id) = field else {
            let password = self.password().ok_or("There is no password here.")?;
            return Ok(("Password".into(), password.map_err(|e| e.to_string())?));
        };
        let def = self.definition(id).ok_or("That field is gone.")?;
        if def.sensitivity() >= Sensitivity::OperationOnly || look != Look::Large && !def.copyable() {
            return Err(format!("{} can't be shown.", def.label));
        }
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return Err("Locked.".into()) };
        let ctx = Ctx { session, item, today: self.today(), now_ms: self.now_ms(), this_year: self.this_year };
        if look == Look::Qr && def.display() == Display::Otp {
            // The address an authenticator app takes, rather than the code of the moment.
            let otp = otp(item, &def).ok_or("Not a valid one-time code secret.")?;
            return Ok((def.label, otp.to_uri()));
        }
        let value = copy_value(&ctx, &def)?;
        if look == Look::Qr && def.kind == "wi-fi-credential" {
            let defs = session.defs(item);
            let of = |kind: &str| {
                let id = &defs.iter().find(|d| d.kind == kind)?.id;
                stored(item, id)?.as_str().filter(|s| !s.is_empty())
            };
            if let Some(network) = of("wi-fi-ssid") {
                let security = match of("wi-fi-authentication") {
                    Some("Open") => "nopass",
                    Some("WEP") => "WEP",
                    _ => "WPA",
                };
                let code = format!("WIFI:T:{security};S:{};P:{};;", escape(network), escape(&value));
                return Ok((format!("Join {network}"), Zeroizing::new(code)));
            }
        }
        Ok((def.label, value))
    }

    /// Opens a closer look at the live field or the password.
    pub(crate) fn look(&mut self, look: Look) {
        let Some(field) = self.target() else { return self.complain("There is nothing to show.") };
        self.look_at(look, field);
    }

    pub(crate) fn look_at(&mut self, look: Look, field: Option<String>) {
        let restricted = field
            .as_deref()
            .and_then(|id| self.definition(id))
            .is_some_and(|d| d.sensitivity() >= Sensitivity::Restricted);
        if restricted && !self.is_verified() {
            return self.ask_again(Pending::Look(look, field));
        }
        match self.looked_at(look, field.as_deref()) {
            Ok((_, value)) => {
                if look != Look::Large && self.code_of(look, &value).is_none() {
                    return self.complain(match look {
                        Look::Barcode => "A barcode takes up to 64 plain characters.",
                        _ => "That is too long for a QR code.",
                    });
                }
                if let Some(id) = self.item().map(|item| item.id.clone()) {
                    self.used(&id, field.as_deref().or(Some("password")), Verb::Reveal);
                }
                self.dialog = Some(Dialog::Pick(Pick::new(Purpose::Look(look, field))));
            }
            Err(problem) => self.complain(problem),
        }
    }

    pub(crate) fn code_of(&self, look: Look, value: &str) -> Option<Code> {
        match look {
            Look::Large => None,
            Look::Qr => Code::qr(value),
            Look::Barcode => Code::barcode(value),
        }
    }

    /// What differs between version `at` of the open record, newest first, and the record now. Hidden values
    /// are masked unless the versions are on show; ones that ask again stay masked until typed for.
    pub(crate) fn differences(&self, at: usize) -> Vec<Difference> {
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return Vec::new() };
        let Some(version) = item.history.get(at) else { return Vec::new() };
        let defs = session.defs(item);
        let mut all = Vec::new();
        let mut put = |field: &str, lines: Vec<String>| {
            all.extend(lines.into_iter().map(|text| {
                let tone = match text.as_bytes().first() {
                    Some(b'+') => "add",
                    Some(b'-') => "del",
                    _ => "",
                };
                Difference { field: field.to_owned(), text, tone }
            }));
        };
        if version.title != item.title {
            put("Title", line_diff(&version.title, &item.title));
        }
        let mut ids: Vec<&str> = Vec::new();
        for field in item.fields.iter().chain(&version.fields) {
            if ids.contains(&field.id.as_str()) {
                continue;
            }
            ids.push(&field.id);
            let held =
                |fields: &[passcloud_core::Field]| fields.iter().find(|f| f.id == field.id).map(|f| f.value.clone());
            let (was, now) = (held(&version.fields), held(&item.fields));
            if was == now {
                continue;
            }
            let def = defs.iter().find(|d| d.id == field.id);
            let label = def.map_or(field.id.as_str(), |d| d.label.as_str());
            let restricted = def.is_some_and(|d| d.sensitivity() >= Sensitivity::Restricted);
            let hidden = def.is_none_or(|d| concealed(d) || d.is_secret());
            let text = |value: &Option<FieldValue>| -> Zeroizing<String> {
                Zeroizing::new(match value {
                    None => String::new(),
                    Some(_) if hidden && (!self.shown || restricted && !self.is_verified()) => MASK.into(),
                    Some(FieldValue::Stored { value }) => text_lines(value.reveal()),
                    Some(made @ FieldValue::Derived { .. }) => made
                        .resolve(session.root(), self.this_year)
                        .map(|text| text.to_string())
                        .unwrap_or_else(|e| e.to_string()),
                    Some(FieldValue::Reference { to }) => to
                        .iter()
                        .map(|l| session.get(&l.item).map_or("A record that is gone", |i| i.title.as_str()).to_owned())
                        .collect::<Vec<_>>()
                        .join("\n"),
                })
            };
            let (was, now) = (text(&was), text(&now));
            // Two masks are alike, though what they hide is not.
            let lines =
                if was == now { vec![format!("- {}", &*was), format!("+ {}", &*now)] } else { line_diff(&was, &now) };
            put(label, lines);
        }
        all
    }

    /// The day of version `at`, for the heading of a comparison.
    pub(crate) fn version_day(&self, at: usize) -> String {
        self.item().and_then(|item| item.history.get(at)).map(|v| date_of(v.updated.ms)).unwrap_or_default()
    }
}
