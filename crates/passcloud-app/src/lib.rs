//! What the Passcloud apps do, without how they look.
//!
//! [`App`] holds the state and reacts to keys and clicks. The terminal app paints it with Ratatui, and the
//! desktop, phone, web and extension apps paint the [`Screen`] it describes. Anything decided here is the
//! same in all of them.

mod actions;
mod app;
mod attach;
mod autofill;
mod builder;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
pub mod clipboard;
mod codes;
mod device;
mod dialogs;
mod did;
mod fieldshare;
mod generator;
mod health;
mod input;
mod keeper;
mod key;
mod keymap;
mod layout;
mod lock;
mod organize;
mod palette;
mod pick;
#[cfg(not(target_arch = "wasm32"))]
mod places;
mod present;
mod recipe;
mod record;
mod records;
pub mod screen;
mod search;
mod shape;
mod sharing;
mod sheet;
mod show;
pub mod sync;
#[cfg(test)]
mod tests;
mod transfer;
mod vaults;

#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use passcloud_core::{ImportReport, Item};

pub use app::{Action, App, Choice, Focus, Row, Side, Status};
pub use attach::{FileView, media_type};
pub use codes::{Chart, Code, Meter};
pub use device::Device;
pub use dialogs::{
    Confirm, Dialog, Form, FormField, Past, SETTINGS_NOTE, Toggle, commands, history, key_name, toggles,
};
pub use did::{Did, FieldOp};
pub use input::Input;
#[cfg(not(target_arch = "wasm32"))]
pub use keeper::system as system_keeper;
pub use keeper::{Keeper, Memory as MemoryKeeper, Nowhere};
pub use key::Key;
pub use keymap::QUICK_ACCESS;
pub use layout::{Card, CardLine, Layout, TAG_COLORS, TreeFolder};
pub use lock::{Flow, Lock, MIN_MASTER, Step};
pub use organize::Scope;
pub use palette::Leave;
pub use pick::{Pick, PickLine};
#[cfg(not(target_arch = "wasm32"))]
pub use places::{Folders, default_vault, load_usage, record_use, vault_at};
pub use present::{FieldView, Linked, MASK};
pub use recipe::Setting;
pub use screen::{Changes, Screen, TextField, changes, empty_list, lock_hint, lock_note, lock_title, origin};
pub use sheet::{Control, Kind, Op, Sheet};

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
