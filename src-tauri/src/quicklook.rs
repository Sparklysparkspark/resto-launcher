//! macOS: the real Quick Look panel (as in Finder and Alfred), opened with Shift.
//!
//! Quick Look asks the key window's responder chain for a controller. We add a
//! small controller right after the launcher window in that chain and show the
//! panel without making it key, so typing focus stays in the launcher: arrow
//! keys move through results and the panel follows; Shift or Esc closes it.
//! All functions must run on the main thread (sync Tauri commands do).

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSResponder, NSWindow, NSWindowCollectionBehavior};
use objc2_foundation::{NSInteger, NSString, NSURL};
use objc2_quick_look_ui::{QLPreviewItem, QLPreviewPanel, QLPreviewPanelDataSource};
use std::cell::RefCell;
use std::ffi::c_void;

thread_local! {
    static CONTROLLER: RefCell<Option<Retained<QLController>>> = const { RefCell::new(None) };
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "RestoQuickLookController"]
    struct QLController;

    impl QLController {
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts_control(&self, _panel: Option<&QLPreviewPanel>) -> bool {
            true
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin_control(&self, panel: Option<&QLPreviewPanel>) {
            if let Some(p) = panel {
                unsafe { p.setDataSource(Some(ProtocolObject::from_ref(self))) };
            }
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn end_control(&self, panel: Option<&QLPreviewPanel>) {
            if let Some(p) = panel {
                unsafe { p.setDataSource(None) };
            }
        }
    }

    unsafe impl NSObjectProtocol for QLController {}

    unsafe impl QLPreviewPanelDataSource for QLController {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn number_of_items(&self, _panel: Option<&QLPreviewPanel>) -> NSInteger {
            CURRENT.with(|c| if c.borrow().is_some() { 1 } else { 0 })
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item_at(&self, _panel: Option<&QLPreviewPanel>, _index: NSInteger) -> Option<Retained<ProtocolObject<dyn QLPreviewItem>>> {
            CURRENT.with(|c| c.borrow().clone()).map(|path| {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
                ProtocolObject::from_retained(url)
            })
        }
    }
);

impl QLController {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn mtm() -> Option<MainThreadMarker> {
    MainThreadMarker::new()
}

/// Put our controller right after the launcher window in its responder chain (once).
fn ensure_controller(window: &NSWindow, mtm: MainThreadMarker) {
    CONTROLLER.with(|c| {
        if c.borrow().is_some() {
            return;
        }
        let controller = QLController::new(mtm);
        unsafe {
            let next = window.nextResponder();
            controller.setNextResponder(next.as_deref());
            window.setNextResponder(Some(&controller));
        }
        *c.borrow_mut() = Some(controller);
    });
}

fn panel(mtm: MainThreadMarker) -> Option<Retained<QLPreviewPanel>> {
    unsafe { QLPreviewPanel::sharedPreviewPanel(mtm) }
}

pub fn is_visible() -> bool {
    let Some(mtm) = mtm() else { return false };
    unsafe { QLPreviewPanel::sharedPreviewPanelExists(mtm) && panel(mtm).is_some_and(|p| p.isVisible()) }
}

/// Show `path` in Quick Look. `ns_window` is the launcher's NSWindow.
pub fn show(ns_window: *mut c_void, path: &str) -> bool {
    let Some(mtm) = mtm() else { return false };
    if ns_window.is_null() {
        return false;
    }
    let window: &NSWindow = unsafe { &*(ns_window as *const NSWindow) };
    CURRENT.with(|c| *c.borrow_mut() = Some(path.to_string()));
    ensure_controller(window, mtm);
    let Some(p) = panel(mtm) else { return false };
    unsafe {
        p.updateController();
        // If the responder chain didn't hand us control, feed the panel directly.
        if p.dataSource().is_none() {
            CONTROLLER.with(|c| {
                if let Some(ctrl) = c.borrow().as_ref() {
                    p.setDataSource(Some(ProtocolObject::from_ref(&**ctrl)));
                }
            });
        }
        p.reloadData();
        p.setCurrentPreviewItemIndex(0);
        // Above the launcher, which is itself an always-on-top window.
        p.setLevel(window.level() + 1);
        p.setCollectionBehavior(over_everything());
        p.orderFront(None);
        // Keep typing in the launcher: arrows move the selection, Shift/Esc close.
        window.makeKeyWindow();
    }
    true
}

/// Visible on every Space, including over full-screen apps.
fn over_everything() -> NSWindowCollectionBehavior {
    NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::IgnoresCycle
}

/// Let the launcher open on top of full-screen apps, like Spotlight and Alfred.
pub fn float_over_fullscreen(ns_window: *mut c_void) {
    if ns_window.is_null() || mtm().is_none() {
        return;
    }
    let window: &NSWindow = unsafe { &*(ns_window as *const NSWindow) };
    window.setCollectionBehavior(over_everything());
    // Above full-screen windows and the menu bar.
    window.setLevel(objc2_app_kit::NSPopUpMenuWindowLevel);
}

/// True when the Quick Look panel has keyboard focus (the rep clicked it).
pub fn has_focus() -> bool {
    let Some(mtm) = mtm() else { return false };
    unsafe { QLPreviewPanel::sharedPreviewPanelExists(mtm) && panel(mtm).is_some_and(|p| p.isKeyWindow()) }
}

/// Point an open panel at a different file (arrow keys in the launcher).
pub fn update(path: &str) -> bool {
    if !is_visible() {
        return false;
    }
    CURRENT.with(|c| *c.borrow_mut() = Some(path.to_string()));
    if let Some(p) = mtm().and_then(panel) {
        unsafe {
            p.reloadData();
            p.refreshCurrentPreviewItem();
        }
    }
    true
}

pub fn close() {
    if is_visible() {
        if let Some(p) = mtm().and_then(panel) {
            p.orderOut(None);
        }
    }
    CURRENT.with(|c| *c.borrow_mut() = None);
}

/// Is this screen point (top-left origin, in points) inside the Quick Look panel?
pub fn contains_point(x: f64, y: f64) -> bool {
    if !is_visible() {
        return false;
    }
    let Some(p) = mtm().and_then(panel) else { return false };
    let f = p.frame();
    // Cocoa measures from the bottom of the main screen; clicks from the top.
    let main_h = core_graphics::display::CGDisplay::main().bounds().size.height;
    let top = main_h - (f.origin.y + f.size.height);
    x >= f.origin.x && x < f.origin.x + f.size.width && y >= top && y < top + f.size.height
}
