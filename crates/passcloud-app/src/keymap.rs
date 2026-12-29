//! The shortcuts of the records (quick access 21.1), which can be changed, to sequences of keys too. They
//! are kept on the device, as is the key that summons the quick-access palette from any program.

use std::collections::BTreeMap;

use crate::{Action, Key};

/// Every shortcut that can be changed: what it does, what it is called, and its key until changed.
pub(crate) const BINDINGS: [(Action, &str, Key); 14] = [
    (Action::CopyPassword, "Copy password", Key::Alt('p')),
    (Action::CopyUsername, "Copy username", Key::Alt('u')),
    (Action::CopyCode, "Copy one-time code", Key::Alt('t')),
    (Action::OpenSite, "Open website", Key::Alt('o')),
    (Action::SelectField, "Copy one field", Key::Alt('f')),
    (Action::Actions, "Show actions", Key::Alt('a')),
    (Action::OpenRecord, "Open the full record", Key::ShiftEnter),
    (Action::New, "New record", Key::Ctrl('n')),
    (Action::Edit, "Edit record", Key::Ctrl('e')),
    (Action::Commands, "Commands", Key::Ctrl('p')),
    (Action::Reveal, "Show or hide", Key::Ctrl('o')),
    (Action::Save, "Save recipe", Key::Ctrl('s')),
    (Action::Hints, "Key hints", Key::Ctrl('g')),
    (Action::Lock, "Lock", Key::Ctrl('l')),
];

/// What the palette is summoned with until changed.
pub const QUICK_ACCESS: &str = "Ctrl+Alt+Shift+Space";

/// What the keys typed so far are.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    Run(Action),
    /// The start of a longer shortcut.
    Begun,
    Nothing,
}

/// The shortcuts that differ from the usual ones.
#[derive(Default)]
pub(crate) struct Keymap {
    changed: BTreeMap<usize, Vec<Key>>,
}

/// `ctrl+k p`.
pub(crate) fn written(keys: &[Key]) -> String {
    keys.iter().map(Key::to_string).collect::<Vec<_>>().join(" ")
}

impl Keymap {
    fn keys_at(&self, at: usize) -> &[Key] {
        self.changed.get(&at).map_or_else(|| std::slice::from_ref(&BINDINGS[at].2), Vec::as_slice)
    }

    pub fn keys(&self, action: Action) -> Option<&[Key]> {
        BINDINGS.iter().position(|b| b.0 == action).map(|at| self.keys_at(at))
    }

    /// The keys of an action, only if they were changed.
    pub fn changed(&self, action: Action) -> Option<String> {
        let at = BINDINGS.iter().position(|b| b.0 == action)?;
        self.changed.get(&at).map(|keys| written(keys))
    }

    /// The first key of each changed shortcut, for a page to hand over from its fields.
    pub fn changed_firsts(&self) -> Vec<String> {
        self.changed.values().filter_map(|keys| keys.first()).map(Key::to_string).collect()
    }

    pub fn find(&self, typed: &[Key]) -> Typed {
        let mut begun = false;
        for (at, binding) in BINDINGS.iter().enumerate() {
            let keys = self.keys_at(at);
            if keys == typed {
                return Typed::Run(binding.0);
            }
            begun |= keys.starts_with(typed);
        }
        if begun { Typed::Begun } else { Typed::Nothing }
    }

    /// Gives an action other keys, or its usual one again for nothing typed.
    pub fn set(&mut self, action: Action, typed: &str) -> Result<(), String> {
        let at = BINDINGS.iter().position(|b| b.0 == action).ok_or("That has no shortcut.")?;
        let names = typed.split_whitespace().map(str::to_ascii_lowercase);
        let keys: Vec<Key> = names.map(|name| name.parse()).collect::<Result<_, _>>()?;
        let keys = if keys.is_empty() { vec![BINDINGS[at].2] } else { keys };
        if !matches!(keys[0], Key::Ctrl(_) | Key::Alt(_) | Key::ShiftEnter) {
            return Err("Start with ctrl+, alt+ or shift+enter, so that typing stays typing.".into());
        }
        if keys.len() > 3 {
            return Err("Use at most three keys.".into());
        }
        // These quit, and edit the text being typed.
        if matches!(keys[0], Key::Ctrl('c' | 'u' | 'w')) {
            return Err(format!("{} is already in use.", keys[0]));
        }
        for (other, binding) in BINDINGS.iter().enumerate() {
            let theirs = self.keys_at(other);
            if other != at && (theirs.starts_with(&keys) || keys.starts_with(theirs)) {
                return Err(format!("{} already does “{}”.", written(theirs), binding.1));
            }
        }
        if keys == [BINDINGS[at].2] {
            self.changed.remove(&at);
        } else {
            self.changed.insert(at, keys);
        }
        Ok(())
    }

    pub fn reset(&mut self) {
        self.changed.clear();
    }

    /// As kept on a device.
    pub fn save(&self) -> String {
        let all: BTreeMap<String, String> = self
            .changed
            .iter()
            .filter_map(|(&at, keys)| {
                Some((serde_json::to_value(BINDINGS[at].0).ok()?.as_str()?.to_owned(), written(keys)))
            })
            .collect();
        serde_json::to_string(&all).expect("valid JSON")
    }

    /// Whatever of a saved map still makes sense.
    pub fn load(saved: &str) -> Self {
        let mut map = Self::default();
        let all: BTreeMap<String, String> = serde_json::from_str(saved).unwrap_or_default();
        for (action, keys) in all {
            if let Ok(action) = serde_json::from_value(action.into()) {
                let _ = map.set(action, &keys);
            }
        }
        map
    }
}

/// A key combination a system can watch for, such as `Alt+Shift+Space`: modifiers, then one key. Empty
/// turns it off.
pub(crate) fn accelerator(typed: &str) -> Result<String, String> {
    let parts: Vec<&str> = typed.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let Some((key, modifiers)) = parts.split_last() else { return Ok(String::new()) };
    let mut out = Vec::new();
    for modifier in modifiers {
        if modifier.eq_ignore_ascii_case("meh") {
            out.extend(["Ctrl", "Alt", "Shift"]);
            continue;
        }
        out.push(match modifier.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" => "Cmd",
            "ctrl" | "control" => "Ctrl",
            "alt" | "option" | "opt" => "Alt",
            "shift" => "Shift",
            "cmdorctrl" | "commandorcontrol" => "CmdOrCtrl",
            _ => return Err(format!("There is no modifier called {modifier}.")),
        });
    }
    if out.iter().all(|m| *m == "Shift") {
        return Err("Hold ctrl, alt or cmd as well.".into());
    }
    let mut chars = key.chars();
    let key = match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_graphic() => c.to_ascii_uppercase().to_string(),
        _ => match key.to_ascii_lowercase().as_str() {
            "space" => "Space".into(),
            "enter" => "Enter".into(),
            "tab" => "Tab".into(),
            name if name
                .strip_prefix('f')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n)) =>
            {
                name.to_ascii_uppercase()
            }
            _ => return Err(format!("There is no key called {key}.")),
        },
    };
    Ok(out.into_iter().map(str::to_owned).chain([key]).collect::<Vec<_>>().join("+"))
}

/// An accelerator as this system writes it, such as `⌥⇧Space` on a Mac.
pub(crate) fn pretty(accelerator: &str) -> String {
    if accelerator.is_empty() {
        return "off".into();
    }
    if !cfg!(target_os = "macos") {
        return accelerator.replace("CmdOrCtrl", "Ctrl");
    }
    accelerator
        .split('+')
        .map(|part| match part {
            "Cmd" | "CmdOrCtrl" => "⌘",
            "Ctrl" => "⌃",
            "Alt" => "⌥",
            "Shift" => "⇧",
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sequence_is_followed_and_clashes_are_refused() {
        let mut map = Keymap::default();
        assert_eq!(map.find(&[Key::Alt('p')]), Typed::Run(Action::CopyPassword));
        map.set(Action::CopyPassword, "ctrl+k p").unwrap();
        assert_eq!(map.find(&[Key::Alt('p')]), Typed::Nothing);
        assert_eq!(map.find(&[Key::Ctrl('k')]), Typed::Begun);
        assert_eq!(map.find(&[Key::Ctrl('k'), Key::Char('p')]), Typed::Run(Action::CopyPassword));
        assert!(map.set(Action::Lock, "ctrl+k").is_err(), "a start of another");
        assert!(map.set(Action::Lock, "alt+u").is_err());
        assert!(map.set(Action::Lock, "l").is_err());
        assert!(map.set(Action::Lock, "ctrl+c").is_err());
        let again = Keymap::load(&map.save());
        assert_eq!(again.keys(Action::CopyPassword), map.keys(Action::CopyPassword));
        map.set(Action::CopyPassword, "").unwrap();
        assert_eq!(map.save(), "{}");
    }

    #[test]
    fn an_accelerator_is_checked_and_tidied() {
        assert_eq!(accelerator("option + shift+space").unwrap(), "Alt+Shift+Space");
        assert_eq!(accelerator("MEH+space").unwrap(), QUICK_ACCESS);
        assert_eq!(accelerator("cmdorctrl+k").unwrap(), "CmdOrCtrl+K");
        assert_eq!(accelerator("ctrl+f5").unwrap(), "Ctrl+F5");
        assert_eq!(accelerator(" ").unwrap(), "");
        for bad in ["k", "shift+k", "hyper+k", "ctrl+banana", "ctrl+f99"] {
            assert!(accelerator(bad).is_err(), "{bad}");
        }
    }
}
