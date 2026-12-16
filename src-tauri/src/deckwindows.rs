//! Deck windows (#36, multiwindow): opening a deck in its own window, the file
//! each new window opens on boot, and which deck window gets an "open this file"
//! from outside the app.
//!
//! Every way of opening a deck routes through `route_open`: an already open deck
//! (or one already opening in a new window) comes to the front; a window that
//! may take the file (it shows no deck, or an untouched new one) opens it itself;
//! otherwise a new `deck-<id>` window is created with the path waiting for it.

use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

use crate::decks;

/// The deck file each window should open when its frontend boots (a launch
/// argument for `main`, or the file a new deck window was created for).
static PENDING_OPEN: Lazy<Mutex<HashMap<String, String>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

/// The deck window most recently in front: it receives opens from outside the app.
static LAST_FOCUSED: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new("main".into()));
/// Deck windows, most recently focused first: a slide dragged over overlapping
/// windows lands in the one in front (slidedrag.rs).
static FOCUS_ORDER: Lazy<Mutex<Vec<String>>> = Lazy::new(|| Mutex::new(Vec::new()));

pub fn set_pending(label: &str, path: String) {
    PENDING_OPEN.lock().unwrap().insert(label.to_string(), path);
}

pub fn take_pending(label: &str) -> Option<String> {
    PENDING_OPEN.lock().unwrap().remove(label)
}

/// The file a window will open on boot, without taking it.
#[cfg(target_os = "macos")]
pub fn peek_pending(label: &str) -> Option<String> {
    PENDING_OPEN.lock().unwrap().get(label).cloned()
}

/// Saved decks that could not be reopened at launch (their file names), shown once
/// by the main window (#36, plan Task 3.5).
static RESTORE_NOTES: Lazy<Mutex<Vec<String>>> = Lazy::new(|| Mutex::new(Vec::new()));

#[cfg(target_os = "macos")]
pub fn set_restore_notes(missing: Vec<String>) {
    *RESTORE_NOTES.lock().unwrap() = missing;
}

/// The names of decks that could not be reopened at launch, for main only, so
/// the notice shows once and in main, not in whichever window loads first.
fn restore_notes_for(label: &str, notes: &mut Vec<String>) -> Vec<String> {
    if label == "main" {
        std::mem::take(notes)
    } else {
        Vec::new()
    }
}

/// The names of decks that could not be reopened at launch (cleared on read).
#[tauri::command]
pub fn take_restore_notes(window: tauri::WebviewWindow) -> Vec<String> {
    restore_notes_for(window.label(), &mut RESTORE_NOTES.lock().unwrap())
}

pub fn note_focused(label: &str) {
    // A presenter or Security window in front stands for its own deck.
    if let Ok(deck) = decks::deck_of_label(label) {
        let mut order = FOCUS_ORDER.lock().unwrap();
        order.retain(|l| *l != deck.0);
        order.insert(0, deck.0.clone());
        *LAST_FOCUSED.lock().unwrap() = deck.0;
    }
}

/// Deck window labels, most recently focused first (closed ones may linger).
pub fn focus_order() -> Vec<String> {
    FOCUS_ORDER.lock().unwrap().clone()
}

/// A deck window's title (MW-4): the file name without .eigendeck, plus the folder
/// name when another open deck has the same file name, so two versions of a talk
/// can be told apart.
#[cfg(any(target_os = "macos", test))]
pub fn display_name(path: &Path, others: &[std::path::PathBuf]) -> String {
    let stem = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.strip_suffix(".eigendeck").unwrap_or(n).to_string())
            .unwrap_or_default()
    };
    let name = stem(path);
    let clash = others
        .iter()
        .any(|o| o.as_path() != path && stem(o) == name);
    match path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
    {
        Some(folder) if clash => format!("{name} — {folder}"),
        _ => name,
    }
}

/// The deck window already created for this file but not yet opened, if any.
fn pending_window_for(path: &Path) -> Option<String> {
    let id = decks::file_id(path).ok()?;
    let pending = PENDING_OPEN.lock().unwrap();
    pending
        .iter()
        .find(|(_, p)| decks::file_id(Path::new(p)).ok().as_ref() == Some(&id))
        .map(|(l, _)| l.clone())
}

#[derive(serde::Serialize, Debug)]
pub struct OpenOutcome {
    /// "focused": the deck was already open (or opening) there; "here": the asking
    /// window should open it itself; "new": a new window was created for it.
    pub action: &'static str,
    pub label: String,
}

fn focus(app: &AppHandle, label: &str) {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Route an open of `path`, asked from window `from` (None from outside the app).
pub fn route_open(
    app: &AppHandle,
    from: Option<&str>,
    path: &str,
    can_replace: bool,
) -> Result<OpenOutcome, String> {
    let p = Path::new(path);
    if let Some(deck) = decks::open_deck_for(p) {
        focus(app, &deck.0);
        return Ok(OpenOutcome {
            action: "focused",
            label: deck.0,
        });
    }
    if let Some(label) = pending_window_for(p) {
        focus(app, &label);
        return Ok(OpenOutcome {
            action: "focused",
            label,
        });
    }
    if let (true, Some(from)) = (can_replace, from) {
        return Ok(OpenOutcome {
            action: "here",
            label: from.to_string(),
        });
    }
    let label = format!("deck-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    set_pending(&label, path.to_string());
    if let Err(e) = create_deck_window(app, &label, from, None) {
        take_pending(&label);
        return Err(e);
    }
    Ok(OpenOutcome {
        action: "new",
        label,
    })
}

/// Create a hidden deck window (its frontend shows it once loaded), the size of
/// the window it was opened from and offset from it, like main's configuration.
fn create_deck_window(
    app: &AppHandle,
    label: &str,
    near: Option<&str>,
    frame: Option<[f64; 4]>,
) -> Result<(), String> {
    let mut builder =
        tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App("index.html".into()))
            .title("Eigendeck")
            .inner_size(1280.0, 800.0)
            .min_inner_size(800.0, 500.0)
            .theme(Some(tauri::Theme::Light))
            .visible(false);
    // A full-screen window's frame is the whole screen: a window copying it would
    // cover the screen inside that window's full-screen Space (#36, MW-41).
    let beside = near
        .and_then(|l| app.get_webview_window(l))
        .filter(|w| !w.is_fullscreen().unwrap_or(false));
    if let Some(w) = beside {
        if let (Ok(size), Ok(pos), Ok(scale)) =
            (w.inner_size(), w.outer_position(), w.scale_factor())
        {
            let size = size.to_logical::<f64>(scale);
            let pos = pos.to_logical::<f64>(scale);
            builder = builder
                .inner_size(size.width, size.height)
                .position(pos.x + 30.0, pos.y + 30.0);
        }
    } else if frame.is_none() {
        #[cfg(target_os = "macos")]
        if let Some([x, y, w, h]) = new_window_spot(app, near) {
            builder = builder.inner_size(w, h).position(x, y);
        }
    }
    if let Some([x, y, w, h]) = frame {
        builder = builder.inner_size(w, h).position(x, y);
    }
    builder.build().map_err(|e| e.to_string())?;
    // Every deck window has its own native toolbar on macOS (#36, MW-18).
    crate::install_native_toolbar(app, label);
    Ok(())
}

// ---------------------------------------------------------------------------
// Opening a deck never switches Spaces (#36, MW-41). A deck handed in from
// outside opens where the user is working: in a deck window on the Space shown
// on the screen under the pointer, or in a new window there. A deck opened from a
// full-screen window goes to another screen when there is one, never into the
// full-screen Space at full size.

/// A screen's frame in logical points, top-left origin (CGDisplayBounds).
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[cfg(any(target_os = "macos", test))]
impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// The screen a new window goes to: with `from` (the screen of the full-screen
/// window it was opened from) another screen if there is one; otherwise the
/// screen under the pointer, or the first screen.
#[cfg(any(target_os = "macos", test))]
fn pick_screen(screens: &[Rect], pointer: Option<(f64, f64)>, from: Option<Rect>) -> Option<Rect> {
    if let Some(from) = from {
        return screens
            .iter()
            .find(|s| **s != from)
            .or(Some(&from))
            .copied();
    }
    pointer
        .and_then(|(x, y)| screens.iter().find(|s| s.contains(x, y)))
        .or(screens.first())
        .copied()
}

/// A new window's frame centred on `screen`, at most 1280 by 800 and inside it.
#[cfg(any(target_os = "macos", test))]
fn centred_frame(screen: Rect) -> [f64; 4] {
    let w = 1280f64.min(screen.w - 40.0).max(800.0);
    let h = 800f64.min(screen.h - 80.0).max(500.0);
    [
        screen.x + (screen.w - w) / 2.0,
        screen.y + (screen.h - h) / 2.0,
        w,
        h,
    ]
}

/// Step a new window's frame down and right by 30 points while another window's
/// top-left corner already sits there, so two new windows never land exactly on
/// top of each other.
#[cfg(any(target_os = "macos", test))]
fn clear_of(mut frame: [f64; 4], taken: &[(f64, f64)]) -> [f64; 4] {
    for _ in 0..10 {
        let busy = taken
            .iter()
            .any(|(x, y)| (x - frame[0]).abs() < 1.0 && (y - frame[1]).abs() < 1.0);
        if !busy {
            break;
        }
        frame[0] += 30.0;
        frame[1] += 30.0;
    }
    frame
}

#[cfg(target_os = "macos")]
fn screen_rect(m: &tauri::Monitor) -> Rect {
    let s = m.scale_factor();
    let (p, z) = (m.position(), m.size());
    Rect {
        x: p.x as f64 / s,
        y: p.y as f64 / s,
        w: z.width as f64 / s,
        h: z.height as f64 / s,
    }
}

/// The pointer in logical points. tao scales it by the primary screen's factor.
#[cfg(target_os = "macos")]
fn pointer(app: &AppHandle) -> Option<(f64, f64)> {
    let p = app.cursor_position().ok()?;
    let s = app.primary_monitor().ok()??.scale_factor();
    Some((p.x / s, p.y / s))
}

/// Where a deck window goes when it does not sit beside the window it came from.
#[cfg(target_os = "macos")]
fn new_window_spot(app: &AppHandle, near: Option<&str>) -> Option<[f64; 4]> {
    let screens: Vec<Rect> = app
        .available_monitors()
        .ok()?
        .iter()
        .map(screen_rect)
        .collect();
    let from = near
        .and_then(|l| app.get_webview_window(l))
        .and_then(|w| w.current_monitor().ok().flatten())
        .map(|m| screen_rect(&m));
    let taken: Vec<(f64, f64)> = app
        .webview_windows()
        .values()
        .filter_map(|w| {
            let scale = w.scale_factor().ok()?;
            let p = w.outer_position().ok()?.to_logical::<f64>(scale);
            Some((p.x, p.y))
        })
        .collect();
    pick_screen(&screens, pointer(app), from).map(|s| clear_of(centred_frame(s), &taken))
}

/// Whether a window is on the Space its screen shows now. AppKit wants this
/// asked on the main thread.
#[cfg(target_os = "macos")]
fn on_shown_space(w: &tauri::WebviewWindow) -> bool {
    let Ok(ptr) = w.ns_window() else { return true };
    let ptr = ptr as usize;
    let ask = move || unsafe { (*(ptr as *const objc2_app_kit::NSWindow)).isOnActiveSpace() };
    if objc2::MainThreadMarker::new().is_some() {
        return ask();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if w.run_on_main_thread(move || {
        let _ = tx.send(ask());
    })
    .is_err()
    {
        return true;
    }
    rx.recv_timeout(std::time::Duration::from_secs(1))
        .unwrap_or(true)
}

/// The deck window that should take a deck handed in from outside: the front
/// one, or else another, that the user can see where they are working. None
/// means a new window on that screen.
#[cfg(target_os = "macos")]
fn deck_where_user_is(app: &AppHandle) -> Option<String> {
    let screens: Vec<Rect> = app
        .available_monitors()
        .map(|v| v.iter().map(screen_rect).collect())
        .unwrap_or_default();
    let here = pick_screen(&screens, pointer(app), None);
    let usable = |label: &String| {
        let Some(w) = app.get_webview_window(label) else {
            return false;
        };
        let screen = w.current_monitor().ok().flatten().map(|m| screen_rect(&m));
        !w.is_fullscreen().unwrap_or(false)
            && w.is_visible().unwrap_or(false)
            && !w.is_minimized().unwrap_or(false)
            && (here.is_none() || screen == here)
            && on_shown_space(&w)
    };
    let all = quit_order(app.webview_windows().into_keys().collect());
    front_deck(app).into_iter().chain(all).find(|l| usable(l))
}

/// The deck window in front: the one most recently focused if it still exists,
/// otherwise main or the first remaining deck window, or None with no deck window.
pub fn front_deck(app: &AppHandle) -> Option<String> {
    let last = LAST_FOCUSED.lock().unwrap().clone();
    if app.get_webview_window(&last).is_some() {
        return Some(last);
    }
    quit_order(app.webview_windows().into_keys().collect())
        .into_iter()
        .next()
}

/// A deck file handed to the running app from outside (Finder, the command line,
/// a second launch): the deck window most recently in front decides where it
/// opens (it may take it itself); with no deck window at all, open a new one.
/// On macOS that window must be where the user is working; with none there, the
/// deck opens in a new window on the screen under the pointer.
pub fn deliver_external_open(app: &AppHandle, path: String) {
    // macOS: only a deck window where the user is working, so focusing it never
    // switches Spaces (#36, MW-41).
    #[cfg(target_os = "macos")]
    let target = deck_where_user_is(app);
    #[cfg(not(target_os = "macos"))]
    let target = front_deck(app);
    match target {
        Some(label) => {
            focus(app, &label);
            let _ = app.emit_to(label.as_str(), "open-file", path);
        }
        None => {
            if let Err(e) = route_open(app, None, &path, false) {
                eprintln!("[deckwindows] could not open {path}: {e}");
            }
        }
    }
}

/// Where a file opened from Finder goes (macOS).
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq)]
pub enum FinderOpen {
    /// Launch has not finished, so main is not up yet: main opens it on boot.
    WaitForMain,
    /// The app is running: deliver it to the front deck, or open a window for it
    /// when none is open (the app keeps running with no windows on macOS).
    Deliver,
}

#[cfg(any(target_os = "macos", test))]
pub fn finder_open_route(launched: bool) -> FinderOpen {
    if launched {
        FinderOpen::Deliver
    } else {
        FinderOpen::WaitForMain
    }
}

/// macOS: set once setup has finished and the main window exists.
#[cfg(target_os = "macos")]
pub static LAUNCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Open a deck: focus it if already open, open it in the asking window if that
/// window may take it, or create a new deck window for it. Async because creating
/// a window from a synchronous command deadlocks on Windows.
#[tauri::command]
pub async fn open_deck(
    app: AppHandle,
    window: tauri::WebviewWindow,
    path: String,
    can_replace: bool,
    fresh: Option<bool>,
) -> Result<OpenOutcome, String> {
    crate::fscmds::require_deck_window(&window)?;
    // A deck New Project just wrote: the window that opens it treats it as an
    // untouched new deck (#231). Only a new window needs telling.
    let fresh = fresh.unwrap_or(false);
    if fresh {
        FRESH.lock().unwrap().insert(path.clone());
    }
    let outcome = route_open(&app, Some(window.label()), &path, can_replace);
    if fresh && !matches!(&outcome, Ok(o) if o.action == "new") {
        FRESH.lock().unwrap().remove(&path);
    }
    outcome
}

/// A deck window is gone: drop the file it was created to open, if it never took
/// it, so a later open of that file does not "focus" a window that no longer exists.
pub fn forget_window(label: &str) {
    if let Some(path) = take_pending(label) {
        FRESH.lock().unwrap().remove(&path);
    }
}

/// Deck files New Project wrote that are on their way to a new window (#231).
static FRESH: Lazy<Mutex<std::collections::HashSet<String>>> =
    Lazy::new(|| Mutex::new(std::collections::HashSet::new()));

/// The file a window opens on boot, and whether it is a fresh deck from New.
#[derive(serde::Serialize, Debug)]
pub struct LaunchFile {
    path: String,
    fresh: bool,
}

fn launch_file_for(
    pending: Option<String>,
    fresh: &mut std::collections::HashSet<String>,
) -> Option<LaunchFile> {
    pending.map(|path| LaunchFile {
        fresh: fresh.remove(&path),
        path,
    })
}

/// The deck file this window should open on boot, if any (cleared on read).
#[tauri::command]
pub fn take_launch_file(window: tauri::WebviewWindow) -> Option<LaunchFile> {
    launch_file_for(take_pending(window.label()), &mut FRESH.lock().unwrap())
}

// ---------------------------------------------------------------------------
// Closing and quitting (#36, plan Task 3.4). Closing a deck window asks only that
// window about unsaved changes; the window answers with deck_close_ready and Rust
// destroys it (which closes its database and child windows). Quitting asks each
// deck window in turn, main first: each "yes" closes that deck and asks the next,
// and a "no" (Cancel, or a save that failed) stops the quit with the rest open,
// the way a Mac app reviews unsaved documents. The app exits after the last deck.

/// A running quit: the deck window it is waiting on, and the ones still to ask.
#[derive(Debug)]
struct Quit {
    asking: String,
    rest: std::collections::VecDeque<String>,
}

/// The running quit (None otherwise).
static QUIT: Lazy<Mutex<Option<Quit>>> = Lazy::new(|| Mutex::new(None));

/// What to do with a deck window's answer to check-close.
#[derive(Debug, PartialEq)]
enum QuitStep {
    /// Keep the window open.
    Nothing,
    /// Close the window; the quit, if any, is not waiting on it.
    CloseOnly,
    /// Close the window and ask this deck window next.
    Ask(String),
    /// Close the window and exit: every deck has answered.
    Exit,
    /// Keep the window open: the deck the quit asked said no, so the quit stops.
    Stop,
}

/// The order quit asks deck windows in: main first, then the others by label.
fn quit_order(mut labels: Vec<String>) -> Vec<String> {
    labels.retain(|l| decks::is_deck_label(l));
    labels.sort_by(|a, b| (a != "main").cmp(&(b != "main")).then(a.cmp(b)));
    labels
}

/// Begin a quit over these deck windows; returns the first one to ask.
fn begin_quit_in(quit: &mut Option<Quit>, labels: Vec<String>) -> Option<String> {
    let mut rest: std::collections::VecDeque<String> = quit_order(labels).into();
    let first = rest.pop_front();
    *quit = first.clone().map(|asking| Quit { asking, rest });
    first
}

/// A deck window's answer to check-close. Only the window the quit asked moves
/// the quit on: a no stops it, and a yes asks the next deck window that still
/// exists, or exits. Any other window's answer concerns that window alone.
fn answer_in(
    quit: &mut Option<Quit>,
    label: &str,
    ok: bool,
    exists: impl Fn(&str) -> bool,
) -> QuitStep {
    let asked = quit.as_ref().is_some_and(|q| q.asking == label);
    if !asked {
        return if ok { QuitStep::CloseOnly } else { QuitStep::Nothing };
    }
    if !ok {
        *quit = None;
        return QuitStep::Stop;
    }
    let q = quit.as_mut().expect("asked implies a quit");
    while let Some(next) = q.rest.pop_front() {
        if exists(&next) {
            q.asking = next.clone();
            return QuitStep::Ask(next);
        }
    }
    *quit = None;
    QuitStep::Exit
}

/// macOS: is a quit running? (The last window closing must not end the app then.)
#[cfg(target_os = "macos")]
pub fn is_quitting() -> bool {
    QUIT.lock().unwrap().is_some()
}

/// Ask one deck window whether it may close (it shows the unsaved prompt if needed).
pub fn ask_close(app: &AppHandle, label: &str) {
    let _ = app.emit_to(label, "check-close", ());
}

/// What the app answers a quit the system asked for (macOS `terminate:`).
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq)]
pub enum SystemQuit {
    /// Terminate now: no deck window is open.
    Now,
    /// Wait: a quit is asking the deck windows, and its end gives the answer.
    Later,
}

/// A quit the system asked for. A quit already running answers for it; otherwise
/// one begins over these windows. Returns the answer and, when a quit began, the
/// first deck window to ask.
#[cfg(any(target_os = "macos", test))]
fn system_quit_in(quit: &mut Option<Quit>, labels: Vec<String>) -> (SystemQuit, Option<String>) {
    if quit.is_some() {
        return (SystemQuit::Later, None);
    }
    match begin_quit_in(quit, labels) {
        Some(first) => (SystemQuit::Later, Some(first)),
        None => (SystemQuit::Now, None),
    }
}

/// macOS: the system is waiting for the running quit to say whether it may
/// terminate (we answered its `terminate:` with "later").
#[cfg(target_os = "macos")]
static SYSTEM_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// macOS: Dock Quit, logout, restart or shutdown. Runs the same quit as the Quit
/// menu item and tells AppKit whether to terminate now or wait for it.
#[cfg(target_os = "macos")]
pub fn system_quit(app: &AppHandle) -> SystemQuit {
    use std::sync::atomic::Ordering;
    let labels: Vec<String> = app.webview_windows().into_keys().collect();
    let (answer, first) = {
        let mut quit = QUIT.lock().unwrap();
        if quit.is_none() {
            save_open_decks(app, &quit_order(labels.clone()));
        }
        system_quit_in(&mut quit, labels)
    };
    match answer {
        SystemQuit::Now => crate::storage::close_all_dbs(),
        SystemQuit::Later => {
            SYSTEM_WAITING.store(true, Ordering::SeqCst);
            if let Some(first) = first {
                focus(app, &first);
                ask_close(app, &first);
            }
        }
    }
    answer
}

/// Every deck has answered yes: close the databases and exit (on macOS, by
/// letting a waiting system quit go ahead).
fn finish_quit(app: &AppHandle) {
    crate::storage::close_all_dbs();
    #[cfg(target_os = "macos")]
    if SYSTEM_WAITING.swap(false, std::sync::atomic::Ordering::SeqCst) {
        crate::mac_terminate::reply(app, true);
        return;
    }
    app.exit(0);
}

/// A deck said no and the quit stopped. On macOS a waiting system quit is told
/// not to terminate (a logout or shutdown is then cancelled, as with any Mac app
/// that has a document to review).
fn quit_stopped(_app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if SYSTEM_WAITING.swap(false, std::sync::atomic::Ordering::SeqCst) {
        crate::mac_terminate::reply(_app, false);
    }
}

/// Quit the app, asking each deck window in turn. With no deck window, exit now.
pub fn start_quit(app: &AppHandle) {
    let labels: Vec<String> = app.webview_windows().into_keys().collect();
    // Remember what was open, so the next launch can reopen it (macOS, Task 3.5).
    #[cfg(target_os = "macos")]
    save_open_decks(app, &quit_order(labels.clone()));
    let first = begin_quit_in(&mut QUIT.lock().unwrap(), labels);
    match first {
        Some(first) => {
            focus(app, &first);
            ask_close(app, &first);
        }
        None => finish_quit(app),
    }
}

/// Quit, from the frontend (and the same path the Quit menu item takes).
#[tauri::command]
pub fn request_quit(app: AppHandle) {
    start_quit(&app);
}

/// A deck window's answer to check-close: `ok` closes it, and when it is the
/// window a quit asked, asks the next deck window or exits. Not ok keeps it open,
/// and stops the quit when the quit asked it.
#[tauri::command]
pub fn deck_close_ready(
    app: AppHandle,
    window: tauri::WebviewWindow,
    ok: bool,
) -> Result<(), String> {
    crate::fscmds::require_deck_window(&window)?;
    let label = window.label().to_string();
    let step = answer_in(&mut QUIT.lock().unwrap(), &label, ok, |l| {
        l != label && app.get_webview_window(l).is_some()
    });
    if !matches!(step, QuitStep::Nothing | QuitStep::Stop) {
        let _ = window.destroy();
    }
    match step {
        QuitStep::Nothing | QuitStep::CloseOnly => {}
        QuitStep::Stop => quit_stopped(&app),
        QuitStep::Ask(next) => {
            focus(&app, &next);
            ask_close(&app, &next);
        }
        QuitStep::Exit => finish_quit(&app),
    }
    Ok(())
}

/// macOS: record the decks open in these windows, with their window frames, for
/// the next launch to reopen.
#[cfg(target_os = "macos")]
fn save_open_decks(app: &AppHandle, labels: &[String]) {
    let saved: Vec<crate::restore::SavedDeck> = labels
        .iter()
        .filter_map(|l| {
            let path = decks::open_deck_path(&decks::DeckKey(l.clone()))?;
            let frame = app.get_webview_window(l).and_then(|w| {
                let scale = w.scale_factor().ok()?;
                let pos = w.outer_position().ok()?.to_logical::<f64>(scale);
                let size = w.inner_size().ok()?.to_logical::<f64>(scale);
                Some([pos.x, pos.y, size.width, size.height])
            });
            Some(crate::restore::SavedDeck {
                path: path.to_string_lossy().into_owned(),
                frame,
            })
        })
        .collect();
    match app.path().app_config_dir() {
        Ok(dir) => {
            if let Err(e) = crate::restore::save_list(&dir, &saved) {
                eprintln!("[deckwindows] could not save the open decks: {e}");
            }
        }
        Err(e) => eprintln!("[deckwindows] no config folder to save the open decks: {e}"),
    }
}

/// macOS: reopen a deck saved at the last quit in a new window at its frame.
#[cfg(target_os = "macos")]
pub fn open_restored(app: &AppHandle, deck: &crate::restore::SavedDeck) {
    let label = format!("deck-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    set_pending(&label, deck.path.clone());
    if let Err(e) = create_deck_window(app, &label, None, deck.frame) {
        take_pending(&label);
        eprintln!("[deckwindows] could not reopen {}: {e}", deck.path);
    }
}

/// macOS: clicking the Dock icon with no deck window open opens a new, empty one.
#[cfg(target_os = "macos")]
pub fn open_empty_window(app: &AppHandle) {
    let label = format!("deck-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    if let Err(e) = create_deck_window(app, &label, None, None) {
        eprintln!("[deckwindows] could not open a window: {e}");
    }
}

// ---------------------------------------------------------------------------
// One presentation at a time (#36, plan Task 4.2). Each deck window presents its
// own deck; while one does, another deck asking to present is refused with a
// message. Closing a presenting deck window ends its talk.

/// The deck window presenting right now, if any.
/// The deck window presenting now, with its deck's title for the refusal message.
static PRESENTING: Lazy<Mutex<Option<(String, String)>>> = Lazy::new(|| Mutex::new(None));

/// Take the presenting slot for `deck`, unless another deck that still exists holds it.
fn try_claim(
    current: &mut Option<(String, String)>,
    deck: &str,
    title: &str,
    still_open: impl Fn(&str) -> bool,
) -> Result<(), String> {
    match current {
        Some((other, other_title)) if other != deck && still_open(other) => {
            // David's wording (2026-12-14 review, E12).
            let who = if other_title.trim().is_empty() {
                "Another presentation".to_string()
            } else {
                format!("“{}”", other_title.trim())
            };
            Err(format!(
                "{who} is presenting right now. You need to stop that presentation before starting this one."
            ))
        }
        _ => {
            *current = Some((deck.to_string(), title.to_string()));
            Ok(())
        }
    }
}

/// Start presenting this window's deck, if no other deck is presenting.
#[tauri::command]
pub fn begin_presenting(
    app: AppHandle,
    window: tauri::WebviewWindow,
    title: Option<String>,
) -> Result<(), String> {
    let deck = decks::deck_of(&window)?;
    try_claim(
        &mut PRESENTING.lock().unwrap(),
        &deck.0,
        title.as_deref().unwrap_or_default(),
        |l| app.get_webview_window(l).is_some(),
    )
}

/// This window's deck stopped presenting.
#[tauri::command]
pub fn end_presenting(window: tauri::WebviewWindow) {
    if let Ok(deck) = decks::deck_of(&window) {
        forget_presenting(&deck.0);
    }
}

/// Free the presenting slot if `deck` holds it (its talk ended or its window closed).
pub fn forget_presenting(deck: &str) {
    let mut p = PRESENTING.lock().unwrap();
    if p.as_ref().is_some_and(|(d, _)| d == deck) {
        *p = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quit_over(labels: &[&str]) -> (Option<Quit>, Option<String>) {
        let mut q = None;
        let first = begin_quit_in(&mut q, labels.iter().map(|l| l.to_string()).collect());
        (q, first)
    }

    const LAPTOP: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1080.0,
    };
    const PROJECTOR: Rect = Rect {
        x: 1920.0,
        y: 0.0,
        w: 2560.0,
        h: 1440.0,
    };

    #[test]
    fn a_new_window_goes_to_the_screen_under_the_pointer() {
        let screens = [LAPTOP, PROJECTOR];
        assert_eq!(
            pick_screen(&screens, Some((3000.0, 100.0)), None),
            Some(PROJECTOR)
        );
        assert_eq!(
            pick_screen(&screens, Some((500.0, 500.0)), None),
            Some(LAPTOP)
        );
        // A pointer off every screen, or none known: the first screen.
        assert_eq!(
            pick_screen(&screens, Some((-50.0, 0.0)), None),
            Some(LAPTOP)
        );
        assert_eq!(pick_screen(&screens, None, None), Some(LAPTOP));
        assert_eq!(pick_screen(&[], None, None), None);
    }

    #[test]
    fn a_window_opened_from_full_screen_goes_to_another_screen() {
        let screens = [LAPTOP, PROJECTOR];
        assert_eq!(
            pick_screen(&screens, Some((3000.0, 0.0)), Some(PROJECTOR)),
            Some(LAPTOP)
        );
        assert_eq!(pick_screen(&screens, None, Some(LAPTOP)), Some(PROJECTOR));
        // One screen: it stays there, at a normal size.
        assert_eq!(pick_screen(&[LAPTOP], None, Some(LAPTOP)), Some(LAPTOP));
    }

    #[test]
    fn a_new_window_is_centred_at_a_normal_size() {
        assert_eq!(centred_frame(PROJECTOR), [2560.0, 320.0, 1280.0, 800.0]);
        // A small screen shrinks it to fit, but not below the minimum size.
        let small = Rect {
            x: 0.0,
            y: 0.0,
            w: 1024.0,
            h: 700.0,
        };
        assert_eq!(centred_frame(small), [20.0, 40.0, 984.0, 620.0]);
    }

    #[test]
    fn a_new_window_steps_clear_of_one_already_there() {
        let spot = [320.0, 140.0, 1280.0, 800.0];
        assert_eq!(clear_of(spot, &[]), spot);
        assert_eq!(
            clear_of(spot, &[(320.0, 140.0)]),
            [350.0, 170.0, 1280.0, 800.0]
        );
        assert_eq!(
            clear_of(spot, &[(350.0, 170.0), (320.0, 140.0)]),
            [380.0, 200.0, 1280.0, 800.0]
        );
    }

    #[test]
    fn quit_asks_main_first_then_each_deck_and_then_exits() {
        let all = |_: &str| true;
        let (mut q, first) = quit_over(&["deck-b", "settings", "main", "deck-a"]);
        assert_eq!(first.as_deref(), Some("main"));
        assert_eq!(answer_in(&mut q, "main", true, all), QuitStep::Ask("deck-a".into()));
        assert_eq!(answer_in(&mut q, "deck-a", true, all), QuitStep::Ask("deck-b".into()));
        assert_eq!(answer_in(&mut q, "deck-b", true, all), QuitStep::Exit);
        assert!(q.is_none());
    }

    #[test]
    fn only_the_deck_quit_asked_moves_the_quit_on() {
        let all = |_: &str| true;
        let (mut q, _) = quit_over(&["main", "deck-a"]);
        // main's prompt is up; another window closing on its own changes nothing.
        assert_eq!(answer_in(&mut q, "deck-z", true, all), QuitStep::CloseOnly);
        assert_eq!(answer_in(&mut q, "deck-z", false, all), QuitStep::Nothing);
        assert_eq!(answer_in(&mut q, "deck-a", true, all), QuitStep::CloseOnly);
        assert!(q.is_some(), "the quit still waits for main");
        let gone_a = |l: &str| l != "deck-a";
        assert_eq!(answer_in(&mut q, "main", true, gone_a), QuitStep::Exit, "deck-a already closed");
    }

    #[test]
    fn a_no_from_the_asked_deck_stops_the_quit() {
        let all = |_: &str| true;
        let (mut q, _) = quit_over(&["main", "deck-a"]);
        assert_eq!(answer_in(&mut q, "main", false, all), QuitStep::Stop);
        assert!(q.is_none());
        // With no quit running, an answer just closes its own window.
        assert_eq!(answer_in(&mut q, "deck-a", true, all), QuitStep::CloseOnly);
    }

    /// Dock Quit, logout and shutdown reach the app as a system quit: with deck
    /// windows open it waits on the same quit as the menu item; with none it
    /// terminates at once; and with a quit already running it waits on that one.
    #[test]
    fn a_system_quit_runs_the_menu_quit_or_terminates_with_no_decks() {
        let mut q = None;
        let labels = |ls: &[&str]| ls.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        assert_eq!(
            system_quit_in(&mut q, labels(&["deck-a", "main"])),
            (SystemQuit::Later, Some("main".into()))
        );
        assert_eq!(
            system_quit_in(&mut q, labels(&["deck-a", "main"])),
            (SystemQuit::Later, None)
        );
        assert_eq!(
            q.as_ref().map(|q| q.asking.as_str()),
            Some("main"),
            "the running quit is kept"
        );
        let mut none = None;
        assert_eq!(
            system_quit_in(&mut none, labels(&["settings"])),
            (SystemQuit::Now, None)
        );
        assert!(none.is_none());
    }

    #[test]
    fn quit_skips_deck_windows_that_are_already_gone() {
        let (mut q, _) = quit_over(&["main", "deck-a", "deck-b"]);
        let open = |l: &str| l != "deck-a";
        assert_eq!(answer_in(&mut q, "main", true, open), QuitStep::Ask("deck-b".into()));
    }

    /// #36: on macOS the app keeps running with no windows, so a Finder open after
    /// launch must open a window, never wait for a main window that is gone. Only
    /// an open that arrives before launch finishes waits for main.
    #[test]
    fn a_finder_open_waits_for_main_only_during_launch() {
        assert_eq!(finder_open_route(false), FinderOpen::WaitForMain);
        assert_eq!(finder_open_route(true), FinderOpen::Deliver);
    }

    /// #231: a deck New Project just wrote opens in a new window as an untouched
    /// new deck, so the next New or Open may replace it (MW-3). Only that window,
    /// only once.
    #[test]
    fn a_fresh_deck_is_reported_once_to_the_window_that_opens_it() {
        let mut fresh = std::collections::HashSet::from(["/d/new.eigendeck".to_string()]);
        let got = launch_file_for(Some("/d/new.eigendeck".into()), &mut fresh).unwrap();
        assert_eq!((got.path.as_str(), got.fresh), ("/d/new.eigendeck", true));
        assert!(fresh.is_empty());
        let again = launch_file_for(Some("/d/new.eigendeck".into()), &mut fresh).unwrap();
        assert!(!again.fresh, "reported once");
        assert!(launch_file_for(None, &mut fresh).is_none());
    }

    /// The "not reopened" notice belongs to main, not to whichever restored
    /// window happens to load first (#36, macOS restore).
    #[test]
    fn only_main_receives_the_restore_notes() {
        let mut notes = vec!["talk.eigendeck".to_string()];
        assert!(restore_notes_for("deck-r1", &mut notes).is_empty());
        assert_eq!(notes.len(), 1, "a deck window leaves them for main");
        assert_eq!(restore_notes_for("main", &mut notes), ["talk.eigendeck"]);
        assert!(notes.is_empty());
    }

    /// A deck window destroyed before it booted must not leave its file pending:
    /// otherwise every later open of that file "focuses" a window that is gone.
    #[test]
    fn a_destroyed_window_leaves_no_pending_file() {
        set_pending("deck-gone1", "/d/gone.eigendeck".into());
        FRESH.lock().unwrap().insert("/d/gone.eigendeck".into());
        forget_window("deck-gone1");
        assert_eq!(take_pending("deck-gone1"), None);
        assert!(!FRESH.lock().unwrap().contains("/d/gone.eigendeck"));
    }

    #[test]
    fn one_deck_presents_at_a_time() {
        let mut slot = None;
        let open = |_: &str| true;
        assert!(try_claim(&mut slot, "main", "Spectral Methods", open).is_ok());
        assert!(
            try_claim(&mut slot, "main", "Spectral Methods", open).is_ok(),
            "claiming again is fine"
        );
        // The refusal names the deck that is presenting (David's wording, E12).
        let err = try_claim(&mut slot, "deck-b", "Graphs", open).unwrap_err();
        assert_eq!(
            err,
            "“Spectral Methods” is presenting right now. You need to stop that presentation before starting this one."
        );
        assert_eq!(slot.as_ref().map(|s| s.0.as_str()), Some("main"));
        // A presenting deck whose window has gone no longer holds the slot.
        assert!(try_claim(&mut slot, "deck-b", "Graphs", |l| l != "main").is_ok());
        assert_eq!(slot.as_ref().map(|s| s.0.as_str()), Some("deck-b"));
        // A deck with no title is named generically.
        let mut untitled = Some(("main".to_string(), String::new()));
        let err = try_claim(&mut untitled, "deck-b", "Graphs", open).unwrap_err();
        assert!(err.starts_with("Another presentation is presenting right now."), "{err}");
    }

    #[test]
    fn a_title_names_the_folder_only_when_another_open_deck_shares_the_file_name() {
        let others = [
            std::path::PathBuf::from("/talks/2025/kdd.eigendeck"),
            std::path::PathBuf::from("/talks/other.eigendeck"),
        ];
        assert_eq!(
            display_name(Path::new("/talks/2026/kdd.eigendeck"), &others),
            "kdd — 2026"
        );
        assert_eq!(
            display_name(Path::new("/talks/2026/siam.eigendeck"), &others),
            "siam"
        );
        assert_eq!(
            display_name(Path::new("/talks/2026/kdd.eigendeck"), &[]),
            "kdd"
        );
    }

    #[test]
    fn quit_asks_main_first_then_the_others_by_label() {
        let order = quit_order(vec![
            "deck-b".into(),
            "settings".into(),
            "main".into(),
            "security-main".into(),
            "deck-a".into(),
        ]);
        assert_eq!(order, ["main", "deck-a", "deck-b"]);
    }

    #[test]
    fn pending_files_are_per_window() {
        set_pending("deck-p1", "/a.eigendeck".into());
        set_pending("main", "/b.eigendeck".into());
        assert_eq!(take_pending("deck-p1").as_deref(), Some("/a.eigendeck"));
        assert_eq!(take_pending("deck-p1"), None);
        assert_eq!(take_pending("main").as_deref(), Some("/b.eigendeck"));
    }

    /// A child window in front stands for its deck: with deck A's Security window
    /// in front, Cmd+S and Undo act on A, not on the deck focused before it.
    /// Settings belongs to no deck and leaves the front deck as it was.
    #[test]
    fn a_child_window_in_front_stands_for_its_deck() {
        note_focused("deck-f1");
        note_focused("security-main");
        assert_eq!(*LAST_FOCUSED.lock().unwrap(), "main");
        note_focused("presenter-deck-f1");
        assert_eq!(*LAST_FOCUSED.lock().unwrap(), "deck-f1");
        note_focused("settings");
        assert_eq!(*LAST_FOCUSED.lock().unwrap(), "deck-f1");
        note_focused("main");
    }
}
