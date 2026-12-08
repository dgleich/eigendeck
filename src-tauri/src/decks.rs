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

#[cfg(test)]
mod tests {
    use super::*;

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
