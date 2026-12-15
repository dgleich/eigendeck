//! Reopening decks after a relaunch (#36, plan Task 3.5). On macOS Eigendeck behaves
//! like a Mac app: when the system setting "Close windows when quitting an
//! application" is off (NSQuitAlwaysKeepsWindows is true), relaunching reopens every
//! deck that was open when it quit, in its window frame. A deck whose file has gone
//! is skipped and named. Windows and Linux launch as before; only the pure planning
//! below runs there, in tests.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// File in the app's config folder listing the decks open at the last quit.
pub const LIST_FILE: &str = "open-decks.json";

/// A deck that was open at quit: its file and window frame (x, y, width, height in
/// logical pixels).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedDeck {
    pub path: String,
    pub frame: Option<[f64; 4]>,
}

pub fn save_list(dir: &Path, decks: &[SavedDeck]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(decks).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(LIST_FILE), json).map_err(|e| e.to_string())
}

/// The saved list, or empty when there is none or it cannot be read.
pub fn load_list(dir: &Path) -> Vec<SavedDeck> {
    std::fs::read_to_string(dir.join(LIST_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// What to reopen: `main` takes the first saved deck unless the app was launched
/// with a file (which main opens instead); every other saved deck gets a window.
#[derive(Debug, Default)]
pub struct RestorePlan {
    pub main: Option<SavedDeck>,
    pub others: Vec<SavedDeck>,
    /// File names of saved decks that no longer exist.
    pub missing: Vec<String>,
}

pub fn plan_restore(
    saved: Vec<SavedDeck>,
    keep_windows: bool,
    launch_file: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> RestorePlan {
    let mut plan = RestorePlan::default();
    if !keep_windows {
        return plan;
    }
    for deck in saved {
        if Some(deck.path.as_str()) == launch_file {
            continue; // main opens it as the launch file
        }
        if !exists(&deck.path) {
            let name = Path::new(&deck.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            plan.missing.push(name.unwrap_or(deck.path));
            continue;
        }
        if plan.main.is_none() && launch_file.is_none() {
            plan.main = Some(deck);
        } else {
            plan.others.push(deck);
        }
    }
    plan
}

/// macOS: does the user want windows reopened (NSQuitAlwaysKeepsWindows true, i.e.
/// "Close windows when quitting an application" turned off)? Read through the
/// `defaults` tool; unset or unreadable means the macOS default, which is not to.
#[cfg(target_os = "macos")]
pub fn mac_keeps_windows() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "NSQuitAlwaysKeepsWindows"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            matches!(
                String::from_utf8_lossy(&o.stdout).trim(),
                "1" | "true" | "YES"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(path: &str) -> SavedDeck {
        SavedDeck {
            path: path.into(),
            frame: Some([10.0, 20.0, 1280.0, 800.0]),
        }
    }
    fn all_exist(_: &str) -> bool {
        true
    }

    #[test]
    fn nothing_reopens_when_the_mac_setting_closes_windows() {
        let plan = plan_restore(
            vec![d("/a.eigendeck"), d("/b.eigendeck")],
            false,
            None,
            all_exist,
        );
        assert!(plan.main.is_none() && plan.others.is_empty() && plan.missing.is_empty());
    }

    #[test]
    fn main_takes_the_first_saved_deck_and_the_rest_get_windows() {
        let plan = plan_restore(
            vec![d("/a.eigendeck"), d("/b.eigendeck"), d("/c.eigendeck")],
            true,
            None,
            all_exist,
        );
        assert_eq!(plan.main.unwrap().path, "/a.eigendeck");
        assert_eq!(
            plan.others
                .iter()
                .map(|x| x.path.as_str())
                .collect::<Vec<_>>(),
            ["/b.eigendeck", "/c.eigendeck"]
        );
    }

    #[test]
    fn a_launch_file_takes_main_and_the_saved_decks_still_reopen() {
        let plan = plan_restore(
            vec![d("/a.eigendeck"), d("/b.eigendeck")],
            true,
            Some("/b.eigendeck"),
            all_exist,
        );
        assert!(
            plan.main.is_none(),
            "main opens the launch file, not a saved deck"
        );
        assert_eq!(
            plan.others
                .iter()
                .map(|x| x.path.as_str())
                .collect::<Vec<_>>(),
            ["/a.eigendeck"]
        );
    }

    #[test]
    fn missing_files_are_skipped_and_named() {
        let exists = |p: &str| p != "/gone/talk.eigendeck";
        let plan = plan_restore(
            vec![d("/gone/talk.eigendeck"), d("/b.eigendeck")],
            true,
            None,
            exists,
        );
        assert_eq!(plan.main.unwrap().path, "/b.eigendeck");
        assert!(plan.others.is_empty());
        assert_eq!(plan.missing, ["talk.eigendeck"]);
    }

    #[test]
    fn the_list_round_trips_and_a_missing_or_bad_file_reads_as_empty() {
        let dir = std::env::temp_dir().join(format!("eigendeck-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_list(&dir).is_empty(), "no file yet");
        save_list(&dir, &[d("/a.eigendeck"), d("/b.eigendeck")]).unwrap();
        assert_eq!(load_list(&dir), vec![d("/a.eigendeck"), d("/b.eigendeck")]);
        std::fs::write(dir.join(LIST_FILE), "not json").unwrap();
        assert!(load_list(&dir).is_empty(), "a corrupt list reopens nothing");
    }
}
