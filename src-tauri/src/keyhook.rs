//! System-wide keyboard listening (for snippet expansion) and key sending
//! (to erase the keyword, paste, and place the caret).
//!
//! macOS: a listen-only CGEventTap on the main run loop. rdev is not used on
//! macOS because it looks up the keyboard layout off the main thread, which
//! crashes on current macOS versions.
//! Windows/Linux: rdev's low-level hook on a background thread, enigo to send keys.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

/// What the expander needs to know about a key press.
#[derive(Debug, Clone, Copy)]
pub enum KeyEvent {
    Char(char),
    Backspace,
    /// Caret moved, focus changed, or a shortcut was pressed.
    Reset,
    /// Escape (closes the launcher even if its page doesn't have focus).
    Escape,
    /// A mouse click at this screen point (macOS: points; Windows: pixels).
    Click(f64, f64),
}

/// True while we are sending synthetic keys, so the hook ignores them.
pub static INJECTING: AtomicBool = AtomicBool::new(false);

fn injecting() -> bool {
    INJECTING.load(Ordering::SeqCst)
}

// ---------------------------------------------------------------- macOS ----

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
    use core_graphics::event::{
        CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
        CGEventType, CallbackResult, EventField,
    };
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use foreign_types::ForeignType;
    use std::ffi::c_void;
    use std::sync::atomic::AtomicPtr;

    static TAP_PORT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventKeyboardGetUnicodeString(event: *mut c_void, max: libc_ulong, actual: *mut libc_ulong, buf: *mut u16);
        fn CGEventTapEnable(tap: *mut c_void, enable: bool);
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
    }
    #[allow(non_camel_case_types)]
    type libc_ulong = std::ffi::c_ulong;

    // macOS virtual key codes.
    const KC_RETURN: i64 = 36;
    const KC_TAB: i64 = 48;
    const KC_DELETE: i64 = 51; // Backspace
    const KC_ESCAPE: i64 = 53;
    const KC_V: u16 = 9;
    const KC_LEFT: u16 = 123;
    const CARET_KEYS: &[i64] = &[
        KC_RETURN, KC_TAB, KC_ESCAPE, 76, /* keypad enter */
        115, 116, 117, 119, 121, /* home, pgup, fwd-delete, end, pgdn */
        123, 124, 125, 126, /* arrows */
    ];

    pub fn has_listen_access() -> bool {
        unsafe { CGPreflightListenEventAccess() }
    }

    pub fn request_listen_access() {
        unsafe {
            CGRequestListenEventAccess();
        }
    }

    /// Must be called on the main thread: the tap is attached to the main run loop.
    pub fn start(tx: Sender<KeyEvent>) -> Result<(), String> {
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            vec![CGEventType::KeyDown, CGEventType::LeftMouseDown, CGEventType::RightMouseDown],
            move |_proxy, etype, event| {
                match etype {
                    CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
                        let port = TAP_PORT.load(Ordering::SeqCst);
                        if !port.is_null() {
                            unsafe { CGEventTapEnable(port, true) };
                        }
                    }
                    _ if injecting() => {}
                    CGEventType::KeyDown => {
                        let _ = tx.send(classify(event));
                    }
                    _ => {
                        let at = event.location();
                        let _ = tx.send(KeyEvent::Click(at.x, at.y));
                    }
                }
                CallbackResult::Keep
            },
        )
        .map_err(|_| "Keyboard access not granted (Input Monitoring)".to_string())?;

        let source = tap
            .mach_port()
            .create_runloop_source(0)
            .map_err(|_| "Could not attach keyboard listener".to_string())?;
        CFRunLoop::get_main().add_source(&source, unsafe { kCFRunLoopCommonModes });
        tap.enable();
        use core_foundation::base::TCFType;
        TAP_PORT.store(tap.mach_port().as_concrete_TypeRef() as *mut c_void, Ordering::SeqCst);
        // The tap and its source live for the rest of the app's life.
        std::mem::forget(source);
        std::mem::forget(tap);
        Ok(())
    }

    fn classify(event: &CGEvent) -> KeyEvent {
        if event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) == KC_ESCAPE {
            return KeyEvent::Escape;
        }
        let flags = event.get_flags();
        if flags.intersects(CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagControl) {
            return KeyEvent::Reset;
        }
        let code = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
        if code == KC_DELETE {
            return KeyEvent::Backspace;
        }
        if CARET_KEYS.contains(&code) {
            return KeyEvent::Reset;
        }
        let mut buf = [0u16; 8];
        let mut len: libc_ulong = 0;
        unsafe {
            CGEventKeyboardGetUnicodeString(event.as_ptr() as *mut c_void, buf.len() as libc_ulong, &mut len, buf.as_mut_ptr());
        }
        let s = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
        match s.chars().next() {
            Some(c) if !c.is_control() => KeyEvent::Char(c),
            _ => KeyEvent::Reset,
        }
    }

    fn post(code: u16, flags: CGEventFlags) {
        let Ok(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return };
        for down in [true, false] {
            if let Ok(ev) = CGEvent::new_keyboard_event(src.clone(), code, down) {
                ev.set_flags(flags);
                ev.post(CGEventTapLocation::HID);
            }
        }
    }

    pub fn tap_backspace() {
        post(KC_DELETE as u16, CGEventFlags::CGEventFlagNull);
    }
    pub fn tap_left() {
        post(KC_LEFT, CGEventFlags::CGEventFlagNull);
    }
    pub fn send_paste() {
        post(KC_V, CGEventFlags::CGEventFlagCommand);
    }
}

// ------------------------------------------------------- Windows / Linux ----

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    use rdev::{EventType, Key as RKey};

    pub fn has_listen_access() -> bool {
        true
    }
    #[allow(dead_code)] // only needed on macOS
    pub fn request_listen_access() {}

    pub fn start(tx: Sender<KeyEvent>) -> Result<(), String> {
        std::thread::Builder::new()
            .name("keyhook".into())
            .spawn(move || {
                let mut ctrl = false;
                let mut alt = false;
                let mut meta = false;
                let mut mouse = (0.0, 0.0);
                let _ = rdev::listen(move |event| {
                    match event.event_type {
                        EventType::KeyPress(key) => {
                            match key {
                                RKey::ControlLeft | RKey::ControlRight => ctrl = true,
                                RKey::Alt => alt = true,
                                RKey::MetaLeft | RKey::MetaRight => meta = true,
                                _ => {}
                            }
                            if injecting() || is_modifier(key) {
                                return;
                            }
                            let ev = if key == RKey::Escape {
                                KeyEvent::Escape
                            } else if ctrl && !alt || meta || alt && !ctrl {
                                // Shortcuts. (Ctrl+Alt is AltGr on many layouts, which types characters.)
                                KeyEvent::Reset
                            } else if key == RKey::Backspace {
                                KeyEvent::Backspace
                            } else if is_caret_key(key) {
                                KeyEvent::Reset
                            } else {
                                match event.name.as_deref().and_then(|n| n.chars().next()) {
                                    Some(c) if !c.is_control() => KeyEvent::Char(c),
                                    _ => KeyEvent::Reset,
                                }
                            };
                            let _ = tx.send(ev);
                        }
                        EventType::KeyRelease(key) => match key {
                            RKey::ControlLeft | RKey::ControlRight => ctrl = false,
                            RKey::Alt => alt = false,
                            RKey::MetaLeft | RKey::MetaRight => meta = false,
                            _ => {}
                        },
                        EventType::MouseMove { x, y } => mouse = (x, y),
                        EventType::ButtonPress(_) if !injecting() => {
                            let _ = tx.send(KeyEvent::Click(mouse.0, mouse.1));
                        }
                        _ => {}
                    }
                });
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn is_modifier(k: RKey) -> bool {
        matches!(
            k,
            RKey::ShiftLeft | RKey::ShiftRight | RKey::ControlLeft | RKey::ControlRight | RKey::Alt | RKey::AltGr
                | RKey::MetaLeft | RKey::MetaRight | RKey::CapsLock
        )
    }

    fn is_caret_key(k: RKey) -> bool {
        matches!(
            k,
            RKey::Return | RKey::KpReturn | RKey::Tab | RKey::Escape | RKey::UpArrow | RKey::DownArrow
                | RKey::LeftArrow | RKey::RightArrow | RKey::Home | RKey::End | RKey::PageUp | RKey::PageDown
                | RKey::Delete
        )
    }

    fn with_enigo(f: impl FnOnce(&mut Enigo)) {
        if let Ok(mut e) = Enigo::new(&Settings::default()) {
            f(&mut e);
        }
    }

    pub fn tap_backspace() {
        with_enigo(|e| {
            let _ = e.key(Key::Backspace, Direction::Click);
        });
    }
    pub fn tap_left() {
        with_enigo(|e| {
            let _ = e.key(Key::LeftArrow, Direction::Click);
        });
    }
    pub fn send_paste() {
        with_enigo(|e| {
            let _ = e.key(Key::Control, Direction::Press);
            #[cfg(windows)]
            let _ = e.key(Key::Other(0x56), Direction::Click); // VK_V, layout-independent
            #[cfg(not(windows))]
            let _ = e.key(Key::Unicode('v'), Direction::Click);
            let _ = e.key(Key::Control, Direction::Release);
        });
    }
}

#[allow(unused_imports)]
pub use imp::{has_listen_access, request_listen_access, send_paste, start, tap_backspace, tap_left};

/// Accessibility permission is needed on macOS to send keystrokes (paste).
#[cfg(target_os = "macos")]
pub fn accessibility_trusted(prompt: bool) -> bool {
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> bool;
        static kAXTrustedCheckOptionPrompt: core_foundation::string::CFStringRef;
    }
    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let value = if prompt { CFBoolean::true_value() } else { CFBoolean::false_value() };
        let opts = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
        AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef())
    }
}

#[cfg(not(target_os = "macos"))]
pub fn accessibility_trusted(_prompt: bool) -> bool {
    true
}
