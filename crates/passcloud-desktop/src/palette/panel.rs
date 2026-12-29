//! A regular window's set_focus activates Passcloud and can switch out of another app's Space.
//! A nonactivating panel takes keyboard input without changing the active application.

#![allow(unsafe_code, reason = "AppKit panel initialization and Tauri's native WebKit view")]

use std::cell::OnceCell;

use block2::RcBlock;
use objc2::{MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSPanel, NSScreen, NSStatusWindowLevel, NSView,
    NSWindowCollectionBehavior as Behavior, NSWindowDidResignKeyNotification, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSNotificationCenter, NSPoint, NSPointInRect, NSRect};
use tauri::{Manager, WebviewWindow};

define_class!(
    // Borderless panels otherwise reject keyboard focus.
    #[unsafe(super(NSPanel))]
    #[name = "PasscloudQuickAccessPanel"]
    struct QuickPanel;

    impl QuickPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { true }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool { false }
    }
);

thread_local! {
    static PANEL: OnceCell<Retained<QuickPanel>> = const { OnceCell::new() };
}

pub(super) fn install(palette: &WebviewWindow) -> tauri::Result<()> {
    let handle = palette.app_handle().clone();
    palette.with_webview(move |webview| {
        // SAFETY: with_webview runs on the main thread with a live WKWebView (an NSView).
        let view = unsafe { &*webview.inner().cast::<NSView>() };
        let mtm = view.mtm();
        let source = view.window().expect("attached palette webview");
        let content = source.contentView().expect("palette content view");
        let frame = content.bounds();
        // SAFETY: NSPanel's designated initializer. NonactivatingPanel must be set at creation.
        let panel: Retained<QuickPanel> = unsafe {
            msg_send![super(QuickPanel::alloc(mtm).set_ivars(())),
                initWithContentRect: frame,
                styleMask: NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        panel.setTitle(&source.title());
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(false);
        panel.setHidesOnDeactivate(false);
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            Behavior::CanJoinAllSpaces
                | Behavior::CanJoinAllApplications
                | Behavior::FullScreenAuxiliary
                | Behavior::FullScreenDisallowsTiling
                | Behavior::IgnoresCycle,
        );

        // Preserve Wry's entire responder chain and IPC identity. The Tauri host stays hidden.
        source.makeFirstResponder(None);
        source.setContentView(Some(&NSView::new(mtm)));
        panel.setContentView(Some(&content));
        panel.makeFirstResponder(Some(view));

        let blur = RcBlock::new(move |_| super::blurred(&handle));
        // SAFETY: the center retains this callback for the lifetime of the one panel.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWindowDidResignKeyNotification),
                Some(&panel),
                None,
                &blur,
            );
        }
        PANEL.with(|slot| assert!(slot.set(panel).is_ok()));
    })
}

pub(super) fn show(palette: &WebviewWindow) -> tauri::Result<()> {
    palette.run_on_main_thread(|| {
        PANEL.with(|slot| {
            let panel = slot.get().expect("installed palette");
            // The hidden host's monitor can be on a completely different desktop.
            let pointer = NSEvent::mouseLocation();
            if let Some(screen) = NSScreen::screens(panel.mtm()).iter().find(|s| NSPointInRect(pointer, s.frame())) {
                panel.setFrameOrigin(center(screen.visibleFrame(), panel.frame()));
            }
            panel.orderFrontRegardless();
            panel.makeKeyWindow();
        })
    })
}

fn center(screen: NSRect, panel: NSRect) -> NSPoint {
    NSPoint::new(
        screen.origin.x + (screen.size.width - panel.size.width) / 2.0,
        screen.origin.y + (screen.size.height - panel.size.height) / 2.0,
    )
}

pub(super) fn hide() {
    PANEL.with(|slot| slot.get().expect("installed palette").orderOut(None));
}

pub(super) fn front_app() -> Option<String> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    (u32::try_from(app.processIdentifier()) != Ok(std::process::id()))
        .then(|| app.localizedName().map(|name| name.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSSize;

    #[test]
    fn palette_moves_from_the_old_display_to_the_center_of_the_pointed_display() {
        let old = NSRect::new(NSPoint::new(600.0, 320.0), NSSize::new(660.0, 440.0));
        let screen = NSRect::new(NSPoint::new(-1080.0, -250.0), NSSize::new(1080.0, 1920.0));
        assert_eq!(center(screen, old), NSPoint::new(-870.0, 490.0));
    }
}
