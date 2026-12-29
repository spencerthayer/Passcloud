//! What is particular to a computer: a menu bar, panels for files, and a window that closes.

use std::{env, error::Error, path::PathBuf};

use passcloud_app::{Action, App, Leave, clipboard};
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewWindow, Window, WindowEvent, Wry, window::Color};
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::{CHANGED, MAIN, act, locked, main_window, menu, palette};
pub use crate::{menu::shortcut, palette::watch};

pub fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let mut folder = passcloud_app::default_vault();
    match args.next() {
        Some(arg) if arg == clipboard::HELPER => return clipboard::helper(),
        Some(arg) if arg == "--vault-dir" => folder = args.next().map(PathBuf::from),
        _ => {}
    }
    crate::run(folder, clipboard::copy_for)
}

pub fn configure(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    builder
        .plugin(palette::plugin())
        .manage(palette::Before::default())
        .menu(menu::build)
        .on_menu_event(|handle, event| menu::chosen(handle, event.id().as_ref()))
        .on_window_event(window_event)
}

pub fn opened(window: &WebviewWindow) -> tauri::Result<()> {
    let ground = ground(window.theme()?);
    window.set_background_color(Some(ground))?;
    let handle = window.app_handle();
    palette::build(handle, ground)?;
    let shortcut = locked(handle).shortcut.clone();
    watch(handle, &shortcut);
    #[cfg(target_os = "macos")]
    crate::system_lock::watch(handle);
    Ok(())
}

pub fn leave(handle: &AppHandle, how: Leave) {
    match how {
        Leave::Hide => palette::hide(handle, true),
        Leave::Show => palette::show_main(handle),
    }
}

fn window_event(window: &Window, event: &WindowEvent) {
    match event {
        // Clicking elsewhere puts the palette away, unless something in it is half typed.
        WindowEvent::Focused(false) if window.label() == palette::LABEL => palette::blurred(window.app_handle()),
        WindowEvent::CloseRequested { api, .. } if window.label() != MAIN => {
            api.prevent_close();
            palette::dismiss(window.app_handle(), true);
        }
        // Closing the window quits, and asks first if something is not saved.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            act(window.app_handle(), Action::Quit);
        }
        WindowEvent::ThemeChanged(theme) => {
            let _ = window.set_background_color(Some(ground(*theme)));
        }
        _ => {}
    }
}

/// The title bar is see-through, so this has to match `--ground` in `ui/style.css`.
fn ground(theme: Theme) -> Color {
    if theme == Theme::Light { Color(0xf7, 0xf6, 0xfb, 0xff) } else { Color(0x20, 0x1f, 0x26, 0xff) }
}

/// Which menu items apply now.
pub fn available(app: &App) -> Vec<bool> {
    menu::available(app)
}

pub fn enable(handle: &AppHandle, can: &[bool]) {
    menu::enable(handle, can);
}

pub fn ask_for_file(handle: &AppHandle, action: Action) {
    let mut panel = handle.dialog().file();
    // Other programs' exports and key files can be called anything.
    if matches!(action, Action::Restore | Action::ImportSchema) {
        panel = panel.add_filter("Passcloud file", &["passcloud", "json"]);
    }
    if action == Action::Attach && locked(handle).choosing_image() {
        panel = panel.add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "tif", "tiff", "svg"]);
    }
    if let Some(window) = main_window(handle) {
        panel = panel.set_parent(&window);
    }
    let app = handle.clone();
    let done = move |file: Option<FilePath>| {
        if let Some(path) = file.and_then(|file| file.into_path().ok()) {
            // Through `settle`, as using a file can ask for the next thing.
            locked(&app).use_file(action, &path);
            crate::settle(&app);
            let _ = app.emit(CHANGED, ());
        }
    };
    match action {
        Action::Import | Action::ImportKeyfile | Action::Restore | Action::ImportSchema | Action::Attach => {
            panel.pick_file(done);
        }
        _ => panel.set_file_name(locked(handle).export_name()).save_file(done),
    }
}
