//! macOS system events that end a vault session without an idle timer.

#![allow(unsafe_code, reason = "Apple notification APIs are called through Objective-C")]

use block2::RcBlock;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceWillPowerOffNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
use objc2_foundation::{NSDistributedNotificationCenter, NSNotificationCenter, NSNotificationName, ns_string};
use tauri::AppHandle;

use crate::{locked, palette};

/// Time since user input anywhere in the current Mac session, not just in Passcloud.
pub(crate) fn device_idle_ms() -> Option<u64> {
    // CoreGraphics' kCGAnyInputEventType is 0xFFFFFFFF, not a single input event.
    let seconds =
        CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::HIDSystemState, CGEventType(u32::MAX));
    (seconds.is_finite() && seconds >= 0.0).then_some((seconds * 1000.0) as u64)
}

pub(crate) fn watch(handle: &AppHandle) {
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    let lock = {
        let handle = handle.clone();
        move || {
            let changed = locked(&handle).lock_on_system_event();
            if changed {
                let on_main = handle.clone();
                let _ = handle.run_on_main_thread(move || palette::dismiss(&on_main, false));
            }
        }
    };
    // SAFETY: AppKit supplies these static notification names for the workspace center.
    let workspace_events = unsafe {
        [
            NSWorkspaceWillSleepNotification,
            // Also on wake, in case sleep suspended the process before it received the first event.
            NSWorkspaceDidWakeNotification,
            NSWorkspaceScreensDidSleepNotification,
            NSWorkspaceSessionDidResignActiveNotification,
            NSWorkspaceWillPowerOffNotification,
        ]
    };
    for name in workspace_events {
        observe(&workspace, name, lock.clone());
    }
    // macOS broadcasts these separately from NSWorkspace events, including when the display stays on.
    for name in [ns_string!("com.apple.screenIsLocked"), ns_string!("com.apple.screensaver.didstart")] {
        observe(&distributed, name, lock.clone());
    }
    locked(handle).system_lock_available = true;
}

fn observe(center: &NSNotificationCenter, name: &NSNotificationName, callback: impl Fn() + Send + Sync + 'static) {
    let block = RcBlock::new(move |_| callback());
    // SAFETY: No sender or queue is supplied. The callback can run on the posting thread and does not borrow.
    // The center keeps the observer alive for the app's lifetime.
    unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn notification_observer_only_dispatches_matching_events() {
        let center = NSNotificationCenter::new();
        let (sent, received) = mpsc::channel();
        let expected = ns_string!("passcloud.test.system-lock");
        observe(&center, expected, move || sent.send(()).unwrap());
        // SAFETY: The private local center has no other observers, and no sender is supplied.
        unsafe {
            center.postNotificationName_object(ns_string!("passcloud.test.other"), None);
            assert!(received.try_recv().is_err());
            center.postNotificationName_object(expected, None);
        }
        received.try_recv().unwrap();
    }
}
