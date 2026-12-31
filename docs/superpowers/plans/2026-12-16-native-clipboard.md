# Native Clipboard Implementation Plan

> **For agentic workers:** execute task by task (inline, as for multiwindow), tests first. Steps use checkbox (`- [ ]`) syntax for tracking. Progress lives in the ledger (`<scratchpad>/native-clipboard-ledger.md`); rulings made while executing go there as `Ruling:` lines.

**Goal:** Move all of Eigendeck's own copy, cut and paste onto the platform's native clipboard with private formats, so a copy pastes correctly into the same deck, another deck, or another app; add Cut; add dragging slides within a deck and between decks; keep every behavior that works today.

**Architecture:** Rust owns the clipboard. A copy builds one envelope (the copied slides or elements as JSON, the source deck's identity, a hash for every asset used, the source preamble) and a self-contained blob (the assets and their cached previews), and writes both as private formats next to public formats for other apps, in one write through the platform's clipboard API. A paste reads the private formats first, imports only the assets the target lacks (by content hash, never into the same deck), remaps asset ids in the JSON, and hands the frontend ready-to-install elements or slides. The frontend's existing paste decisions (join, link, independent copy, offsets, slide insertion) stay; only where the clip comes from changes. A debug-only test MCP server lets scripts and agents drive the real app on Linux and macOS.

**Tech Stack:** Tauri 2.12 (Rust; objc2-app-kit on macOS, gtk 0.18 on Linux, clipboard-win on Windows), rusqlite 0.44, React + TypeScript + Zustand/zundo, Vitest, the e2e rig, GitHub Actions (ubuntu and macos runners).

**Spec:** `docs/superpowers/specs/2026-12-08-cross-deck-copy-design.md`. Regression catalog: `docs/copy-paste-regression-catalog.md` (CP-1 to CP-50, G1 to G13, D1 to D9).

## Global Constraints

- Branch `feat/native-clipboard`. No git worktrees. One task is one or more commits, each independently green, made before moving on.
- Gates for every commit: `npx tsc --noEmit`, `npx vitest run`, and in `src-tauri` with `PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR=$HOME/el-target`: `cargo check`, `cargo clippy -- -D warnings`, `cargo test --lib -- --test-threads=1`, `cargo test --test schema_compat`. Each stage ends with the full e2e suite (`VITE_EIGENDECK_SEAM=1 npm run build`, then `E2E_APP=... E2E_CLI=... bash e2e/run-all.sh`); check the build's exit code before trusting a probe.
- Never suppress warnings; fix the cause. macOS-only and Windows-only code cannot be compiled here: keep it small, behind `cfg`, and prove it in the macOS CI job (and the Windows release build) before a stage is called done.
- Every catalog behavior keeps working. A test that pins today's private format in `text/html` is rewritten against the new format in the task that moves that path, never deleted without a replacement.
- Clipboard content is untrusted: size-check before unpacking, check each asset's bytes against its declared type, normalize and sanitize every pasted element and slide.
- Nothing reinstallable goes in `/work` (installs, browsers, throwaway scripts, logs).
- Docs in `docs/`; commit messages are prose with a conventional header, no backticks in `-m`, ending with the Co-Authored-By and Claude-Session trailers.

## Review Focus

1. A copy in another app after an Eigendeck copy must win at paste time, on every platform (CP-8). Expect the foreign content, never a stale Eigendeck clip.
2. A crafted clipboard: an oversized blob, an asset whose bytes do not match its type, malformed JSON, a newer format version, a source path that is a different deck. Expect a safe refusal or the public-format fallback, never a crash, a read outside the target's approval, or a write to the wrong deck.
3. Assets without bloat: a same-deck paste adds no asset or cache rows; pasting the same thing into another deck twice stores each asset once.
4. Paste while editing text: never a double paste (CP-37), and undo returns to the text box with the typing intact.
5. Cut never loses data: when the copy fails, nothing is deleted (#233).

Each gets a test in the task that owns the code (Tasks 2.3, 2.1, 2.3, 3.4, 3.3).

## Rulings made while planning (for David)

- **The test MCP server is compiled only into debug builds and starts only when `EIGENDECK_TEST_MCP` is set** (to `port:token`), listening on 127.0.0.1. Release builds contain no trace of it. Cost if wrong: a later user-facing version needs its own build flag and permission work, as the spec already says.
- **Edit > Cut, Copy and Paste stay the built-in menu items**, which make the web view fire the DOM `cut`, `copy` and `paste` events; Eigendeck's handlers do the work on those events, as today. Tests dispatch those DOM events and then check the real native clipboard, so everything below the menu is exercised; the menu-to-event step stays on the manual list. Cost if wrong: if a platform's built-in item fails to reach the page, a later task swaps in custom items the way Undo did (#228).
- **Assets a copy uses are found by key**: `assetId`, `captionsAssetId` and `recordingAssetId` anywhere in the copied JSON, plus each copied element's owned sidecars (`owner_element_id`). One Rust function does this, so a new asset field is one line. Cost if wrong: a future asset field missed by the list arrives broken until added.
- **Private format names**: `dev.eigendeck.clip.v1` (the envelope, JSON) and `dev.eigendeck.clip-assets.v1` (the blob). macOS uses them as pasteboard types, Linux as GTK targets, Windows as registered clipboard formats.
- **Windows is verified by compiling in the release workflow and by a manual check** until a Windows runner joins CI.

---

## Stage 0: pin today's behavior

### Task 0.1: Regression tests for catalog behaviors without coverage

**Files:**
- Test: `src/lib/pasteClip.test.ts`, `src/lib/elementClipboard.test.ts`, `src/store/presentation.test.ts`, new `src/lib/pasteRegression.test.ts`
- Test: new e2e probes `e2e/paste-regression-probe.mjs` (single window) and `e2e/multiwindow-paste-probe.mjs` (two windows); manifest entries in `e2e/run-all.sh`

**Interfaces:** none new. Tests use today's entry points (`pasteInternalClip`, the store actions, the seam) and assert behavior, not the private format, so they survive Stage 3.

- [ ] Write tests for every L-mode catalog item marked "none" or partial: CP-10 (cross-slide paste keeps position, images too), CP-13 (link target found by slide id after a reorder), CP-14 (slide clips are normalized), CP-17 (one undo removes a multi-element paste), CP-19 (pasting the same image twice stores one asset), CP-21 and CP-48 (cross-window paste: independent copy, image bytes arrive), CP-33 (an unmatched paste logs its types), CP-35 (an element copy keeps its colour), CP-36 (paste at the caret inserts sanitized marked HTML), CP-40 (Cmd+Shift+V does nothing), CP-41 (Cmd+D on a multi-selection), CP-18 (slide paste after a build).
- [ ] Run them on today's code. Expected: all pass. A test that fails here has found a current bug: file it (bug-triage) and mark the test as the known-failing case, with the issue number, instead of weakening it.
- [ ] Run the full e2e suite, then commit `test(clipboard): pin today's copy and paste behavior before the native rewrite (#217)`.

---

## Stage 1: the harness

### Task 1.1: Debug-only test MCP server

**Files:**
- Create: `src-tauri/src/testmcp.rs` (`#[cfg(debug_assertions)]`), `src/lib/testmcp.ts` (dev and seam builds only)
- Modify: `src-tauri/src/lib.rs` (start it in setup when `EIGENDECK_TEST_MCP` is set; register `testmcp_reply`)
- Test: Rust unit tests in `testmcp.rs`; `e2e/testmcp-smoke-probe.mjs`

**Interfaces:**
- Produces: an HTTP endpoint `POST /mcp` on 127.0.0.1 speaking MCP JSON-RPC (`initialize`, `tools/list`, `tools/call`), requiring header `Authorization: Bearer <token>`. Tools:
  - `windows` → list of `{label, deckPath, title, focused}`;
  - `open_deck {path}` → routes like File > Open from the front window;
  - `focus {label}`;
  - `menu {id}` → runs `handle_menu`, the real menu handler;
  - `eval {label, js}` → runs `js` in that window and returns its JSON result (reading state and driving input, under the seam rule: never app logic);
  - `deck_file {path}` → a read-only summary of a saved deck: slides with element ids and asset ids, asset rows (id, hash, size), asset_cache row count;
  - `clipboard_types` → the native clipboard's formats;
  - `clipboard_read {format}` → base64 bytes;
  - `clipboard_write {formats: {name: base64}}` → writes as another app would (for freshness tests).
- Frontend: `src/lib/testmcp.ts` listens (current window only) for `testmcp:eval` and answers with `invoke('testmcp_reply', {id, result})`; installed only in dev and seam builds.

- [ ] Write Rust tests first: request parsing, a wrong or missing token is refused, `tools/list` names every tool, unknown tool errors, `deck_file` summary of a fixture deck.
- [ ] Implement; the server runs on its own thread with `tiny_http` (add as a debug-only dependency) and reaches windows through the app handle; `eval` waits for the reply with a timeout.
- [ ] e2e smoke probe: launch with `EIGENDECK_TEST_MCP`, call `windows`, `eval` the deck title, `menu slide-new`, `deck_file` after save. Expected: pass on Linux.
- [ ] Commit `test(mcp): a debug-only test MCP server for driving the real app (#217)`.

### Task 1.2: Scenario runner

**Files:**
- Create: `e2e/scenarios/run.mjs` (runner), `e2e/scenarios/lib.mjs` (MCP client helpers), `e2e/scenarios/smoke.mjs`; `npm run test:scenarios`
- Modify: `e2e/README.md`

**Interfaces:**
- A scenario is a module exporting `{ name, platforms: ['linux','macos'], decks: {...fixtures}, async run(ctx) }`; `ctx` has `mcp.call(tool, args)`, `open(fixture)`, `expect`, and `tmpDir`. The runner launches the debug app with a throwaway HOME (and XDG dirs on Linux, under xvfb), serves `dist/` for the debug build, waits for the MCP port, runs the scenarios for the current platform, and reports pass or fail per scenario with logs; it exits non-zero on any failure.

- [ ] Write the smoke scenario (two decks open, both listed, a menu action reaches the front deck). Expected: it fails before the runner exists, passes after.
- [ ] Commit `test(scenarios): a scenario runner over the test MCP server (#217)`.

### Task 1.3: macOS CI trial

**Files:**
- Create: `.github/workflows/scenarios.yml` (jobs `scenarios-linux` on ubuntu-22.04 under xvfb, `scenarios-macos` on macos-latest), triggered on pushes to `feat/native-clipboard` and by hand.

- [ ] The macOS job: checkout, Node and Rust, `npm ci`, `npm run setup`, `cargo build` (debug), `VITE_EIGENDECK_SEAM=1 npm run build`, `npm run test:scenarios`; plus `cargo test --lib -- --test-threads=1` on macOS. Upload app logs and screenshots on failure.
- [ ] Expected: the smoke scenario passes on macOS, and `pbpaste` reads what `clipboard_write` wrote. If a hosted runner cannot run the app with windows and the clipboard, record a ruling, keep the Rust tests in the macOS job, and move the scenario suite to the Mac VM (spec, Testing).
- [ ] Push the branch to run it (David's go-ahead for pushing the branch is part of this task). Commit `ci: run the clipboard scenarios on Linux and macOS (#217)`.

---

## Stage 2: the clipboard core in Rust

### Task 2.1: The clip format (Review Focus 2)

**Files:**
- Create: `src-tauri/src/clipfmt.rs`
- Test: in-file unit tests

**Interfaces:**
- `pub struct ClipEnvelope { v: u32, kind: ClipKind /* Elements | Slides */, payload: serde_json::Value, source: ClipSource { deck_token, path, paste_identity }, assets: Vec<AssetRef { id, hash, mime, size, path, owner }>, preamble: Option<String>, has_blob: bool }`
- `pub struct ClipBlob { assets: Vec<BlobAsset { id, hash, mime, data, previews: Vec<Preview { variant, width, height, png }> }> }` with a binary encoding (a JSON header with offsets, then the bytes).
- `pub const FORMAT_ENVELOPE: &str = "dev.eigendeck.clip.v1"; pub const FORMAT_ASSETS: &str = "dev.eigendeck.clip-assets.v1"; pub const BLOB_LIMIT: usize = 25 * 1024 * 1024;`
- `encode_envelope`, `decode_envelope(bytes) -> Result<ClipEnvelope, ClipError>`, `encode_blob`, `decode_blob(bytes, &envelope) -> Result<ClipBlob, ClipError>`; `ClipError::{Newer(u32), Malformed(String), TooLarge, HashMismatch(id), TypeMismatch(id)}`.

- [ ] Tests first: round trip; a newer version is reported, not misread; malformed JSON; a blob over the limit is refused before allocation; an asset whose hash does not match; an asset declared `image/png` whose bytes are not PNG (sniff PNG, JPEG, GIF, WebP, SVG text, PDF, ipynb JSON, MP4/WebM).
- [ ] Implement; commit `feat(clipboard): the private clip format and its checks (#217)`.

### Task 2.2: Platform clipboard backends

**Files:**
- Create: `src-tauri/src/nativeclip.rs` with `trait ClipBoard { fn write(&self, formats: &[(String, Vec<u8>)]) -> Result<(), String>; fn read(&self, format: &str) -> Result<Option<Vec<u8>>, String>; fn formats(&self) -> Result<Vec<String>, String>; }` and three backends: macOS (NSPasteboard; `declareTypes` then `setData` per type, public types `public.png`, `public.utf8-plain-text`, `public.html`, `com.adobe.pdf`, `public.svg-image`), Linux (GTK `Clipboard::set_with_data` with targets including the private ones and `image/png`, `text/plain;charset=utf-8`, `text/html`, `image/svg+xml`, `application/pdf`; the data lives in a process static and is served on request; runs on the GTK main thread), Windows (clipboard-win, registered formats for the private ones, CF_UNICODETEXT, PNG and HTML Format).
- Modify: `src-tauri/Cargo.toml` (gtk 0.18 for Linux, matching Tauri's; clipboard-win for Windows)
- Test: Linux tests under xvfb (write then read back every format; a foreign write replaces ours); macOS tests on a uniquely named pasteboard (same cases), run in the macOS CI job.

- [ ] Tests first; implement Linux here; write the macOS and Windows backends carefully, and prove macOS in CI (Task 1.3's job) and Windows in a `workflow_dispatch` run of the release build.
- [ ] Commit `feat(clipboard): native clipboard backends with private formats (#217)`.

### Task 2.3: Asset collection and import rules (Review Focus 1 and 3)

**Files:**
- Create: `src-tauri/src/clipimport.rs`
- Modify: `src-tauri/src/storage.rs` (small helpers: asset rows by ids with hash, cache rows by source, sidecars by owner, insert asset with a given id, insert cache rows)
- Test: in-file tests on in-memory decks

**Interfaces:**
- `pub fn asset_ids_in(json: &Value) -> BTreeSet<String>` (the three keys, anywhere).
- `pub fn collect_for_copy(deck, payload: &Value, element_ids: &[String]) -> (Vec<AssetRef>, ClipBlob)` (assets plus owned sidecars plus their cache rows; the blob only when under the limit).
- `pub fn import_for_paste(target, env: &ClipEnvelope, blob: Option<&ClipBlob>, source: Option<SourceAccess>) -> Result<ImportResult { payload: Value /* ids remapped */, missing: usize }, String>` with the rules: same deck and hash still matches → reuse, store nothing; same deck but changed → store the copied bytes, deduped by hash; other deck → reuse an asset with the same hash, else store (new id on collision) with its previews; sidecars re-owned by the caller's element-id map.
- `SourceAccess` reads a source deck that is open in another window through its connection, or a closed deck read-only by path, only when its deck token matches the envelope.

- [ ] Tests first, one per rule: same deck no growth (asset and cache row counts unchanged); same deck after the source asset changed; cross deck new; cross deck already present (twice, one row); id collision remaps the payload; blob only; source closed; a different deck at the old path is never read; nothing available counts `missing`; sidecars follow the new element ids.
- [ ] Commit `feat(clipboard): import a clip's assets into a deck without duplicates (#217)`.

### Task 2.4: Copy and paste commands

**Files:**
- Modify: `src-tauri/src/clip.rs` (new commands; the old internal clip stays until Task 3.2 retires it)
- Test: Rust tests through the backends (Linux under xvfb), and a scenario: copy in one deck, read the native formats, paste in another.

**Interfaces:**
- `clip_copy(window, kind, payload, element_ids, public: PublicReps { png: Option<Vec<u8>>, plain: Option<String>, html: Option<String> }) -> Result<CopyInfo { assets, blob_written }, String>`: builds the envelope and blob, adds the image element's own formats (PDF, SVG, PNG raster), and writes everything in one write.
- `clip_peek(window) -> Option<PeekInfo { kind, same_deck, version_ok }>`.
- `clip_paste(window, element_id_map: HashMap<String,String>) -> Option<PasteResult { kind, payload, missing, preamble }>`.
- Freshness: the private envelope's presence on the clipboard is the proof (spec); no generation counter.

- [ ] Tests first (the Review Focus 1 case: a foreign write after `clip_copy` makes `clip_peek` return None); implement; commit `feat(clipboard): copy and paste through the native clipboard (#217)`.

---

## Stage 3: the frontend on the native clipboard

### Task 3.1: Copy through Rust, with public formats for other apps

**Files:** Modify `src/App.tsx` (handleCopy), `src/lib/elementClipboard.ts`; create `src/lib/clipCopy.ts`. Test: `src/lib/clipCopy.test.ts`; scenarios `copy-formats` (Linux and macOS).

- [ ] Every element, multi-selection and slide copy calls `clip_copy`. The picture is the slide or selection rendered by the existing thumbnail renderer; plain text is the text of the copied elements; an html element's source is sanitized first (G5); an image element adds its PDF or SVG and a PNG on every platform (G8). Text-box and field copies stay the editor's own (CP-6).
- [ ] Rewrite the tests that pin `data-eigendeck-json` to check the native formats. Commit `feat(clipboard): copy writes native private and public formats (#217, #188)`.

### Task 3.2: Paste through Rust, and retire the old channels

**Files:** Modify `src/App.tsx` (handlePaste), `src/components/SlideEditor.tsx` (the ladder's first rung), `src/lib/pasteClip.ts`, `src-tauri/src/clip.rs` (remove the internal clip and its commands). Test: `pasteClip.test.ts`, scenarios `paste-same-deck`, `paste-cross-deck` (source open, closed, deleted), `paste-foreign-wins`.

- [ ] Paste asks `clip_peek`; an Eigendeck clip goes through `clip_paste`, then `pasteInternalClip` with the remapped payload, keeping every decision rule (CP-9 to CP-18). Images now take the same join or link path (G4). A decoded legacy `text/html` clip still pastes. Remove `INTERNAL_CLIP`, `clip_copy_asset`, `clip_paste_asset`, `hasFreshInternalAsset` and the arboard staleness hash.
- [ ] When assets were missing, show how many could not be brought over (G7). Commit `feat(clipboard): paste reads the native clipboard first; retire the internal clip (#217, #188, #193)`.

### Task 3.3: Cut, and the right-click menu (Review Focus 5)

**Files:** Modify `src/App.tsx` (a `cut` listener), `src/components/SlideElementRenderer.tsx` and `src/components/SlideEditor.tsx` (context menus call `copySelection`, `cutSelection`, `pasteFromClipboard` directly). Test: `src/lib/clipCopy.test.ts` (cut deletes only after a successful copy), `e2e/context-menu-clipboard-probe.mjs`.

- [ ] Cut is copy then delete, one undo step; a failed copy deletes nothing. Commit `fix(clipboard): Cut works, and right-click Cut, Copy and Paste use the real clipboard (#233)`.

### Task 3.4: Pasting slides while editing text (Review Focus 4)

**Files:** Modify `src/components/SlideElementRenderer.tsx` (text-box paste handler), `src/store/presentation.ts`. Test: `src/store/pasteWhileEditing.test.ts`, scenario `paste-slide-while-editing`.

- [ ] A slide clip pasted while editing commits the typing as its own undo step, inserts the slide after the current one and moves there; undo removes the slide and restores editing with the caret; a second undo takes back the typing. Element clips while editing still paste as text at the caret (CP-36). Commit `feat(clipboard): a slide pasted while editing text goes in as the next slide (#217)`.

### Task 3.5: Math macros from the source preamble

**Files:** Create `src/lib/preambleMacros.ts`. Modify the paste path to offer the definitions. Test: `src/lib/preambleMacros.test.ts`, scenario `paste-macros`.

- [ ] Find `\newcommand`, `\renewcommand`, `\DeclareMathOperator` and `\def` macros used in the pasted math that the source preamble defines and the target does not; offer to add them; a macro the target defines differently keeps the target's and the user is told. Commit `feat(clipboard): offer the source deck's math macros on paste (#217)`.

---

## Stage 4: dragging slides

### Task 4.1: Option-drag copies within the slide list

**Files:** Modify `src/components/SlideSidebar.tsx`, `src/store/presentation.ts`. Test: `src/store/presentation.test.ts`, `e2e/slide-drag-copy-probe.mjs`.

- [ ] Option (macOS) or Ctrl (Windows and Linux) at drop time copies the dragged slides to the drop point as independent slides (as a slide paste, CP-18), storing no new assets; a plain drag still reorders (CP-47). Commit `feat(slides): Option-drag copies slides in the slide list (#217)`.

### Task 4.2: Dragging slides to another deck

**Files:** Create `src-tauri/src/slidedrag.rs` (start a native drag session carrying the clip formats; read a drop's formats), modify `src/components/SlideSidebar.tsx` (when a drag leaves the window, hand it to Rust; accept drops of the private format at a slide-list position). Test: scenario `drag-slides-between-decks` through an MCP tool `drag_slides {from, slideIds, to, index}` that starts the app's own drag and delivers the drop through the app's own handler.

- [ ] Linux first (GTK drag source and destination), then macOS (`NSDraggingSession` with an `NSPasteboardItem` holding the private types; the drop reads the drag pasteboard, as `pasteboard_read_drag_type` does today), proven in the macOS CI job; Windows OLE drag last, compile-only plus the manual check. A real mouse drag across windows goes on the manual list.
- [ ] Commit per platform: `feat(slides): drag slides into another deck's slide list (#217)`.

---

## Finish

- [ ] Rewrite `docs/clipboard-formats.md`, `docs/manual/clipboard.md`, the relevant parts of `docs/copy-and-paste.md`, `docs/sync-and-link.md` and `docs/manual/keyboard-shortcuts.md` (D1 to D9); update `docs/copy-paste-regression-catalog.md` coverage; add the new behaviors and the manual list to `docs/macos-test-cases.md`; add a `.claude/logs/` session entry.
- [ ] Full gates, the full e2e suite, and the scenario suite on Linux and macOS. A handoff in `gitignore/` for the Mac agent covers the manual list (real mouse drag, Universal Clipboard, Keynote, sleep and wake).
- [ ] A fresh whole-branch review; fix Critical and Important findings with tests first. Merge and release only with David's go-ahead.
