# Multiwindow Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let several decks be open at once, one window per deck, with slides and elements (and every asset they use) copyable between decks.

**Architecture:** One Tauri process. Each deck window is its own webview, so it already has its own frontend state; Rust replaces the single global SQLite connection with one connection per deck, resolved from the window that calls each command. Child windows (presenter, Security) carry their owner deck in their label. Opening, closing, quitting, menus and presenting are routed per deck. Cross-deck copy carries a reference with the deck's identity, a self-contained bundle, and (on macOS) a picture.

**Tech Stack:** Tauri 2.12 (Rust, tao 0.37, wry 0.57), rusqlite, React + TypeScript + Zustand/zundo, Vitest, the e2e rig (tauri-driver + WebKitWebDriver + xvfb).

**Spec:** `docs/superpowers/specs/2026-12-07-multiwindow-design.md`. Test catalog: `docs/macos-test-cases.md` (MW-1 to MW-55).

## Global Constraints

- Branch `feat/multiwindow`. No git worktrees. Commit after each task, each commit independently green.
- Gates for every commit: `npx tsc --noEmit`, `npx vitest run`, and in `src-tauri` with `PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR=$HOME/el-target`: `cargo check`, `cargo clippy -- -D warnings`, `cargo test --lib -- --test-threads=1`. Stages end with the full e2e suite: `VITE_EIGENDECK_SEAM=1 npm run build` then `E2E_APP=... E2E_CLI=... bash e2e/run-all.sh`.
- Never suppress warnings; fix the cause.
- With exactly one window open, behaviour must be identical to today until a stage deliberately changes it. The first window keeps the label `main`.
- macOS behaves like a Mac app; Windows and Linux follow their conventions (spec, "Principle").
- Paste reproduces what was copied (spec, "Paste is what was copied"). Deck properties (author and venue footer, numbering, theme, fonts, type scale, typeset math) stay with the target deck.
- Clipboard content is untrusted: normalize and sanitize everything; only open a path from the clipboard read-only and only when its deck token matches.
- Docs go in `docs/`; commit messages are prose with a conventional header, no backticks in `-m`, ending with the Co-Authored-By and Claude-Session trailers.

## Review Focus

1. Two windows racing: two decks autosaving at once, and a command arriving from a window whose deck just closed. Expect each to touch only its own connection, and a clean "deck closed" error, never a write to the wrong deck.
2. A child window outliving its owner (Security window left open, owner closed). Expect it to close with its owner, or its commands to fail cleanly.
3. The same file reached by two paths (symlink, letter case). Expect one window, never two connections to one file.
4. A paste whose source deck changed after the copy. Expect the copied content and copied asset bytes, never the source's current ones.
5. Quit with one deck unable to save. Expect the quit to stop and every other deck to stay saved.

Each of these gets a test in the task that owns the code (Tasks 1.3, 2.2, 3.1, 5.4, 3.4).

## Rulings made while planning (for David)

- **Where the self-contained copy lives.** On Linux and Windows the clipboard crate (arboard) can only hold text, HTML and an image, not a private binary flavor, and writing an image replaces the HTML. So the self-contained bundle is written to Eigendeck's cache folder at copy time (survives quit, crash and source deletion) and the clipboard's private JSON names it; on macOS the bundle also goes on the pasteboard as a private flavor, so Universal Clipboard (MW-9) works. Cost if wrong: Universal Clipboard needs the pasteboard flavor, which macOS gets; Linux and Windows only lose pasting on another machine.
- **The picture layer is macOS only at first.** macOS writes every flavor at once (`mac_write_multi`); elsewhere an image write would replace the private flavor. Cost if wrong: pasting a slide into another app on Linux or Windows gives its text, not a picture.
- **Child window labels carry their owner**: `presenter-<owner>`, `security-<owner>` (for example `presenter-main`, `security-deck-3f2a`). Rust derives the owner from the label, so there is no registry to get out of step. Cost if wrong: a label rename later touches the capability file and these helpers only.

---

## Stage 1: storage per deck (no visible change)

### Task 1.1: DeckKey and the connection map

**Files:**
- Create: `src-tauri/src/decks.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod decks;`)
- Test: `src-tauri/src/decks.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: `pub struct DeckKey(pub String)`; `DeckKey::cli()`; `pub fn deck_of_label(label: &str) -> Result<DeckKey, String>`; `pub fn deck_of(window: &tauri::WebviewWindow) -> Result<DeckKey, String>`; `pub fn is_deck_label(label: &str) -> bool`; `pub fn child_label(kind: &str, owner: &str) -> String`.

- [ ] **Step 1: Write the failing tests**

```rust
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
    }
    #[test]
    fn deck_labels() {
        assert!(is_deck_label("main") && is_deck_label("deck-a1"));
        assert!(!is_deck_label("presenter-main") && !is_deck_label("settings"));
    }
}
```

- [ ] **Step 2: Run** `cargo test --lib decks -- --test-threads=1`. Expected: fails to compile (module missing).

- [ ] **Step 3: Implement**

```rust
//! Which deck a window belongs to (#36). Deck windows are `main` and `deck-<id>`;
//! child windows carry their owner in the label (`presenter-<owner>`,
//! `security-<owner>`), so ownership needs no registry. Settings has no deck.

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeckKey(pub String);

impl DeckKey {
    /// The CLI's single deck.
    pub fn cli() -> DeckKey { DeckKey("cli".into()) }
}

pub fn is_deck_label(label: &str) -> bool {
    label == "main" || label.strip_prefix("deck-").is_some_and(|id| !id.is_empty())
}

const CHILD_KINDS: [&str; 2] = ["presenter-", "security-"];

pub fn child_label(kind: &str, owner: &str) -> String { format!("{kind}-{owner}") }

pub fn deck_of_label(label: &str) -> Result<DeckKey, String> {
    if is_deck_label(label) { return Ok(DeckKey(label.to_string())); }
    for p in CHILD_KINDS {
        if let Some(owner) = label.strip_prefix(p) {
            if is_deck_label(owner) { return Ok(DeckKey(owner.to_string())); }
        }
    }
    Err(format!("window \"{label}\" has no deck"))
}

pub fn deck_of(window: &tauri::WebviewWindow) -> Result<DeckKey, String> {
    deck_of_label(window.label())
}
```

- [ ] **Step 4: Run** the tests. Expected: 4 passed.
- [ ] **Step 5: Commit** `feat(decks): resolve the deck a window belongs to (#36)`.

### Task 1.2: One connection per deck in storage.rs

**Files:**
- Modify: `src-tauri/src/storage.rs` (the `DB` static, `open_db`, `open_memory_db`, `save_to_file`, `close_db`, `with_db`, every command, the test setup)
- Modify: `src-tauri/src/cli.rs`, `src-tauri/src/clip.rs`, `src-tauri/src/pdf.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `DeckKey`, `deck_of` (Task 1.1).
- Produces: `static DBS: Lazy<Mutex<HashMap<DeckKey, Connection>>>`; `pub fn with_deck<F,T>(deck: &DeckKey, f: F) -> Result<T,String>`; `pub fn open_db(deck: &DeckKey, path: &str)`; `open_memory_db(deck)`; `save_to_file(deck, path)`; `close_db(deck)`; `close_all_dbs()`; for every command `db_x(window, args)` an inner `pub fn x(deck: &DeckKey, args)`; `db_get_asset_bytes_by_id(deck, id)`, `store_asset_deduped(deck, ...)`.

The transformation is mechanical; the compiler enforces it once `DB` and `with_db` are deleted. Every Tauri command becomes a thin wrapper:

```rust
#[tauri::command]
pub fn db_load_presentation(window: tauri::WebviewWindow) -> Result<String, String> {
    load_presentation(&decks::deck_of(&window)?)
}
pub fn load_presentation(deck: &DeckKey) -> Result<String, String> {
    with_deck(deck, |conn| { /* the old body, unchanged */ })
}
```

```rust
static DBS: Lazy<Mutex<HashMap<DeckKey, Connection>>> = Lazy::new(|| Mutex::new(HashMap::new()));

fn with_deck<F, T>(deck: &DeckKey, f: F) -> Result<T, String>
where F: FnOnce(&Connection) -> SqlResult<T> {
    let dbs = DBS.lock().unwrap();
    let conn = dbs.get(deck).ok_or_else(|| format!("No deck open in window \"{}\"", deck.0))?;
    f(conn).map_err(|e| e.to_string())
}
```

The frontend's `invoke` calls do not change (Tauri injects `window`). Commands that already take `window` keep it. The two async commands resolve the key before their first `.await`.

- [ ] **Step 1: Write the failing tests** (add to the storage test module; `setup_global_db` becomes `setup_deck(&DeckKey)`):

```rust
#[test]
fn two_decks_are_independent() {
    let a = DeckKey("deck-a".into()); let b = DeckKey("deck-b".into());
    setup_deck(&a); setup_deck(&b);
    import_json(&a, r#"{"title":"A","slides":[{"id":"s1","elements":[]}],"config":{}}"#).unwrap();
    import_json(&b, r#"{"title":"B","slides":[],"config":{}}"#).unwrap();
    assert!(load_presentation(&a).unwrap().contains("\"A\""));
    assert!(load_presentation(&b).unwrap().contains("\"B\""));
    close_db(&a).unwrap();
    assert!(load_presentation(&a).is_err());              // closed deck: clean error
    assert!(load_presentation(&b).unwrap().contains("\"B\"")); // the other is untouched
    close_db(&b).unwrap();
}
```

- [ ] **Step 2: Run** it. Expected: does not compile (`import_json`, `load_presentation`, `setup_deck` missing).
- [ ] **Step 3: Implement** the static, `with_deck`, the open/close/save functions keyed by deck, and convert every command and internal helper (114 sites in storage.rs; 4 in cli.rs use `DeckKey::cli()`; clip.rs and pdf.rs take `window` and pass `deck_of(&window)?`; `force_quit` calls `close_all_dbs()`; the `Destroyed` handler closes `deck_of(window)`).
- [ ] **Step 4: Run** `cargo test --lib -- --test-threads=1` (all existing storage tests, now on a test deck key, plus the new one), clippy, `npx vitest run`.
- [ ] **Step 5: Run the full e2e suite.** Expected: 157/157 (one window, behaviour unchanged).
- [ ] **Step 6: Commit** `refactor(storage): one SQLite connection per deck window (#36)`.

### Task 1.3: Racing windows (Review Focus 1)

**Files:** Test: `src-tauri/src/storage.rs`

- [ ] **Step 1: Write the failing test**: two threads each write 200 elements to their own deck while a third closes and reopens a third deck; assert each deck holds exactly its own 200 elements and a command against a closed deck returns `Err("No deck open ...")`.
- [ ] **Step 2: Run**; it passes only if `with_deck` holds the map lock for the whole closure. If it fails, fix `with_deck` (do not loosen the test).
- [ ] **Step 3: Commit** `test(storage): concurrent writes to two decks stay separate (#36)`.

---

## Stage 2: windows and permissions

### Task 2.1: Capability patterns and the deck-window check

**Files:**
- Modify: `src-tauri/capabilities/default.json` (windows: `["main", "deck-*", "presenter-*", "security-*", "settings"]`)
- Modify: `src-tauri/src/fscmds.rs` (`require_main` → `require_deck_window`, using `decks::is_deck_label`), `src-tauri/src/lib.rs:245` (`require_windows(&window, &["main","presenter","security"])` → deck window or a child of one, via `deck_of`)
- Test: `src-tauri/src/fscmds.rs`

- [ ] **Step 1: Failing tests**: `require_deck_window` accepts `main` and `deck-x`, rejects `settings`, `security-main`, `presenter-main`, and a label like `deckx`.
- [ ] **Step 2: Run**; fails (function missing).
- [ ] **Step 3: Implement**; update the capability file and its description text.
- [ ] **Step 4: Gates; commit** `feat(security): file commands accept any deck window, still no child windows (#36)`.

### Task 2.2: Child windows carry their owner

**Files:**
- Modify: `src/lib/multiMonitor.ts`, `src/lib/securityWindow.ts` (labels via a new `src/lib/windowLabels.ts`: `ownLabel()`, `childLabel(kind)`, `ownerLabel()`)
- Modify: `src/presenter.tsx`, `src/security.tsx` (`emitTo('main', …)` → `emitTo(ownerLabel(), …)`)
- Modify: `src-tauri/src/lib.rs` (`on_window_event`: a closing child emits to its owner; closing a deck window closes its children)
- Test: `src/lib/windowLabels.test.ts`; e2e `present-projector-probe.mjs` and `security-window-trust-probe.mjs` must stay green.

- [ ] **Step 1: Failing unit tests** for `childLabel('presenter')` from `main` → `presenter-main`, from `deck-a1` → `presenter-deck-a1`, and `ownerLabel()` inverting it (mirror the Rust rules of Task 1.1).
- [ ] **Step 2: Run**; fails. **Step 3: Implement**, and replace every `'presenter'` / `'security'` label literal and every `emitTo('main'`.
- [ ] **Step 4: Rust test for Review Focus 2**: closing the owner closes `security-<owner>` and `presenter-<owner>`; a command from an orphaned child label returns a clean error.
- [ ] **Step 5: Gates + the two e2e probes; commit** `feat(windows): presenter and Security windows belong to their deck window (#36)`.

---

## Stage 3: opening, closing and quitting

### Task 3.1: Deck identity and the open-decks registry (Review Focus 3)

**Files:**
- Modify: `src-tauri/src/decks.rs` (registry `OPEN: HashMap<FileId, DeckKey>`; `FileId` from `std::fs::canonicalize` plus `(dev, ino)` on Unix via `MetadataExt`; an advisory lock on the file while open, using the `fs4` crate's `try_lock_exclusive`)
- Modify: `src-tauri/Cargo.toml` (add `fs4`)
- Test: `src-tauri/src/decks.rs`

- [ ] **Step 1: Failing tests**: the same file through a symlink and through a different letter case (on a case-insensitive temp volume when available, otherwise skipped with a note) maps to one `FileId`; registering a second deck for an open file is refused; a lock held by another handle makes `open` fail with "open in another copy of Eigendeck".
- [ ] **Step 2–4:** run (fails), implement, run (passes).
- [ ] **Step 5: Commit** `feat(decks): identify open decks by file, not path, and lock them (#36)`.

### Task 3.2: One command to open a deck

**Files:**
- Modify: `src-tauri/src/lib.rs` (new `open_deck(path, replace_label: Option<String>)` command; single-instance plugin, `RunEvent::Opened` and the launch-file path route to it; `PENDING_OPEN_FILE` becomes per window label)
- Modify: `src/store/fileOps.ts` (`openProject`, `openRecentProject` call `open_deck`, passing the current window as `replace_label` only when it holds an untouched new deck), `src/App.tsx` (boot reads its own pending file)
- Create: `e2e/multiwindow-open-probe.mjs` (MW-1, MW-2, MW-3)

Behaviour (spec, "Opening a deck"): already open → focus that window; `replace_label` given → open in that window; otherwise create `deck-<uuid8>` (same size as the front window, offset by 30 px) whose frontend opens the pending path on boot. Window titles are the deck title, plus the folder name when two open decks share a file name (MW-4).

- [ ] **Step 1: Failing e2e probe**: open deck A, then B through the open-deck path; expect two window handles, each with its own `__eigendeck` store title; edit both, undo in one, check the other; open A again and expect no third handle and A focused; from a fresh untouched deck, open C and expect it to replace, not add.
- [ ] **Step 2: Run**; fails (second open replaces the first).
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the probe and the full e2e suite. **Commit** `feat(windows): open each deck in its own window (#36)`.

### Task 3.3: Save As onto an open deck

**Files:** `src-tauri/src/storage.rs` (`db_save_as_to_file` checks the registry), `src/store/fileOps.ts` (message). Test: Rust unit test plus a case in `multiwindow-open-probe.mjs` (MW-34).

- [ ] Failing test → implement → pass → commit `fix(save): refuse Save As onto a deck open in another window (#36)`.

### Task 3.4: Closing and quitting per deck (Review Focus 5)

**Files:**
- Modify: `src-tauri/src/lib.rs` (`CloseRequested` for any deck window emits `check-close` to that window; quit asks each deck window in turn via a `quit-request` event and a `deck_close_ready(ok: bool)` command, exiting only when all answer ok; `force_quit` closes all decks)
- Modify: `src/App.tsx` (the `check-close` handler answers through `deck_close_ready` instead of `force_quit` when part of a quit; a lone window close keeps today's flow)
- macOS: `RunEvent::ExitRequested` is prevented when the last window closes, and `RunEvent::Reopen` opens a new deck window; Windows and Linux exit.
- Create: `e2e/multiwindow-quit-probe.mjs` (MW-17 with seam stand-ins for the dialog, MW-49 with a read-only target)

- [ ] Failing probe → implement → pass → full e2e → commit `feat(windows): close and quit each deck window on its own (#36)`.

### Task 3.5: Reopening windows after a relaunch (macOS)

**Files:** `src-tauri/src/lib.rs` (on quit, write open deck paths and window frames to `app_config_dir/open-decks.json`; on launch, reopen them unless `NSQuitAlwaysKeepsWindows` is false, read through `NSUserDefaults` in a `#[cfg(target_os = "macos")]` block; skip a missing file with a message). Test: Rust unit test for the file round trip and missing-file skip; MW-40 waits for the macOS driver.

- [ ] Failing unit test → implement → pass → commit `feat(macos): reopen the decks that were open, like a Mac app (#36)`.

---

## Stage 4: menus, toolbar and presenting

### Task 4.1: Menus go to the front deck window

**Files:** `src-tauri/src/lib.rs` (`on_menu_event` resolves the focused deck window, tracked through `WindowEvent::Focused`, instead of `"main"`; the Window menu gets one item per open deck, rebuilt on open, close and title change, that focuses it), `src-tauri/src/mac_toolbar.rs` (install the toolbar on every deck window, route its actions to that window). Test: e2e probe that sends a menu event with two windows and checks only the focused deck changes (MW-13 on Linux); MW-14 and MW-18 wait for the macOS driver.

- [ ] Failing probe → implement → pass → commit `feat(menus): menu actions and the toolbar act on the front deck (#36)`.

### Task 4.2: One presentation at a time

**Files:** `src-tauri/src/decks.rs` (`PRESENTING: Option<DeckKey>`, set and cleared through commands), `src/App.tsx` (`startPresenting` asks first and shows a message if another deck presents), `src-tauri/src/lib.rs` (closing a presenting deck window ends its presentation and closes `presenter-<owner>`). Test: e2e `multiwindow-present-probe.mjs` (MW-12 single screen, MW-44, MW-45).

- [ ] Failing probe → implement → pass → full e2e → commit `feat(present): each deck presents on its own, one talk at a time (#36)`.

### Task 4.3: Security window per deck

**Files:** `src/lib/securityWindow.ts` (title includes the deck title; one per owner). Test: extend `security-window-trust-probe.mjs` with two decks (MW-15).

- [ ] Failing probe case → implement → pass → commit `feat(security): one Security window per deck (#36)`.

---

## Stage 5: copying across decks

### Task 5.1: Clipboard format v2

**Files:**
- Modify: `src/lib/clipboardModel.ts` (`encodeClipHtml`/`decodeClipHtml`: add `version: 2`, `source: { deckToken, path }`, `assets: [{ id, sha256, mime, size }]`, `bundle?: { id, path }`; decoding a newer version returns `{ kind: 'unsupported' }`)
- Test: `src/lib/clipboardModel.test.ts`

- [ ] Failing tests: round trip of every field; a v1 clip still decodes; a v3 clip decodes as unsupported; malformed and oversized input is rejected.
- [ ] Implement → pass → commit `feat(clip): versioned clipboard format with source identity and asset hashes (#36)`.

### Task 5.2: The self-contained bundle

**Files:**
- Modify: `src-tauri/src/clip.rs` (new `clip_make_bundle(window, asset_ids, content_json) -> Option<{id, path}>`: collects each asset's row and cached previews from the window's deck, writes `app_cache_dir/clips/<id>.edclip` (a small SQLite file with an `assets` and `asset_cache` table and the content JSON) when the total is under 25 MB, keeps the newest 20 bundles; on macOS also adds the bytes as the private pasteboard flavor `org.eigendeck.clip-bundle` through `mac_write_multi`)
- Modify: `src/App.tsx` `handleCopy` (calls it for slide and element copies, async after the synchronous clipboard write, as `copyAssetElement` does today)
- Test: Rust unit tests (bundle contents, the size limit, pruning); vitest for the copy handler wiring.

- [ ] Failing tests → implement → pass → commit `feat(clip): write a self-contained bundle at copy time (#36)`.

### Task 5.3: The picture layer (macOS)

**Files:** `src/App.tsx` / `src/lib/elementClipboard.ts` (render the copied slide with the existing thumbnail capture and add PNG plus plain text through `mac_write_multi`; skipped on Linux and Windows, see Rulings). Test: vitest for the flavor list; MW-11 waits for the macOS driver.

- [ ] Failing test → implement → pass → commit `feat(clip): add a picture and text of copied slides on macOS (#36)`.

### Task 5.4: Paste imports assets: what was copied (Review Focus 4)

**Files:**
- Modify: `src-tauri/src/clip.rs` (new `clip_import_assets(window, clip) -> { remap: {old: new}, missing: n }`: for each asset in the clip, skip if the target holds the same id and hash; else take it from the source deck when its token matches an open deck (`decks::OPEN`) or the file at `source.path` opened read-only has that token, and only when the hash matches; else from the bundle (cache file, then the macOS flavor); else count it missing; an id taken in the target with other bytes gets a new id; a watched (linked) asset arrives as an embedded copy, never with its external path, and the target's trust settings are not touched; a bundle is size-checked before it is opened and each asset's declared type is checked against its bytes)
- Modify: `src/lib/pasteClip.ts` (cross-deck slide and element paste calls it, applies `remap`, drops sync and cross-slide links that leave the copied set, keeps links among copied slides, then inserts; shows the "could not bring over N items" message)
- Test: Rust unit tests for every branch (same deck, open source, closed source, source edited after copy so the hash differs, source replaced by another deck at the same path, id collision, bundle only, nothing); e2e `multiwindow-copy-probe.mjs` (MW-5, MW-6, MW-7 within limit, MW-8, MW-25, MW-26, MW-30, MW-32).

- [ ] Failing tests → implement → pass → full e2e → commit `feat(clip): paste brings each asset across decks, exactly as copied (#36)`.

### Task 5.5: Missing preamble macros

**Files:** `src/lib/preambleMacros.ts` (new: parse `\newcommand`, `\renewcommand`, `\def`, `\DeclareMathOperator` names from a preamble; find which names pasted math uses; list those the target lacks or defines differently), `src/lib/pasteClip.ts` (the clip carries the source preamble; after a cross-deck paste, offer to add the missing definitions; keep the target's definition on conflict and say so). Test: `src/lib/preambleMacros.test.ts`; e2e case in `multiwindow-copy-probe.mjs` (MW-20).

- [ ] Failing tests → implement → pass → commit `feat(paste): offer the source deck's macros that pasted math needs (#36)`.

### Task 5.6: Pasting a slide while editing text

**Files:** `src/App.tsx` paste handler and `src/components/SlideElementRenderer.tsx` (a slide clip pasted while a text box is editing commits the typing as its own undo step, then inserts the slide after the current one and moves there; the undo entry records the editing element and caret so undo returns to editing it). Test: vitest for the undo sequence; e2e case (MW-31).

- [ ] Failing tests → implement → pass → commit `feat(paste): a slide pasted while editing text goes in next; undo returns to the text (#36)`.

### Task 5.7: Deck properties stay with the target

**Files:** `src/lib/pasteClip.ts` (nothing from the source config crosses; named sizes and accent colours resolve against the target). Test: vitest plus an e2e case (MW-21, MW-22, MW-23).

- [ ] Failing tests → implement → pass → commit `test(paste): pasted slides take the target deck's footer, theme and type scale (#36)`.

---

## Finish

- [ ] Update `docs/SPEC.md` (multiwindow, clipboard v2), `docs/copy-and-paste.md`, `AGENTS.md` (key files: `decks.rs`), the e2e README, and add a `.claude/logs/` session entry.
- [ ] Full gates and full e2e suite; close #167 items 1 and 2 with a comment; leave #36 open until the macOS driver has run the Mac-only cases.
