//! The quick-access palette: a small window on top of everything, summoned by a key from any program. It
//! paints the same [`App`](passcloud_app::App) as the window.

use std::sync::{Mutex, PoisonError};

use tauri::{
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry, plugin::TauriPlugin,
    window::Color,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{CHANGED, locked, main_window};

pub const LABEL: &str = "palette";

/// The process that was in front before the palette, to give the keyboard back to.
#[derive(Default)]
pub struct Before(Mutex<Option<i32>>);

pub fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|handle, _, event| {
            if event.state() == ShortcutState::Pressed {
                summon(handle);
            }
        })
        .build()
}

/// Watches for the key that summons the palette, in place of any watched before. Empty watches for none.
pub fn watch(handle: &AppHandle, shortcut: &str) {
    let keys = handle.global_shortcut();
    let watched = keys.unregister_all().and_then(|()| match shortcut {
        "" => Ok(()),
        shortcut => keys.register(shortcut),
    });
    if let Err(e) = watched {
        locked(handle).complain(format!("Could not use {shortcut} for quick access: {e}"));
        let _ = handle.emit(CHANGED, ());
    }
}

pub fn build(handle: &AppHandle, ground: Color) -> tauri::Result<()> {
    // Made at start and kept hidden, so that it appears at once.
    let builder = WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("index.html".into()))
        .title("Passcloud Quick Access")
        .inner_size(660.0, 440.0)
        .center()
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .background_color(ground)
        .disable_drag_drop_handler()
        .visible(false)
        .focused(false);
    #[cfg(target_os = "macos")]
    {
        let palette = builder.build()?;
        join_fullscreen_spaces(&palette)?;
    }
    #[cfg(not(target_os = "macos"))]
    builder.build()?;
    Ok(())
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "Tauri exposes the AppKit window as a native pointer")]
fn join_fullscreen_spaces(palette: &WebviewWindow) -> tauri::Result<()> {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior as Behavior};

    // SAFETY: setup runs on the main thread and the live Tauri window owns this NSWindow.
    let window = unsafe { &*palette.ns_window()?.cast::<NSWindow>() };
    // Tauri's all-workspaces option alone only joins ordinary Spaces. The palette is an overlay,
    // not a document window, and should join other applications' fullscreen Spaces too.
    window.setCollectionBehavior(
        Behavior::CanJoinAllSpaces | Behavior::CanJoinAllApplications | Behavior::FullScreenAuxiliary,
    );
    Ok(())
}

fn window(handle: &AppHandle) -> Option<WebviewWindow> {
    handle.get_webview_window(LABEL)
}

fn before(handle: &AppHandle) -> std::sync::MutexGuard<'_, Option<i32>> {
    handle.state::<Before>().inner().0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The key was pressed: shows the palette, or puts it away if it is up.
pub fn summon(handle: &AppHandle) {
    let Some(palette) = window(handle) else { return };
    if locked(handle).in_palette() {
        return dismiss(handle, true);
    }
    // Asked before the palette takes its place.
    let front = front::app();
    let can = {
        let mut app = locked(handle);
        let can = app.palette_can_open();
        if can {
            app.open_palette(front.as_ref().map(|(_, name)| name.clone()));
        }
        can
    };
    // With no vault yet there is only setting one up, which takes the window.
    if !can {
        return show_main(handle);
    }
    *before(handle) = front.map(|(process, _)| process);
    let _ = handle.emit(CHANGED, ());
    let shown = palette.center().and_then(|()| palette.show()).and_then(|()| palette.set_focus());
    if let Err(e) = shown {
        locked(handle).complain(format!("Could not show quick access: {e}"));
    }
}

/// Hides the window, and gives the keyboard back to what had it.
pub fn hide(handle: &AppHandle, give_back: bool) {
    if let Some(palette) = window(handle) {
        let _ = palette.hide();
    }
    let process = before(handle).take();
    if give_back && let Some(process) = process {
        front::activate(process);
    }
    let _ = handle.emit(CHANGED, ());
}

pub fn dismiss(handle: &AppHandle, give_back: bool) {
    locked(handle).close_palette();
    hide(handle, give_back);
}

/// The user clicked somewhere else.
pub fn blurred(handle: &AppHandle) {
    let away = {
        let app = locked(handle);
        app.in_palette() && !app.palette_holds()
    };
    if away {
        dismiss(handle, false);
    }
}

pub fn show_main(handle: &AppHandle) {
    hide(handle, false);
    if let Some(window) = main_window(handle) {
        let _ = window.unminimize().and_then(|()| window.show()).and_then(|()| window.set_focus());
    }
}

/// The application in front. Asking needs no permission; a browser's address would, so it is not asked for.
#[cfg(target_os = "macos")]
mod front {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

    /// Its process and name, unless it is this one.
    pub fn app() -> Option<(i32, String)> {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let process = front.processIdentifier();
        (u32::try_from(process) != Ok(std::process::id()))
            .then(|| (process, front.localizedName().map(|name| name.to_string()).unwrap_or_default()))
    }

    pub fn activate(process: i32) {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(process) {
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }
}

/// Elsewhere there is no way to ask without more than this app has.
#[cfg(not(target_os = "macos"))]
mod front {
    pub fn app() -> Option<(i32, String)> {
        None
    }

    pub fn activate(_: i32) {}
}
