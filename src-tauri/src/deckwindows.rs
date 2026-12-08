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

pub fn set_pending(label: &str, path: String) {
    PENDING_OPEN.lock().unwrap().insert(label.to_string(), path);
}

pub fn take_pending(label: &str) -> Option<String> {
    PENDING_OPEN.lock().unwrap().remove(label)
}

pub fn note_focused(label: &str) {
    if decks::is_deck_label(label) {
        *LAST_FOCUSED.lock().unwrap() = label.to_string();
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
    if let Err(e) = create_deck_window(app, &label, from) {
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
fn create_deck_window(app: &AppHandle, label: &str, near: Option<&str>) -> Result<(), String> {
    let mut builder =
        tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App("index.html".into()))
            .title("Eigendeck")
            .inner_size(1280.0, 800.0)
            .min_inner_size(800.0, 500.0)
            .theme(Some(tauri::Theme::Light))
            .visible(false);
    if let Some(w) = near.and_then(|l| app.get_webview_window(l)) {
        if let (Ok(size), Ok(pos), Ok(scale)) =
            (w.inner_size(), w.outer_position(), w.scale_factor())
        {
            let size = size.to_logical::<f64>(scale);
            let pos = pos.to_logical::<f64>(scale);
            builder = builder
                .inner_size(size.width, size.height)
                .position(pos.x + 30.0, pos.y + 30.0);
        }
    }
    builder.build().map(|_| ()).map_err(|e| e.to_string())
}

/// A deck file handed to the running app from outside (Finder, the command line,
/// a second launch): the deck window most recently in front decides where it
/// opens (it may take it itself); with no deck window at all, open a new one.
pub fn deliver_external_open(app: &AppHandle, path: String) {
    let last = LAST_FOCUSED.lock().unwrap().clone();
    let target = if app.get_webview_window(&last).is_some() {
        Some(last)
    } else {
        app.webview_windows()
            .into_keys()
            .find(|l| decks::is_deck_label(l))
    };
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

/// Open a deck: focus it if already open, open it in the asking window if that
/// window may take it, or create a new deck window for it. Async because creating
/// a window from a synchronous command deadlocks on Windows.
#[tauri::command]
pub async fn open_deck(
    app: AppHandle,
    window: tauri::WebviewWindow,
    path: String,
    can_replace: bool,
) -> Result<OpenOutcome, String> {
    crate::fscmds::require_deck_window(&window)?;
    route_open(&app, Some(window.label()), &path, can_replace)
}

/// The deck file this window should open on boot, if any (cleared on read).
#[tauri::command]
pub fn take_launch_file(window: tauri::WebviewWindow) -> Option<String> {
    take_pending(window.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_files_are_per_window() {
        set_pending("deck-p1", "/a.eigendeck".into());
        set_pending("main", "/b.eigendeck".into());
        assert_eq!(take_pending("deck-p1").as_deref(), Some("/a.eigendeck"));
        assert_eq!(take_pending("deck-p1"), None);
        assert_eq!(take_pending("main").as_deref(), Some("/b.eigendeck"));
    }

    #[test]
    fn only_deck_windows_count_as_focused() {
        note_focused("deck-f1");
        note_focused("settings");
        note_focused("security-deck-f1");
        assert_eq!(*LAST_FOCUSED.lock().unwrap(), "deck-f1");
        note_focused("main");
    }
}
