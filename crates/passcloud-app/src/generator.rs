//! The generator sheet: passwords, passphrases, PINs, tokens and recovery codes, with their options.

use passcloud_core::{Characters, Encoding, passphrase, password, pin, recovery_codes, token};
use zeroize::Zeroizing;

use crate::{
    App,
    dialogs::Dialog,
    sheet::{Control, Failed, Kind},
};

/// How the generator is set. One sheet's choices are where the next one starts.
#[derive(Clone)]
pub(crate) struct Generator {
    length: usize,
    characters: Characters,
    words: usize,
    separator: String,
    capitalize: bool,
    pin: usize,
    bits: usize,
    encoding: Encoding,
    codes: usize,
    code_length: usize,
}

impl Default for Generator {
    fn default() -> Self {
        Self {
            length: 20,
            characters: Characters::default(),
            words: 5,
            separator: "-".into(),
            capitalize: false,
            pin: 6,
            bits: 256,
            encoding: Encoding::Base64Url,
            codes: 10,
            code_length: 10,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Password,
    Passphrase,
    Pin,
    Token,
    /// A set of recovery codes.
    Codes,
}

impl Sort {
    const CHOICES: [(Self, &'static str); 4] =
        [(Self::Password, "password"), (Self::Passphrase, "passphrase"), (Self::Pin, "PIN"), (Self::Token, "token")];

    /// What a field type asks for first.
    pub(crate) fn of(kind: &str) -> Self {
        match kind {
            "passphrase" => Self::Passphrase,
            "pin" => Self::Pin,
            "password" | "application-password" | "wi-fi-credential" => Self::Password,
            _ => Self::Token,
        }
    }
}

const ENCODINGS: [(Encoding, &str); 3] =
    [(Encoding::Hex, "hex"), (Encoding::Base32, "base32"), (Encoding::Base64Url, "base64url")];

pub(crate) struct GeneratorDraft {
    /// The control of the sheet underneath that takes what is made.
    target: String,
    sort: Sort,
    options: Generator,
    /// One value, or a set of codes. Empty when the options can't make any.
    made: Vec<Zeroizing<String>>,
    problem: Option<String>,
}

impl GeneratorDraft {
    pub(crate) fn new(app: &App, target: String, sort: Sort) -> Self {
        let mut draft = Self { target, sort, options: app.generator.clone(), made: Vec::new(), problem: None };
        draft.make();
        draft
    }

    pub(crate) fn heading(&self) -> String {
        if self.sort == Sort::Codes { "Recovery codes".into() } else { "Generator".into() }
    }

    pub(crate) fn make(&mut self) {
        let o = &self.options;
        let made = match self.sort {
            Sort::Password => password(o.length, &o.characters).map(|made| vec![made]),
            Sort::Passphrase => passphrase(o.words, &o.separator, o.capitalize).map(|made| vec![made]),
            Sort::Pin => pin(o.pin).map(|made| vec![made]),
            Sort::Token => token(o.bits, o.encoding).map(|made| vec![made]),
            Sort::Codes => recovery_codes(o.codes, o.code_length),
        };
        (self.made, self.problem) = match made {
            Ok(made) => (made, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
    }

    pub(crate) fn controls(&self) -> Vec<Control> {
        let o = &self.options;
        let slider = |key: &str, label: &str, value: usize, min: usize, max: usize| {
            let mut c = Control::new(key, Kind::Slider, label).value(value.to_string());
            c.range = Some([min as f64, max as f64, 1.0]);
            c
        };
        let toggle = |key: &str, label: &str, on: bool| {
            let mut c = Control::new(key, Kind::Toggle, label).value(if on { "yes" } else { "no" });
            c.on = Some(on);
            c
        };
        let radio = |key: &str, label: &str, value: &str, options: &[&str]| {
            let mut c = Control::new(key, Kind::Radio, label).value(value);
            c.options = options.iter().map(|s| (*s).into()).collect();
            c
        };
        let mut made =
            Control::new("made", Kind::Readonly, if self.sort == Sort::Codes { "New codes" } else { "New value" });
        made.secret = true;
        made.value = self.made.iter().map(|one| one.as_str()).collect::<Vec<_>>().join("  ");
        made.error = self.problem.clone();
        let mut all = vec![made];
        if self.sort != Sort::Codes {
            let chosen = Sort::CHOICES.iter().find(|(sort, _)| *sort == self.sort).map_or("", |(_, name)| name);
            all.push(radio("sort", "Make a", chosen, &Sort::CHOICES.map(|(_, name)| name)));
        }
        match self.sort {
            Sort::Password => {
                let mut exclude = Control::new("exclude", Kind::Text, "Leave out").value(&*o.characters.exclude);
                exclude.hint = "Il1O0".into();
                all.extend([
                    slider("length", "Length", o.length, 8, 128),
                    toggle("lowercase", "a-z", o.characters.lowercase),
                    toggle("uppercase", "A-Z", o.characters.uppercase),
                    toggle("digits", "0-9", o.characters.digits),
                    toggle("symbols", "Symbols", o.characters.symbols),
                    exclude,
                ]);
            }
            Sort::Passphrase => all.extend([
                slider("words", "Words", o.words, 3, 12),
                Control::new("separator", Kind::Text, "Between").value(&*o.separator),
                toggle("capitalize", "Capitals", o.capitalize),
            ]),
            Sort::Pin => all.push(slider("pin", "Digits", o.pin, 3, 32)),
            Sort::Token => {
                let bits = ["128", "192", "256", "384", "512"];
                let encoding = ENCODINGS.iter().find(|(e, _)| *e == o.encoding).map_or("", |(_, name)| name);
                all.extend([
                    radio("bits", "Bits", &o.bits.to_string(), &bits),
                    radio("encoding", "Written as", encoding, &ENCODINGS.map(|(_, name)| name)),
                ]);
            }
            Sort::Codes => all.extend([
                slider("codes", "How many", o.codes, 1, 30),
                slider("codeLength", "Length", o.code_length, 8, 32),
            ]),
        }
        all.extend([Control::new("again", Kind::Button, "Make another"), Control::new("save", Kind::Button, "Use it")]);
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        // A slider reports `12` or `12.0`.
        let number = |old: usize| value.parse::<f64>().map_or(old, |n| n.max(0.0) as usize);
        let on = value == "true";
        let o = &mut self.options;
        match key {
            "sort" => {
                if let Some((sort, _)) = Sort::CHOICES.iter().find(|(_, name)| *name == value) {
                    self.sort = *sort;
                }
            }
            "length" => o.length = number(o.length),
            "lowercase" => o.characters.lowercase = on,
            "uppercase" => o.characters.uppercase = on,
            "digits" => o.characters.digits = on,
            "symbols" => o.characters.symbols = on,
            "exclude" => o.characters.exclude = value.into(),
            "words" => o.words = number(o.words),
            "separator" => o.separator = value.into(),
            "capitalize" => o.capitalize = on,
            "pin" => o.pin = number(o.pin),
            "bits" => o.bits = number(o.bits),
            "encoding" => {
                if let Some((encoding, _)) = ENCODINGS.iter().find(|(_, name)| *name == value) {
                    o.encoding = *encoding;
                }
            }
            "codes" => o.codes = number(o.codes),
            "codeLength" => o.code_length = number(o.code_length),
            _ => return,
        }
        self.make();
    }

    /// Puts what was made into the sheet underneath.
    pub(crate) fn save(&mut self, app: &mut App) -> Result<(), Failed> {
        if self.made.is_empty() {
            return Err(self.problem.clone().unwrap_or_else(|| "Nothing was made.".into()).into());
        }
        let Some(Dialog::Sheet(mut parent)) = app.below.pop() else { return Err("Nothing to put it in.".into()) };
        parent.generated(app, &self.target, &self.made);
        app.below.push(Dialog::Sheet(parent));
        app.generator = self.options.clone();
        Ok(())
    }
}
