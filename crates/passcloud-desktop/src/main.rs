//! The desktop app: a window, a menu and file panels around the same [`App`] the terminal app runs.
//!
//! The window paints the [`Screen`] it is given and sends back what the user did. It never decides anything,
//! and a password is only in it while the user has it on show.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod menu;

use std::{
    env,
    error::Error,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    thread,
    time::Duration,
};

use passcloud_app::{Action, App, Choice, Focus, Key, Screen, Setting, TextField, clipboard, now_ms, this_year};
use passcloud_core::VaultDir;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewWindow, WindowEvent, window::Color};
use tauri_plugin_dialog::DialogExt;

/// Tells the window to ask for the screen again.
const CHANGED: &str = "changed";

struct Shared(Mutex<App>);

/// What the user did in the window.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "do")]
enum Did {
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
    /// Clicked a line of the open dialog.
    Point {
        at: usize,
    },
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let mut folder = passcloud_app::default_vault();
    match args.next() {
        Some(arg) if arg == clipboard::HELPER => return clipboard::helper(),
        Some(arg) if arg == "--vault-dir" => folder = args.next().map(PathBuf::from),
        _ => {}
    }
    let mut app = App::new(VaultDir::new(folder.ok_or("No vault folder.")?), Box::new(clipboard::copy));
    app.file_panels = true;
    app.tick(now_ms(), this_year());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Shared(Mutex::new(app)))
        .menu(menu::build)
        .on_menu_event(|handle, event| menu::chosen(handle, event.id().as_ref()))
        .invoke_handler(tauri::generate_handler![handle, derive])
        .on_window_event(|window, event| match event {
            // Closing the only window quits, and asks first if something is not saved.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                act(window.app_handle(), Action::Quit);
            }
            WindowEvent::ThemeChanged(theme) => {
                let _ = window.set_background_color(Some(ground(*theme)));
            }
            _ => {}
        })
        .setup(|tauri| {
            let window = main_window(tauri.handle()).ok_or("The window is missing.")?;
            window.set_background_color(Some(ground(window.theme()?)))?;
            let handle = tauri.handle().clone();
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(500));
                    if locked(&handle).tick(now_ms(), this_year()) {
                        let _ = handle.emit(CHANGED, ());
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

/// The title bar is see-through, so this has to match `--ground` in `ui/style.css`.
fn ground(theme: Theme) -> Color {
    if theme == Theme::Light { Color(0xf7, 0xf6, 0xfb, 0xff) } else { Color(0x20, 0x1f, 0x26, 0xff) }
}

fn main_window(handle: &AppHandle) -> Option<WebviewWindow> {
    handle.get_webview_window("main")
}

fn locked(handle: &AppHandle) -> MutexGuard<'_, App> {
    handle.state::<Shared>().inner().0.lock().expect("no crash while holding the app")
}

#[tauri::command]
fn handle(app: AppHandle, did: Did) -> Screen {
    {
        let mut app = locked(&app);
        app.active();
        match did {
            Did::Look => {}
            Did::Key { key } => {
                if let Ok(key) = key.parse::<Key>() {
                    app.key(key);
                }
            }
            Did::Text { field, text } => app.type_text(field, &text),
            Did::Act { action } => app.act(action),
            Did::Row { id } => {
                let choice = if id == "new" { Some(Choice::New) } else { id.parse().ok().map(Choice::Saved) };
                if app.rows().iter().any(|row| Some(&row.choice) == choice.as_ref()) {
                    app.select(choice);
                    app.focus = Focus::List;
                }
            }
            Did::Setting { setting, forward } => app.pick_setting(setting, forward),
            Did::Focus { focus } => app.focus = focus,
            Did::Point { at } => {
                if let Some(dialog) = &mut app.dialog {
                    dialog.point(at);
                }
            }
        }
    }
    settle(&app)
}

/// The slow part of unlocking, away from the main thread so that the window keeps painting.
#[tauri::command(async)]
fn derive(app: AppHandle) -> Screen {
    {
        let mut app = locked(&app);
        if app.is_deriving() {
            app.derive();
        }
    }
    settle(&app)
}

/// Does what the app asked for: quit, show a file panel, or gray out menu items.
fn settle(handle: &AppHandle) -> Screen {
    let (screen, quit, wants_file, can) = {
        let mut app = locked(handle);
        (app.screen(menu::shortcut), app.quit, app.wants_file.take(), menu::available(&app))
    };
    // These wait for the main thread, which may itself be waiting for the app, so it has to be free by now.
    if quit {
        handle.exit(0);
    }
    menu::enable(handle, &can);
    if let Some(action) = wants_file {
        ask_for_file(handle, action);
    }
    screen
}

/// Runs an action that did not come from the window.
fn act(handle: &AppHandle, action: Action) {
    {
        let mut app = locked(handle);
        if action == Action::Quit {
            // Asks about unsaved changes, and choosing it again means it.
            app.key(Key::Ctrl('c'));
        } else {
            app.active();
            app.dialog = None;
            app.act(action);
        }
    }
    settle(handle);
    let _ = handle.emit(CHANGED, ());
}

fn ask_for_file(handle: &AppHandle, action: Action) {
    let mut panel = handle.dialog().file().add_filter("Passcloud backup", &["passcloud", "json"]);
    if let Some(window) = main_window(handle) {
        panel = panel.set_parent(&window);
    }
    let handle = handle.clone();
    let done = move |file: Option<tauri_plugin_dialog::FilePath>| {
        if let Some(path) = file.and_then(|file| file.into_path().ok()) {
            locked(&handle).use_file(action, &path);
            let _ = handle.emit(CHANGED, ());
        }
    };
    if action == Action::Import {
        panel.pick_file(done);
    } else {
        panel.set_file_name("passcloud-backup.passcloud").save_file(done);
    }
}
