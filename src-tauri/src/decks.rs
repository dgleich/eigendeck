//! Which deck a window belongs to (#36, multiwindow).
//!
//! Deck windows are `main` (the first) and `deck-<id>`. A child window carries its
//! owner in its label (`presenter-<owner>`, `security-<owner>`), so ownership needs no
//! registry that could fall out of step. The Settings window has no deck.

/// The deck a storage call works on: the label of the deck window that owns it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeckKey(pub String);

impl DeckKey {
    /// The CLI's single deck (it never has windows).
    pub fn cli() -> DeckKey {
        DeckKey("cli".into())
    }
}

/// Is this the label of a deck window (`main` or `deck-<id>`)?
pub fn is_deck_label(label: &str) -> bool {
    label == "main" || label.strip_prefix("deck-").is_some_and(|id| !id.is_empty())
}

/// Label prefixes of the windows that belong to a deck window.
const CHILD_PREFIXES: [&str; 2] = ["presenter-", "security-"];

/// The label for a child window of `kind` ("presenter", "security") owned by `owner`.
pub fn child_label(kind: &str, owner: &str) -> String {
    format!("{kind}-{owner}")
}

/// The labels of every child window a deck window can have.
pub fn child_labels(owner: &str) -> [String; 2] {
    CHILD_PREFIXES.map(|p| format!("{p}{owner}"))
}

/// The deck a window label belongs to: itself for a deck window, its owner for a child.
pub fn deck_of_label(label: &str) -> Result<DeckKey, String> {
    if is_deck_label(label) {
        return Ok(DeckKey(label.to_string()));
    }
    for prefix in CHILD_PREFIXES {
        if let Some(owner) = label.strip_prefix(prefix) {
            if is_deck_label(owner) {
                return Ok(DeckKey(owner.to_string()));
            }
        }
    }
    Err(format!("window \"{label}\" has no deck"))
}

/// The deck the calling window belongs to.
pub fn deck_of(window: &tauri::WebviewWindow) -> Result<DeckKey, String> {
    deck_of_label(window.label())
}

// ---------------------------------------------------------------------------
// Open decks, by file (#36). A deck is identified by the file itself, not the
// path string, so a symlink, a hard link or a different letter case on a
// case-insensitive disk can never open one deck in two windows. While a deck is
// open its file carries an advisory lock (Unix), so a second copy of Eigendeck
// cannot write to it. Windows locks block every other handle, SQLite's own
// included, so there the lock is skipped and only this registry applies.

use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// The identity of a file: device and inode on Unix, the lowercased full path on
/// Windows (whose disks ignore letter case).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileId(String);

pub fn file_id(path: &Path) -> Result<FileId, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
        Ok(FileId(format!("{}:{}", m.dev(), m.ino())))
    }
    #[cfg(not(unix))]
    {
        let c = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
        Ok(FileId(c.to_string_lossy().to_lowercase()))
    }
}

/// Why a deck file could not be registered as open.
#[derive(Debug)]
pub enum OpenError {
    /// Already open in another window of this app (that deck window).
    AlreadyOpen(DeckKey),
    /// Locked by another copy of Eigendeck.
    LockedElsewhere,
    Io(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::AlreadyOpen(d) => write!(f, "already open in window \"{}\"", d.0),
            OpenError::LockedElsewhere => write!(f, "open in another copy of Eigendeck"),
            OpenError::Io(e) => write!(f, "{e}"),
        }
    }
}

struct OpenDeck {
    file: FileId,
    /// The path the deck was opened or last saved under (for reopening at launch).
    path: std::path::PathBuf,
    /// The lock file for this path, held open so the lock lasts while the deck is open.
    lock: Option<(std::path::PathBuf, std::fs::File)>,
}

/// Folder for the lock files that keep a second copy of Eigendeck off an open deck.
/// The app sets it to a folder of its own at startup; tests and the CLI use a
/// folder under the system temp folder.
static LOCK_DIR: Lazy<Mutex<Option<std::path::PathBuf>>> = Lazy::new(|| Mutex::new(None));

pub fn set_lock_dir(dir: std::path::PathBuf) {
    *LOCK_DIR.lock().unwrap() = Some(dir);
}

/// The lock file for a deck path. The lock never goes on the deck file itself:
/// SQLite locks that file with fcntl, and on macOS fcntl and flock locks conflict,
/// so a flock there would stop SQLite from opening the deck. The name is a hash
/// of the real path (case folded where file names usually ignore case), so a
/// symlink and an atomic save, which replaces the file, keep the same lock.
pub fn lock_path_for(path: &Path) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut key = real.to_string_lossy().into_owned();
    if cfg!(any(target_os = "macos", windows)) {
        key = key.to_lowercase();
    }
    let hash = Sha256::digest(key.as_bytes());
    let name: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
    let dir = LOCK_DIR
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("eigendeck-open-locks"));
    dir.join(format!("{name}.lock"))
}

static OPEN: Lazy<Mutex<HashMap<DeckKey, OpenDeck>>> = Lazy::new(|| Mutex::new(HashMap::new()));

/// The deck window that has this file open, if any.
pub fn open_deck_for(path: &Path) -> Option<DeckKey> {
    let id = file_id(path).ok()?;
    let open = OPEN.lock().unwrap();
    open.iter()
        .find(|(_, d)| d.file == id)
        .map(|(k, _)| k.clone())
}

/// Record that `deck` now has `path` open, and lock the file. Refuses a file that
/// another deck window has open or another copy of Eigendeck has locked. A deck
/// registering a new file (Save As) releases its old one.
pub fn register_open(deck: &DeckKey, path: &Path) -> Result<(), OpenError> {
    let id = file_id(path).map_err(OpenError::Io)?;
    let mut open = OPEN.lock().unwrap();
    if let Some((other, _)) = open.iter().find(|(k, d)| d.file == id && *k != deck) {
        return Err(OpenError::AlreadyOpen(other.clone()));
    }
    if open.get(deck).is_some_and(|d| d.file == id) {
        return Ok(()); // already ours (reopen)
    }
    // Saving in place replaces the file but keeps the path, so the deck keeps its
    // lock; only a different path (Save As, another deck) takes a new one.
    let lock_path = lock_path_for(path);
    let kept = open
        .get_mut(deck)
        .and_then(|d| d.lock.take_if(|(p, _)| *p == lock_path));
    let lock = match kept {
        Some(l) => Some(l),
        None => lock_file(&lock_path)?.map(|f| (lock_path, f)),
    };
    open.insert(
        deck.clone(),
        OpenDeck {
            file: id,
            path: path.to_path_buf(),
            lock,
        },
    );
    Ok(())
}

/// Take the lock on a deck's lock file. A folder or file we cannot create only
/// loses the guard against a second copy of the app, so it opens the deck unlocked
/// rather than refusing it. Windows has no lock here: the in-app registry covers
/// one copy of the app, as before.
#[cfg(unix)]
fn lock_file(lock_path: &Path) -> Result<Option<std::fs::File>, OpenError> {
    let opened = lock_path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(lock_path)
        });
    let f = match opened {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[decks] no lock file at {}: {e}", lock_path.display());
            return Ok(None);
        }
    };
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Err(OpenError::LockedElsewhere),
        Err(std::fs::TryLockError::Error(e)) => Err(OpenError::Io(e.to_string())),
    }
}

#[cfg(not(unix))]
fn lock_file(_lock_path: &Path) -> Result<Option<std::fs::File>, OpenError> {
    Ok(None)
}

/// The file `deck` has open, if any.
pub fn open_deck_path(deck: &DeckKey) -> Option<std::path::PathBuf> {
    OPEN.lock().unwrap().get(deck).map(|d| d.path.clone())
}

/// Every open deck and its file.
pub fn open_deck_paths() -> Vec<(DeckKey, std::path::PathBuf)> {
    OPEN.lock()
        .unwrap()
        .iter()
        .map(|(k, d)| (k.clone(), d.path.clone()))
        .collect()
}

/// Forget that `deck` has a file open and release its lock.
pub fn unregister_open(deck: &DeckKey) {
    OPEN.lock().unwrap().remove(deck);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_deck_file(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("eigendeck-decks-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("talk.eigendeck");
        std::fs::write(&p, b"deck").unwrap();
        p
    }

    #[cfg(unix)]
    #[test]
    fn the_same_file_through_a_symlink_or_hard_link_is_one_file() {
        let p = temp_deck_file("links");
        let dir = p.parent().unwrap();
        std::os::unix::fs::symlink(&p, dir.join("alias.eigendeck")).unwrap();
        std::fs::hard_link(&p, dir.join("hard.eigendeck")).unwrap();
        std::fs::write(dir.join("other.eigendeck"), b"deck").unwrap();
        let id = file_id(&p).unwrap();
        assert_eq!(file_id(&dir.join("alias.eigendeck")).unwrap(), id);
        assert_eq!(file_id(&dir.join("hard.eigendeck")).unwrap(), id);
        assert_ne!(file_id(&dir.join("other.eigendeck")).unwrap(), id);
    }

    #[test]
    fn a_deck_file_opens_in_one_window_only() {
        let p = temp_deck_file("once");
        let a = DeckKey("deck-oa".into());
        let b = DeckKey("deck-ob".into());
        register_open(&a, &p).unwrap();
        assert_eq!(open_deck_for(&p), Some(a.clone()));
        match register_open(&b, &p) {
            Err(OpenError::AlreadyOpen(d)) => assert_eq!(d, a),
            other => panic!("expected AlreadyOpen, got {other:?}"),
        }
        // Registering again from the same window is fine (reopen, save in place).
        register_open(&a, &p).unwrap();
        unregister_open(&a);
        assert_eq!(open_deck_for(&p), None);
        register_open(&b, &p).unwrap();
        unregister_open(&b);
    }

    #[test]
    fn a_deck_locked_by_another_copy_of_eigendeck_is_refused() {
        let p = temp_deck_file("locked");
        let lock = lock_path_for(&p);
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
        let other_app = std::fs::File::create(&lock).unwrap();
        other_app.try_lock().unwrap();
        let a = DeckKey("deck-la".into());
        assert!(matches!(
            register_open(&a, &p),
            Err(OpenError::LockedElsewhere)
        ));
        drop(other_app);
        register_open(&a, &p).unwrap();
        // While registered, the lock file is held against another copy of the app.
        let late = std::fs::File::open(&lock).unwrap();
        assert!(late.try_lock().is_err());
        unregister_open(&a);
        assert!(late.try_lock().is_ok());
    }

    /// SQLite locks the deck file with fcntl, and on macOS fcntl and flock locks
    /// conflict, so a flock on the deck file stops SQLite from opening it. The
    /// cross-app lock must sit on a separate file, never on the database.
    #[cfg(unix)]
    #[test]
    fn the_deck_file_itself_is_never_locked() {
        let p = temp_deck_file("not-the-db");
        let a = DeckKey("deck-nl".into());
        register_open(&a, &p).unwrap();
        let db = std::fs::File::open(&p).unwrap();
        assert!(db.try_lock().is_ok(), "the deck file must stay free for SQLite's locks");
        db.unlock().unwrap();
        unregister_open(&a);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_and_its_target_share_one_lock_file() {
        let p = temp_deck_file("lock-link");
        let alias = p.parent().unwrap().join("alias.eigendeck");
        std::os::unix::fs::symlink(&p, &alias).unwrap();
        assert_eq!(lock_path_for(&alias), lock_path_for(&p));
        let other = temp_deck_file("lock-other");
        assert_ne!(lock_path_for(&other), lock_path_for(&p));
    }

    #[test]
    fn saving_under_a_new_name_releases_the_old_file() {
        let old = temp_deck_file("save-as-old");
        let new = temp_deck_file("save-as-new");
        let a = DeckKey("deck-sa".into());
        register_open(&a, &old).unwrap();
        register_open(&a, &new).unwrap();
        assert_eq!(open_deck_for(&old), None);
        assert_eq!(open_deck_for(&new), Some(a.clone()));
        unregister_open(&a);
    }

    #[test]
    fn deck_windows_are_their_own_deck() {
        assert_eq!(deck_of_label("main").unwrap().0, "main");
        assert_eq!(deck_of_label("deck-3f2a").unwrap().0, "deck-3f2a");
    }

    #[test]
    fn child_windows_resolve_to_their_owner() {
        assert_eq!(deck_of_label("presenter-main").unwrap().0, "main");
        assert_eq!(deck_of_label("security-deck-3f2a").unwrap().0, "deck-3f2a");
        assert_eq!(child_label("presenter", "deck-3f2a"), "presenter-deck-3f2a");
    }

    #[test]
    fn other_windows_have_no_deck() {
        assert!(deck_of_label("settings").is_err());
        assert!(deck_of_label("presenter-settings").is_err());
        assert!(deck_of_label("deck").is_err());
        assert!(deck_of_label("deck-").is_err());
    }

    #[test]
    fn bare_child_labels_have_no_deck() {
        // Every child window carries its owner in its label (plan Task 2.2).
        assert!(deck_of_label("presenter").is_err());
        assert!(deck_of_label("security").is_err());
    }

    #[test]
    fn a_deck_windows_children() {
        assert_eq!(
            child_labels("deck-a1"),
            ["presenter-deck-a1", "security-deck-a1"]
        );
    }

    #[test]
    fn deck_labels() {
        assert!(is_deck_label("main") && is_deck_label("deck-a1"));
        assert!(!is_deck_label("presenter-main") && !is_deck_label("settings"));
    }
}
