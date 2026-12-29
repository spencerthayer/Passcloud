//! The generator sheet: passwords, passphrases, PINs, tokens and recovery codes, with their options.

use passcloud_core::{Characters, Encoding, passphrase, password, pin, recovery_codes, token};
use zeroize::Zeroizing;

use crate::{
    App,
    dialogs::Dialog,
    sheet::{Control, Failed, Kind},
};

#[derive(Clone)]
struct Size {
    text: String,
    min: usize,
    max: usize,
}

impl Size {
    fn new(value: usize, min: usize, max: usize) -> Self {
        Self { text: value.to_string(), min, max }
    }

    fn value(&self) -> Result<usize, String> {
        self.text
            .parse::<usize>()
            .ok()
            .filter(|n| (self.min..=self.max).contains(n))
            .ok_or_else(|| format!("Enter a whole number from {} to {}.", self.min, self.max))
    }

    fn control(&self, key: &str, label: &str) -> Control {
        let mut control = Control::new(key, Kind::Number, label).value(&self.text);
        control.range = Some([self.min as f64, self.max as f64, 1.0]);
        control.error = self.value().err();
        control
    }
}

/// How the generator is set. One sheet's choices are where the next one starts.
#[derive(Clone)]
pub(crate) struct Generator {
    length: Size,
    characters: Characters,
    words: Size,
    separator: String,
    capitalize: bool,
    pin: Size,
    bits: usize,
    encoding: Encoding,
    codes: Size,
    code_length: Size,
}

impl Default for Generator {
    fn default() -> Self {
        Self {
            length: Size::new(20, 8, 128),
            characters: Characters::default(),
            words: Size::new(5, 3, 12),
            separator: "-".into(),
            capitalize: false,
            pin: Size::new(6, 3, 32),
            bits: 256,
            encoding: Encoding::Base64Url,
            codes: Size::new(10, 1, 30),
            code_length: Size::new(10, 8, 32),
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
        let make = || -> Result<_, String> {
            let made = match self.sort {
                Sort::Password => password(o.length.value()?, &o.characters).map(|made| vec![made]),
                Sort::Passphrase => passphrase(o.words.value()?, &o.separator, o.capitalize).map(|made| vec![made]),
                Sort::Pin => pin(o.pin.value()?).map(|made| vec![made]),
                Sort::Token => token(o.bits, o.encoding).map(|made| vec![made]),
                Sort::Codes => recovery_codes(o.codes.value()?, o.code_length.value()?),
            };
            made.map_err(|e| e.to_string())
        };
        (self.made, self.problem) = match make() {
            Ok(made) => (made, None),
            Err(e) => (Vec::new(), Some(e)),
        };
    }

    pub(crate) fn controls(&self) -> Vec<Control> {
        let o = &self.options;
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
                    o.length.control("length", "Length"),
                    toggle("lowercase", "a-z", o.characters.lowercase),
                    toggle("uppercase", "A-Z", o.characters.uppercase),
                    toggle("digits", "0-9", o.characters.digits),
                    toggle("symbols", "Symbols", o.characters.symbols),
                    exclude,
                ]);
            }
            Sort::Passphrase => all.extend([
                o.words.control("words", "Words"),
                Control::new("separator", Kind::Text, "Between").value(&*o.separator),
                toggle("capitalize", "Capitals", o.capitalize),
            ]),
            Sort::Pin => all.push(o.pin.control("pin", "Digits")),
            Sort::Token => {
                let bits = ["128", "192", "256", "384", "512"];
                let encoding = ENCODINGS.iter().find(|(e, _)| *e == o.encoding).map_or("", |(_, name)| name);
                all.extend([
                    radio("bits", "Bits", &o.bits.to_string(), &bits),
                    radio("encoding", "Written as", encoding, &ENCODINGS.map(|(_, name)| name)),
                ]);
            }
            Sort::Codes => {
                all.extend([o.codes.control("codes", "How many"), o.code_length.control("codeLength", "Length")])
            }
        }
        all.extend([Control::new("again", Kind::Button, "Make another"), Control::new("save", Kind::Button, "Use it")]);
        all
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        let on = value == "true";
        let o = &mut self.options;
        match key {
            "sort" => {
                if let Some((sort, _)) = Sort::CHOICES.iter().find(|(_, name)| *name == value) {
                    self.sort = *sort;
                }
            }
            "length" => o.length.text = value.into(),
            "lowercase" => o.characters.lowercase = on,
            "uppercase" => o.characters.uppercase = on,
            "digits" => o.characters.digits = on,
            "symbols" => o.characters.symbols = on,
            "exclude" => o.characters.exclude = value.into(),
            "words" => o.words.text = value.into(),
            "separator" => o.separator = value.into(),
            "capitalize" => o.capitalize = on,
            "pin" => o.pin.text = value.into(),
            "bits" => {
                if let Ok(bits) = value.parse() {
                    o.bits = bits;
                }
            }
            "encoding" => {
                if let Some((encoding, _)) = ENCODINGS.iter().find(|(_, name)| *name == value) {
                    o.encoding = *encoding;
                }
            }
            "codes" => o.codes.text = value.into(),
            "codeLength" => o.code_length.text = value.into(),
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
