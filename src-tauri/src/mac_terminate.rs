//! macOS: a quit the system asks for (Dock → Quit, logout, restart, shutdown, or
//! an AppleScript `quit`) goes through the same quit as the Quit menu item (#36).
//!
//! AppKit sends these as `-[NSApplication terminate:]`. tao's app delegate does not
//! implement `applicationShouldTerminate:`, so AppKit terminated at once: no deck
//! was asked about unsaved changes, queued autosave writes were not flushed, and
//! the open decks were not recorded for the next launch. Here the delegate gains
//! that method. With a deck window open it answers "later" and starts the quit;
//! the quit's end replies yes, and a deck that cancels replies no. Logout and
//! shutdown then wait for the prompts instead of cutting them off.
//!
//! The app's own exits (`AppHandle::exit`) stop the event loop with
//! `-[NSApplication stop:]`, not `terminate:`, so they never reach this method.

use std::ffi::CStr;
use std::sync::OnceLock;

use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use tauri::AppHandle;

use crate::deckwindows::{self, SystemQuit};

static APP: OnceLock<AppHandle> = OnceLock::new();

extern "C-unwind" fn should_terminate(
    _this: &AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> NSApplicationTerminateReply {
    let Some(app) = APP.get() else {
        return NSApplicationTerminateReply::TerminateNow;
    };
    match deckwindows::system_quit(app) {
        SystemQuit::Now => NSApplicationTerminateReply::TerminateNow,
        SystemQuit::Later => NSApplicationTerminateReply::TerminateLater,
    }
}

/// Add `applicationShouldTerminate:` to the app delegate's class. Call once, from
/// setup (on the main thread, after the delegate exists).
pub fn install(app: &AppHandle) {
    if APP.set(app.clone()).is_err() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let ns_app = NSApplication::sharedApplication(mtm);
    let delegate: *mut AnyObject = unsafe { msg_send![&*ns_app, delegate] };
    if delegate.is_null() {
        eprintln!("[quit] no app delegate; system quits will skip the quit flow");
        return;
    }
    let class: &AnyClass = unsafe { (*delegate).class() };
    let imp: Imp = unsafe {
        std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> NSApplicationTerminateReply,
            Imp,
        >(should_terminate)
    };
    // NSUInteger return, then self, _cmd and one object argument.
    let types: &CStr = c"Q@:@";
    let added = unsafe {
        objc2::ffi::class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            sel!(applicationShouldTerminate:),
            imp,
            types.as_ptr(),
        )
    };
    if !added.as_bool() {
        eprintln!("[quit] the app delegate already answers applicationShouldTerminate:");
    }
}

/// Answer a terminate request that was told "later". Yes lets AppKit terminate
/// (tao then ends the event loop); no keeps the app running.
pub fn reply(app: &AppHandle, terminate: bool) {
    let _ = app.run_on_main_thread(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(terminate);
        }
    });
}
