//! The menu bar. Its items run the same actions as the keys and the command list.

use passcloud_app::{Action, App, Focus};
use tauri::{
    AppHandle, Emitter, Wry,
    menu::{AboutMetadata, Menu, MenuItem, MenuItemKind, PredefinedMenuItem as System, Submenu},
};

use crate::{CHANGED, act, locked};

const FIND: &str = "find";
const PALETTE: &str = "palette";

/// The label, the shortcut for the menu, and how that shortcut is written on screen.
const ITEMS: &[(Action, &str, &str, &str)] = &[
    (Action::Copy, "Copy Password", "Shift+Cmd+C", "⇧⌘C"),
    (Action::Reveal, "Show or Hide Password", "Cmd+R", "⌘R"),
    (Action::Save, "Save Recipe", "Cmd+S", "⌘S"),
    (Action::Undo, "Undo Recipe Change", "Alt+Cmd+Z", "⌥⌘Z"),
    (Action::CopyOld, "Copy Old Password", "Alt+Cmd+C", "⌥⌘C"),
    (Action::NewVersion, "New Version", "Alt+Cmd+N", "⌥⌘N"),
    (Action::History, "Earlier Versions…", "", ""),
    (Action::New, "New Record…", "Cmd+N", "⌘N"),
    (Action::Edit, "Edit Record…", "Cmd+E", "⌘E"),
    (Action::AddField, "Add a Field…", "", ""),
    (Action::Favorite, "Favorite", "Cmd+D", "⌘D"),
    (Action::Pin, "Pin to the Top", "", ""),
    (Action::Archive, "Archive", "", ""),
    (Action::Move, "Move to Folder…", "", ""),
    (Action::AnotherLogin, "Another Login for This Site", "", ""),
    (Action::Delete, "Move to Trash", "", ""),
    (Action::Untrash, "Restore from Trash", "", ""),
    (Action::Purge, "Delete Forever…", "", ""),
    (Action::Keep, "Keep a Secret…", "Shift+Cmd+N", "⇧⌘N"),
    (Action::Folders, "Folders, Archive and Trash…", "", ""),
    (Action::NewFolder, "New Folder…", "", ""),
    (Action::Views, "Saved Views…", "", ""),
    (Action::SaveView, "Save Search as a View…", "", ""),
    (Action::Collections, "Collections and Templates…", "", ""),
    (Action::ImportSchema, "Import a Collection Definition…", "", ""),
    (Action::Import, "Import Backup…", "", ""),
    (Action::Export, "Export Backup…", "Shift+Cmd+E", "⇧⌘E"),
    (Action::ExportProfile, "Export Recovery Profile…", "", ""),
    (Action::ExportAs, "Export As…", "", ""),
    (Action::Dashboard, "Security Dashboard…", "", ""),
    (Action::Vaults, "Vaults…", "", ""),
    (Action::Sync, "Sync…", "", ""),
    (Action::Shortcuts, "Keyboard Shortcuts…", "", ""),
    (Action::Actions, "Actions…", "", ""),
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
        // The window takes these itself.
        Action::CopyPassword => "⌥P",
        Action::CopyUsername => "⌥U",
        Action::CopyCode => "⌥T",
        Action::OpenSite => "⌥O",
        Action::SelectField => "⌥F",
        Action::OpenRecord => "⇧enter",
        Action::Actions => "⌥A",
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
    let palette = MenuItem::with_id(handle, PALETTE, "Quick Access", true, None::<&str>)?;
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
                    &item(Action::New)?,
                    &item(Action::Keep)?,
                    &line()?,
                    &item(Action::ImportSchema)?,
                    &item(Action::Import)?,
                    &item(Action::Export)?,
                    &item(Action::ExportProfile)?,
                    &item(Action::ExportAs)?,
                    &item(Action::Sync)?,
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
                "Record",
                true,
                &[
                    &item(Action::Copy)?,
                    &item(Action::Reveal)?,
                    &item(Action::Actions)?,
                    &line()?,
                    &item(Action::NewVersion)?,
                    &item(Action::Save)?,
                    &item(Action::Undo)?,
                    &item(Action::CopyOld)?,
                    &line()?,
                    &item(Action::Edit)?,
                    &item(Action::AddField)?,
                    &item(Action::History)?,
                    &item(Action::AnotherLogin)?,
                    &line()?,
                    &item(Action::Favorite)?,
                    &item(Action::Pin)?,
                    &item(Action::Archive)?,
                    &item(Action::Move)?,
                    &line()?,
                    &item(Action::Delete)?,
                    &item(Action::Untrash)?,
                    &item(Action::Purge)?,
                ],
            )?,
            &Submenu::with_items(
                handle,
                "Organize",
                true,
                &[
                    &item(Action::Folders)?,
                    &item(Action::NewFolder)?,
                    &line()?,
                    &item(Action::Views)?,
                    &item(Action::SaveView)?,
                    &line()?,
                    &item(Action::Collections)?,
                ],
            )?,
            &Submenu::with_items(
                handle,
                "View",
                true,
                &[
                    &item(Action::Commands)?,
                    &palette,
                    &item(Action::Shortcuts)?,
                    &item(Action::Hints)?,
                    &item(Action::Dashboard)?,
                    &item(Action::Vaults)?,
                    &line()?,
                    &System::fullscreen(handle, None)?,
                ],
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
    if id == PALETTE {
        crate::palette::summon(handle);
    } else if id == FIND {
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
