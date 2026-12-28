//! Native macOS text insertion: AppKit for app focus and the pasteboard, CoreGraphics for Cmd+V.
//! Requires only the Accessibility permission (no AppleScript, no Automation prompt).

use super::ForegroundWindowInfo;
use core_foundation::base::{CFRelease, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::ClassType;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSPasteboardItem, NSPasteboardTypeString,
    NSPanel, NSPasteboardWriting, NSRunningApplication, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSArray, NSString};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(element: CFTypeRef, attr: CFStringRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(element: CFTypeRef, attr: CFStringRef, value: CFTypeRef) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
}

const KEY_V: u16 = 9;

/// Turns the pill into a floating panel. macOS lets only panels appear over another app's
/// full-screen window, and a panel does not take the keyboard from the app being typed in.
pub fn make_floating_panel(window: *mut std::ffi::c_void) {
    // SAFETY: Tauri hands out its live NSWindow, and this runs during setup on the main thread
    let Some(window) = (unsafe { (window as *const NSWindow).as_ref() }) else { return };
    let object: &AnyObject = window;
    // SAFETY: NSPanel is a subclass of NSWindow that needs no more memory than the window has
    if object.class().instance_size() >= NSPanel::class().instance_size() {
        unsafe { AnyObject::set_class(object, NSPanel::class()) };
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        window.setHidesOnDeactivate(false);
    }
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setLevel(25); // the menu bar's own level (NSStatusWindowLevel)
}

pub fn show_without_focus(window: *mut std::ffi::c_void) {
    // SAFETY: Tauri hands out its live NSWindow, and the caller is on the main thread
    if let Some(window) = unsafe { (window as *const NSWindow).as_ref() } {
        window.orderFrontRegardless();
    }
}

/// Whether the user has granted Accessibility access, optionally showing the system prompt.
pub fn accessibility_trusted(prompt: bool) -> bool {
    let key = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::from(prompt).as_CFType())]);
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) }
}

fn with_app_element<T>(pid: i32, f: impl FnOnce(CFTypeRef) -> T) -> Option<T> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return None;
        }
        // Never let an unresponsive app hang dictation.
        AXUIElementSetMessagingTimeout(app, 0.3);
        let result = f(app);
        CFRelease(app);
        Some(result)
    }
}

/// Title of the app's focused window; empty without Accessibility access.
fn focused_window_title(pid: i32) -> String {
    if !accessibility_trusted(false) {
        return String::new();
    }
    let copy = |element: CFTypeRef, name: &'static str| -> Option<CFType> {
        let attr = CFString::from_static_string(name);
        let mut value: CFTypeRef = std::ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(element, attr.as_concrete_TypeRef(), &mut value) };
        (err == 0 && !value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
    };
    with_app_element(pid, |app| {
        let window = copy(app, "AXFocusedWindow")?;
        copy(window.as_CFTypeRef(), "AXTitle")?.downcast::<CFString>().map(|s| s.to_string())
    })
    .flatten()
    .unwrap_or_default()
}

fn frontmost_pid() -> Option<i32> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace().frontmostApplication().map(|app| app.processIdentifier())
    })
}

pub fn get_foreground_window() -> Option<ForegroundWindowInfo> {
    let (pid, process_name) = autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let name = app.localizedName().map(|n| n.to_string()).unwrap_or_default();
        Some((app.processIdentifier(), name))
    })?;
    let title = focused_window_title(pid);
    Some(ForegroundWindowInfo {
        hwnd: pid as isize,
        title: if title.is_empty() { process_name.clone() } else { title },
        process_name,
    })
}

/// Brings the target app to the front and waits until it really is.
fn activate_app(pid: i32) -> Result<(), String> {
    if frontmost_pid() == Some(pid) {
        return Ok(());
    }
    autoreleasepool(|_| {
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .ok_or("The target application was closed before text could be inserted.")?;
        #[allow(deprecated)]
        app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        Ok::<(), String>(())
    })?;
    // macOS 14+ may ignore activation requests from background apps; Accessibility does not.
    let attr = CFString::from_static_string("AXFrontmost");
    with_app_element(pid, |app| unsafe {
        AXUIElementSetAttributeValue(app, attr.as_concrete_TypeRef(), CFBoolean::true_value().as_CFTypeRef())
    });

    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1000) {
        if frontmost_pid() == Some(pid) {
            sleep(Duration::from_millis(60)); // let the app restore its focused text field
            return Ok(());
        }
        sleep(Duration::from_millis(20));
    }
    Err("Could not switch back to the target application.".to_string())
}

/// Copies every item and format on the pasteboard, so images, files and rich text survive a paste.
fn snapshot_pasteboard(pb: &NSPasteboard) -> Vec<Retained<NSPasteboardItem>> {
    let Some(items) = pb.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let copy = NSPasteboardItem::new();
            for kind in item.types().iter() {
                if let Some(data) = item.dataForType(&kind) {
                    copy.setData_forType(&data, &kind);
                }
            }
            copy
        })
        .collect()
}

fn write_text(pb: &NSPasteboard, text: &str, transient: bool) -> bool {
    pb.clearContents();
    let ok = pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    if transient {
        // Convention that tells clipboard managers not to record this entry.
        pb.setString_forType(&NSString::from_str(""), &NSString::from_str("org.nspasteboard.TransientType"));
    }
    ok
}

/// Puts text on the clipboard for the user to paste themselves.
pub fn set_clipboard_text(text: &str) -> bool {
    autoreleasepool(|_| write_text(&NSPasteboard::generalPasteboard(), text, false))
}

fn press_cmd_v() -> Result<(), String> {
    // A private source keeps physically held hotkey modifiers (Ctrl, Option) out of the shortcut.
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|_| "Could not create a keyboard event source.")?;
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.clone(), KEY_V, down)
            .map_err(|_| "Could not create a keyboard event.")?;
        event.set_flags(CGEventFlags::CGEventFlagCommand);
        event.post(CGEventTapLocation::HID);
        sleep(Duration::from_millis(12));
    }
    Ok(())
}

pub fn insert_text(target_pid: isize, text: &str, restore_delay_ms: u64) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    if !accessibility_trusted(true) {
        set_clipboard_text(text);
        return Err("Copied: press Cmd+V. To type for you, AMIYO FLOW needs Accessibility access. If it is already on, remove it and add it again.".to_string());
    }
    if target_pid > 0 {
        if let Err(e) = activate_app(target_pid as i32) {
            set_clipboard_text(text);
            return Err(format!("{} Your text was copied to the clipboard.", e));
        }
    }

    // Runs on its own thread so the caller continues as soon as the text is pasted, instead of
    // waiting for the clipboard to be restored.
    let (pasted_tx, pasted_rx) = std::sync::mpsc::channel();
    let text = text.to_string();
    std::thread::spawn(move || {
        // A second paste waits here until the first one has given the clipboard back.
        static CLIPBOARD_IN_USE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _in_use = CLIPBOARD_IN_USE.lock();
        autoreleasepool(|_| paste_and_restore(&text, restore_delay_ms, &pasted_tx));
    });
    pasted_rx.recv().unwrap_or_else(|_| Err("The text could not be pasted.".to_string()))
}

fn paste_and_restore(text: &str, restore_delay_ms: u64, pasted: &std::sync::mpsc::Sender<Result<(), String>>) {
    let pb = NSPasteboard::generalPasteboard();
    let saved = snapshot_pasteboard(&pb);
    if !write_text(&pb, text, true) {
        let _ = pasted.send(Err("Could not write to the clipboard.".to_string()));
        return;
    }
    let our_change = pb.changeCount();
    sleep(Duration::from_millis(30));
    let result = press_cmd_v();
    let failed = result.is_err();
    let _ = pasted.send(result);
    if failed {
        return; // the text stays on the clipboard for the user to paste
    }

    // Give slow (Electron/Chromium) apps time to read the pasteboard before restoring it.
    sleep(Duration::from_millis(restore_delay_ms.clamp(400, 3000)));
    // If something else was copied meanwhile, that newer content wins.
    if pb.changeCount() == our_change {
        pb.clearContents();
        if !saved.is_empty() {
            let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
                saved.into_iter().map(ProtocolObject::from_retained).collect();
            pb.writeObjects(&NSArray::from_retained_slice(&objects));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses a private pasteboard, so the user's clipboard is never touched.
    #[test]
    fn pasteboard_keeps_unicode_and_restores_all_formats() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        let custom = NSString::from_str("com.amiyoflow.test-format");
        pb.clearContents();
        pb.setString_forType(&NSString::from_str("before"), unsafe { NSPasteboardTypeString });
        pb.setString_forType(&NSString::from_str("rich"), &custom);

        let saved = snapshot_pasteboard(&pb);
        let text = "Café — नमस्ते বাংলা 🚀";
        assert!(write_text(&pb, text, true));
        assert_eq!(pb.stringForType(unsafe { NSPasteboardTypeString }).unwrap().to_string(), text);

        pb.clearContents();
        let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
            saved.into_iter().map(ProtocolObject::from_retained).collect();
        assert!(pb.writeObjects(&NSArray::from_retained_slice(&objects)));
        assert_eq!(pb.stringForType(unsafe { NSPasteboardTypeString }).unwrap().to_string(), "before");
        assert_eq!(pb.stringForType(&custom).unwrap().to_string(), "rich");
    }
}
