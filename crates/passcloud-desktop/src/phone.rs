//! What is particular to an iPhone or iPad: its clipboard, sharing a file, and going to the background.

#![allow(unsafe_code, reason = "Apple's frameworks are called through Objective-C")]

use std::{env, fs, path::Path, thread, time::Duration};

use block2::RcBlock;
use objc2::{
    MainThreadMarker, MainThreadOnly,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSArray, NSDate, NSDictionary, NSNotificationCenter, NSNumber, NSString, NSURL, ns_string};
use objc2_ui_kit::{
    UIActivityViewController, UIApplicationDidBecomeActiveNotification, UIApplicationWillResignActiveNotification,
    UIPasteboard, UIPasteboardOptionExpirationDate, UIPasteboardOptionLocalOnly, UIView, UIViewController,
};
use passcloud_app::{Action, App, Leave, now_ms, this_year};
use passcloud_core::write_private;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Wry, webview::PlatformWebview};
use tauri_plugin_dialog::DialogExt;

use crate::{CHANGED, locked, main_window};

#[tauri::mobile_entry_point]
fn start() {
    if let Err(e) = crate::run(passcloud_app::default_vault(), copy) {
        panic!("could not start: {e}");
    }
}

/// The system clears it, even if this app is gone by then, and keeps it off the user's other devices.
fn copy(secret: &str, seconds: u64) -> Result<(), String> {
    let text = NSString::from_str(secret);
    let until = NSDate::dateWithTimeIntervalSinceNow(seconds as f64);
    let here = NSNumber::new_bool(true);
    let item = NSDictionary::<NSString, AnyObject>::from_slices(&[ns_string!("public.utf8-plain-text")], &[&*text]);
    // SAFETY: the keys and values are of the types that UIPasteboard documents.
    unsafe {
        let options = NSDictionary::<NSString, AnyObject>::from_slices(
            &[UIPasteboardOptionExpirationDate, UIPasteboardOptionLocalOnly],
            &[&*until as &AnyObject, &*here],
        );
        UIPasteboard::generalPasteboard().setItems_options(&NSArray::from_retained_slice(&[item]), &options);
    }
    Ok(())
}

pub fn configure(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    builder
}

/// Tauri's own events do not do: it says when the app stops being in front, but not when it is back in front
/// after a look at the app switcher or the Control Center.
pub fn opened(window: &WebviewWindow) -> tauri::Result<()> {
    // SAFETY: these are constants.
    let (leaving, back) =
        unsafe { (UIApplicationWillResignActiveNotification, UIApplicationDidBecomeActiveNotification) };
    for (name, is_away) in [(leaving, true), (back, false)] {
        let handle = window.app_handle().clone();
        let block = RcBlock::new(move |_| away(&handle, is_away));
        // SAFETY: UIKit posts these on the main thread. The observer is never removed, so the block stays alive.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                None,
                &block,
            );
        }
    }
    Ok(())
}

/// Hides the accounts from the app switcher, which keeps a picture of the app on disk.
fn away(handle: &AppHandle, away: bool) {
    let just_locked = {
        let mut app = locked(handle);
        let was_open = app.session.is_some();
        if away {
            app.shown = false;
        } else {
            // Nothing ran in the meantime, so it may be past time to lock.
            app.tick(now_ms(), this_year());
        }
        was_open && app.session.is_none()
    };
    let _ = handle.emit(CHANGED, ());
    if just_locked {
        // The page still shows the accounts. Give it time to paint the lock screen.
        let handle = handle.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            hide(&handle, false);
        });
    } else {
        hide(handle, away);
    }
}

fn hide(handle: &AppHandle, hidden: bool) {
    if let Some(window) = main_window(handle) {
        // SAFETY: on iOS this is a WKWebView, which is a UIView, and Tauri runs this on the main thread.
        let _ = window.with_webview(move |webview| unsafe { &*webview.inner().cast::<UIView>() }.setHidden(hidden));
    }
}

/// A phone has no shortcuts to show.
pub fn shortcut(_: Action) -> &'static str {
    ""
}

pub fn available(_: &App) {}

pub fn enable(_: &AppHandle, _: &()) {}

/// A phone has no palette, and no keys to watch for.
pub fn watch(_: &AppHandle, _: &str) {}

pub fn leave(_: &AppHandle, _: Leave) {}

pub fn ask_for_file(handle: &AppHandle, action: Action) {
    use Action as A;
    if !matches!(action, A::Import | A::ImportKeyfile | A::Restore | A::ImportSchema | A::Attach) {
        return share_file(handle);
    }
    let app = handle.clone();
    let mut panel = handle.dialog().file();
    // Asking for pictures alone opens the photo library.
    if action == A::Attach && locked(handle).choosing_image() {
        panel = panel.add_filter("Images", &["image/*"]);
    }
    // Else any file, because iOS does not know what a .passcloud file is and would gray it out.
    panel.pick_file(move |file| {
        if let Some(path) = file.and_then(|file| file.into_path().ok()) {
            locked(&app).use_file(action, &path);
            // This is a copy that iOS made for us.
            let _ = fs::remove_file(path);
            crate::settle(&app);
            let _ = app.emit(CHANGED, ());
        }
    });
}

fn share_file(handle: &AppHandle) {
    // Bound first: a `match` on the call would hold the lock into the arm that takes it again.
    let exported = {
        let mut app = locked(handle);
        app.export_file().map(|bytes| (app.export_name(), bytes))
    };
    let (name, bytes) = match exported {
        Ok(exported) => exported,
        Err(problem) => {
            locked(handle).complain(problem);
            let _ = handle.emit(CHANGED, ());
            return;
        }
    };
    let file = env::temp_dir().join(name);
    let done = match (write_private(&file, &bytes), main_window(handle)) {
        (Err(e), _) => Err(e.to_string()),
        (Ok(()), None) => Err("The window is missing.".into()),
        (Ok(()), Some(window)) => {
            let handle = handle.clone();
            window.with_webview(move |webview| share(handle, &webview, &file)).map_err(|e| e.to_string())
        }
    };
    if let Err(problem) = done {
        locked(handle).complain(problem);
        let _ = handle.emit(CHANGED, ());
    }
}

fn share(handle: AppHandle, webview: &PlatformWebview, file: &Path) {
    let main = MainThreadMarker::new().expect("webviews are only handed out on the main thread");
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    let file = file.to_owned();
    let done = RcBlock::new(move |_, shared: Bool, _, _| {
        let _ = fs::remove_file(&file);
        if shared.as_bool() {
            {
                let mut app = locked(&handle);
                app.say("Shared the file.");
                app.exported();
            }
            let _ = handle.emit(CHANGED, ());
        }
    });
    // SAFETY: the pointers are the WKWebView and its controller, alive while the window is, and the block has
    // the signature UIKit documents.
    unsafe {
        let (view, controller) = (&*webview.inner().cast::<UIView>(), &*webview.view_controller().cast());
        let sheet = UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(main),
            &NSArray::<AnyObject>::from_slice(&[&*url]),
            None,
        );
        sheet.setCompletionWithItemsHandler(RcBlock::as_ptr(&done));
        // An iPad shows it as a popover, which has to come from somewhere.
        if let Some(popover) = sheet.popoverPresentationController() {
            popover.setSourceView(Some(view));
            popover.setSourceRect(view.bounds());
        }
        UIViewController::presentViewController_animated_completion(controller, &sheet, true, None);
    }
}
