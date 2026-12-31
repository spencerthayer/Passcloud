//! The desktop and phone apps: a window around the same [`App`] the terminal app runs.
//!
//! The window paints the [`Screen`] it is given and sends back what the user did. It never decides anything,
//! and a password is only in it while the user has it on show.

#[cfg(desktop)]
pub mod desktop;
#[cfg(any(target_os = "ios", target_os = "macos"))]
mod icon;
#[cfg(desktop)]
mod menu;
#[cfg(any(target_os = "ios", target_os = "macos"))]
mod pair;
#[cfg(desktop)]
mod palette;
#[cfg(target_os = "ios")]
mod phone;
#[cfg(target_os = "macos")]
mod system_lock;

use std::{
    error::Error,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    thread,
    time::Duration,
};

#[cfg(desktop)]
use passcloud_app::Action;
use passcloud_app::{App, Did, Folders, Leave, Screen, now_ms, system_keeper, this_year, vault_at};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

#[cfg(desktop)]
use desktop as system;
#[cfg(target_os = "ios")]
use phone as system;

/// Tells the window to ask for the screen again.
const CHANGED: &str = "changed";

struct Shared(Mutex<App>);

fn run(folder: Option<PathBuf>, copy: fn(&str, u64) -> Result<(), String>) -> Result<(), Box<dyn Error>> {
    let folder = folder.ok_or("No vault folder.")?;
    let mut app = App::new(vault_at(&folder), Box::new(copy), system_keeper());
    app.set_device(Box::new(Folders::new(folder)));
    app.file_panels = true;
    app.has_icon = true;
    app.touch = cfg!(mobile);
    app.pair_receive = cfg!(target_os = "ios");
    app.pair_send = cfg!(target_os = "macos");
    app.palette_available = cfg!(desktop);
    app.tick(now_ms(), this_year());

    let builder = system::configure(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Shared(Mutex::new(app)));
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    use icon::wear_icon;
    #[cfg(target_os = "macos")]
    use pair::desktop::{approve_pairing, cancel_pairing, pairing_status, start_pairing};
    #[cfg(target_os = "macos")]
    let builder = builder.manage(pair::desktop::Pairing::default()).invoke_handler(tauri::generate_handler![
        handle,
        derive,
        preview,
        frame_painted,
        wear_icon,
        start_pairing,
        pairing_status,
        approve_pairing,
        cancel_pairing
    ]);
    #[cfg(target_os = "ios")]
    use pair::{cancel_receive_pairing, receive_pairing};
    #[cfg(target_os = "ios")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        handle,
        derive,
        preview,
        frame_painted,
        wear_icon,
        receive_pairing,
        cancel_receive_pairing
    ]);
    #[cfg(not(any(target_os = "ios", target_os = "macos")))]
    let builder = builder.invoke_handler(tauri::generate_handler![handle, derive, preview, frame_painted]);
    builder
        .setup(|tauri| {
            system::opened(&main_window(tauri.handle()).ok_or("The window is missing.")?)?;
            let handle = tauri.handle().clone();
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(500));
                    #[cfg(target_os = "macos")]
                    let device_idle = system_lock::device_idle_ms();
                    #[cfg(not(target_os = "macos"))]
                    let device_idle = None;
                    if locked(&handle).tick_with_device_idle(now_ms(), this_year(), device_idle) {
                        let _ = handle.emit(CHANGED, ());
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

const MAIN: &str = "main";

fn main_window(handle: &AppHandle) -> Option<WebviewWindow> {
    handle.get_webview_window(MAIN)
}

fn locked(handle: &AppHandle) -> MutexGuard<'_, App> {
    handle.state::<Shared>().inner().0.lock().expect("no crash while holding the app")
}

type Frame = (Screen, Option<u64>);

#[tauri::command]
fn handle(app: AppHandle, window: WebviewWindow, did: Did) -> Frame {
    // A phone has the one window and no palette.
    #[cfg(mobile)]
    let _ = window;
    // Using the window puts the palette away, unless something in the palette is half typed.
    #[cfg(desktop)]
    if window.label() == MAIN && !matches!(did, Did::Look) {
        let (open, holds) = {
            let shared = locked(&app);
            (shared.in_palette(), shared.palette_holds())
        };
        if holds {
            return settle(&app);
        }
        if open {
            palette::dismiss(&app);
        }
    }
    locked(&app).apply(did);
    settle(&app)
}

/// The picture of an image file on show.
#[tauri::command]
fn preview(app: AppHandle, id: String) -> Option<String> {
    locked(&app).preview(&id)
}

/// The slow part of unlocking, away from the main thread so that the window keeps painting.
#[tauri::command(async)]
fn derive(app: AppHandle) -> Frame {
    {
        let mut app = locked(&app);
        if app.is_deriving() {
            app.derive();
        }
    }
    settle(&app)
}

/// Does what the app asked for: quit, open a link, show a file panel, put the palette away, or gray out menu
/// items.
fn settle(handle: &AppHandle) -> Frame {
    let (frame, quit, wants_file, wants_open, wants_pair, leave, shortcut, can) = {
        let mut app = locked(handle);
        let wants = (app.wants_file.take(), app.wants_open.take(), std::mem::take(&mut app.wants_pair));
        let shortcut = std::mem::take(&mut app.wants_shortcut).then(|| app.shortcut.clone());
        let leave: Option<Leave> = app.take_leave();
        #[cfg(target_os = "ios")]
        let resume = phone::foreground_frame();
        #[cfg(not(target_os = "ios"))]
        let resume = None;
        (
            (app.screen(system::shortcut), resume),
            app.quit,
            wants.0,
            wants.1,
            wants.2,
            leave,
            shortcut,
            system::available(&app),
        )
    };
    // These wait for the main thread, which may itself be waiting for the app, so it has to be free by now.
    if quit {
        handle.exit(0);
    }
    system::enable(handle, &can);
    if let Some(shortcut) = shortcut {
        system::watch(handle, &shortcut);
    }
    // Before a link is opened, so that the browser ends up in front.
    if let Some(leave) = leave {
        system::leave(handle, leave);
    }
    // The app gives only web, mail and telephone addresses.
    if let Some(address) = wants_open
        && let Err(e) = handle.opener().open_url(address, None::<&str>)
    {
        locked(handle).complain(format!("Could not open it: {e}"));
        let _ = handle.emit(CHANGED, ());
    }
    if let Some(action) = wants_file {
        system::ask_for_file(handle, action);
    }
    if wants_pair {
        let _ = handle.emit("pair", ());
    }
    frame
}

#[tauri::command]
fn frame_painted(app: AppHandle, epoch: u64) {
    #[cfg(target_os = "ios")]
    phone::frame_painted(&app, epoch);
    #[cfg(not(target_os = "ios"))]
    let _ = (app, epoch);
}

/// Runs an action that did not come from a window's page.
#[cfg(desktop)]
fn act(handle: &AppHandle, action: Action) {
    locked(handle).run(action);
    settle(handle);
    let _ = handle.emit(CHANGED, ());
}
