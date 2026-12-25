//! What the Passcloud apps do, without how they look.
//!
//! [`App`] holds the state and reacts to keys and clicks. The terminal app paints it with Ratatui, and the
//! desktop and phone apps paint the [`Screen`] it describes. Anything decided here is the same in all of them.

mod app;
#[cfg(not(target_os = "ios"))]
pub mod clipboard;
mod dialogs;
mod input;
mod key;
mod recipe;
mod screen;

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use passcloud_core::{ImportReport, Item, normalize_login};

pub use app::{Action, App, Choice, Focus, Lock, Row, Side, Status};
pub use dialogs::{Confirm, Dialog, Form, FormField, Past, commands, history};
pub use input::Input;
pub use key::Key;
pub use recipe::Setting;
pub use screen::{Changes, Screen, TextField, changes, empty_list, lock_note, lock_title, origin};

/// How long a copied password stays on the clipboard.
pub const CLEAR_SECONDS: u64 = 30;

/// The vault every Passcloud program on this computer uses, unless told otherwise.
pub fn default_vault() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "passcloud").map(|dirs| dirs.data_dir().join("default"))
}

/// `GitHub (spencer)`.
pub fn name(item: &Item) -> String {
    match normalize_login(item.login()).as_str() {
        "" => item.title.clone(),
        login => format!("{} ({login})", item.title),
    }
}

pub fn describe(report: &ImportReport) -> String {
    let ImportReport { added, updated, unchanged, skipped } = report;
    let mut text = format!("Added {added}, updated {updated}, {unchanged} already up to date.");
    if !skipped.is_empty() {
        text += &format!(" Kept your own settings for {}.", skipped.join(", "));
    }
    text
}

pub fn this_year() -> i32 {
    jiff::Zoned::now().year().into()
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}
