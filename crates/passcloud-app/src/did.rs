//! What a person did in an app that paints with HTML, as its window or page sends it.

use serde::Deserialize;
use zeroize::Zeroize;

use crate::{Action, App, Choice, Focus, Key, Setting, TextField};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "do")]
pub enum Did {
    /// Nothing: it only wants the screen.
    Look,
    Key {
        key: String,
    },
    Text {
        field: TextField,
        text: String,
    },
    Act {
        action: Action,
    },
    /// Clicked an account, by the ID in the screen.
    Row {
        id: String,
    },
    Setting {
        setting: Setting,
        forward: Option<bool>,
    },
    Focus {
        focus: Focus,
    },
    /// Clicked a line of the lock screen or of the open dialog.
    Point {
        at: usize,
    },
}

impl App {
    pub fn apply(&mut self, did: Did) {
        // A window also asks when something else changed, which must not put off the idle lock.
        if !matches!(did, Did::Look) {
            self.active();
        }
        match did {
            Did::Look => {}
            Did::Key { key } => {
                if let Ok(key) = key.parse::<Key>() {
                    self.key(key);
                }
            }
            Did::Text { field, mut text } => {
                self.type_text(field, &text);
                // It may be the master password.
                text.zeroize();
            }
            Did::Act { action } => self.act(action),
            Did::Row { id } => {
                let choice = if id == "new" { Some(Choice::New) } else { id.parse().ok().map(Choice::Saved) };
                if self.rows().iter().any(|row| Some(&row.choice) == choice.as_ref()) {
                    self.select(choice);
                    self.focus = Focus::List;
                }
            }
            Did::Setting { setting, forward } => self.pick_setting(setting, forward),
            Did::Focus { focus } => self.focus = focus,
            Did::Point { at } if self.session.is_none() => self.point_lock(at),
            Did::Point { at } => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.point(at);
                }
            }
        }
    }
}
