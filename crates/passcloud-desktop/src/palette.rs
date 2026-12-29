//! The quick-access palette: a small window on top of everything, summoned by a key from any program. It
//! paints the same [`App`](passcloud_app::App) as the window.

#[cfg(target_os = "macos")]
mod panel;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Wry, plugin::TauriPlugin, window::Color};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{CHANGED, locked, main_window};

pub const LABEL: &str = "palette";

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
    let palette = WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("index.html".into()))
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
        .focused(false)
        .build()?;
    #[cfg(target_os = "macos")]
    panel::install(&palette)?;
    #[cfg(not(target_os = "macos"))]
    drop(palette);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn show(palette: &tauri::WebviewWindow) -> tauri::Result<()> {
    palette.center()?;
    palette.show()?;
    palette.set_focus()
}

#[cfg(target_os = "macos")]
use panel::show;

/// The key was pressed: shows the palette, or puts it away if it is up.
pub fn summon(handle: &AppHandle) {
    let Some(palette) = handle.get_webview_window(LABEL) else { return };
    if locked(handle).in_palette() {
        return dismiss(handle);
    }
    #[cfg(target_os = "macos")]
    let front = panel::front_app();
    #[cfg(not(target_os = "macos"))]
    let front = None;
    let can = {
        let mut app = locked(handle);
        let can = app.palette_can_open();
        if can {
            app.open_palette(front);
        }
        can
    };
    // With no vault yet there is only setting one up, which takes the window.
    if !can {
        return show_main(handle);
    }
    let _ = handle.emit(CHANGED, ());
    if let Err(e) = show(&palette) {
        locked(handle).complain(format!("Could not show quick access: {e}"));
        dismiss(handle);
    }
}

pub fn hide(handle: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = handle.run_on_main_thread(panel::hide);
    #[cfg(not(target_os = "macos"))]
    if let Some(palette) = handle.get_webview_window(LABEL) {
        let _ = palette.hide();
    }
    let _ = handle.emit(CHANGED, ());
}

pub fn dismiss(handle: &AppHandle) {
    locked(handle).close_palette();
    hide(handle);
}

/// The user clicked somewhere else.
pub fn blurred(handle: &AppHandle) {
    let away = {
        let app = locked(handle);
        app.in_palette() && !app.palette_holds()
    };
    if away {
        dismiss(handle);
    }
}

pub fn show_main(handle: &AppHandle) {
    hide(handle);
    if let Some(window) = main_window(handle) {
        let _ = window.unminimize().and_then(|()| window.show()).and_then(|()| window.set_focus());
    }
}
