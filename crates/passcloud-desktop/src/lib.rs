//! The desktop and phone apps: a window around the same [`App`] the terminal app runs.
//!
//! The window paints the [`Screen`] it is given and sends back what the user did. It never decides anything,
//! and a password is only in it while the user has it on show.

#[cfg(desktop)]
pub mod desktop;
#[cfg(desktop)]
mod menu;
#[cfg(target_os = "ios")]
mod phone;

use std::{
    error::Error,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    thread,
    time::Duration,
};

use passcloud_app::{Action, App, Choice, Focus, Key, Screen, Setting, TextField, now_ms, this_year};
use passcloud_core::VaultDir;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

#[cfg(desktop)]
use desktop as system;
#[cfg(target_os = "ios")]
use phone as system;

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

fn run(folder: Option<PathBuf>, copy: fn(&str) -> Result<(), String>) -> Result<(), Box<dyn Error>> {
    let mut app = App::new(VaultDir::new(folder.ok_or("No vault folder.")?), Box::new(copy));
    app.file_panels = true;
    app.touch = cfg!(mobile);
    app.tick(now_ms(), this_year());

    system::configure(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .manage(Shared(Mutex::new(app)))
        .invoke_handler(tauri::generate_handler![handle, derive])
        .setup(|tauri| {
            system::opened(&main_window(tauri.handle()).ok_or("The window is missing.")?)?;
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
        (app.screen(system::shortcut), app.quit, app.wants_file.take(), system::available(&app))
    };
    // These wait for the main thread, which may itself be waiting for the app, so it has to be free by now.
    if quit {
        handle.exit(0);
    }
    system::enable(handle, &can);
    if let Some(action) = wants_file {
        system::ask_for_file(handle, action);
    }
    screen
}

/// Runs an action that did not come from the window.
#[cfg(desktop)]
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
