
pub mod storage;
pub mod decks;
mod deckwindows;
#[cfg(any(target_os = "macos", test))]
mod restore;

use tauri::menu::{AboutMetadataBuilder, CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::image::Image;
use tauri::{Emitter, Manager};

/// Credits shown in the native About panel (macOS `credits` area; folded into
/// `comments` for the Windows/Linux dialogs, where `credits` is unsupported).
const ABOUT_CREDITS: &str = "Created by David Gleich\n\n\
Built with Tauri, React, Zustand, Vite, CodeMirror, MathJax, highlight.js, \
marked, modern-screenshot, SQLite (rusqlite), and PDFium.\n\n\
Font families (SIL OFL 1.1, each with a matching math font): PT Sans, Lato, \
Libertinus, Libertinus Sans, Computer Modern Sans, Noto Sans, Source Sans 3, \
Source Code Pro, Shantell Sans, Computer Modern Concrete.\n\n\
Monospace / code fonts (SIL OFL 1.1): Fira Code, IBM Plex Mono, Inconsolata, \
JetBrains Mono, PT Mono, Computer Modern Typewriter.\n\n\
Math is set with MathJax using custom math-font packs matched to these fonts.\n\n\
Built with LLMs. Developed with the assistance of Anthropic's Claude (Claude Code).\n\n\
We acknowledge that LLM-assisted coding products pose complex societal questions \
without clear answers regarding copyrighted code that may have been used in \
training without acknowledgement.";

/// The app icon as a tauri Image, decoded from the bundled PNG via the `image`
/// crate. Set explicitly so the native About panel shows the real icon even in
/// `tauri dev` (where there's no bundle .icns to auto-pick).
fn app_about_icon() -> Option<Image<'static>> {
    let img = image::load_from_memory(include_bytes!("../icons/128x128.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(Image::new_owned(img.into_raw(), w, h))
}

mod clip;
pub mod clipcmd;
pub mod clipfmt;
pub mod clipimport;
pub mod nativeclip;
pub mod slidedrag;
// Debug tooling (the Debug menu, its batch/diagnostic commands, the pasteboard
// dump) is compiled ONLY into debug builds — none of it ships in a release
// binary. Every debug:: reference below is #[cfg(debug_assertions)]-gated to match.
#[cfg(debug_assertions)]
mod debug;
// The test MCP server for driving the real app in tests (#217). Debug builds only.
#[cfg(debug_assertions)]
mod testmcp;
mod fscmds;
mod llmtools;
#[cfg(target_os = "macos")]
mod mac_terminate;
#[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
mod mac_toolbar;
mod pasteboard;
mod pdf;
mod youtube_shim;
use std::sync::Mutex;
use once_cell::sync::Lazy;

// Store recent project paths so we can map menu item IDs back to paths
static RECENT_PATHS: Lazy<Mutex<Vec<String>>> = Lazy::new(|| Mutex::new(Vec::new()));

// CLI export mode: store args for the hidden webview to retrieve
static CLI_EXPORT_ARGS: Lazy<Mutex<Option<(String, String)>>> = Lazy::new(|| Mutex::new(None));

/// First existing `*.eigendeck` path in `args` (skips argv[0] and flags).
/// Used to open a deck the OS handed us on double-click / "open with".
fn first_eigendeck_path(args: &[String]) -> Option<String> {
    args.iter()
        .skip(1)
        .find(|a| !a.starts_with('-')
            && a.ends_with(".eigendeck")
            && std::path::Path::new(a).is_file())
        .cloned()
}

/// The path behind an "Open Recent" menu item id (`recent-<index>`).
fn recent_path(id: &str) -> Option<String> {
    let idx: usize = id.strip_prefix("recent-")?.parse().ok()?;
    RECENT_PATHS.lock().unwrap().get(idx).cloned()
}

/// Run a menu item (#36). Every item acts on the deck window in front (the last one
/// focused), never on every deck window; Quit asks each deck window in turn. With
/// no deck window open (macOS after closing the last one), a recent deck opens in a
/// new window and anything else opens an empty one.
pub(crate) fn handle_menu(app: &tauri::AppHandle, id: &str) {
    if id == "quit" {
        deckwindows::start_quit(app);
        return;
    }
    let Some(label) = deckwindows::front_deck(app) else {
        if let Some(path) = recent_path(id) {
            if let Err(e) = deckwindows::route_open(app, None, &path, false) {
                eprintln!("[menu] could not open {path}: {e}");
            }
            return;
        }
        #[cfg(target_os = "macos")]
        deckwindows::open_empty_window(app);
        return;
    };
    // Developer Tools toggles on the front deck window. No debug_assertions gate:
    // the `devtools` Cargo feature is enabled for all profiles (Cargo.toml), so
    // open/close/is_devtools_open exist in release too.
    if id == "devtools" {
        if let Some(window) = app.get_webview_window(&label) {
            if window.is_devtools_open() {
                window.close_devtools();
            } else {
                window.open_devtools();
            }
        }
        return;
    }
    if let Some(path) = recent_path(id) {
        let _ = app.emit_to(label.as_str(), "menu-event-recent", path);
        return;
    }
    let _ = app.emit_to(label.as_str(), "menu-event", id);
}

/// Run a menu item as if it were clicked (same handler), for the front deck window.
#[tauri::command]
fn menu_action(app: tauri::AppHandle, id: String) {
    handle_menu(&app, &id);
}

#[tauri::command]
fn force_quit() {
    storage::close_all_dbs();
    std::process::exit(0);
}

/// Base URL of the YouTube loopback shim (`http://127.0.0.1:<port>/yt/<token>`),
/// or "" if the shim failed to start. The frontend appends `/<id>?<flags>` to
/// present YouTube in the packaged app (see youtube_shim.rs).
#[tauri::command]
fn youtube_shim_base(state: tauri::State<youtube_shim::ShimState>) -> String {
    state.base.clone()
}

/// Show the macOS-native unsaved-changes dialog using NSAlert.
/// Returns "save" | "cancel" | "discard" | "fallback" (non-mac).
///
/// NSAlert must run on the main thread; we use AppHandle::run_on_main_thread
/// and a oneshot channel to get the response back to the worker thread that
/// the Tauri command runs on.
#[tauri::command]
fn show_unsaved_dialog(_app: tauri::AppHandle, title: String, has_file: bool) -> String {
    #[cfg(target_os = "macos")]
    {
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel::<String>();
        let _ = _app.run_on_main_thread(move || {
            let result = mac_show_unsaved_dialog(&title, has_file);
            let _ = tx.send(result);
        });
        // Block worker thread until main thread reports back. The dialog
        // is modal; the main thread is busy in runModal, but our channel
        // recv is on a non-main thread so this is safe.
        rx.recv().unwrap_or_else(|_| "cancel".into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, has_file);
        // Non-mac platforms: tell the JS to fall back to its in-app modal.
        "fallback".into()
    }
}

#[cfg(target_os = "macos")]
fn mac_show_unsaved_dialog(title: &str, has_file: bool) -> String {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertStyle};
    use objc2_foundation::NSString;

    let (heading, body, destructive_label) = if has_file {
        (
            format!("Do you want to save the changes you made to \u{201C}{}\u{201D}?", title),
            "Your changes will be lost if you don\u{2019}t save them.".to_string(),
            "Don\u{2019}t Save".to_string(),
        )
    } else {
        (
            format!("Do you want to keep this new document \u{201C}{}\u{201D}?", title),
            "You can choose to save your changes, or delete this document immediately. You can\u{2019}t undo this action.".to_string(),
            "Delete and Quit".to_string(),
        )
    };

    let save_label = if has_file { "Save" } else { "Save\u{2026}" };

    // We're on the main thread (caller dispatches via run_on_main_thread),
    // so MainThreadMarker::new() succeeds.
    let mtm = MainThreadMarker::new()
        .expect("show_unsaved_dialog must run on the main thread");

    // Order matters: addButtonWithTitle assigns return values
    // 1000, 1001, 1002 in the order added. The FIRST button is the
    // default (Save) — Enter activates it and it's rendered rightmost
    // on macOS. Cancel/destructive come after.
    //
    // objc2's typed wrappers make all of these calls safe (they validate
    // selector and argument types at compile time), so no unsafe block
    // is needed.
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&heading));
    alert.setInformativeText(&NSString::from_str(&body));
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.addButtonWithTitle(&NSString::from_str(save_label));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.addButtonWithTitle(&NSString::from_str(&destructive_label));

    // NSModalResponse: NSAlertFirstButtonReturn = 1000, etc.
    match alert.runModal() as i64 {
        1000 => "save".into(),
        1001 => "cancel".into(),
        1002 => "discard".into(),
        _ => "cancel".into(),
    }
}

#[tauri::command]
fn cli_export_args() -> Result<serde_json::Value, String> {
    let args = CLI_EXPORT_ARGS.lock().unwrap();
    match args.as_ref() {
        Some((db, out)) => Ok(serde_json::json!({ "dbPath": db, "outputPath": out })),
        None => Err("Not in export mode".into()),
    }
}

#[tauri::command]
fn cli_write_and_exit(
    window: tauri::WebviewWindow,
    path: String,
    content: String,
    error: Option<String>,
) -> Result<(), String> {
    fscmds::require_deck_window(&window)?; // audit C-3: arbitrary-content file writer (CLI export runs in the main window)
    if let Some(e) = error {
        eprintln!("Export failed: {}", e);
        std::process::exit(1);
    }
    if path.is_empty() {
        std::process::exit(1);
    }
    std::fs::write(&path, &content).map_err(|e| format!("Failed to write {}: {}", path, e))?;
    println!("Exported to {}", path);
    std::process::exit(0);
}

#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
struct ResolvedRead {
    canonical_path: String,
    bytes: Vec<u8>,
    /// The resolved file's FULL size on disk. `bytes` may be shorter than this when a
    /// bounded read was requested (see `max_bytes`), so callers can tell a prefix read
    /// from a whole-file read.
    size: u64,
}

/// The single external-file read primitive for asset security (docs/ASSETS-SECURITY.md).
/// Resolves `path` to its REAL on-disk target — following every symlink and
/// normalizing `.`/`..` via `canonicalize` — then reads that resolved target and
/// returns its canonical path alongside the bytes. Callers gate on the RESOLVED
/// path + bytes (so a symlink `a.png -> ~/.ssh/id_rsa` is judged as `id_rsa`), and
/// re-run the gate on every read. Rejects non-regular files (dirs, fifos, devices)
/// and anything over a sane size cap. Errors (missing/too-big/not-a-file) are
/// returned so the caller can treat them as "unreadable → not watchable".
///
/// `max_bytes`: read at most this many bytes (a bounded "sniff" read). None reads the
/// whole file (the read path, which needs the bytes). The whole-file SIZE is still
/// checked against the cap first — so an oversized file is rejected identically whether
/// the caller wants a sniff or the full bytes, keeping the report's verdict in lockstep
/// with the read gate. The type gate inspects at most a small prefix (except .ipynb,
/// which the caller re-reads in full), so a bounded read yields the same verdict.
/// Command wrapper: restrict the arbitrary-path read to the windows that legitimately
/// resolve deck-referenced files — the main editor, the presenter (both render assets;
/// the CLI export runs in the main window), and the SECURITY window (securityReport.ts
/// → resolveAndGate resolves every linked file to show its gate decision). Settings is
/// excluded (it renders no assets). NOTE (audit C-3, read-side): the TRUST decision on
/// the resolved path is still made in JS (assetGate.ts) AFTER the bytes cross into the
/// webview; this window allowlist is blast-radius reduction, not a Rust-side trust gate.
/// Moving the trust decision into Rust (or passing assets by db id / app-issued grant)
/// is deferred read-side hardening.
#[tauri::command]
fn resolve_and_read(
    window: tauri::WebviewWindow,
    path: String,
    max_bytes: Option<u64>,
) -> Result<ResolvedRead, String> {
    fscmds::require_deck_or_child(&window)?;
    resolve_and_read_impl(path, max_bytes)
}

fn resolve_and_read_impl(path: String, max_bytes: Option<u64>) -> Result<ResolvedRead, String> {
    use std::io::Read;
    const MAX_BYTES: u64 = 512 * 1024 * 1024;
    let canonical = std::fs::canonicalize(&path)
        .map_err(|e| format!("cannot resolve {}: {}", path, e))?;
    let meta = std::fs::metadata(&canonical).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("not a regular file: {}", canonical.display()));
    }
    let size = meta.len();
    if size > MAX_BYTES {
        return Err(format!("file too large ({} bytes): {}", size, canonical.display()));
    }
    let to_read = max_bytes.map(|m| m.min(size)).unwrap_or(size);
    let mut bytes = Vec::with_capacity(to_read as usize);
    std::fs::File::open(&canonical)
        .map_err(|e| e.to_string())?
        .take(to_read)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(ResolvedRead {
        canonical_path: canonical.to_string_lossy().to_string(),
        bytes,
        size,
    })
}

/// Set window level above the menu bar on macOS so it covers everything
/// on the secondary monitor (including the menu bar strip).
#[tauri::command]
fn set_window_above_menubar(app: tauri::AppHandle, label: String) -> Result<(), String> {
    let window = app
        .get_webview_window(&label)
        .ok_or_else(|| format!("Window '{}' not found", label))?;

    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWindow;

        // Tauri returns the NSWindow* as a raw pointer; cast to a typed
        // objc2 reference. Safety: the pointer is non-null and points to a
        // valid NSWindow owned by Tauri's webview for the lifetime of the
        // window.
        let ns_win_ptr = window.ns_window().map_err(|e| e.to_string())?;
        let ns_win: &NSWindow = unsafe { &*(ns_win_ptr as *const NSWindow) };
        // kCGMainMenuWindowLevel = 24. Level 25 is above the menu bar.
        // setLevel is a safe property setter in objc2-app-kit.
        ns_win.setLevel(25);
    }

    #[cfg(not(target_os = "macos"))]
    let _ = window;

    Ok(())
}

/// The window title for a project file path: the file name with the `.eigendeck`
/// extension dropped (matching the app's display convention), or the full path
/// when it has no file-name component. Pure — unit-testable without a live
/// NSWindow. NOTE: the represented FILE uses the full path (extension intact) so
/// the proxy-icon drag resolves; only the visible title is de-extensioned.
// Called only from the macOS window block (+ its tests); unused on other targets.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn document_title(path: &str) -> String {
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path);
    name.strip_suffix(".eigendeck").unwrap_or(name).to_string()
}

/// Set the window's macOS proxy icon (represented file), title, and edited dot
/// from the current project path + dirty flag. This is what lets a user
/// Cmd-click / drag the little document icon in the title bar. macOS only;
/// no-op elsewhere. Called from the frontend on open / save / dirty change.
#[tauri::command]
fn set_window_document(
    app: tauri::AppHandle,
    label: String,
    path: Option<String>,
    dirty: bool,
) -> Result<(), String> {
    let window = app
        .get_webview_window(&label)
        .ok_or_else(|| format!("Window '{}' not found", label))?;

    #[cfg(target_os = "macos")]
    {
        // AppKit must be touched on the main thread; Tauri commands may run off
        // it. Hopping explicitly is also the likely reason the edited dot
        // (setDocumentEdited) wasn't updating.
        let win = window.clone();
        let _ = window.run_on_main_thread(move || {
            use objc2_app_kit::NSWindow;
            use objc2_foundation::{NSString, NSURL};
            let Ok(ns_win_ptr) = win.ns_window() else { return };
            // Safety: Tauri owns a valid NSWindow for this label's lifetime.
            let ns_win: &NSWindow = unsafe { &*(ns_win_ptr as *const NSWindow) };
            match &path {
                Some(p) => {
                    // representedURL (canonical) gives the centered native title's
                    // proxy icon + path popover + drag-to-share for free.
                    let url = NSURL::fileURLWithPath(&NSString::from_str(p));
                    ns_win.setRepresentedURL(Some(&url));
                    ns_win.setTitle(&NSString::from_str(&document_title(p)));
                }
                // Clear the proxy for an unsaved deck.
                None => ns_win.setRepresentedURL(None),
            }
            ns_win.setDocumentEdited(dirty);
            // Mirror the edited state onto the native toolbar's Save icon.
            #[cfg(feature = "mac-toolbar")]
            crate::mac_toolbar::set_save_dirty(win.label(), dirty);
        });
        // A deck opening or moving to a new file can make two open decks share a
        // file name, so every deck window's title is worked out again (MW-4).
        retitle_deck_windows(&app);
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (&window, &path, dirty);
    }

    Ok(())
}

/// macOS: title every deck window that has a file by its file name, adding the
/// folder name when another open deck has the same file name (MW-4), so two
/// versions of a talk can be told apart. Run when a deck opens, moves to a new
/// file, or closes.
#[cfg(target_os = "macos")]
fn retitle_deck_windows(app: &tauri::AppHandle) {
    let open = decks::open_deck_paths();
    let paths: Vec<std::path::PathBuf> = open.iter().map(|(_, p)| p.clone()).collect();
    for (deck, path) in &open {
        let Some(window) = app.get_webview_window(&deck.0) else { continue };
        let title = deckwindows::display_name(path, &paths);
        let win = window.clone();
        let _ = window.run_on_main_thread(move || {
            use objc2_app_kit::NSWindow;
            use objc2_foundation::NSString;
            let Ok(ns_win_ptr) = win.ns_window() else { return };
            // Safety: Tauri owns a valid NSWindow for this label's lifetime.
            let ns_win: &NSWindow = unsafe { &*(ns_win_ptr as *const NSWindow) };
            ns_win.setTitle(&NSString::from_str(&title));
        });
    }
}

/// Give a deck window its own native toolbar (#36) on the macOS mac-toolbar build,
/// unless the HTML toolbar is forced. Called when a deck window is created.
pub(crate) fn install_native_toolbar(app: &tauri::AppHandle, label: &str) {
    #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
    if !webview_toolbar_forced() {
        let (handle, label) = (app.clone(), label.to_string());
        let _ = app.run_on_main_thread(move || crate::mac_toolbar::install(&handle, &label));
    }
    #[cfg(not(all(target_os = "macos", feature = "mac-toolbar")))]
    let _ = (app, label);
}

/// Push the current author/venue into the native toolbar's text fields (macOS +
/// mac-toolbar feature). no-op otherwise. Called from the frontend on config change.
#[tauri::command]
fn set_toolbar_fields(window: tauri::WebviewWindow, title: String, author: String, venue: String) -> Result<(), String> {
    #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
    {
        let label = window.label().to_string();
        let _ = window.run_on_main_thread(move || {
            crate::mac_toolbar::set_fields(&label, &title, &author, &venue);
        });
    }
    #[cfg(not(all(target_os = "macos", feature = "mac-toolbar")))]
    {
        let _ = (&window, &title, &author, &venue);
    }
    Ok(())
}

/// Runtime override: `EIGENDECK_WEBVIEW_TOOLBAR=1` suppresses the native NSToolbar
/// so the cross-platform HTML toolbar renders instead — for seeing/working on the
/// web-view toolbar on macOS (`mac-build.sh --webview-toolbar`). The mac-toolbar
/// feature stays compiled in; this only skips install() and reports it inactive.
fn webview_toolbar_forced() -> bool {
    std::env::var_os("EIGENDECK_WEBVIEW_TOOLBAR").is_some()
}

/// Whether the native macOS NSToolbar is active in this app (macOS + mac-toolbar
/// feature, and not runtime-suppressed). Settings shows its toolbar options when
/// true.
#[tauri::command]
fn native_toolbar_active() -> bool {
    cfg!(all(target_os = "macos", feature = "mac-toolbar")) && !webview_toolbar_forced()
}

/// Toggle the native toolbar's compact view (labels off + smaller icons).
/// Driven by the `compactToolbar` preference. no-op off the mac-toolbar build.
#[tauri::command]
fn set_toolbar_compact(window: tauri::WebviewWindow, compact: bool) -> Result<(), String> {
    #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
    {
        let label = window.label().to_string();
        let _ = window.run_on_main_thread(move || crate::mac_toolbar::set_compact(&label, compact));
    }
    #[cfg(not(all(target_os = "macos", feature = "mac-toolbar")))]
    {
        let _ = (&window, compact);
    }
    Ok(())
}

/// Update the native toolbar's Jupyter server-status icon (health tint +
/// tooltip). Mirrors the HTML ServerStatusPill. no-op off the mac-toolbar build.
#[tauri::command]
fn set_toolbar_jupyter(
    window: tauri::WebviewWindow,
    status: String,
    tooltip: String,
) -> Result<(), String> {
    #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
    {
        let label = window.label().to_string();
        let _ = window.run_on_main_thread(move || crate::mac_toolbar::set_jupyter(&label, &status, &tooltip));
    }
    #[cfg(not(all(target_os = "macos", feature = "mac-toolbar")))]
    {
        let _ = (&window, status, tooltip);
    }
    Ok(())
}

/// Show/hide the native toolbar (hidden on the welcome screen and while
/// presenting). no-op off the mac-toolbar build.
#[tauri::command]
fn set_toolbar_visible(window: tauri::WebviewWindow, visible: bool) -> Result<(), String> {
    #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
    {
        let label = window.label().to_string();
        let _ = window.run_on_main_thread(move || crate::mac_toolbar::set_visible(&label, visible));
    }
    #[cfg(not(all(target_os = "macos", feature = "mac-toolbar")))]
    {
        let _ = (&window, visible);
    }
    Ok(())
}

/// Check if displays are mirrored and return info about available displays.
#[tauri::command]
fn check_display_mirroring() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::display::*;

        unsafe {
            let max_displays: u32 = 16;
            let mut displays = vec![0u32; max_displays as usize];
            let mut display_count: u32 = 0;

            let err = CGGetActiveDisplayList(max_displays, displays.as_mut_ptr(), &mut display_count);
            if err != 0 {
                return Err(format!("CGGetActiveDisplayList failed: {}", err));
            }

            displays.truncate(display_count as usize);
            let main_display = CGMainDisplayID();

            let mut is_mirrored = false;
            let mut mirror_source: u32 = 0;
            let mut secondary_display: u32 = 0;

            for &d in &displays {
                let mirror = CGDisplayMirrorsDisplay(d);
                if mirror != 0 {
                    is_mirrored = true;
                    mirror_source = mirror;
                    secondary_display = d;
                    break;
                }
            }

            // If not mirrored, find secondary display
            if !is_mirrored {
                for &d in &displays {
                    if d != main_display {
                        secondary_display = d;
                        break;
                    }
                }
            }

            Ok(serde_json::json!({
                "displayCount": display_count,
                "mainDisplay": main_display,
                "secondaryDisplay": secondary_display,
                "isMirrored": is_mirrored,
                "mirrorSource": mirror_source,
            }))
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        Ok(serde_json::json!({
            "displayCount": 1,
            "mainDisplay": 0,
            "secondaryDisplay": 0,
            "isMirrored": false,
            "mirrorSource": 0,
        }))
    }
}

/// Disable display mirroring (un-mirror). Returns true if mirroring was disabled.
#[tauri::command]
fn disable_display_mirroring() -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::display::*;

        unsafe {
            let max_displays: u32 = 16;
            let mut displays = vec![0u32; max_displays as usize];
            let mut display_count: u32 = 0;

            let err = CGGetActiveDisplayList(max_displays, displays.as_mut_ptr(), &mut display_count);
            if err != 0 {
                return Err(format!("CGGetActiveDisplayList failed: {}", err));
            }

            displays.truncate(display_count as usize);

            // Find a mirrored display
            let mut mirrored_display: u32 = 0;
            for &d in &displays {
                if CGDisplayMirrorsDisplay(d) != 0 {
                    mirrored_display = d;
                    break;
                }
            }

            if mirrored_display == 0 {
                return Ok(false); // Not mirrored
            }

            // Disable mirroring
            let mut config: CGDisplayConfigRef = std::ptr::null_mut();
            let err = CGBeginDisplayConfiguration(&mut config);
            if err != 0 {
                return Err(format!("CGBeginDisplayConfiguration failed: {}", err));
            }

            // Setting mirror to kCGNullDirectDisplay (0) disables mirroring
            let err = CGConfigureDisplayMirrorOfDisplay(config, mirrored_display, 0);
            if err != 0 {
                CGCancelDisplayConfiguration(config);
                return Err(format!("CGConfigureDisplayMirrorOfDisplay failed: {}", err));
            }

            let err = CGCompleteDisplayConfiguration(config, CGConfigureOption::ConfigureForSession);
            if err != 0 {
                return Err(format!("CGCompleteDisplayConfiguration failed: {}", err));
            }

            Ok(true)
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        Ok(false)
    }
}

/// Re-enable display mirroring (mirror secondary to main).
#[tauri::command]
fn enable_display_mirroring() -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::display::*;

        unsafe {
            let max_displays: u32 = 16;
            let mut displays = vec![0u32; max_displays as usize];
            let mut display_count: u32 = 0;

            let err = CGGetActiveDisplayList(max_displays, displays.as_mut_ptr(), &mut display_count);
            if err != 0 {
                return Err(format!("CGGetActiveDisplayList failed: {}", err));
            }

            displays.truncate(display_count as usize);

            if display_count < 2 {
                return Ok(false); // Only one display
            }

            let main_display = CGMainDisplayID();
            let mut secondary_display: u32 = 0;
            for &d in &displays {
                if d != main_display {
                    secondary_display = d;
                    break;
                }
            }

            if secondary_display == 0 {
                return Ok(false);
            }

            // Enable mirroring: mirror secondary to main
            let mut config: CGDisplayConfigRef = std::ptr::null_mut();
            let err = CGBeginDisplayConfiguration(&mut config);
            if err != 0 {
                return Err(format!("CGBeginDisplayConfiguration failed: {}", err));
            }

            let err = CGConfigureDisplayMirrorOfDisplay(config, secondary_display, main_display);
            if err != 0 {
                CGCancelDisplayConfiguration(config);
                return Err(format!("CGConfigureDisplayMirrorOfDisplay failed: {}", err));
            }

            let err = CGCompleteDisplayConfiguration(config, CGConfigureOption::ConfigureForSession);
            if err != 0 {
                return Err(format!("CGCompleteDisplayConfiguration failed: {}", err));
            }

            Ok(true)
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        Ok(false)
    }
}

/// Update the "Open Recent" submenu with the given list of recent projects.
#[tauri::command]
fn update_recent_menu(app: tauri::AppHandle, projects: Vec<serde_json::Value>) -> Result<(), String> {
    // Store paths for lookup when menu items are clicked
    let paths: Vec<String> = projects
        .iter()
        .filter_map(|p| p.get("path").and_then(|v| v.as_str()).map(String::from))
        .collect();
    *RECENT_PATHS.lock().unwrap() = paths;

    // Build the "Open Recent" submenu
    let mut recent_sub = SubmenuBuilder::new(&app, "Open Recent");

    if projects.is_empty() {
        let empty = MenuItemBuilder::new("No Recent Projects")
            .id("recent-empty")
            .enabled(false)
            .build(&app)
            .map_err(|e| e.to_string())?;
        recent_sub = recent_sub.item(&empty);
    } else {
        for (i, proj) in projects.iter().enumerate() {
            let title = proj.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled");
            let dir = proj.get("path").and_then(|v| v.as_str())
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or("");
            let label = if dir.is_empty() { title.to_string() } else { format!("{} — {}", title, dir) };
            let item = MenuItemBuilder::new(&label)
                .id(format!("recent-{}", i))
                .build(&app)
                .map_err(|e| e.to_string())?;
            recent_sub = recent_sub.item(&item);
        }
    }

    let recent_menu = recent_sub.build().map_err(|e| e.to_string())?;

    let menu = build_app_menu(&app, Some(recent_menu))?;
    app.set_menu(menu.clone()).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    mark_windows_menu(&menu);

    Ok(())
}

/// The id of the Window menu (macOS), so it can be found once the bar is installed.
#[cfg(target_os = "macos")]
const WINDOW_MENU_ID: &str = "window-menu";

/// macOS: make the installed bar's Window menu AppKit's Windows menu, so macOS
/// lists every open window (each deck window by its title) and raises the one
/// chosen (MW-14). Call after every `set_menu`: muda finds the submenu through the
/// installed main menu, and each rebuild of the bar makes a new Window menu.
#[cfg(target_os = "macos")]
fn mark_windows_menu(menu: &tauri::menu::Menu<tauri::Wry>) {
    let window_menu = menu.get(WINDOW_MENU_ID).and_then(|item| item.as_submenu().cloned());
    if let Some(window_menu) = window_menu {
        if let Err(e) = window_menu.set_as_windows_menu_for_nsapp() {
            eprintln!("[menu] could not set the Windows menu: {e}");
        }
    }
}

/// Build the complete application menu bar. Called from both setup() and update_recent_menu().
fn build_app_menu(app: &tauri::AppHandle, recent_menu: Option<tauri::menu::Submenu<tauri::Wry>>) -> Result<tauri::menu::Menu<tauri::Wry>, String> {
    // Native, cross-platform About panel (macOS standard panel; built-in dialog
    // on Windows/Linux) — with the real icon, author, copyright, website, and
    // the OSS + fonts credits.
    let about_meta = AboutMetadataBuilder::new()
        .name(Some("Eigendeck"))
        .version(Some(env!("CARGO_PKG_VERSION")))
        .authors(Some(vec!["David Gleich".to_string()]))
        .copyright(Some("© 2026 David Gleich"))
        .website(Some("https://github.com/dgleich/eigendeck"))
        .website_label(Some("GitHub"))
        .comments(Some(ABOUT_CREDITS))
        // NB: do NOT set .credits() — leaving it None lets the macOS standard
        // About panel auto-load Contents/Resources/Credits.html (bundled), which
        // renders with its own CSS (centered). Setting credits here would pass a
        // plain left-aligned NSAttributedString that overrides the bundled file.
        // (comments above still carries the credits text on Windows/Linux.)
        .icon(app_about_icon())
        .build();
    // Platform-native menu placement. Settings/Preferences, Quit/Exit, and Deck
    // Security live in DIFFERENT menus per OS (macOS app menu vs File/Edit/Help),
    // so build the items once here and slot them in below via cfg. Same ids →
    // the same JS handlers on every platform.
    //   - Settings label: "Preferences..." on Linux (GTK), "Settings..." elsewhere.
    #[cfg(target_os = "linux")]
    let settings_item = MenuItemBuilder::new("Preferences...").id("settings").accelerator("CmdOrCtrl+,")
        .build(app).map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let settings_item = MenuItemBuilder::new("Settings...").id("settings").accelerator("CmdOrCtrl+,")
        .build(app).map_err(|e| e.to_string())?;
    //   - Quit label/accel: macOS "Quit Eigendeck" ⌘Q (app menu); Linux "Quit"
    //     Ctrl+Q (File); Windows "Exit" (File; Alt+F4 is the OS-level accelerator).
    #[cfg(target_os = "macos")]
    let quit_item = MenuItemBuilder::new("Quit Eigendeck").id("quit").accelerator("CmdOrCtrl+Q")
        .build(app).map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    let quit_item = MenuItemBuilder::new("Exit").id("quit")
        .build(app).map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    let quit_item = MenuItemBuilder::new("Quit").id("quit").accelerator("CmdOrCtrl+Q")
        .build(app).map_err(|e| e.to_string())?;
    //   - Deck Security: macOS Window menu; Win/Linux File (no Window menu there).
    let deck_security_item = MenuItemBuilder::new("Deck Security Settings").id("deck-security")
        .build(app).map_err(|e| e.to_string())?;

    // App menu (macOS ONLY): About/Services/Hide/Settings/Quit. Windows and Linux
    // have no app-name menu — those items are relocated to File/Edit/Help below.
    #[cfg(target_os = "macos")]
    let app_menu = SubmenuBuilder::new(app, "Eigendeck")
        .about(Some(about_meta))
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&settings_item)
        .separator()
        .item(&quit_item)
        .build()
        .map_err(|e| e.to_string())?;

    let new_item = MenuItemBuilder::new("New Project").id("new-project").accelerator("CmdOrCtrl+N")
        .build(app).map_err(|e| e.to_string())?;
    let open_item = MenuItemBuilder::new("Open Project").id("open-project").accelerator("CmdOrCtrl+O")
        .build(app).map_err(|e| e.to_string())?;
    let save_item = MenuItemBuilder::new("Save").id("save").accelerator("CmdOrCtrl+S")
        .build(app).map_err(|e| e.to_string())?;
    let save_as_item = MenuItemBuilder::new("Save As...").id("save-as").accelerator("CmdOrCtrl+Shift+S")
        .build(app).map_err(|e| e.to_string())?;
    let export_item = MenuItemBuilder::new("Export to HTML…").id("export").accelerator("CmdOrCtrl+Shift+E")
        .build(app).map_err(|e| e.to_string())?;
    let export_pdf_item = MenuItemBuilder::new("Export Printable HTML…").id("export-pdf").accelerator("CmdOrCtrl+Shift+P")
        .build(app).map_err(|e| e.to_string())?;
    let export_pdf_ss_item = MenuItemBuilder::new("Export to PDF (Screenshots)…").id("export-pdf-screenshots")
        .build(app).map_err(|e| e.to_string())?;
    // Import: single source today, in its own group. When a second source lands,
    // consider promoting this to an "Import From ▸" submenu.
    let import_item = MenuItemBuilder::new("Import from HTML…").id("import-html")
        .build(app).map_err(|e| e.to_string())?;
    let install_llm_tools_item = MenuItemBuilder::new("Install LLM Tools…").id("install-llm-tools")
        .build(app).map_err(|e| e.to_string())?;
    let presentation_settings_item = MenuItemBuilder::new("Presentation Settings...").id("presentation-settings")
        .build(app).map_err(|e| e.to_string())?;
    let gc_assets_item = MenuItemBuilder::new("Compact (Free Unused Assets)").id("gc-assets")
        .build(app).map_err(|e| e.to_string())?;
    // Snapshot the deck's live elements (demo/notebook/video) to static images so
    // exports/print/thumbnails show real content, not placeholders. Routed via
    // menu-event to captureAllSnapshots.
    let generate_snapshots_item = MenuItemBuilder::new("Generate Missing Snapshots").id("generate-snapshots")
        .build(app).map_err(|e| e.to_string())?;
    let refresh_snapshots_item = MenuItemBuilder::new("Refresh All Snapshots").id("refresh-snapshots")
        .build(app).map_err(|e| e.to_string())?;

    let mut file_sub = SubmenuBuilder::new(app, "File")
        .item(&new_item)
        .item(&open_item);
    if let Some(ref rm) = recent_menu {
        file_sub = file_sub.item(rm);
    }
    let mut file_sub = file_sub
        .separator()
        .item(&save_item)
        .item(&save_as_item)
        .separator()
        .item(&import_item)
        .separator()
        .item(&export_item)
        .item(&export_pdf_item)
        .item(&export_pdf_ss_item)
        .separator()
        .item(&presentation_settings_item)
        .item(&gc_assets_item)
        .item(&generate_snapshots_item)
        .item(&refresh_snapshots_item);
    // Win/Linux have no Window menu, so Deck Security lives here in File.
    #[cfg(not(target_os = "macos"))]
    {
        file_sub = file_sub.item(&deck_security_item);
    }
    file_sub = file_sub
        .separator()
        .item(&install_llm_tools_item)
        .separator();
    // Windows: app Settings live in File (native "File → Settings…"). Linux puts
    // Preferences in Edit instead; macOS in the app menu.
    #[cfg(target_os = "windows")]
    {
        file_sub = file_sub.item(&settings_item).separator();
    }
    file_sub = file_sub.close_window();
    // Win/Linux: File ends with Exit/Quit (macOS quits from the app menu).
    #[cfg(not(target_os = "macos"))]
    {
        file_sub = file_sub.separator().item(&quit_item);
    }
    let file_menu = file_sub.build().map_err(|e| e.to_string())?;

    // "Paste as…" chooser (docs/copy-and-paste.md Stage 4) — routed via the
    // catch-all menu-event to the JS `paste-as` handler, which opens the picker.
    let paste_as_item = MenuItemBuilder::new("Paste as…").id("paste-as")
        .build(app).map_err(|e| e.to_string())?;
    // Custom Select All (NOT the predefined .select_all(), whose Cmd+A does the
    // webview's DOM select-all and janks over the slide HTML). Clicking it routes
    // through our menu-event so JS selects all ELEMENTS on the canvas.
    //
    // NO accelerator: binding Cmd+A here hijacks it natively, so it never reaches
    // a focused text field as the browser's own select-all — and in the toolbar
    // title/author/venue inputs the menu-event path couldn't reliably re-select
    // the field (activeElement wasn't the input when the accelerator fired), so
    // Cmd+A did nothing there and a following keystroke mangled the value. Leaving
    // Cmd+A to the webview gives native select-all in any focused field, while the
    // App keydown fallback (src/App.tsx) still selects all canvas elements when no
    // field is focused. (#select-all / toolbar-input Cmd+A)
    let select_all_item = MenuItemBuilder::new("Select All").id("select-all")
        .build(app).map_err(|e| e.to_string())?;
    // Undo and Redo are Eigendeck's own items, not the built-in ones (#228). On
    // macOS the built-in items send AppKit's undo: to the web view, which only
    // undoes typing, so a click never reached the deck. Ours go to the front deck
    // window (src/lib/undoRoute.ts): the typing being edited, otherwise the deck.
    let undo_item = MenuItemBuilder::new("Undo").id("undo").accelerator("CmdOrCtrl+Z")
        .build(app).map_err(|e| e.to_string())?;
    let redo_item = MenuItemBuilder::new("Redo").id("redo").accelerator("CmdOrCtrl+Shift+Z")
        .build(app).map_err(|e| e.to_string())?;
    let edit_base = SubmenuBuilder::new(app, "Edit")
        .item(&undo_item).item(&redo_item).separator().cut().copy().paste()
        .item(&paste_as_item)
        .item(&select_all_item);
    // Linux (GTK): app Preferences live at the bottom of Edit. Windows puts them in
    // File; macOS in the app menu. Consume the builder per-cfg so there's no unused
    // `mut` on the platforms that add nothing here (the macOS build warned on it).
    #[cfg(target_os = "linux")]
    let edit_menu = edit_base.separator().item(&settings_item).build().map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let edit_menu = edit_base.build().map_err(|e| e.to_string())?;

    // Insert menu — every insertable element type, ALWAYS available
    // regardless of which buttons the user hid from the editor toolbar
    // (Settings → Toolbar buttons). Ids mirror src/lib/insertItems.ts,
    // prefixed `insert-`; the JS `menu-event` handler routes them through
    // `runInsert`. Items that open a file dialog get an ellipsis.
    let insert_menu = SubmenuBuilder::new(app, "Insert")
        .item(&MenuItemBuilder::new("Title").id("insert-title").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Body").id("insert-body").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Text Box").id("insert-textbox").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Note").id("insert-note").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Footnote").id("insert-footnote").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Card").id("insert-card").build(app).map_err(|e| e.to_string())?)
        .separator()
        .item(&MenuItemBuilder::new("Arrow").id("insert-arrow").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Cover Rectangle").id("insert-cover").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Image…").id("insert-image").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Hype Note").id("insert-hype").build(app).map_err(|e| e.to_string())?)
        // Raw-HTML escape hatch (#137) — menu-only (no toolbar button); routes
        // through the shared insert- handler to runInsert('html').
        .item(&MenuItemBuilder::new("HTML Element").id("insert-html").build(app).map_err(|e| e.to_string())?)
        // Insert an HTML element from a .html snippet file (validated first).
        .item(&MenuItemBuilder::new("HTML Element from File…").id("insert-html-file").build(app).map_err(|e| e.to_string())?)
        .separator()
        .item(&MenuItemBuilder::new("Demo (HTML)…").id("insert-demo").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Notebook…").id("insert-notebook").build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Video…").id("insert-video").build(app).map_err(|e| e.to_string())?)
        .build().map_err(|e| e.to_string())?;

    let present_item = MenuItemBuilder::new("Present Mode").id("present").accelerator("F5")
        .build(app).map_err(|e| e.to_string())?;
    // Explicit single-window present on the current screen — bypasses projector
    // mode regardless of the "Present will try projector mode" preference.
    let test_present_single_item = MenuItemBuilder::new("Present in This Window").id("test-present-single")
        .build(app).map_err(|e| e.to_string())?;
    // Screen-share presentation: dual-window present on a single screen — a
    // chromeless, non-fullscreen live-slide window (shareable over Zoom/Meet)
    // plus the speaker view in the main window.
    let screen_share_item = MenuItemBuilder::new("Screen Share Presentation").id("screen-share-present")
        .build(app).map_err(|e| e.to_string())?;
    let speaker_item = MenuItemBuilder::new("Toggle Speaker Notes").id("speaker").accelerator("CmdOrCtrl+Alt+S")
        .build(app).map_err(|e| e.to_string())?;
    // No accelerator — Cmd+I is handled in JS (italic in contentEditable, inspector otherwise)
    let inspector_item = MenuItemBuilder::new("Toggle Inspector").id("inspector")
        .build(app).map_err(|e| e.to_string())?;
    let history_item = MenuItemBuilder::new("History").id("history").accelerator("CmdOrCtrl+Shift+H")
        .build(app).map_err(|e| e.to_string())?;
    let debug_item = MenuItemBuilder::new("Debug Console").id("debug-console").accelerator("CmdOrCtrl+Shift+D")
        .build(app).map_err(|e| e.to_string())?;
    let decorations_item = MenuItemBuilder::new("Hide Window Chrome").id("toggle-decorations").accelerator("CmdOrCtrl+Shift+F")
        .build(app).map_err(|e| e.to_string())?;
    let devtools_item = MenuItemBuilder::new("Developer Tools").id("devtools").accelerator("CmdOrCtrl+Alt+I")
        .build(app).map_err(|e| e.to_string())?;
    // Alignment grid (editor-only). Check items — muda toggles the checkmark
    // on click; the catch-all menu-event handler relays the id to JS, which
    // flips the matching store flag. checked(false) is REQUIRED: without it
    // the items render CHECKED at launch while the store starts false, so the
    // checkmark is inverted forever. Pinning the initial state to false (the
    // store default) keeps muda's per-click toggle in sync with the store.
    let snap_grid_item = CheckMenuItemBuilder::new("Snap to Grid").id("toggle-snap-grid")
        .checked(false).build(app).map_err(|e| e.to_string())?;
    let show_grid_item = CheckMenuItemBuilder::new("Show Grid Points").id("toggle-show-grid")
        .checked(false).build(app).map_err(|e| e.to_string())?;

    let view_menu = SubmenuBuilder::new(app, "View")
        .item(&present_item)
        .item(&screen_share_item)
        .item(&test_present_single_item)
        .separator()
        .item(&speaker_item)
        .item(&inspector_item)
        .item(&history_item)
        .separator()
        .item(&snap_grid_item)
        .item(&show_grid_item)
        .separator()
        .item(&decorations_item)
        // macOS-standard toolbar customization. Eigendeck's insert buttons aren't
        // NSToolbar items (no native drag-sheet), so this routes to the Settings
        // "UI & Toolbar" section (App.tsx `customize-toolbar` → openSettingsWindow('ui')).
        .item(&MenuItemBuilder::new("Customize Toolbar…").id("customize-toolbar").build(app).map_err(|e| e.to_string())?)
        .separator()
        .item(&debug_item)
        .item(&devtools_item)
        .separator()
        .fullscreen()
        .build()
        .map_err(|e| e.to_string())?;

    // Slide menu — slide operations + the Slide/Deck inspector entries (makes the
    // per-slide and presentation-wide inspectors discoverable without the toolbar).
    let slide_new_item = MenuItemBuilder::new("New Slide").id("slide-new").accelerator("CmdOrCtrl+Shift+N")
        .build(app).map_err(|e| e.to_string())?;
    let slide_dup_item = MenuItemBuilder::new("Duplicate Slide").id("slide-duplicate").accelerator("CmdOrCtrl+D")
        .build(app).map_err(|e| e.to_string())?;
    let slide_del_item = MenuItemBuilder::new("Delete Slide").id("slide-delete")
        .build(app).map_err(|e| e.to_string())?;
    let slide_props_item = MenuItemBuilder::new("Slide Properties").id("slide-properties")
        .build(app).map_err(|e| e.to_string())?;
    let deck_props_item = MenuItemBuilder::new("Presentation Properties").id("deck-properties")
        .build(app).map_err(|e| e.to_string())?;
    let slide_menu = SubmenuBuilder::new(app, "Slide")
        .item(&slide_new_item)
        .item(&slide_dup_item)
        .item(&slide_del_item)
        .separator()
        .item(&slide_props_item)
        .item(&deck_props_item)
        .build()
        .map_err(|e| e.to_string())?;

    // Window menu (macOS ONLY) — min/max/close come from the native title bar on
    // Win/Linux. Deck Security moved to File there (see above).
    #[cfg(target_os = "macos")]
    let window_menu = SubmenuBuilder::with_id(app, WINDOW_MENU_ID, "Window")
        .item(&deck_security_item)
        .separator()
        .minimize().maximize().separator().close_window()
        .build().map_err(|e| e.to_string())?;

    // Help menu — last in the bar (macOS convention). Each item opens a URL via
    // the opener plugin, routed through the catch-all `menu-event` emit (handled
    // in App.tsx). The OSS/font credits live in the native About panel
    // (Eigendeck → About Eigendeck).
    let help_base = SubmenuBuilder::new(app, "Help")
        .item(&MenuItemBuilder::new("Learning about Eigendeck").id("help-learning")
            .build(app).map_err(|e| e.to_string())?)
        .item(&MenuItemBuilder::new("Manual").id("help-manual")
            .build(app).map_err(|e| e.to_string())?)
        .separator()
        .item(&MenuItemBuilder::new("Report a Bug…").id("help-report-bug")
            .build(app).map_err(|e| e.to_string())?);
    // Windows/Linux: "About Eigendeck" at the bottom of Help (macOS has it in the app
    // menu; same AboutMetadata → built-in About dialog). Consume per-cfg so there's
    // no unused `mut` on macOS (which adds nothing here).
    #[cfg(not(target_os = "macos"))]
    let help_menu = help_base.separator().about(Some(about_meta)).build().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let help_menu = help_base.build().map_err(|e| e.to_string())?;

    // Debug submenu — DEBUG BUILDS ONLY, and within those, appended only when
    // launched with --debug (the flag is read inside attach_submenu_if_enabled).
    #[cfg(debug_assertions)]
    let debug_menu = debug::attach_submenu_if_enabled(app)?;

    let mut bar = MenuBuilder::new(app);
    // App-name menu first — macOS only.
    #[cfg(target_os = "macos")]
    {
        bar = bar.item(&app_menu);
    }
    bar = bar
        .item(&file_menu)
        .item(&edit_menu)
        .item(&view_menu)
        .item(&insert_menu)
        .item(&slide_menu);
    // Window menu — macOS only.
    #[cfg(target_os = "macos")]
    {
        bar = bar.item(&window_menu);
    }
    #[cfg(debug_assertions)]
    if let Some(ref dm) = debug_menu {
        bar = bar.item(dm);
    }
    // Help last (after the optional Debug submenu).
    bar = bar.item(&help_menu);
    bar.build().map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Parse --debug ONCE here (debug builds only). Stored as managed state; only
    // the debug module reads it. Nothing else may branch on this flag (see debug.rs).
    #[cfg(debug_assertions)]
    let debug_flag = debug::DebugFlag(debug::parse_debug_flag());

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();
    #[cfg(debug_assertions)]
    {
        builder = builder.manage(debug_flag);
    }
    builder
        .manage(Mutex::new(fscmds::WatchState::default()))
        .invoke_handler(tauri::generate_handler![
            #[cfg(debug_assertions)]
            debug::debug_enabled,
            pasteboard::pasteboard_list_types,
            pasteboard::pasteboard_read_type,
            #[cfg(debug_assertions)]
            pasteboard::pasteboard_dump,
            #[cfg(debug_assertions)]
            testmcp::testmcp_reply,
            pasteboard::pasteboard_list_drag_types,
            pasteboard::pasteboard_read_drag_type,
            clip::clip_read_system_image,
            clipcmd::clip_copy,
            clipcmd::clip_peek,
            clipcmd::clip_paste,
            slidedrag::slide_drag_hover,
            slidedrag::slide_drag_end,
            slidedrag::slide_drag_drop,
            slidedrag::slide_drag_take,
            #[cfg(debug_assertions)]
            clipcmd::clip_debug_envelope,
            #[cfg(debug_assertions)]
            clipcmd::clip_debug_write_text,
            set_window_above_menubar,
            set_window_document,
            set_toolbar_fields,
            native_toolbar_active,
            set_toolbar_compact,
            set_toolbar_visible,
            set_toolbar_jupyter,
            check_display_mirroring,
            disable_display_mirroring,
            enable_display_mirroring,
            update_recent_menu,
            deckwindows::take_launch_file,
            deckwindows::open_deck,
            deckwindows::request_quit,
            deckwindows::deck_close_ready,
            deckwindows::take_restore_notes,
            menu_action,
            deckwindows::begin_presenting,
            deckwindows::end_presenting,
            youtube_shim_base,
            storage::db_open,
            storage::db_open_memory,
            storage::db_save_to_file,
            storage::db_save_as_to_file,
            storage::db_check_save_target,
            storage::db_create_deck_file,
            storage::db_get_project_id,
            storage::db_close,
            storage::db_import_json,
            storage::db_load_presentation,
            storage::db_export_json_with_assets,
            storage::db_get_slides,
            storage::db_get_slide_elements,
            storage::db_update_element,
            storage::db_add_element,
            storage::db_add_element_to_slide,
            storage::db_remove_element_from_slide,
            storage::db_element_exists,
            storage::db_compact,
            storage::db_gc_assets,
            pdf::db_render_pdf_page,
            pdf::db_pdf_page_count,
            storage::db_get_history,
            storage::db_get_history_timestamps,
            storage::db_get_state_at,
            storage::db_checkpoint,
            storage::db_add_slide,
            storage::db_delete_slide,
            storage::db_duplicate_slide,
            storage::db_move_slide,
            storage::db_update_slide,
            storage::db_update_z_order,
            storage::db_write_slide,
            storage::db_set_slides,
            storage::db_free_element,
            storage::db_store_asset,
            storage::db_store_asset_raw,
            storage::db_get_asset,
            storage::db_get_asset_by_id,
            storage::db_get_owned_asset_id,
            storage::db_close_owned_overlay,
            storage::db_get_asset_version,
            storage::db_get_asset_external_path,
            storage::db_get_asset_meta_by_path,
            storage::db_get_asset_meta_by_id,
            storage::db_get_asset_history,
            storage::db_restore_asset_version,
            storage::db_set_asset_auto_reload,
            storage::db_list_linked_assets,
            storage::db_put_math_svg,
            storage::db_get_math_svg,
            storage::db_load_math_cache,
            storage::db_put_asset_cache,
            storage::db_get_asset_cache,
            storage::db_get_asset_cache_bytes,
            storage::db_downscale_asset_cache,
            storage::db_list_asset_cache_variants,
            storage::db_clear_asset_cache,
            storage::db_update_presentation,
            force_quit,
            show_unsaved_dialog,
            cli_export_args,
            cli_write_and_exit,
            resolve_and_read,
            llmtools::install_llm_tools,
            fscmds::write_file,
            fscmds::write_text_file,
            fscmds::make_dir,
            fscmds::path_stat,
            fscmds::path_exists,
            #[cfg(debug_assertions)]
            fscmds::read_dir,
            fscmds::read_trust_ledger,
            fscmds::write_trust_ledger,
            fscmds::watch_path,
            fscmds::unwatch_path,
        ])
        // MUST be the first plugin. A second launch (e.g. double-clicking
        // another .eigendeck while the app is open) forwards its args to THIS
        // instance and exits, instead of spawning a duplicate process that
        // would fight over the same SQLite file. We focus the window and push
        // the file as an "open-file" event for the frontend to open safely.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // A deck handed to a second launch opens through the multiwindow routing
            // (#36): the front deck window decides where it goes.
            match first_eigendeck_path(&argv) {
                Some(path) => deckwindows::deliver_external_open(app, path),
                None => {
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.set_focus();
                    }
                }
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            // Start the YouTube loopback shim (see youtube_shim.rs). The packaged
            // app's tauri://localhost origin is rejected by YouTube's player; the
            // shim gives it an http://127.0.0.1 parent. A bind failure is
            // non-fatal — the base is left empty and the frontend embeds directly.
            let shim = youtube_shim::start().unwrap_or_default();
            app.manage(shim);

            // Native macOS NSToolbar (behind the mac-toolbar feature). Skipped
            // when EIGENDECK_WEBVIEW_TOOLBAR=1 forces the HTML toolbar instead.
            #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
            if !webview_toolbar_forced() {
                mac_toolbar::install(app.handle(), "main");
            }

            // Check for --export CLI mode
            let args: Vec<String> = std::env::args().collect();
            if let Some(idx) = args.iter().position(|a| a == "--export") {
                let db_path = args.get(idx + 1).cloned().unwrap_or_default();
                let out_path = args.get(idx + 2).cloned().unwrap_or_default();
                if db_path.is_empty() || out_path.is_empty() {
                    eprintln!("Usage: eigendeck --export <file.eigendeck> <output.html>");
                    std::process::exit(1);
                }
                // Store args for the JS export script to retrieve
                *CLI_EXPORT_ARGS.lock().unwrap() = Some((db_path, out_path));

                // Hide the default main window
                if let Some(main_win) = app.get_webview_window("main") {
                    let _ = main_win.hide();
                    // Navigate to the export entry point
                    let _ = main_win.eval("window.location.href = '/export-cli.html'");
                }
                return Ok(());
            }

            // Launched by double-clicking / "open with" a .eigendeck? On
            // Linux/Windows the OS passes the file as a CLI arg. Stash it for
            // the frontend to open on boot (take_launch_file). macOS delivers
            // it via RunEvent::Opened instead (handled in run()).
            if let Some(path) = first_eigendeck_path(&args) {
                deckwindows::set_pending("main", path);
            }

            // The test MCP server, when EIGENDECK_TEST_MCP asks for it (debug builds only).
            #[cfg(debug_assertions)]
            testmcp::start(app.handle());

            // Lock files that keep a second copy of the app off an open deck (#36).
            if let Ok(dir) = app.path().app_local_data_dir() {
                decks::set_lock_dir(dir.join("open-locks"));
            }

            // macOS: reopen the decks that were open at the last quit, in their
            // window frames, when the system setting asks windows to be kept (#36).
            #[cfg(target_os = "macos")]
            if let Ok(dir) = app.path().app_config_dir() {
                let launch = deckwindows::peek_pending("main");
                let plan = restore::plan_restore(
                    restore::load_list(&dir),
                    restore::mac_keeps_windows(),
                    launch.as_deref(),
                    |p| std::path::Path::new(p).is_file(),
                );
                if let Some(first) = plan.main {
                    if let (Some([x, y, w, h]), Some(win)) = (first.frame, app.get_webview_window("main")) {
                        let _ = win.set_position(tauri::LogicalPosition::new(x, y));
                        let _ = win.set_size(tauri::LogicalSize::new(w, h));
                    }
                    deckwindows::set_pending("main", first.path);
                }
                for deck in &plan.others {
                    deckwindows::open_restored(app.handle(), deck);
                }
                deckwindows::set_restore_notes(plan.missing);
            }

            // Build menu bar (shared function — also used by update_recent_menu)
            let menu = build_app_menu(app.handle(), None)
                .map_err(|e| e.to_string())?;
            app.set_menu(menu.clone())?;
            #[cfg(target_os = "macos")]
            mark_windows_menu(&menu);

            app.on_menu_event(move |app_handle, event| handle_menu(app_handle, event.id().0.as_str()));

            // macOS: Dock Quit, logout and shutdown run the same quit as the menu.
            #[cfg(target_os = "macos")]
            mac_terminate::install(app.handle());

            // macOS: from here on a Finder open is delivered rather than left for main.
            #[cfg(target_os = "macos")]
            deckwindows::LAUNCHED.store(true, std::sync::atomic::Ordering::SeqCst);

            Ok(())
        })
        .on_window_event(|window, event| {
            // Each deck window closes on its own after asking about unsaved changes;
            // a presenter or Security window closes without that, and never closes a
            // deck's database (#36).
            match event {
                tauri::WindowEvent::Focused(true) => deckwindows::note_focused(window.label()),
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if decks::is_deck_label(window.label()) {
                        // Ask only this deck window about unsaved changes (#36); it
                        // answers with deck_close_ready, which closes it.
                        api.prevent_close();
                        deckwindows::ask_close(window.app_handle(), window.label());
                    } else if window.label().starts_with("presenter-") {
                        // A presenter window closing tells only its own deck window
                        // to leave the dual-screen speaker view (#36); let it close.
                        if let Ok(owner) = decks::deck_of_label(window.label()) {
                            let _ = window.app_handle().emit_to(owner.0.as_str(), "presenter:closed", ());
                        }
                    }
                }
                tauri::WindowEvent::Destroyed if decks::is_deck_label(window.label()) => {
                    // A deck window going away takes its presenter and Security
                    // windows with it, so none is left talking to a closed deck.
                    deckwindows::forget_presenting(window.label());
                    deckwindows::forget_window(window.label());
                    if let Some(watch) = window.app_handle().try_state::<std::sync::Mutex<fscmds::WatchState>>() {
                        if let Ok(mut w) = watch.lock() {
                            w.forget_window(window.label());
                        }
                    }
                    for child in decks::child_labels(window.label()) {
                        if let Some(w) = window.app_handle().get_webview_window(&child) {
                            let _ = w.close();
                        }
                    }
                    if let Ok(deck) = decks::deck_of_label(window.label()) {
                        let _ = storage::close_db(&deck);
                    }
                    // Drop the window's native toolbar and its delegate (#36).
                    #[cfg(all(target_os = "macos", feature = "mac-toolbar"))]
                    crate::mac_toolbar::remove(window.label());
                    // A title that named its folder may no longer need to (MW-4).
                    #[cfg(target_os = "macos")]
                    retitle_deck_windows(window.app_handle());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app_handle, _event| {
            // macOS: closing the last deck window leaves the app running, like a Mac
            // app; it exits only when quitting. Clicking the Dock icon with no deck
            // window open opens a new one (#36).
            #[cfg(target_os = "macos")]
            match &_event {
                tauri::RunEvent::ExitRequested { code: None, api, .. } if !deckwindows::is_quitting() => {
                    api.prevent_exit();
                }
                tauri::RunEvent::Reopen { has_visible_windows: false, .. } => {
                    let any_deck = _app_handle.webview_windows().keys().any(|l| decks::is_deck_label(l));
                    if !any_deck {
                        deckwindows::open_empty_window(_app_handle);
                    }
                }
                _ => {}
            }
            // macOS delivers double-click / "open with" as an Apple Event
            // surfaced here (no CLI arg; RunEvent::Opened is macOS-only).
            // Forward to the running window, or stash if the window isn't up
            // yet (frontend drains on boot via take_launch_file).
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                let path = urls.iter().find_map(|u| {
                    u.to_file_path().ok().and_then(|p| {
                        let s = p.to_string_lossy().into_owned();
                        s.ends_with(".eigendeck").then_some(s)
                    })
                });
                if let Some(path) = path {
                    let launched = deckwindows::LAUNCHED.load(std::sync::atomic::Ordering::SeqCst);
                    match deckwindows::finder_open_route(launched) {
                        deckwindows::FinderOpen::Deliver => {
                            deckwindows::deliver_external_open(_app_handle, path)
                        }
                        deckwindows::FinderOpen::WaitForMain => deckwindows::set_pending("main", path),
                    }
                }
            }
        });
}

#[cfg(test)]
mod resolve_read_tests {
    // Direct tests of the asset-security read primitive (docs/ASSETS-SECURITY.md). The
    // whole realpath/symlink defense rests on this: it must resolve symlinks + `..` to
    // the REAL target (so the caller judges the resolved path), read only regular files,
    // and surface missing/oversized/non-file as errors ("unreadable → not watchable").
    use super::resolve_and_read_impl;
    use std::env::temp_dir;
    use std::fs;

    fn tmp(name: &str) -> std::path::PathBuf {
        temp_dir().join(format!("rr-{}-{}", std::process::id(), name))
    }

    #[test]
    fn reads_a_regular_file_and_returns_its_canonical_path() {
        let p = tmp("reg.png");
        fs::write(&p, b"hello").unwrap();
        let r = resolve_and_read_impl(p.to_string_lossy().into_owned(), None).unwrap();
        assert_eq!(r.bytes, b"hello");
        assert_eq!(r.canonical_path, fs::canonicalize(&p).unwrap().to_string_lossy());
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn a_missing_file_is_an_error() {
        assert!(resolve_and_read_impl(tmp("nope.png").to_string_lossy().into_owned(), None).is_err());
    }

    #[test]
    fn max_bytes_reads_only_a_bounded_prefix_and_reports_full_size() {
        let p = tmp("big.png");
        fs::write(&p, vec![7u8; 10_000]).unwrap();
        let r = resolve_and_read_impl(p.to_string_lossy().into_owned(), Some(512)).unwrap();
        assert_eq!(r.bytes.len(), 512, "read only the requested prefix");
        assert_eq!(r.size, 10_000, "size is still the FULL file length");
        let full = resolve_and_read_impl(p.to_string_lossy().into_owned(), None).unwrap();
        assert_eq!(full.bytes.len(), 10_000);
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn a_directory_is_rejected_as_not_a_regular_file() {
        let d = tmp("adir");
        fs::create_dir_all(&d).unwrap();
        let err = resolve_and_read_impl(d.to_string_lossy().into_owned(), None).unwrap_err();
        assert!(err.contains("not a regular file"), "got: {err}");
        let _ = fs::remove_dir_all(&d);
    }

    // THE symlink defense: an innocuously-named link pointing at a secret must resolve
    // to the secret's real path (so the caller's extension/type gate judges *that*).
    #[cfg(unix)]
    #[test]
    fn a_symlink_resolves_to_and_reads_its_real_target() {
        use std::os::unix::fs::symlink;
        let target = tmp("secret.txt");
        fs::write(&target, b"SECRET").unwrap();
        let link = tmp("a.png"); // looks like an image, actually points at the secret
        let _ = fs::remove_file(&link);
        symlink(&target, &link).unwrap();
        let r = resolve_and_read_impl(link.to_string_lossy().into_owned(), None).unwrap();
        // canonicalize followed the symlink → canonical is the TARGET, not the link name
        assert_eq!(r.bytes, b"SECRET");
        assert_eq!(r.canonical_path, fs::canonicalize(&target).unwrap().to_string_lossy());
        assert!(r.canonical_path.ends_with("secret.txt"));
        let _ = fs::remove_file(&link);
        let _ = fs::remove_file(&target);
    }

    // `..` traversal is normalized by canonicalize too (belt-and-suspenders on the path).
    #[test]
    fn dot_dot_traversal_is_normalized() {
        let p = tmp("trav.png");
        fs::write(&p, b"x").unwrap();
        let messy = temp_dir().join("sub").join("..").join(format!("rr-{}-trav.png", std::process::id()));
        fs::create_dir_all(temp_dir().join("sub")).ok();
        let r = resolve_and_read_impl(messy.to_string_lossy().into_owned(), None).unwrap();
        assert_eq!(r.canonical_path, fs::canonicalize(&p).unwrap().to_string_lossy());
        let _ = fs::remove_file(&p);
    }
}

#[cfg(test)]
mod window_document_tests {
    use super::document_title;

    #[test]
    fn uses_the_file_name_without_the_eigendeck_extension() {
        assert_eq!(document_title("/Users/dg/Talks/matrix.eigendeck"), "matrix");
    }

    #[test]
    fn handles_a_bare_file_name() {
        assert_eq!(document_title("deck.eigendeck"), "deck");
    }

    #[test]
    fn keeps_a_name_that_is_not_an_eigendeck_file() {
        // Only .eigendeck is stripped; other names are shown as-is.
        assert_eq!(document_title("/Users/dg/notes.txt"), "notes.txt");
    }

    #[test]
    fn falls_back_to_the_full_string_when_there_is_no_file_name() {
        // Trailing-slash path has no file_name component.
        assert_eq!(document_title("/"), "/");
    }
}

#[cfg(test)]
mod launch_tests {
    use super::first_eigendeck_path;

    #[test]
    fn picks_existing_eigendeck_skips_flags_and_binary() {
        let deck = std::env::temp_dir().join(format!("fe-{}.eigendeck", std::process::id()));
        std::fs::write(&deck, b"x").unwrap();
        let d = deck.to_string_lossy().into_owned();
        // argv[0]=binary, a flag, a NON-existent deck, then the real one.
        let args = vec![
            "/usr/bin/eigendeck".to_string(),
            "--export".to_string(),
            "/nope/missing.eigendeck".to_string(),
            d.clone(),
        ];
        assert_eq!(first_eigendeck_path(&args), Some(d));
        // No deck arg -> None (skips argv[0], ignores flags).
        assert_eq!(
            first_eigendeck_path(&["bin".to_string(), "--debug".to_string()]),
            None
        );
        let _ = std::fs::remove_file(&deck);
    }
}
