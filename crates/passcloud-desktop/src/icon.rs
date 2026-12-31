//! Dresses the app in the icon its user chose: the Dock on a Mac, the home screen on an iPhone or iPad.

#![allow(unsafe_code, reason = "Apple's frameworks are called through Objective-C")]

use objc2::MainThreadMarker;
use tauri::AppHandle;

/// The name of the default, which each system already has as the app's own.
const DEFAULT: &str = "cloudLock";

/// `icon` is a name of `AppIcon`, and `png` its picture in base64 for the system that needs one.
#[tauri::command]
pub fn wear_icon(app: AppHandle, icon: String, png: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let picture = {
        use base64::{Engine, engine::general_purpose::STANDARD};
        STANDARD.decode(png).map_err(|e| e.to_string())?
    };
    #[cfg(target_os = "ios")]
    drop(png);
    app.run_on_main_thread(move || {
        let Some(main) = MainThreadMarker::new() else { return };
        #[cfg(target_os = "macos")]
        dock(main, &icon, &picture);
        #[cfg(target_os = "ios")]
        home_screen(main, &icon);
    })
    .map_err(|e| e.to_string())
}

/// Lasts while the app runs; the window asks again at each start.
#[cfg(target_os = "macos")]
fn dock(main: MainThreadMarker, icon: &str, png: &[u8]) {
    use objc2::AnyThread;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    // No image puts the bundle's own back.
    let image = (icon != DEFAULT).then(|| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))).flatten();
    // SAFETY: on the main thread, with an image or none.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(image.as_deref()) };
}

/// The system keeps the choice, and tells the user when it changes.
#[cfg(target_os = "ios")]
fn home_screen(main: MainThreadMarker, icon: &str) {
    use objc2_foundation::NSString;
    use objc2_ui_kit::UIApplication;

    let app = UIApplication::sharedApplication(main);
    let name = (icon != DEFAULT).then(|| NSString::from_str(&format!("AppIcon-{icon}")));
    if !app.supportsAlternateIcons() || app.alternateIconName() == name {
        return;
    }
    app.setAlternateIconName_completionHandler(name.as_deref(), None);
}
