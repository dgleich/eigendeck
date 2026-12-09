# Notebook E2E (headless WebDriver)

End-to-end tests that drive the **real built app** via `tauri-driver` +
`WebKitWebDriver` under `xvfb`. These catch frontend↔Rust boundary bugs
that unit tests (mocked `invoke`) cannot — e.g. overlay load/merge,
persistence, and the duplicate→share flow.

## Gating suite (`npm run test:e2e`)

`e2e/run-all.sh` is the **gate**: it runs a manifest of pass/fail probes via
`run-probe.sh`, aggregates results, and exits non-zero if any fail (ending with
`ALL E2E PASS` on success). `package.json`'s `test:e2e` calls it. Run it with the
prebuilt app binary:

```bash
E2E_APP=/tmp/elrig/eigendeck bash e2e/run-all.sh
```

Each manifest entry is `probe.mjs | deck | extra-env | setup-cmd`:
- **deck** — when `setup-cmd` is empty, a static source deck (copied into a fresh
  temp `HOME`). When `setup-cmd` is present, just the BASENAME of the deck to
  build.
- **extra-env** — `KEY=val …` passed to the probe (e.g. `E2E_MODE=duplicate`); may
  reference `$DECK` / `$DECKDIR`.
- **setup-cmd** — optional shell that BUILDS the deck at `$DECK` (a fixture
  generator → `eigendeck-cli $DECK import json …`). It has `$DECK`, `$DECKDIR`,
  `$CLI`, `$ROOT`, and the `import_json <json>` helper in scope. The CLI is
  auto-located (override with `E2E_CLI`).

Fixture builders: `fixtures/make_roundtrip_decks.py` (sync/link),
`fixtures/make_link_conflict_deck.py` (nb1=MARK_A / nb2=MARK_B), and
`fixtures/make_e2e_decks.py` (`shared` / `copypaste` / `export` / `watch` notebook
decks).

### Breadth exercise probes (gated)

Wide probes that sweep a whole layer of the real app in one launch. Each has a
hard core (load-bearing steps call `fail()` directly) with a small `soft()`
budget for documented-optional steps, so they gate:

- **editor-paste-probe.mjs** (`empty` fixture) — drives the REAL SlideEditor
  `handlePaste` block via synthetic `ClipboardEvent`s and asserts hard that the
  expected element appears for each path: an image FILE, a rich-HTML block
  (HTML→PNG screenshot), a `text/uri-list` file url, an
  `x-special/gnome-copied-files` url, and plain text. A no-uncaught-error
  sentinel guards the run; the canvas-background marquee is a guarded squeeze.
- **interaction-exercise-probe.mjs** (`make_interaction_deck.py`) — drives the
  REAL UI (pointer gestures, per-type inspector sections, the right-click context
  menu, the text toolbar, the Settings/Security windows) and asserts hard: a drag
  moves an element, the resize handle changes its w/h, context-menu Bring to Front
  STRICTLY raises z-order, menu Delete removes an element, and canvas Add Body
  inserts one. Optional inspector buttons, the text toolbar and the Settings/
  Security window content stay soft.
- **user-journey-probe.mjs** (`make_journey_deck.py`) — fires the REAL native-menu
  router via emitted menu-events and asserts hard: slide new/dup/delete change the
  count, all ten dialog-free inserts add an element, present enter/advance/exit,
  the toolbar:action/field listeners, and a menu `save` that writes the deck
  (WAL-sidecar mtime bump) and round-trips title + slide count through a fresh
  session. Window-openers, pickers and screen-share are soft (menu-event delivery
  degrades once secondary windows exist).
- **deep-editor-gestures-probe.mjs** (`make_deep_editor_deck.py`) — drives the cold
  keyboard + multi-select + group-drag + snap paths and asserts hard: keyboard
  nudge deltas (1px / 10px, all four directions), z-order to-top/bottom, Cmd+A
  select-all → real-pointer GROUP drag (moveElementsBy) + group nudge co-move, and
  keyboard delete (single + multi) removes. Shift-click additive select, the resize
  handle and a snap-to-grid drag stay soft.
- **asset-layer-probe.mjs** (`make_asset_layer_deck.py`) — mounts AssetSection for a
  stored raster asset and asserts hard: the AssetSection body renders (source /
  versions / usage), the svg element renders an `<img>`, the pdf element renders via
  pdfium when the dylib is present, and the MISSING asset shows "Not yet stored" + a
  canvas placeholder (no `<img>`). The version-row hover preview, the resize-to-image
  box change, and the #74 missing-source banner (absent on an untrusted deck by
  design — the app never reads an untrusted linked file, so it cannot learn it is
  missing) stay soft.

### Several decks at once (#36)

The multiwindow probes open a second deck with the `openRecent` seam, which runs the
same `open_deck` routing as File → Open, and switch WebDriver window handles to drive
each deck. They copy `intro-slide` as deck A and `graph-explorer` as `b.eigendeck`.

- **multiwindow-open-probe.mjs**: each deck opens in its own window and keeps its own
  edits and undo. A deck already open, directly or through a symlink, is not opened
  twice. Saving onto a deck open in another window is refused, and the Welcome window
  takes the opened deck itself (MW-1, MW-2, MW-3, MW-33, MW-34).
- **multiwindow-quit-probe.mjs**: a clean window closes on its own, and a dirty one
  asks first. Quit asks each deck in turn, and Cancel or a failed save stops it with
  the window kept (MW-17, MW-49).
- **multiwindow-menu-probe.mjs**: a menu item, run through `menu_action`, acts on
  the deck window in front only (MW-13).
- **multiwindow-present-probe.mjs**: one deck presents at a time, and closing a
  presenting deck ends its talk (MW-12, MW-44).
- **multiwindow-security-probe.mjs**: each deck opens its own Security window,
  titled with its deck, and closing a deck closes its window (MW-15).

The macOS-only cases wait for the macOS test driver (`docs/macos-test-cases.md`).

### Not yet gated (intentionally excluded)

The rule is about assertions, not breadth. A broad probe is gated once its
load-bearing steps call `fail()` directly and any `soft()` budget covers only
steps that are documented as optional (window openers, dialog-gated ids,
optional inspector controls). The build-hunt probes below stay out because
they are exploratory and have no such hard core.

These live in `e2e/` but are NOT in `run-all.sh`, by design:

- **user-build-hunt-probe.mjs** — broad exploratory workflow that authors a
  four-slide talk through the real insert toolbar, contentEditable surface,
  notes textarea, drag gesture, sidebar actions/context menu, video URL modal,
  and undo/redo. It then saves/reopens and edits a synced duplicate after the
  normalized reload. It is intentionally broader than a narrow regression gate;
  run it against the `empty` fixture with `run-probe.sh` while hunting editor
  boundary bugs.
- **user-asset-build-hunt-probe.mjs** — creates a raster image and SVG beside
  the temporary deck, copies a PDF supplied via `E2E_PDF`, and pastes all three
  as copied files through the real canvas ingest handler. It moves/resizes the
  elements at human-scale cadence, waits for Pdfium rendering, then verifies
  geometry and embedded bytes after save/reopen. The bare debug rig needs the
  Pdfium setup described in the e2e skill. Set `E2E_ASSET_SETTLE_MS=50` to
  exercise the accelerated in-flight autosave race regression from #186; the
  default remains a 1.4-second human-scale pause after each insertion.
- **overflow-hunt.mjs** — audit/diagnostic: walks a deck and *reports* overflowing
  text; no PASS/FAIL, always exits 0.
- **check.mjs** — the generic parameterized DOM asserter; needs `E2E_EXPECT`/
  `E2E_ABSENT`, not a standalone scenario (it's the engine the other probes
  predate).
- **ipc-bytes-probe.mjs** — diagnostic: measures how Tauri IPC accepts byte args
  (#174). Prints `IPC_BYTES_RESULT` and exits 0 regardless of correctness (only
  fails on infra/session errors), so it can't gate.
- **store-timing-probe.mjs** — perf benchmark: times `db_store_asset` for 10/50/
  100 MB and prints `STORE_TIMING`; exits 0 on success, no behavioral assert.
- **undo-granularity-probe.mjs** — measurement (#55): prints undo-stack depths
  for drag/typing coalescing; always exits 0, no pass/fail.
- **notebook-watch-takecontrol-probe.mjs** — exercises the REAL OS fs-watch
  (mutate the linked `.ipynb` on disk → notebook reloads). Whether watching is
  active depends on the per-user `autoReloadAssets` preference, which
  `run-probe.sh` wipes (`XDG_DATA_HOME`) on every run, so step 1 ("fs-watch
  reloaded WATCHED1") is non-deterministic in the gate. It passes interactively /
  with the preference on; the asset-reload merge path it shares is covered
  deterministically by `notebook-reload-shared-probe.mjs` (which drives the
  `eigendeck:asset-changed` event directly). Run it standalone via `run-probe.sh`
  with `E2E_NB=<deckdir>/nb.ipynb` and the `watch` fixture deck.
- **title-shift-probe.mjs** — #47 visual regression: measures the on-screen glyph
  rectangle of a title in display (SVG `foreignObject`) vs edit (contentEditable)
  mode and asserts they don't shift. In this headless WebKit build the display
  measurement reads `null` (the glyph Range rect isn't resolvable), so it can't
  gate. The text-render path is covered deterministically by the
  `buildTextElementSvgMarkup` unit test (`src/components/TextElementSvg.test.ts`).
- **nb-overlay-save-flush-probe.mjs** — #123 regression guard: commits a notebook
  source edit (edit + blur), then saves the deck *within* the overlay's 800ms
  flush debounce and hard-closes (no graceful unmount), and asserts on reopen
  that the edit persisted. Discriminating by construction — passes with the
  save-path force-flush (`src/lib/overlayFlushRegistry`, called from
  `flushToSqlite` + the clean-quit handler), fails without it. Kernel-free (edits
  + blurs, never runs a cell), so it's in the gated `run-all.sh` set.
- **nb-live-run-persist.mjs** — boots a REAL Jupyter kernel and runs a cell.
  Proves the live path unit/overlay tests can't: edit a cell's source in-app
  (CodeMirror), run it against an external kernel, assert the computed output
  (`E2E_LIVE_42` = `6*7`, un-fakeable) **and** the `[N]` execution-count prompt,
  then confirm the edited source + output survive save→quit→reopen (via the
  overlay). It is **language-parametrized** (env: `E2E_KERNEL_NAME`,
  `E2E_CELL_SRC`, `E2E_EXPECT`, `E2E_LANG`) so ONE probe covers python3, R (`ir`),
  … — the client is language-neutral; only the fixture kernel + cell source +
  expected marker differ.

  These run as part of the **default** `run-all.sh` (multi-language: python + R),
  driven by `e2e/_live-kernels.sh`. A language is skipped with a note when its
  tooling isn't installed (so a bare box still finishes); disable the whole
  live-kernel section with `E2E_NO_LIVE_JUPYTER=1`. For faster feedback on just
  the live path:

  ```bash
  bash e2e/run-live-kernels.sh          # python + R (whichever kernels are present)
  ```

  `E2E_JUPYTER=1` makes `run-probe.sh` source `e2e/jupyter-server.sh`, which boots
  (and tears down) a `jupyter server` on `127.0.0.1:8888` (token `e2e-token`) via
  a cached `uv` venv. **Enabling R:** install R + IRkernel and register a
  kernelspec named `ir` into the venv prefix:

  ```bash
  sudo apt-get install -y r-base-core libzmq3-dev
  sudo R -e 'install.packages("IRkernel", repos="https://cloud.r-project.org")'
  # register: create $JUP_VENV/share/jupyter/kernels/ir/kernel.json with argv
  #   ["R","--slave","-e","IRkernel::main()","--args","{connection_file}"]
  ```

## Platform

**Linux only.** `tauri-driver` has no macOS support, so this runs in CI /
a Linux box, not the Mac dev loop.

## Prerequisites

```bash
sudo apt-get install -y xvfb webkit2gtk-driver        # Xvfb + WebKitWebDriver
cargo install tauri-driver                            # WebDriver bridge
```

## Build the app

A **debug** build loads `devUrl` (the vite dev server), so `run.sh` serves
`dist/` on :1420 as a stand-in. A proper CI job should build a **release**
binary (self-contained, embeds `dist/`) and skip the server:

```bash
VITE_EIGENDECK_SEAM=1 npm run build                    # produce dist/ WITH the seam
cargo build --bin eigendeck                            # debug binary
# (CI: cargo build --release --bin eigendeck, then drop the :1420 server)
```

> **The `VITE_EIGENDECK_SEAM=1` is required.** The probes drive the app through
> `window.__eigendeck`, which is installed only in a dev build or when this flag
> is baked into the dist. A plain release build tree-shakes it away entirely
> (it's a dev/test-only hook, not a user-facing feature).

Set `E2E_APP` to the binary (default `/tmp/el-target/debug/eigendeck`).

## Run

```bash
# 1. generate fixture decks (needs eigendeck-cli built)
python3 e2e/fixtures/make_overlay_deck.py single /tmp/ov-single.json
eigendeck-cli /tmp/ov-single.eigendeck import json /tmp/ov-single.json

# 2. run a scenario: open the deck via launch-arg, assert DOM
E2E_DECK=/tmp/ov-single.eigendeck \
E2E_EXPECT=EDITED_OVERLAY_MARKER E2E_ABSENT="k = 5" \
  bash e2e/run.sh
```

The app is launched with the deck path as an argument (the .eigendeck
file-association seam), so no native Open dialog is involved. Save-in-place
(Cmd+S / autosave) is also dialog-free, so the full record→save→reopen
round-trip is drivable.

## What's covered

- **load** — app opens a deck passed as a launch arg.
- **overlay-load** — overlay loads + merges (edited cell shows, raw hidden).
- **overlay-heal** — a deck with two overlays for one element (the test-1
  corruption) loads the content-bearing one.
- **B2 duplicate** — Duplicate → the copy shows the SHARED overlay.
- **link is non-destructive** — `link-smoke.mjs`: clicking a target in the "L"
  picker establishes an *animation link* only — it asserts NO sync/merge chooser
  appears and neither recording is touched. (The link-conflict fixture,
  `make_link_conflict_deck.py`, nb1=MARK_A / nb2=MARK_B.)
- **promote chooser** — `promote-chooser-probe.mjs`: when you PROMOTE
  (link→sync) two notebooks that hold DIFFERENT recordings, a chooser lists each
  and the picked copy's recording is kept. Drives link → `promote-to-sync` event
  → clicks the slide-2 card → asserts MARK_B kept, MARK_A discarded, one entry.
  (Same fixture.)

- **sync/link round-trip** — `roundtrip-probe.mjs` drives store actions
  (duplicate / linkElements / promoteToSync) via the `window.__eigendeck` seam,
  runs the REAL `flushToSqlite`, then `db_load_presentation`, and asserts the persisted
  structure: duplicate & promote → one entry (shared id + syncId); link → shared
  linkId with separate positions and no syncId. This is the in-session→save
  reopen path end-to-end.

  ```bash
  python3 e2e/fixtures/make_roundtrip_decks.py ab /tmp/rt-ab.json
  eigendeck-cli /tmp/rt-ab.eigendeck import json /tmp/rt-ab.json
  # run roundtrip-probe.mjs under run.sh's xvfb+tauri-driver wrapper with
  # E2E_DECK=/tmp/rt-ab.eigendeck E2E_MODE=linkpromote  (or 'a' deck + duplicate)
  ```

- **true close+reopen round-trip** — `roundtrip-reload-probe.mjs`: TWO app
  sessions — session 1 opens, runs a store op, flush + `save()`, then QUITS;
  session 2 launches FRESH on the saved file and asserts the structure
  (`E2E_MODE=duplicate` → one synced entry; `linkpromote` → link then promote →
  one entry). The real save→close→reopen path.
- **notebook promote round-trip** — `nb-promote-reload.mjs`: two notebooks with
  their own recordings (nb1=MARK_A / nb2=MARK_B) → link → promote nb1 → save →
  QUIT → relaunch → assert the master's recording (MARK_A) survived, MARK_B
  discarded, one synced entry. Combined promote + overlay + close/reopen.
- **copy carries the recording** — `copypaste-reload.mjs`: copy a notebook with
  a recording → paste on a different slide (cross-slide → linked copy) → save →
  QUIT → relaunch → assert the pasted notebook still shows its recording.

All the `*-reload.mjs` / `*-probe.mjs` drivers use the `window.__eigendeck`
seam (store + flush + save) and run under run.sh's xvfb + tauri-driver wrapper
with `E2E_APP` / `E2E_DECK` (some also `E2E_MODE`); decks must be SQLite, so
convert JSON fixtures with `eigendeck-cli out.eigendeck import json in.json`.

- **notebook file-watching + take control** — `notebook-watch-takecontrol-probe.mjs`
  drives the REAL fs-watch end-to-end: mutate the linked `.ipynb` on disk →
  notebook auto-reloads; take control (make editable → watching off) → mutate →
  does NOT reload; make an in-deck edit → save → QUIT → relaunch → edit persists;
  "Reload from disk now" → latest file shown + edit wiped; re-enable watching →
  mutate → reloads again.

  ⚠️ **fs-watch scope:** `fs:allow-watch` only covers the home / documents /
  desktop / downloads / temp dirs. Files in an arbitrary `/tmp/...` path are NOT
  in scope and watch() throws "forbidden path". The probe runs with the app's
  **`HOME=/tmp`** so the deck + `.ipynb` live under `scope-home-recursive`.
  (Real users' decks live in home/Documents, so it just works.)

- **S5c free→move→animate round-trip** — `free-animate-reload-probe.mjs`
  (`E2E_MODE=samesession|settled`): duplicate a slide → free the slide-2 instance
  → move it +300 → save → reopen. Asserts TWO distinct rows (slide 1 @ x=60,
  slide 2 @ x=360), neither synced, both sharing one `linkId` (animation pairing),
  recording intact on the moved frame. The headline animation workflow — `freeElement`
  gives the freed instance a fresh id so it splits onto its own DB row.
- **S2 resync position reconcile** — `resync-position-probe.mjs`: duplicate →
  free + move (positions diverge to [60,260]) → resync. Asserts resync SNAPS to
  the canonical position (decision 2026-06): in-session [60,60], a later synced
  move keeps both equal, and it round-trips.

See `../.claude/notes/notebook-edge-cases-findings.md` for findings.

### Video probes

- **video-watch-probe.mjs** — a local video bound to an external file reloads on
  disk change (byte-level; no codecs). Needs an empty deck under `HOME=/tmp`.
- **video-captions-watch-probe.mjs** — the `.vtt` captions sidecar is watched too
  (edit it on disk → the asset reloads). Byte-level.
- **video-roundtrip-probe.mjs** — file + embed video elements survive save→reopen
  with all fields (kind, assetId, provider, url, loop, pingPong, playbackRate,
  controls, muted). Codec-independent.
- **video-decode-probe.mjs** — REAL decode + frame-capture + playback, using the
  committed `fixtures/test.webm` (vp8). **Codec-dependent:** needs WebKit's
  GStreamer media plugins — `gstreamer1.0-plugins-good` (vpx) decodes the webm;
  add `gstreamer1.0-libav` for h264/mp4. (They're present in the dev container;
  CI must apt-install them.) Asserts the `<video>` decoded (readyState/size/
  duration), a real poster PNG was cached, and muted playback advances.
- **video-playback-probe.mjs** — REAL loop + ping-pong: asserts native loop wraps
  currentTime back to the start, and ping-pong plays forward then reverse-seeks
  back down (rAF runs headlessly). Codec-dependent (uses the webm fixture).

### Asset security (docs/ASSETS-SECURITY.md)

The trust/approve gate: a linked file is read/watched only when the deck is trusted
AND its path approved. Fixtures must use real-enough bytes (mp4 `ftyp`, leading
`<svg>`, `WEBVTT`) or the content gate rejects them. Watch probes trust the (CLI-
built, untrusted) fixture through the **REAL Security window** via
`trustAndWatchAllViaUI(sid)` in `_ui.mjs` (the trust-all action-seam was retired —
seam discipline). That driver clicks "Trust this deck", then approves **every**
control the window offers — folder "Approve all …" bulk buttons AND per-row "Approve"
(a root-level / single file has only a per-row button; approving folders alone left
it gated — the #150 bug). Second windows (Security/Settings/Presenter) are all
drivable via WebDriver window handles; settle after `switchTo` before reading.

- **asset-trust-states-probe.mjs** — one deck through the whole matrix in one launch:
  untrusted → trust → trusted-but-unapproved-new-path → approve → revoke. Asserts a
  watched video's bytes follow disk exactly in the "watched" states and never in the
  others (zero reads when untrusted/unapproved/revoked).
- **asset-open-untrusted-probe.mjs** — opening an untrusted deck whose linked source
  changed while closed does ZERO reads (snapshot stays).
- **asset-open-trusted-probe.mjs** — opening a trusted deck reconciles the changed
  source on open, and proves trust persists across the reopen (token in deck + ledger
  in appData). Uses an svg image asset (headless WebKit hangs re-rendering a synthetic
  mp4 during init — a container artifact).
- **asset-approval-cleanup-probe.mjs** — ledger hygiene: relocating an asset re-points
  its approval in place; the old resolved path is dropped, leaving no orphan (asserts
  the raw ledger approvals via the `trustReport` seam). The delete/reconcile-on-save
  side is unit-covered (`trustStore.test.ts`).
- **asset-watch-warning-probe.mjs** — UX: the untrusted "files won't live-update" nudge
  in the asset inspector shows only when watching is on; toggling the deck's watch
  setting off hides it, on shows it again.
- **off-missing.mjs** — a missing source is flagged even when auto-reload is OFF, on a
  trusted deck (#74 ungating).
- The exhaustive content-gate matrix is a **unit** test: `src/lib/assetTypes.test.mjs`
  (every content family × extension; garbage; non-allowlisted extensions).

### Demo theme inheritance (#86) + text clipping (#79)

- **demo-theme-verify.mjs** — demos run **opaque-origin**, so the app can't reach
  their `contentDocument`. The demo **self-reports** its resolved `--eigendeck-*`
  vars + loaded font back over `postMessage`; the probe asserts they match the
  slide. Theme vars + `@font-face` are spliced in at mount, so a theme switch
  **re-mounts** the demo (in-demo state is lost) and it re-reports under the new
  theme.
- **demo-theme-scenario.mjs** — builds a 40-slide deck (10 `FONT_PACKAGES` × 4
  themes), full-bleed `fixtures/theme-probe-demo.html` per slide; asserts every
  `--eigendeck-*` color = the slide's theme AND the slide's font face loads
  (PASS 40/40). Self-contained (builds its own deck).
- **demo-theme-deck-verify.mjs** — opens an EXISTING deck and verifies each demo
  matches its slide's theme + font. Point `E2E_DECK` at
  `test-presentations/font-theme-matrix.eigendeck` (the committed fixture).
- **present-clip-probe.mjs** — #79 regression: a title that overflows its box is
  CLIPPED in present mode (rendered box computes `overflow:hidden` AND content
  genuinely exceeds the box). The deterministic markup guard is the
  `buildTextElementSvgMarkup` unit test (`src/components/TextElementSvg.test.ts`).
- **present-projector-probe.mjs** — the screen-share PRESENTER 2nd window
  (`eigendeck:screen-share-present` → `openPresenterWindow`) opens, renders the slide,
  and leaves the main window drivable. Proves the multi-window present path the
  `a1-present-*` probes dodge; the "2nd window crashes WebKitWebDriver" belief is stale.
- **card-render-probe.mjs** — Card (#132) render smoke: a themed Card fill
  (`boxTint` + `borderRadius` + `boxShadow`) must render its RESOLVED tint in the
  real WebKit webview across editor (#1), sidebar thumbnail (#7), present (#2), and
  the real `exportHtml()` pipeline (#4), on a light AND a dark theme
  (`e2e/fixtures/card-deck.json`). Computes the expected tint from the app's own
  `textBackgroundResolved`, asserts computed `background-color` per path, and drops
  editor/present PNGs to `PROBE_OUT`. Caught the editor dropping the tint (it used
  the tint-blind `textBackgroundCss`); the deterministic markup guard is
  `src/lib/cardRenderPaths.test.tsx`. Run:
  ```bash
  /tmp/el-target/debug/eigendeck-cli /tmp/card.eigendeck import json e2e/fixtures/card-deck.json
  PROBE=e2e/card-render-probe.mjs E2E_DECK=/tmp/card.eigendeck \
    PROBE_OUT=gitignore/card-e2e bash e2e/run-probe.sh   # -> CARD_PASS
  ```
- **color-token-probe.mjs** — live theme-relative color token (#132 follow-up): a
  foreground `color:'accent'` (text + arrow) and a cover `boxTint:'accent'` render as
  the slide theme's accent/wash in the REAL app AND **re-adapt when the theme changes
  at runtime** (`e2e/fixtures/color-token-deck.json`). Presents the slide, asserts
  text color / arrow stroke / cover fill follow the white accent, switches the slide
  to `dark` via the store seam, and asserts all three re-adapt to the dark accent
  (the live-token property a unit test can't prove); then the real `exportHtml()`
  carries the now-dark accent. Screenshots each theme. Static resolution is pinned by
  `src/lib/colorTokenRenderPaths.test.tsx`. Run:
  ```bash
  /tmp/el-target/debug/eigendeck-cli /tmp/token.eigendeck import json e2e/fixtures/color-token-deck.json
  PROBE=e2e/color-token-probe.mjs E2E_DECK=/tmp/token.eigendeck \
    PROBE_OUT=gitignore/color-token-e2e bash e2e/run-probe.sh   # -> TOKEN_PASS
  ```
- **font-default-probe.mjs** — font-resolution priority in the real app (deck-stored
  font > global default). Lato is the global default; example decks store PT Sans
  explicitly. Opens a deck and asserts the body text's computed `font-family` includes
  `E2E_EXPECT`. Run against both fixtures:
  ```bash
  eigendeck-cli /tmp/font-ptsans.eigendeck import json e2e/fixtures/font-ptsans-deck.json
  PROBE=e2e/font-default-probe.mjs E2E_DECK=/tmp/font-ptsans.eigendeck E2E_EXPECT="PT Sans" bash e2e/run-probe.sh
  eigendeck-cli /tmp/font-lato.eigendeck import json e2e/fixtures/font-lato-deck.json
  PROBE=e2e/font-default-probe.mjs E2E_DECK=/tmp/font-lato.eigendeck E2E_EXPECT="Lato" bash e2e/run-probe.sh
  ```
- **color-control-probe.mjs** — the unified `<ColorControl>` (#132 M2) driving the
  REAL inspector: picking the accent tint in Text Color writes the live token
  (`color:'accent'`), picking a fill tint on a cover writes `boxTint`, and the deck
  `customPalette` swatch now appears on the Background control (was missing). Asserts
  the click→store-write chain in WebKit and screenshots the inspector. jsdom
  characterization: `src/components/PropertiesPanel.colorControls.test.tsx`. Run:
  ```bash
  eigendeck-cli /tmp/ctrl.eigendeck import json e2e/fixtures/color-control-deck.json
  PROBE=e2e/color-control-probe.mjs E2E_DECK=/tmp/ctrl.eigendeck \
    PROBE_OUT=gitignore/color-control-e2e bash e2e/run-probe.sh   # -> CTRL_PASS
  ```
- **cover-card-probe.mjs** — inserting a Cover over a selected **card** (text with a
  box shadow) grows the mask past the shadow so it's hidden too; over a **shadowless**
  box it matches the bounds exactly. Drives the real insert HUD, asserts the new cover's
  position (`App.tsx` runInsert 'cover' + `boxShadowExtents`). Extent math unit:
  `src/lib/textStyle.test.mjs`. Run:
  ```bash
  eigendeck-cli /tmp/cover.eigendeck import json e2e/fixtures/cover-card-deck.json
  PROBE=e2e/cover-card-probe.mjs E2E_DECK=/tmp/cover.eigendeck bash e2e/run-probe.sh   # -> COVER_PASS
  ```
- **slide-delete-probe.mjs** — the sidebar "X" must CONFIRM before deleting a slide
  (the raw `window.confirm()` returned a truthy Promise under Tauri, so it deleted then
  showed the dialog). Drives the confirm via the `window.__eigendeckConfirm` one-shot:
  Cancel keeps all 3 slides, Confirm drops to 2. Run:
  ```bash
  eigendeck-cli /tmp/slidedel.eigendeck import json e2e/fixtures/slide-delete-deck.json
  PROBE=e2e/slide-delete-probe.mjs E2E_DECK=/tmp/slidedel.eigendeck bash e2e/run-probe.sh   # -> SLIDEDEL_PASS
  ```
- **present-cover-probe.mjs** — present mode must black out the page root so no light
  editor UI peeks behind the overlay (#133: a grey/white sliver at the bottom on dark
  slides when the cursor left the window and macOS overlay scrollbars retracted).
  Asserts `body.presenting` (bg `#000`, `overflow:hidden`) + the `.present-mode` overlay
  reaches the viewport edges, and that it's cleaned up on exit. Run:
  ```bash
  eigendeck-cli /tmp/slidedel.eigendeck import json e2e/fixtures/slide-delete-deck.json
  PROBE=e2e/present-cover-probe.mjs E2E_DECK=/tmp/slidedel.eigendeck bash e2e/run-probe.sh   # -> PRESENTCOVER_PASS
  ```
- **theme-persist-probe.mjs** — switching the DECK theme must COMMIT to the saved
  `.eigendeck`. The flush wrote `title`+`config` but not the `theme` row, and the
  change-detector ignored deck-theme changes, so a `setTheme()` was lost on reopen.
  Drives `setTheme('dark')` + `save()` via the seam, then inspects the saved file's
  `presentation.theme` row (white → dark). Run:
  ```bash
  eigendeck-cli /tmp/themesave.eigendeck import json e2e/fixtures/slide-delete-deck.json
  PROBE=e2e/theme-persist-probe.mjs E2E_DECK=/tmp/themesave.eigendeck bash e2e/run-probe.sh   # -> THEMESAVE_PASS
  ```
- **hud-remeasure-probe.mjs** — present mode fully unmounts the editor; on Escape the
  floating insert HUD remounts and its `--insert-hud-h` measurement must re-run, or the
  canvas keeps the fallback padding and the +Title/+Body chips overlap the slide (worst
  with the inspector open → chips wrap to extra rows). Asserts `--insert-hud-h` still
  matches the real HUD height after an inspector-on present→escape cycle. Run:
  ```bash
  eigendeck-cli /tmp/hud.eigendeck import json e2e/fixtures/slide-delete-deck.json
  PROBE=e2e/hud-remeasure-probe.mjs E2E_DECK=/tmp/hud.eigendeck bash e2e/run-probe.sh   # -> HUD_PASS
  ```
- **overflow-hunt.mjs** — audit (not pass/fail): walks a deck and reports text
  elements whose content overflows its box (surfaced the #95 cut-off risk).
- **deck-demos-render-probe.mjs** — opens a deck and asserts every demo /
  demo-piece MOUNTED (an `iframe.el-demo-frame` exists and isn't the "not a valid
  demo" block) and didn't crash (no bridge `demo-error`). Opaque origin blocks the
  parent from reading a demo's contentDocument, so content assertions move to a
  self-report over the bridge. Gated against the real talk decks (`magnetic-powers`,
  `local-networks`). With `E2E_EXPECT=<csv>` it asserts the demo self-reports the
  expected marker — used with the `hyphenpiece` fixture to prove **hyphenated
  demo-piece names route end-to-end (#44)**: the demo posts `FORCE-GRAPH-OK` only if
  `force-graph` wasn't truncated to `force`. (Detection-on-add is covered by the
  `extractDemoPieceNames` unit test.)

## Demo framerate regression (relay-fps-probe.mjs)

Measures a demo's rAF fps via `fixtures/fps-probe.html`. Catches the opaque-origin
**cross-origin rAF throttle**: WebKit caps rAF in cross-origin/sandboxed iframes,
so a demo drops from ~60 fps (same-origin, main) to ~30 fps (opaque, this branch).
Affects ALL animated demos (single + multi-part), not just the relay.

    # build a 1-demo deck from the fixture, then:
    PROBE=$PWD/e2e/relay-fps-probe.mjs E2E_DECK=/tmp/fps-solo.eigendeck \
      FPS_MIN=45 bash e2e/run-probe.sh
    # -> FPS_REGRESSION (exit 1) while the throttle stands; FPS_PASS once fixed.

NOT in the gating suite yet: it is RED until the throttle is addressed (see the
demo-platform framerate discussion). Same fixture also measures multi-part relay
throughput (controller fps + viewport received/sec).

## Notebook output isolation (nb-security-probe.mjs, docs/NOTEBOOK-ISOLATION.md)

Verifies the audit **C-1/C-2/C-5** fix end-to-end. `make_nb_security_deck.py`
builds a deck whose notebook (recorded outputs, no kernel needed) carries the
payloads: an INTERACTIVE `text/html` output (has `<script>`), a STATIC `text/html`
output (a table), and a MARKDOWN cell with `<img onerror=…>`. The probe asserts:

  1. the interactive output **ran** (interactivity survives) …
  2. … from a CONTAINED origin — accessing `window.top.__TAURI_INTERNALS__` throws
     (`tauri=blocked:SecurityError`), so the output can't reach Tauri;
  3. the markdown `<img onerror>` **never fired** (sanitized);
  4. DOM shape: interactive → `iframe.el-demo-frame` (`sandbox="allow-scripts"`),
     static → inline.

    python3 e2e/fixtures/make_nb_security_deck.py /tmp/nbsec.json
    /tmp/el-target/debug/eigendeck-cli /tmp/nbsec.eigendeck import json /tmp/nbsec.json
    PROBE=$PWD/e2e/nb-security-probe.mjs E2E_DECK=/tmp/nbsec.eigendeck bash e2e/run-probe.sh
    # -> NBSEC_PASS

Note: the payload defers its self-report (load + setTimeout) — a parse-time
`postMessage` from a freshly-mounted opaque iframe can be lost to the mount race
(real outputs like Plotly render at parse time and don't post to the parent, so
this is a probe artifact, not a functional issue).

## Demo internet block enforcement (netblock-probe.mjs, docs/CSP-AND-EGRESS.md)

Verifies the demo internet-block ENFORCEMENT. `make_netblock_deck.py` builds a deck
whose notebook (slide 1) has an interactive output that self-reports whether
`RTCPeerConnection` is gone and whether a `fetch` trips a `connect-src` CSP
violation. The probe flips the global `demoInternetAccess` pref OFF *before* the
notebook mounts (slide 0 is empty), then selects slide 1 and asserts the output
comes up with **WebRTC neutered** and the **`connect-src 'none'` lockdown
enforced** — while its inline script still runs (rendering unaffected).

    python3 e2e/fixtures/make_netblock_deck.py /tmp/netblock.json
    /tmp/el-target/debug/eigendeck-cli /tmp/netblock.eigendeck import json /tmp/netblock.json
    PROBE=$PWD/e2e/netblock-probe.mjs E2E_DECK=/tmp/netblock.eigendeck bash e2e/run-probe.sh
    # -> NETBLOCK_PASS

Note: the securitypolicyviolation fires async after the fetch, so the probe waits
for a report with cspBlocked set (the deferred sends carry it).

## Manifest-scoped egress (netmanifest-probe.mjs, docs/CSP-AND-EGRESS.md §2b)

Verifies that a demo is offline-by-default and reaches ONLY its declared hosts.
Internet stays ON (the probe does not flip the master switch). `make_netmanifest_deck.py`
builds a deck whose notebook (slide 1) output declares a manifest for
`allowed.example`, then fetches both the declared host and an undeclared
`blocked.example`, reporting which fetches tripped a `connect-src` violation. The
probe selects slide 1 and asserts the **undeclared host is blocked** while the
**declared host is allowed** by the injected scoped `connect-src` (declared ≠ granted).

    python3 e2e/fixtures/make_netmanifest_deck.py /tmp/netmanifest.json
    /tmp/el-target/debug/eigendeck-cli /tmp/netmanifest.eigendeck import json /tmp/netmanifest.json
    PROBE=$PWD/e2e/netmanifest-probe.mjs E2E_DECK=/tmp/netmanifest.eigendeck bash e2e/run-probe.sh
    # -> NETMANIFEST_PASS

## Raw HTML element (#137, src/lib/htmlElement.mjs)

The `html` element renders arbitrary markup in a sandboxed `<iframe srcdoc>` with
NO `allow-scripts` (zero JS) and an injected CSP that blocks all network (only
`data:` URIs + inline styles). The editor uses `sandbox="allow-same-origin"` (so
the parent can toggle contentEditable and probes can read `contentDocument`);
present / export / thumbnail use the fully-locked `sandbox=""`. All probes below
are gated in `run-all.sh` and build via `import_json` (fixtures in `fixtures/`).

- **html-element-probe.mjs** (`html-element-deck.json`) — the core: same-origin
  script-less editor iframe renders the authored markup + carries the CSP;
  double-click → contentEditable; HTML export emits a locked iframe;
  copy/paste + cut round-trip.
- **html-security-noscript-probe.mjs** (`html-security-deck.json`) — the
  high-value real-WebKit check jsdom can't do: the fixture embeds
  `<script>window.__pwned=1</script>`, `<img onerror=…>`, `<svg><script>`. Asserts
  NOTHING runs — parent AND frame `window.__pwned` unset, canary div has no
  `data-ran`/`data-onerror` — in the editor AND present mode (locked, opaque
  origin, `contentDocument` unreadable).
- **html-security-network-probe.mjs** (`html-network-deck.json`) — CSP blocks
  egress: a remote `<img>`/`<link>` fails (`complete && naturalWidth===0`) while a
  `data:` `<img>` loads (`naturalWidth>0`) — the block is at the CSP layer.
- **html-persist-probe.mjs** — edit `html`+`background` → `save()` → inspect the
  SAVED DB (`valid_to IS NULL`) for the new string, then reopen in a fresh session
  and confirm it re-renders.
- **html-inspector-probe.mjs** — drive the real `.properties-panel` Raw HTML
  `<textarea>` (native setter + `input` event) → store + srcdoc update; Background
  control → srcdoc `background:<color>`.
- **html-present-render-probe.mjs** — present mode renders a locked iframe
  (`sandbox=""`, no allow-scripts) with CSP + markup (present `/screenshot` hangs,
  so it captures via the seam best-effort).
- **html-thumbnail-probe.mjs** — the sidebar thumbnail renders the html element as
  a locked iframe — same isolation as present/export, no drift.
- **html-duplicate-delete-probe.mjs** — `duplicateSlide` carries the html element
  (markup+background, fresh slide); `deleteElement` removes it from the source
  slide only.
- **html-undo-redo-probe.mjs** — the REAL Cmd+Z / Cmd+Shift+Z keyboard path
  (`undoWithNav`/`redoWithNav`) reverts + restores an html edit.

## Performance regression checks (per-fix)

Guards against silent perf regressions (#115 preview pipeline, #153 op smoothness).
Timings are ENVIRONMENT-RELATIVE (slow xvfb, not a Mac) — the signal is the
**before/after delta on the same machine**, not the absolute number.

For each fix that touches rendering, the store, assets, demos, or the export/preview
paths, run BEFORE and AFTER and compare:

```bash
# on the fix's base (before) AND after the change, same machine:
TMP=$(mktemp -d); cp examples/graph-explorer.eigendeck "$TMP/d.eigendeck"; rm -f "$TMP"/d.eigendeck-*
PERF_RUNS=3 PROBE=$PWD/e2e/perf-probe.mjs E2E_DECK="$TMP/d.eigendeck" bash e2e/run-probe.sh | grep PERF_REPORT -A15
# demo smoothness (asserts an fps floor):
PROBE=$PWD/e2e/relay-fps-probe.mjs E2E_DECK=<fps deck> bash e2e/run-probe.sh
```

`perf-probe.mjs` reports median-of-N for: open→seam, seam→first-slide, all
thumbnails, and the common editing ops (switch slide, add text/image/slide, move
elements, undo/redo). A reference snapshot is `e2e/perf-baseline.json`. A clear jump
(>~25%) on a metric the fix could plausibly touch = investigate before merging.
Also run the full gate (`npm run test:e2e`) so no fix introduces a functional regression.

### Coverage

The instrumented run (`COVERAGE_INSTRUMENT=1`) collects real-WebKit line hits
from every probe through `src/lib/coverageBeacon.ts`. How it works, how to run
it, and what stays cold headlessly: `docs/e2e-coverage.md`.
