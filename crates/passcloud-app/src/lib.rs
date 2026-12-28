//! What the Passcloud apps do, without how they look.
//!
//! [`App`] holds the state and reacts to keys and clicks. The terminal app paints it with Ratatui, and the
//! desktop, phone, web and extension apps paint the [`Screen`] it describes. Anything decided here is the
//! same in all of them.

mod app;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
pub mod clipboard;
mod dialogs;
mod did;
mod input;
mod keeper;
mod key;
mod lock;
#[cfg(not(target_arch = "wasm32"))]
mod places;
mod recipe;
mod screen;

#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use passcloud_core::{ImportReport, Item};

pub use app::{Action, App, Choice, Focus, Row, Side, Status};
pub use dialogs::{
    Confirm, Dialog, Form, FormField, Past, SETTINGS_NOTE, Toggle, commands, history, key_name, toggles,
};
pub use did::Did;
pub use input::Input;
#[cfg(not(target_arch = "wasm32"))]
pub use keeper::system as system_keeper;
pub use keeper::{Keeper, Memory as MemoryKeeper, Nowhere};
pub use key::Key;
pub use lock::{Flow, Lock, MIN_MASTER, Step};
#[cfg(not(target_arch = "wasm32"))]
pub use places::{default_vault, vault_at};
pub use recipe::Setting;
pub use screen::{Changes, Screen, TextField, changes, empty_list, lock_hint, lock_note, lock_title, origin};

/// How long a copied password stays on the clipboard.
pub const CLEAR_SECONDS: u64 = 30;

/// `GitHub (spencer)`.
pub fn name(item: &Item) -> String {
    match item.login().trim() {
        "" => item.title.clone(),
        login => format!("{} ({login})", item.title),
    }
}

pub fn describe(report: &ImportReport) -> String {
    let ImportReport { added, updated, unchanged } = report;
    format!("Added {added}, updated {updated}, {unchanged} already up to date.")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn this_year() -> i32 {
    jiff::Zoned::now().year().into()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}
