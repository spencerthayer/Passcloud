//! What a person did in an app that paints with HTML, as its window or page sends it.

use serde::Deserialize;
use zeroize::Zeroize;

use crate::{Action, App, Choice, Dialog, Focus, Key, Op, Setting, TextField};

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
    Context {
        target: ContextTarget,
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
    /// Did something to a control of the open sheet.
    Control {
        key: String,
        op: Op,
    },
    /// Did something to a field of the open record.
    Field {
        id: String,
        op: FieldOp,
    },
    /// Opens a record that another points at, or that points at it.
    Open {
        id: String,
    },
    /// Moved a card of a board to a column.
    Card {
        id: String,
        lane: String,
    },
    /// Saves a copy of one file of a field of the open record.
    SaveFile {
        field: String,
        file: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ContextTarget {
    Row { id: String },
    Field { id: String },
    Password,
    Folder { at: usize },
    ActiveFolder,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldOp {
    Focus,
    Copy,
    Reveal,
    /// Follows its link.
    Follow,
    Check {
        at: usize,
        done: bool,
    },
}

impl App {
    pub fn apply(&mut self, did: Did) {
        // A window also asks when something else changed, which must not put off the idle lock.
        let looked = matches!(did, Did::Look);
        if !looked {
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
                    if self.in_palette() {
                        self.focus = Focus::Prompt;
                        self.act(if id == "new" { Action::Default } else { Action::SelectField });
                    } else {
                        self.focus = Focus::List;
                    }
                }
            }
            Did::Context { target } => self.open_context(target),
            Did::Setting { setting, forward } => self.pick_setting(setting, forward),
            Did::Focus { focus: Focus::Recipe } if self.session.is_some() => self.enter_record(),
            Did::Focus { focus } => self.focus = focus,
            Did::Point { at } if self.session.is_none() => self.point_lock(at),
            Did::Point { at } => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.point(at);
                }
            }
            Did::Control { key, op } => match self.dialog.take() {
                Some(Dialog::Sheet(sheet)) => sheet.apply(self, &key, op),
                other => self.dialog = other,
            },
            Did::Field { id, op } => {
                // The login and the password block of a recipe are not field lines of their own.
                let listed = self.fields().iter().any(|f| f.id == id);
                let apart = !listed && (id == "username" || id == "password" && self.has_password_block());
                if !(listed || apart) || self.dialog.is_some() {
                    return;
                }
                if !apart && id != "username" {
                    (self.focus, self.line) = (Focus::Recipe, Some(id.clone()));
                }
                match op {
                    FieldOp::Focus => {}
                    FieldOp::Copy => self.copy_field(&id),
                    FieldOp::Reveal => self.reveal_field(&id),
                    FieldOp::Follow => self.follow(&id),
                    FieldOp::Check { at, done } => self.check_entry(&id, at, done),
                }
            }
            Did::Card { id, lane } => {
                if self.dialog.is_none() {
                    self.move_card(&id, &lane);
                }
            }
            Did::Open { id } => {
                if let Ok(id) = id.parse()
                    && self.dialog.is_none()
                {
                    self.show_record(&id);
                }
            }
            Did::SaveFile { field, file } => {
                let shown = self.fields().iter().any(|f| f.id == field && f.files.iter().any(|x| x.id == file));
                if shown && self.dialog.is_none() {
                    self.save_file(&field, Some(&file));
                }
            }
        }
        if !looked {
            self.settle_palette();
        }
    }
}
