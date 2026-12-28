//! The menu bar. Its items run the same actions as the keys and the command list.

use passcloud_app::{Action, App, Focus};
use tauri::{
    AppHandle, Emitter, Wry,
    menu::{AboutMetadata, Menu, MenuItem, MenuItemKind, PredefinedMenuItem as System, Submenu},
};

use crate::{CHANGED, act, locked};

const FIND: &str = "find";

/// The label, the shortcut for the menu, and how that shortcut is written on screen.
const ITEMS: &[(Action, &str, &str, &str)] = &[
    (Action::Copy, "Copy Password", "Shift+Cmd+C", "⇧⌘C"),
    (Action::Reveal, "Show or Hide Password", "Cmd+R", "⌘R"),
    (Action::Save, "Save Recipe", "Cmd+S", "⌘S"),
    (Action::Undo, "Undo Recipe Change", "Alt+Cmd+Z", "⌥⌘Z"),
    (Action::CopyOld, "Copy Old Password", "Alt+Cmd+C", "⌥⌘C"),
    (Action::NewVersion, "New Version", "Alt+Cmd+N", "⌥⌘N"),
    (Action::History, "Earlier Passwords…", "", ""),
    (Action::Details, "Edit Details…", "Cmd+E", "⌘E"),
    (Action::Favorite, "Favorite", "Cmd+D", "⌘D"),
    (Action::AnotherLogin, "Another Login for This Site", "", ""),
    (Action::Delete, "Delete Account…", "", ""),
    (Action::Keep, "Keep a Secret…", "Cmd+N", "⌘N"),
    (Action::Import, "Import Backup…", "", ""),
    (Action::Export, "Export Backup…", "Shift+Cmd+E", "⇧⌘E"),
    (Action::ExportProfile, "Export Recovery Profile…", "", ""),
    (Action::Commands, "Commands…", "Cmd+K", "⌘K"),
    (Action::Hints, "More or Fewer Key Hints", "", ""),
    (Action::Settings, "Settings…", "Cmd+,", "⌘,"),
    (Action::Lock, "Lock", "Cmd+L", "⌘L"),
    (Action::Quit, "Quit Passcloud", "Cmd+Q", "⌘Q"),
];

pub fn shortcut(action: Action) -> &'static str {
    match action {
        Action::Focus => "tab",
        Action::Back => "esc",
        _ => ITEMS.iter().find(|item| item.0 == action).map_or("", |item| item.3),
    }
}

pub fn build(handle: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |action: Action| {
        let (at, (_, label, keys, _)) =
            ITEMS.iter().enumerate().find(|(_, item)| item.0 == action).expect("every action used here is listed");
        MenuItem::with_id(handle, at.to_string(), label, true, Some(*keys).filter(|keys| !keys.is_empty()))
    };
    let line = || System::separator(handle);
    let about = AboutMetadata { license: Some(env!("CARGO_PKG_LICENSE").into()), ..AboutMetadata::default() };
    let find = MenuItem::with_id(handle, FIND, "Find or Make a Password", true, Some("Cmd+F"))?;
    Menu::with_items(
        handle,
        &[
            &Submenu::with_items(
                handle,
                "Passcloud",
                true,
                &[
                    &System::about(handle, None, Some(about))?,
                    &line()?,
                    &item(Action::Settings)?,
                    &item(Action::Lock)?,
                    &line()?,
                    &System::hide(handle, None)?,
                    &System::hide_others(handle, None)?,
                    &System::show_all(handle, None)?,
                    &line()?,
                    &item(Action::Quit)?,
                ],
            )?,
            &Submenu::with_items(
                handle,
                "File",
                true,
                &[
                    &item(Action::Keep)?,
                    &line()?,
                    &item(Action::Import)?,
                    &item(Action::Export)?,
                    &item(Action::ExportProfile)?,
                    &line()?,
                    &System::close_window(handle, None)?,
                ],
            )?,
            // Without these, a Mac window has no cut, copy and paste.
            &Submenu::with_items(
                handle,
                "Edit",
                true,
                &[
                    &System::undo(handle, None)?,
                    &System::redo(handle, None)?,
                    &line()?,
                    &System::cut(handle, None)?,
                    &System::copy(handle, None)?,
                    &System::paste(handle, None)?,
                    &System::select_all(handle, None)?,
                    &line()?,
                    &find,
                ],
            )?,
            &Submenu::with_items(
                handle,
                "Account",
                true,
                &[
                    &item(Action::Copy)?,
                    &item(Action::Reveal)?,
                    &line()?,
                    &item(Action::NewVersion)?,
                    &item(Action::Save)?,
                    &item(Action::Undo)?,
                    &item(Action::CopyOld)?,
                    &line()?,
                    &item(Action::History)?,
                    &item(Action::Details)?,
                    &item(Action::Favorite)?,
                    &item(Action::AnotherLogin)?,
                    &line()?,
                    &item(Action::Delete)?,
                ],
            )?,
            &Submenu::with_items(
                handle,
                "View",
                true,
                &[&item(Action::Commands)?, &item(Action::Hints)?, &line()?, &System::fullscreen(handle, None)?],
            )?,
            &Submenu::with_items(
                handle,
                "Window",
                true,
                &[&System::minimize(handle, None)?, &System::maximize(handle, None)?],
            )?,
        ],
    )
}

pub fn chosen(handle: &AppHandle, id: &str) {
    if id == FIND {
        {
            let mut app = locked(handle);
            app.active();
            app.dialog = None;
            app.focus = Focus::Prompt;
        }
        let _ = handle.emit(CHANGED, ());
    } else if let Some((action, ..)) = id.parse().ok().and_then(|at: usize| ITEMS.get(at)) {
        act(handle, *action);
    }
}

/// For each of [`ITEMS`], whether it applies now.
pub fn available(app: &App) -> Vec<bool> {
    ITEMS.iter().map(|item| app.can(item.0)).collect()
}

pub fn enable(handle: &AppHandle, can: &[bool]) {
    let Some(menu) = handle.menu() else { return };
    for submenu in menu.items().unwrap_or_default().iter().filter_map(MenuItemKind::as_submenu) {
        for item in submenu.items().unwrap_or_default() {
            if let Some(item) = item.as_menuitem()
                && let Some(can) = item.id().as_ref().parse().ok().and_then(|at: usize| can.get(at))
            {
                let _ = item.set_enabled(*can);
            }
        }
    }
}
