//! What is particular to an iPhone or iPad: its clipboard, sharing a file, and going to the background.

#![allow(unsafe_code, reason = "Apple's frameworks are called through Objective-C")]

use std::{
    env, fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use block2::RcBlock;
use objc2::{
    MainThreadMarker, MainThreadOnly,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSArray, NSDate, NSDictionary, NSNotificationCenter, NSNumber, NSString, NSURL, ns_string};
use objc2_ui_kit::{
    UIActivityViewController, UIApplicationDidBecomeActiveNotification, UIApplicationWillResignActiveNotification,
    UIColor, UIPasteboard, UIPasteboardOptionExpirationDate, UIPasteboardOptionLocalOnly, UIView, UIViewAutoresizing,
    UIViewController,
};
use passcloud_app::{Action, App, Leave, now_ms, this_year};
use passcloud_core::{Id, write_private};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Wry, webview::PlatformWebview};
use tauri_plugin_dialog::{DialogExt, FileAccessMode, PickerMode};

use crate::{CHANGED, locked, main_window};

const PRIVACY_COVER: isize = 0x5043;
/// Odd while inactive; even when the next frame may uncover the app.
static FOREGROUND: AtomicU64 = AtomicU64::new(0);
static FILE_PANEL: AtomicBool = AtomicBool::new(false);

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
        let options = if seconds == 0 {
            NSDictionary::<NSString, AnyObject>::from_slices(&[UIPasteboardOptionLocalOnly], &[&*here])
        } else {
            NSDictionary::<NSString, AnyObject>::from_slices(
                &[UIPasteboardOptionExpirationDate, UIPasteboardOptionLocalOnly],
                &[&*until as &AnyObject, &*here],
            )
        };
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
    // The app may have been terminated with an export sheet open.
    let _ = fs::remove_dir_all(share_folder());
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

/// Cover the webview before UIKit snapshots it. Keep WebKit running under the cover so it can draw on return.
fn away(handle: &AppHandle, away: bool) {
    if away {
        let epoch = FOREGROUND.load(Ordering::Relaxed) | 1;
        FOREGROUND.store(epoch, Ordering::Relaxed);
        if let Some(window) = main_window(handle) {
            let _ = window.with_webview(move |webview| {
                // SAFETY: iOS hands out a WKWebView on the main thread.
                let view = unsafe { &*webview.inner().cast::<UIView>() };
                if view.viewWithTag(PRIVACY_COVER).is_none() {
                    let main = MainThreadMarker::new().expect("on the main thread");
                    let cover = UIView::initWithFrame(UIView::alloc(main), view.bounds());
                    cover.setTag(PRIVACY_COVER);
                    cover.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight);
                    cover.setBackgroundColor(Some(&UIColor::blackColor()));
                    view.addSubview(&cover);
                }
            });
        }
        locked(handle).conceal_on_background();
    } else {
        let mut app = locked(handle);
        app.tick(now_ms(), this_year());
        let epoch = FOREGROUND.load(Ordering::Relaxed);
        if !epoch.is_multiple_of(2) {
            FOREGROUND.store(epoch + 1, Ordering::Relaxed);
        }
    }
    let _ = handle.emit(CHANGED, ());
}

pub(crate) fn foreground_frame() -> Option<u64> {
    let epoch = FOREGROUND.load(Ordering::Relaxed);
    (epoch != 0 && epoch.is_multiple_of(2)).then_some(epoch)
}

pub(crate) fn frame_painted(handle: &AppHandle, epoch: u64) {
    if let Some(window) = main_window(handle) {
        let _ = window.with_webview(move |webview| {
            if foreground_frame() == Some(epoch) {
                // SAFETY: iOS hands out a WKWebView on the main thread.
                let view = unsafe { &*webview.inner().cast::<UIView>() };
                if let Some(cover) = view.viewWithTag(PRIVACY_COVER) {
                    cover.removeFromSuperview();
                }
            }
        });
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
    if FILE_PANEL.swap(true, Ordering::Relaxed) {
        locked(handle).complain("Finish the open file panel first.");
        let _ = handle.emit(CHANGED, ());
        return;
    }
    if !matches!(action, A::Import | A::ImportKeyfile | A::Restore | A::ImportSchema | A::Attach) {
        if let Err(problem) = share_file(handle) {
            end_share(handle, Err(problem), None);
        }
        return;
    }
    let (vault, image) = {
        let mut app = locked(handle);
        (current_vault(&app).cloned(), action == A::Attach && app.choosing_image())
    };
    let app = handle.clone();
    let panel = handle.dialog().file().set_file_access_mode(FileAccessMode::Copy);
    // Leave Documents unfiltered: iOS does not know what a .passcloud file is and would gray it out.
    let panel = if image { panel.set_picker_mode(PickerMode::Image) } else { panel };
    panel.pick_file(move |file| {
        if let Some(file) = file {
            match file.into_path() {
                Ok(path) => {
                    let mut state = locked(&app);
                    if current_vault(&state) == vault.as_ref() {
                        state.use_file(action, &path);
                    }
                    // Files and Photos each provide a private copy.
                    let _ = fs::remove_file(path);
                }
                Err(_) => locked(&app).complain("Could not read the selected file."),
            }
        }
        FILE_PANEL.store(false, Ordering::Relaxed);
        crate::settle(&app);
        let _ = app.emit(CHANGED, ());
    });
}

fn current_vault(app: &App) -> Option<&Id> {
    app.session.as_ref().map(|s| &s.header().vault_id)
}

fn share_folder() -> std::path::PathBuf {
    env::temp_dir().join("passcloud-share")
}

fn share_file(handle: &AppHandle) -> Result<(), String> {
    let (name, bytes, vault) = {
        let mut app = locked(handle);
        let name = app.export_name();
        let bytes = app.export_file();
        let vault = app.take_export_vault();
        (name, bytes?, vault)
    };
    let window = main_window(handle).ok_or("The window is missing.")?;
    let folder = share_folder();
    fs::create_dir(&folder).map_err(|e| e.to_string())?;
    let file = folder.join(name);
    write_private(&file, &bytes).map_err(|e| e.to_string())?;
    let app = handle.clone();
    window.with_webview(move |webview| share(app, &webview, &file, vault)).map_err(|e| e.to_string())
}

fn end_share(handle: &AppHandle, result: Result<bool, String>, vault: Option<&Id>) {
    let _ = fs::remove_dir_all(share_folder());
    FILE_PANEL.store(false, Ordering::Relaxed);
    {
        let mut app = locked(handle);
        match result {
            Err(problem) => app.complain(problem),
            Ok(true) => {
                app.say("Shared the file.");
                if let Some(vault) = vault {
                    app.backup_saved(vault);
                }
            }
            Ok(false) => {}
        }
    }
    let _ = handle.emit(CHANGED, ());
}

fn share(handle: AppHandle, webview: &PlatformWebview, file: &Path, vault: Option<Id>) {
    let main = MainThreadMarker::new().expect("webviews are only handed out on the main thread");
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    // SAFETY: both pointers are from the live iOS webview on the main thread.
    let (view, controller) =
        unsafe { (&*webview.inner().cast::<UIView>(), &*webview.view_controller().cast::<UIViewController>()) };
    if controller.presentedViewController().is_some() {
        end_share(&handle, Err("Finish the open panel before sharing a file.".into()), None);
        return;
    }
    let done = RcBlock::new(move |_, shared: Bool, _, error: *mut objc2_foundation::NSError| {
        // SAFETY: a non-null error belongs to UIKit for this call.
        let result = unsafe { error.as_ref() }
            .map_or_else(|| Ok(shared.as_bool()), |e| Err(e.localizedDescription().to_string()));
        end_share(&handle, result, vault.as_ref());
    });
    // SAFETY: the completion block has UIKit's expected signature.
    unsafe {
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
