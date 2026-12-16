#!/bin/bash
# Gating e2e suite (Linux only). Runs each probe in the MANIFEST via run-probe.sh
# and exits non-zero if ANY probe fails — so `npm run test:e2e` is one command
# the release gate (and CI) can call. Each probe gets a FRESH temp HOME dir with
# its deck; the deck is either a COPY of a static source deck, or BUILT by a
# per-entry setup command (for fixtures that must be generated).
#
# Prereqs (see the eigendeck-e2e skill):
#   - E2E_APP built (default /tmp/el-target/debug/eigendeck)
#   - dist/ built with VITE_EIGENDECK_SEAM=1 npm run build
#   - eigendeck-cli built (for fixture setup commands) — CLI env var below
#
# MANIFEST entry format (pipe-separated, 4 fields):
#   "probe.mjs | deck | extra-env | setup-cmd"
#     probe.mjs   probe under e2e/
#     deck        if setup-cmd is EMPTY: a static source deck (path under repo
#                 root) that's COPIED into the temp HOME.
#                 if setup-cmd is PRESENT: just the BASENAME of the deck to build
#                 (e.g. fixture.eigendeck) — the setup command produces it.
#     extra-env   KEY=val ... passed to the probe (e.g. E2E_MODE=duplicate).
#                 May reference $DECK / $DECKDIR (the temp deck path / its dir).
#     setup-cmd   optional shell command that BUILDS the deck at $DECK. It runs
#                 with $DECK (target .eigendeck), $DECKDIR, $CLI, $ROOT in scope.
#
# Audit/diagnostic-only probes (no pass/fail assert, or non-deterministic) are
# intentionally NOT here — see e2e/README.md "Not yet gated".
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export E2E_APP="${E2E_APP:-/tmp/el-target/debug/eigendeck}"
# CLI that builds fixture decks from JSON (import json). Pick the first that exists.
CLI="${E2E_CLI:-}"
for c in "$CLI" /work/src-tauri/target/debug/eigendeck-cli /tmp/el-target/debug/eigendeck-cli "$ROOT/src-tauri/target/debug/eigendeck-cli"; do
  [ -n "$c" ] && [ -x "$c" ] && { CLI="$c"; break; }
done

[ -x "$E2E_APP" ] || { echo "FATAL: E2E_APP not executable: $E2E_APP — build it (see eigendeck-e2e skill)"; exit 2; }
[ -d "$ROOT/dist" ] || { echo "FATAL: dist/ missing — run: VITE_EIGENDECK_SEAM=1 npm run build"; exit 2; }
# Guard against a plain (seam-less) build: every probe would hang on waitSeam.
# Match the seam ASSIGNMENT (`.__eigendeck={…}`), NOT any `__eigendeck` occurrence:
# a plain (seam-less) `npm run build` still leaves stray `.__eigendeck` *reads*
# (type casts) in the bundle, so a bare `grep __eigendeck` FALSE-POSITIVES and the
# suite runs seam-less — every probe then times out on waitSeam while the frontend
# loads fine, which reads as "decks won't open." See the eigendeck-e2e skill.
grep -rq "__eigendeck={" "$ROOT/dist/assets" 2>/dev/null || {
  echo "FATAL: dist/ has no __eigendeck seam ASSIGNMENT — a plain 'npm run build' strips it."
  echo "       Rebuild with: VITE_EIGENDECK_SEAM=1 npm run build"; exit 2; }

# Helpers usable from setup-cmd: build a SQLite deck from a JSON the python
# builder emits. Usage: build_json <builder.py> <subcmd...>
EXFIX="$ROOT/e2e/fixtures"
# shellcheck disable=SC2317
import_json() { "$CLI" "$DECK" import json "$1" >/dev/null; }
# Build a clean single-slide, no-element deck at $DECK. Used by every editor /
# asset / video probe that asserts exact slide[0] contents or a save→reopen round
# trip — a committed example deck (with pre-existing elements + stripped history)
# breaks those assertions.
# shellcheck disable=SC2317
build_empty() { python3 "$EXFIX/make_e2e_decks.py" empty "$DECKDIR/empty.json" >/dev/null && import_json "$DECKDIR/empty.json"; }
EMPTY='build_empty'

MANIFEST=(
  # ── already-working entries (static example/fixture decks) ───────────────
  "present-clip-probe.mjs|examples/intro-slide.eigendeck||"
  "present-navkey-probe.mjs|navkey.eigendeck||import_json \$EXFIX/internal-paste-deck.json"   # #155 present nav-key message routing (demo-swallowed Space/arrows)
  "present-html-interactive-navkey-probe.mjs|htmlint.eigendeck||import_json \$ROOT/e2e/fixtures/html-interactive-deck.json"   # #155 CAVEAT: interactive html iframe is script-less + forwarder-less (nav keys swallowed) — regression guard
  "present-theme-parity-probe.mjs|examples/intro-slide.eigendeck||"
  "present-projector-probe.mjs|examples/intro-slide.eigendeck||"
  "window-create-probe.mjs|examples/intro-slide.eigendeck||"   # #213 opening an app window must not stall (tao portal theme lookup)
  "multiwindow-open-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK; cp \$ROOT/examples/graph-explorer.eigendeck \$DECKDIR/b.eigendeck; cp \$ROOT/examples/welcome.eigendeck \$DECKDIR/c.eigendeck"   # #36 each deck in its own window (MW-1, MW-2, MW-3)
  "multiwindow-quit-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK; cp \$ROOT/examples/graph-explorer.eigendeck \$DECKDIR/b.eigendeck"   # #36 close and quit each deck window on its own (MW-17, MW-49)
  "multiwindow-menu-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK; cp \$ROOT/examples/graph-explorer.eigendeck \$DECKDIR/b.eigendeck"   # #36 menu items act on the front deck window only (MW-13)
  "multiwindow-present-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK; cp \$ROOT/examples/graph-explorer.eigendeck \$DECKDIR/b.eigendeck"   # #36 one deck presents at a time (MW-12, MW-44)
  "multiwindow-security-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK; cp \$ROOT/examples/graph-explorer.eigendeck \$DECKDIR/b.eigendeck"   # #36 one Security window per deck, titled with its deck (MW-15)
  "multiwindow-new-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK"   # #231 New Project opens a new window unless this window may be replaced
  "menu-undo-probe.mjs|a.eigendeck||cp \$ROOT/examples/intro-slide.eigendeck \$DECK"   # #228 Edit > Undo and Redo act on the typing or the deck, like other apps
  "multiwindow-paste-probe.mjs|imglink.eigendeck||import_json $EXFIX/image-link-deck.json; \"$CLI\" \$DECKDIR/b.eigendeck import json $EXFIX/caret-paste-deck.json >/dev/null"   # native clipboard: pin cross-window image bytes (CP-21) and independent copies (CP-48)
  "typeset-math-probe.mjs|typeset-math.eigendeck||import_json \$ROOT/e2e/fixtures/typeset-math-deck.json"   # #208 Typeset math setting + \\$ escape: editor, inspector, present, export
  # #134 present-mode VISUAL check via the in-app seam capture (captureElement),
  # NOT WebDriver /screenshot which hangs in headless present. Asserts non-blank pixels.
  "present-visual-probe.mjs|present-visual.eigendeck||import_json \$ROOT/e2e/fixtures/present-visual-deck.json"
  "demo-theme-verify.mjs|examples/graph-explorer.eigendeck||"
  "demo-theme-scenario.mjs|examples/intro-slide.eigendeck||"
  "demo-theme-deck-verify.mjs|test-presentations/font-theme-matrix.eigendeck||"
  "demo-theme-recapture-probe.mjs|examples/intro-slide.eigendeck||"
  "import-html-probe.mjs|examples/intro-slide.eigendeck||"   # #164 export->import round-trip (Unicode)
  "welcome-roundtrip-probe.mjs|examples/welcome.eigendeck||"   # HTML export->import restores assets (single-store)
  "export-print-layer-probe.mjs|examples/intro-slide.eigendeck||"   # #109 interactive HTML export embeds a printable inch-based print layer
  "export-print-demo-probe.mjs|printdemo.eigendeck||python3 $EXFIX/make_e2e_decks.py printdemo \$DECKDIR/pd.json; import_json \$DECKDIR/pd.json"   # #109 print layer doesn't break the LIVE demo/html/notebook in the interactive export
  "present-no-tooltip-probe.mjs|notooltip.eigendeck||python3 $EXFIX/make_e2e_decks.py printdemo \$DECKDIR/pd.json; import_json \$DECKDIR/pd.json"   # #203 nothing in the presenter carries a title (hover tooltip)
  "snapshot-command-probe.mjs|examples/graph-explorer.eigendeck||"   # Generate Missing Snapshots flips through + re-caches a live-element preview
  "element-fidelity-probe.mjs|examples/welcome.eigendeck||"   # every element PROPERTY survives import (asset types)
  "element-fidelity-probe.mjs|all-elements.eigendeck||import_json $ROOT/e2e/fixtures/all-elements-deck.json"   # video/html/cover/rich-text/arrow
  "element-fidelity-probe.mjs|stylematrix.eigendeck||python3 $EXFIX/make_style_matrix_deck.py \$DECKDIR/sm.json; import_json \$DECKDIR/sm.json"   # every export-matrix STYLE round-trips
  "demo-preview-bg-probe.mjs|examples/intro-slide.eigendeck||"

  # ── editor / store correctness (clean empty deck; probes self-build) ─────
  "sync-orphan-probe.mjs|examples/intro-slide.eigendeck||"
  "backspace-sidebar-probe.mjs|examples/intro-slide.eigendeck||"
  "fontsize-probe.mjs|empty.eigendeck||$EMPTY"
  "group-probe.mjs|empty.eigendeck||$EMPTY"
  "kitchensink.mjs|empty.eigendeck||$EMPTY"
  "redo-probe.mjs|empty.eigendeck||$EMPTY"
  "undo-probe.mjs|empty.eigendeck||$EMPTY"
  "undo-nav-probe.mjs|empty.eigendeck||$EMPTY"
  "undo-seed-history-probe.mjs|empty.eigendeck||$EMPTY"
  "text-undo-probe.mjs|empty.eigendeck||$EMPTY"
  "text-edit-newslide-probe.mjs|textedit.eigendeck||import_json \$ROOT/e2e/fixtures/text-edit-deck.json"   # #177 CRITICAL: in-progress text edit survives New Slide (commit-after-slide-change)
  "text-edit-crosselement-probe.mjs|xedit.eigendeck||import_json \$ROOT/e2e/fixtures/text-edit-two-deck.json"   # text edit survives double-clicking STRAIGHT into another text box (defer commit off the gesture)
  "snap-grid-probe.mjs|empty.eigendeck||$EMPTY"
  # title-shift-probe is NOT gated — see e2e/README.md "Not yet gated"
  # (headless SVG glyph-geometry measurement reads null in this WebKit build).
  "zorder-probe.mjs|empty.eigendeck||$EMPTY"
  "insert-dup-keys-probe.mjs|empty.eigendeck||$EMPTY"   
  "paste-text-probe.mjs|empty.eigendeck||$EMPTY"   # #161 paste plain/styled text → text element (color kept, font-size dropped)
  "paste-file-probe.mjs|empty.eigendeck||$EMPTY"   # #160 paste a copied FILE (uri-list) → insert as an image asset
  # editor-paste: drives SlideEditor's ~470-line handlePaste block via synthetic
  # ClipboardEvents and asserts hard that each vector inserts the right element —
  # an image FILE (insertPastedAsset), a rich HTML block that screenshots to a PNG
  # (insertRichHtmlScreenshot/captureHtmlToPng), text/uri-list +
  # x-special/gnome-copied-files file-urls (insertPastedFilePaths), and plain text —
  # plus a canvas marquee and a no-uncaught-error sentinel.
  "editor-paste-probe.mjs|empty.eigendeck||$EMPTY"
  "internal-paste-probe.mjs|ip.eigendeck||import_json $EXFIX/internal-paste-deck.json"   # copy/paste redesign: private-flavor round-trip + stale guard
  "demo-copypaste-probe.mjs|dcp.eigendeck||import_json $EXFIX/internal-paste-deck.json"   # #188 demo copy->paste->render logic (NOT the keyboard/iframe-focus path)
  "image-link-probe.mjs|imglink.eigendeck||import_json $EXFIX/image-link-deck.json"   # copy/paste redesign: image copy -> paste + cross-slide link
  "caret-double-paste-probe.mjs|caret-paste.eigendeck||import_json $EXFIX/caret-paste-deck.json"   # editing + paste must NOT create a canvas element (double-paste guard)
  "paste-regression-probe.mjs|imglink.eigendeck|E2E_MODE=image|import_json $EXFIX/image-link-deck.json"   # native clipboard: pin same-deck image paste (CP-19) and multi Cmd+D (CP-41)
  "context-menu-clipboard-probe.mjs|ctxclip.eigendeck||import_json $EXFIX/internal-paste-deck.json"   # native clipboard: right-click Cut, Copy and Paste use the real clipboard (#233)
  "paste-slide-while-editing-probe.mjs|pwe.eigendeck||import_json $EXFIX/internal-paste-deck.json"   # native clipboard: a slide pasted while editing text, and undo back into the box
  "slide-drag-copy-probe.mjs|slidedrag.eigendeck||import_json $EXFIX/slide-drag-deck.json"   # Option-drag copies a slide; a plain drag reorders (CP-47)
  "slide-drag-between-decks-probe.mjs|slidedrag.eigendeck||import_json $EXFIX/slide-drag-deck.json; \"$CLI\" \$DECKDIR/b.eigendeck import json $EXFIX/caret-paste-deck.json >/dev/null"   # dragging a slide into another deck window brings its assets
  "preamble-thumbnail-probe.mjs|pthumb.eigendeck||import_json $EXFIX/preamble-thumb-deck.json"   # #236 a preamble change re-renders the slide list thumbnails
  "testmcp-smoke-probe.mjs|imglink.eigendeck|EIGENDECK_TEST_MCP=47911:e2etoken-abcdef|import_json $EXFIX/image-link-deck.json"   # the debug-only test MCP server answers in the real app
  "paste-regression-probe.mjs|caret-paste.eigendeck|E2E_MODE=text|import_json $EXFIX/caret-paste-deck.json"   # native clipboard: pin paste at the caret (CP-36) and Cmd+Shift+V (CP-40)
  "styling-roundtrip.mjs|empty.eigendeck||$EMPTY"
  "sync-badge-reopen-probe.mjs|empty.eigendeck||$EMPTY"

  # ── asset missing / relocate (empty deck under HOME; probe writes files) ─
  "asset-missing-probe.mjs|empty.eigendeck||$EMPTY"
  "asset-relocate-offset-probe.mjs|empty.eigendeck||$EMPTY"
  "off-missing.mjs|empty.eigendeck||$EMPTY"
  # ── asset-security spec conformance (trusted/untrusted × approved × watched) ─
  "asset-trust-states-probe.mjs|empty.eigendeck||$EMPTY"
  "asset-open-untrusted-probe.mjs|empty.eigendeck||$EMPTY"
  "asset-open-trusted-probe.mjs|empty.eigendeck||$EMPTY"
  "asset-watch-warning-probe.mjs|empty.eigendeck||$EMPTY"
  "asset-durability-probe.mjs|empty.eigendeck||$EMPTY"          # #190 an explicit Save checkpoints the WAL → reload is sync-safe in the MAIN file
  "asset-durability-close-probe.mjs|empty.eigendeck||$EMPTY"    # #190 a graceful save+close persists a watched-asset reload (v2), reopen shows v2
  "security-actions-probe.mjs|empty.eigendeck||$EMPTY"
  # REAL second-window trust: drives the actual Security window (window-handle
  # switch) + clicks the real "Trust this deck" button — NOT the trust seam — and
  # asserts trust reaches + persists on the MAIN deck. Catches the trust-
  # persistence bug the seam-based probes structurally could not (seam discipline).
  "security-window-trust-probe.mjs|empty.eigendeck||$EMPTY"
  "settings-window-probe.mjs|examples/intro-slide.eigendeck||"
  "keyboard-shortcuts-probe.mjs|examples/intro-slide.eigendeck||"
  "context-menu-target-probe.mjs|examples/intro-slide.eigendeck||"
  # interaction-exercise: drives the REAL UI (genuine pointer gestures, per-type
  # inspector sections, the right-click context menu, the text toolbar, the
  # Settings/Security windows) and asserts hard: a pointer drag moves an element,
  # the resize handle changes its w/h, context-menu Bring to Front STRICTLY raises
  # z-order, menu Delete removes an element, and canvas Add Body inserts one. The
  # optional inspector buttons, the text toolbar, and the Settings/Security window
  # content stay soft.
  "interaction-exercise-probe.mjs|ix.eigendeck||python3 $EXFIX/make_interaction_deck.py \$DECKDIR/ix.json; import_json \$DECKDIR/ix.json"
  # user-journey: fires the REAL native-menu router via emitted menu-events and
  # asserts hard: slide new/dup/delete change the count, all 10 dialog-free inserts
  # add an element, present enter/advance/exit, the toolbar:action/field listeners,
  # and a menu `save` that writes the deck (WAL-sidecar mtime bump) and round-trips
  # title + slide count through a fresh session. Window-openers, pickers and
  # screen-share are soft (menu-event delivery degrades once secondary windows exist).
  "user-journey-probe.mjs|journey.eigendeck||python3 $EXFIX/make_journey_deck.py \$DECKDIR/journey.json; import_json \$DECKDIR/journey.json"
  # deep-editor-gestures: drives the COLD keyboard + multi-select + group-drag +
  # snap paths and asserts hard: keyboard nudge deltas (1px / 10px, all four
  # directions), z-order to-top/bottom, Cmd+A select-all → real-pointer GROUP drag
  # (moveElementsBy) + group nudge co-move, and keyboard delete (single + multi)
  # removes. Shift-click additive select, the resize handle and a snap-to-grid drag
  # stay soft. Targets App.tsx keydown branches + SlideElementRenderer's DraggableBox.
  "deep-editor-gestures-probe.mjs|de.eigendeck||python3 $EXFIX/make_deep_editor_deck.py \$DECKDIR/de.json; import_json \$DECKDIR/de.json"
  # asset-layer: mounts AssetSection for a stored raster asset and asserts hard: the
  # AssetSection body renders (source / versions / usage), the svg element renders
  # an <img>, the pdf element renders via pdfium when the dylib is present, and the
  # MISSING asset shows "Not yet stored" + a canvas placeholder (no <img>). The
  # version-row hover preview, the resize-to-image box change, and the #74
  # missing-source banner (absent on an untrusted deck by design) stay soft.
  "asset-layer-probe.mjs|al.eigendeck||python3 $EXFIX/make_asset_layer_deck.py \$DECKDIR/al.json; import_json \$DECKDIR/al.json"
  "demo-mount-gate-probe.mjs|empty.eigendeck||$EMPTY"

  # ── sync / link / promote round-trips (built fixture decks) ─────────────
  "roundtrip-probe.mjs|rt.eigendeck|E2E_MODE=linkpromote|python3 $EXFIX/make_roundtrip_decks.py ab \$DECKDIR/rt.json; import_json \$DECKDIR/rt.json"
  "roundtrip-probe.mjs|rt.eigendeck|E2E_MODE=duplicate|python3 $EXFIX/make_roundtrip_decks.py a \$DECKDIR/rt.json; import_json \$DECKDIR/rt.json"
  "roundtrip-reload-probe.mjs|rt.eigendeck|E2E_MODE=linkpromote|python3 $EXFIX/make_roundtrip_decks.py ab \$DECKDIR/rt.json; import_json \$DECKDIR/rt.json"
  "roundtrip-reload-probe.mjs|rt.eigendeck|E2E_MODE=duplicate|python3 $EXFIX/make_roundtrip_decks.py a \$DECKDIR/rt.json; import_json \$DECKDIR/rt.json"

  # ── notebook link/promote/free/resync (link-conflict fixture: nb1=MARK_A
  #    slide1, nb2=MARK_B slide2) ────────────────────────────────────────
  "link-smoke.mjs|lc.eigendeck||python3 $EXFIX/make_link_conflict_deck.py \$DECKDIR/lc.json; import_json \$DECKDIR/lc.json"
  "promote-chooser-probe.mjs|lc.eigendeck||python3 $EXFIX/make_link_conflict_deck.py \$DECKDIR/lc.json; import_json \$DECKDIR/lc.json"
  "nb-promote-reload.mjs|lc.eigendeck||python3 $EXFIX/make_link_conflict_deck.py \$DECKDIR/lc.json; import_json \$DECKDIR/lc.json"
  # resync + free-animate DUPLICATE the slide themselves → need a SOLO (one-slide,
  # nb1=MARK_A) deck, not the two-slide link-conflict deck.
  "resync-position-probe.mjs|solo.eigendeck||python3 $EXFIX/make_e2e_decks.py solo \$DECKDIR/solo.json; import_json \$DECKDIR/solo.json"
  "free-animate-reload-probe.mjs|solo.eigendeck|E2E_MODE=samesession|python3 $EXFIX/make_e2e_decks.py solo \$DECKDIR/solo.json; import_json \$DECKDIR/solo.json"
  "free-animate-reload-probe.mjs|solo.eigendeck|E2E_MODE=settled|python3 $EXFIX/make_e2e_decks.py solo \$DECKDIR/solo.json; import_json \$DECKDIR/solo.json"
  # Durability: an unsync must reach disk NOW (flushSyncLinkNow), not on the 1s
  # autosave debounce — else a fast/non-graceful close loses it and, since sync is
  # DERIVED, it silently reverts. nosave = quit inside the window (regression guard
  # for the fix); settled = wait for the debounce (control).
  "sync-durability-probe.mjs|syncgroup.eigendeck|E2E_MODE=nosave|python3 $EXFIX/make_e2e_decks.py syncgroup \$DECKDIR/syncgroup.json; import_json \$DECKDIR/syncgroup.json"
  "sync-durability-probe.mjs|syncgroup.eigendeck|E2E_MODE=settled|python3 $EXFIX/make_e2e_decks.py syncgroup \$DECKDIR/syncgroup.json; import_json \$DECKDIR/syncgroup.json"
  # Sync/link persistence bugs (.claude/notes/sync-link-hunt-2026-09-24.md). These are OPEN
  # bugs, so these entries FAIL until the persistence redesign fixes them (E2E_EXPECT=clean).
  "sync-durability-probe.mjs|syncgroup.eigendeck|E2E_MODE=mainfile|python3 $EXFIX/make_e2e_decks.py syncgroup \$DECKDIR/syncgroup.json; import_json \$DECKDIR/syncgroup.json"   # #200 free stays in the WAL: main file still synced
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=L1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 L1: dup slide, delete ORIGINAL slide, edit copy: edit lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=L3 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 L3: dup, delete original element, move copy: move lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=L4 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 L4: dup, delete original element, delete copy: copy resurrects
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=L5 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 L5: dup, delete original element, reorder copy: order lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=F2 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 F2: dup, free ORIGINAL, edit copy: edit lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=F3 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 F3: dup, free original, resync, edit: edit lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=D1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #194 D1: move original then free it within 1s: move lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=C1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 C1: delete element + Cmd+Z: duplicated and synced on reopen
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=C2 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 C2: delete slide + Cmd+Z: slide doubled on reopen
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=C3 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 C3: delete, autosave, Cmd+Z: duplicate current row
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=C4 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 C4: delete element, Cmd+Z, Cmd+Shift+Z: delete lost
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=C5 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 C5: delete slide, Cmd+Z, Cmd+Shift+Z: delete lost
  "sync-hunt-probe.mjs|syncgroup.eigendeck|E2E_MODE=FUR E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 FUR: free, Cmd+Z, Cmd+Shift+Z: duplicate current row
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=U2 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #195 #199 U2: dup, free copy, Cmd+Z x2: original comes back synced
  "sync-hunt-probe.mjs|syncgroup.eigendeck|E2E_MODE=A1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #196 A1: unlink one synced instance: link comes back
  "sync-hunt-probe.mjs|syncgroup.eigendeck|E2E_MODE=B1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #196 B1: paste synced clip onto a slide holding the group: copy dropped
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=P1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #196 P1: copy synced, edit group, paste: stale content
  "sync-hunt-probe.mjs|linked.eigendeck|E2E_MODE=R1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #196 R1: promote with two link members on one slide: duplicate ids
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=U1 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #196 U1: paste synced clip after undoing the dup: original synced
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=U3 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #196 U3: paste synced clip after deleting the dup: original synced
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=Z2 E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #197 Z2: delete then add: stacking order flips on reopen
  "sync-hunt-probe.mjs|solo.eigendeck|E2E_MODE=IDX E2E_EXPECT=clean|node \$ROOT/e2e/sync-hunt-fixtures.mjs \$DECKDIR \$CLI"   # #201 IDX: undo a duplicate of the last slide: index out of range

  # ── notebook overlay / share / watch / copy-paste / export (built) ──────
  "notebook-reload-shared-probe.mjs|shared.eigendeck||python3 $EXFIX/make_e2e_decks.py shared \$DECKDIR/d.json; import_json \$DECKDIR/d.json"
  "copypaste-reload.mjs|copypaste.eigendeck||python3 $EXFIX/make_e2e_decks.py copypaste \$DECKDIR/d.json; import_json \$DECKDIR/d.json"
  "export-notebook-probe.mjs|export.eigendeck||python3 $EXFIX/make_e2e_decks.py export \$DECKDIR/d.json; import_json \$DECKDIR/d.json"
  "export-image-deck-probe.mjs|examples/intro-slide.eigendeck||"
  # #123: a committed source edit must survive a deck save WITHIN the overlay's
  # 800ms flush debounce + a hard close (regression guard for the data-loss race;
  # kernel-free — edits + blurs to commit, never runs a cell).
  "nb-overlay-save-flush-probe.mjs|saveflush.eigendeck||python3 $EXFIX/make_live_nb_deck.py \$DECKDIR/saveflush.json; import_json \$DECKDIR/saveflush.json"
  # notebook-watch-takecontrol is NOT gated — see e2e/README.md "Not yet gated"
  # (real fs-watch depends on the per-user auto-reload preference run-probe wipes).
  # nb-live-run-persist (the only probe that boots a REAL jupyter kernel) is
  # appended conditionally just below — it's non-hermetic (needs uv), so it can't
  # live in the always-on list.

  # ── video (codec-INDEPENDENT: round-trip + byte-level file/caption watch) ─
  # #152 YouTube loopback shim: the Rust server's security hardening (id/Host/
  # token/method allowlists, no-CORS, CSP/nosniff), driven against the REAL app.
  "youtube-shim-probe.mjs|examples/intro-slide.eigendeck||"
  "video-roundtrip-probe.mjs|empty.eigendeck||$EMPTY"
  "video-watch-probe.mjs|empty.eigendeck||$EMPTY"
  "video-captions-watch-probe.mjs|empty.eigendeck||$EMPTY"

  # ── video (codec-DEPENDENT: need GStreamer plugins; present in this env) ──
  "video-decode-probe.mjs|empty.eigendeck||$EMPTY"
  "video-playback-probe.mjs|empty.eigendeck||$EMPTY"

  # ── demo rendering: the real talk-deck demos actually load/render, + #44
  #    hyphenated demo-piece names route end-to-end (truncation → UNMATCHED) ──
  "deck-demos-render-probe.mjs|examples/magnetic-powers.eigendeck||"
  "deck-demos-render-probe.mjs|examples/local-networks.eigendeck||"
  "deck-demos-render-probe.mjs|hp.eigendeck|E2E_EXPECT=FORCE-GRAPH-OK,BAR-CHART-2-OK|python3 $EXFIX/make_e2e_decks.py hyphenpiece \$DECKDIR/hp.json; import_json \$DECKDIR/hp.json"

  # ── visual: themed Card fill (#132), the live 'accent' color token + cover
  #    tint (re-adapts on theme change), and font-resolution priority ──────────
  "card-render-probe.mjs|card.eigendeck||import_json \$ROOT/e2e/fixtures/card-deck.json"
  "color-token-probe.mjs|token.eigendeck||import_json \$ROOT/e2e/fixtures/color-token-deck.json"
  "font-default-probe.mjs|font-ptsans.eigendeck|E2E_EXPECT=ptsans|import_json \$ROOT/e2e/fixtures/font-ptsans-deck.json"
  "font-default-probe.mjs|font-lato.eigendeck|E2E_EXPECT=lato|import_json \$ROOT/e2e/fixtures/font-lato-deck.json"
  "color-control-probe.mjs|ctrl.eigendeck||import_json \$ROOT/e2e/fixtures/color-control-deck.json"
  "cover-card-probe.mjs|cover.eigendeck||import_json \$ROOT/e2e/fixtures/cover-card-deck.json"
  # #95 editor cut-off badge: overflowing text shows it, fitting text doesn't
  # (jsdom can't measure overflow, so this needs the real rig).
  "text-overflow-probe.mjs|overflow.eigendeck||import_json \$ROOT/e2e/fixtures/overflow-text-deck.json"
  # #136 right-click context menu opens for every element type, incl. the html
  # iframe (whose overlay could swallow contextmenu). Real right-click via WebDriver.
  "context-menu-elements-probe.mjs|ctxmenu.eigendeck||import_json \$ROOT/e2e/fixtures/contextmenu-deck.json"
  # #158 Google Slides image paste: image embedded in text/html (<img data:> in a
  # <b docs-internal-guid>), no image on the clipboard → must still insert an image.
  "gslides-paste-probe.mjs|gslides.eigendeck||import_json \$ROOT/e2e/fixtures/gslides-paste-deck.json"
  # #135 footer: presence/absence (per-slide omitFooter) + deck footerFont across
  # editor, present, and HTML export (print path covered by exportMatrix units).
  "footer-probe.mjs|footer.eigendeck||import_json \$ROOT/e2e/fixtures/footer-deck.json"
  "slide-delete-probe.mjs|slidedel.eigendeck||import_json \$ROOT/e2e/fixtures/slide-delete-deck.json"
  "present-cover-probe.mjs|slidedel.eigendeck||import_json \$ROOT/e2e/fixtures/slide-delete-deck.json"
  "theme-persist-probe.mjs|themesave.eigendeck||import_json \$ROOT/e2e/fixtures/slide-delete-deck.json"
  "hud-remeasure-probe.mjs|hud.eigendeck||import_json \$ROOT/e2e/fixtures/slide-delete-deck.json"
  "a1-present-midedit-loss-probe.mjs|a1mid.eigendeck||import_json \$ROOT/e2e/fixtures/a1-present-lifecycle-deck.json"
  "a4-image-visuals.mjs|a4img.eigendeck||python3 $EXFIX/make_a4_image_deck.py \$DECKDIR/a4img.json; import_json \$DECKDIR/a4img.json"
  "a1-speaker-stale-flag-probe.mjs|a1life.eigendeck||import_json \$ROOT/e2e/fixtures/a1-present-lifecycle-deck.json"
  "a1-present-escape-invariants-probe.mjs|a1life.eigendeck||import_json \$ROOT/e2e/fixtures/a1-present-lifecycle-deck.json"
  "a1-present-render-nav-probe.mjs|a1life.eigendeck||import_json \$ROOT/e2e/fixtures/a1-present-lifecycle-deck.json"
  "a1-present-startslide-repeat-probe.mjs|a1life.eigendeck||import_json \$ROOT/e2e/fixtures/a1-present-lifecycle-deck.json"
  "a2-config-slide.mjs|a2cfg.eigendeck||import_json \$ROOT/e2e/fixtures/a2-cfg-deck.json"
  "a2-elprops.mjs|a2el.eigendeck||import_json \$ROOT/e2e/fixtures/a2-elprops-deck.json"
  "a2-undo.mjs|a2undo.eigendeck||import_json \$ROOT/e2e/fixtures/a2-undo-deck.json"
  "a2-clear-props.mjs|a2clear.eigendeck||import_json \$ROOT/e2e/fixtures/a2-clear-deck.json"
  "a4-arrow-visuals.mjs|a4arrow.eigendeck||import_json \$ROOT/e2e/fixtures/a4-arrowvis-deck.json"
  "arrow-spline-probe.mjs|arrspline.eigendeck||import_json \$ROOT/e2e/fixtures/arrow-spline-deck.json"
  "html-element-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  # #137 raw-HTML element — security + all render/output paths in REAL WebKit.
  # The two security probes are the high-value ones jsdom cannot do: no-script
  # (script/onerror never fire, parent+frame uncompromised) and no-egress (CSP
  # blocks remote img/link while data: loads). Then persistence round-trip,
  # inspector textarea + background, present/thumbnail lock, duplicate/delete,
  # undo/redo.
  "html-security-noscript-probe.mjs|htmlsec.eigendeck||import_json \$ROOT/e2e/fixtures/html-security-deck.json"
  "html-security-network-probe.mjs|htmlnet.eigendeck||import_json \$ROOT/e2e/fixtures/html-network-deck.json"
  "html-persist-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  "html-inspector-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  "html-present-render-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  "html-thumbnail-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  "html-duplicate-delete-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  "html-undo-redo-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  # undo captured for the REAL edit UIs (Inspector textarea + in-canvas contentEditable),
  # not just a store-level updateElement.
  "html-ui-undo-probe.mjs|htmlel.eigendeck||import_json \$ROOT/e2e/fixtures/html-element-deck.json"
  # opt-in `interactive` flag: a pure-CSS radio/:checked thermometer is clickable
  # in the editor interact-mode + present (pointer-events plumbing), no JavaScript.
  "html-interactive-probe.mjs|htmlint.eigendeck||import_json \$ROOT/e2e/fixtures/html-interactive-deck.json"
  # regression: a deck with NO config block must still present (PresentMode defaults
  # 1920×1080; without it the stage collapsed to 0×0 → present showed nothing).
  "html-present-stage-probe.mjs|htmlnc.eigendeck||import_json \$ROOT/e2e/fixtures/html-noconfig-deck.json"
  "a4-text-cover.mjs|a4txt.eigendeck||import_json \$ROOT/e2e/fixtures/a4-textcover-deck.json"
  "a3-output-themes.mjs|a3out.eigendeck||python3 $EXFIX/make_a3_output_deck.py dark \$DECKDIR/a3out.json; import_json \$DECKDIR/a3out.json"
  "a3-discard-reload.mjs|a3ov.eigendeck||python3 $EXFIX/make_overlay_deck.py single \$DECKDIR/a3ov.json; import_json \$DECKDIR/a3ov.json"
  # Text with middle/bottom vertical-align must NOT shift on double-click-to-edit.
  # Regression guard for the border+box-sizing geometry fix (chrome → inset outline).
  "valign-edit-shift-probe.mjs|valign.eigendeck||import_json \$ROOT/e2e/fixtures/valign-shift-deck.json"
)

# Live-kernel probes run as part of the DEFAULT suite (maintainer's call) — they
# boot a REAL jupyter kernel and drive the live path across languages (python + R).
# They're non-hermetic (need uv, and R needs IRkernel), so a language is skipped
# with a note when its tooling is absent rather than failing a bare box. Disable
# them entirely with E2E_NO_LIVE_JUPYTER=1. See e2e/_live-kernels.sh.

pass=0; fail=0; failed=()
for entry in "${MANIFEST[@]}"; do
  IFS='|' read -r probe deck extra setup <<< "$entry"
  # Optional E2E_FILTER (regex) to run a SUBSET — the full suite is long, so CI /
  # local verification can chunk it (e.g. E2E_FILTER='undo|redo|video').
  if [ -n "${E2E_FILTER:-}" ] && ! printf '%s' "$probe" | grep -Eq "$E2E_FILTER"; then continue; fi
  [ -f "$ROOT/e2e/$probe" ] || { echo "✗ $probe — probe file missing"; fail=$((fail+1)); failed+=("$probe"); continue; }
  tmpdir="$(mktemp -d)"
  export DECKDIR="$tmpdir"
  export DECK="$tmpdir/$(basename "$deck")"

  if [ -n "$setup" ]; then
    [ -x "$CLI" ] || { echo "✗ $probe — eigendeck-cli not found (set E2E_CLI)"; fail=$((fail+1)); failed+=("$probe ($extra)"); rm -rf "$tmpdir"; continue; }
    if ! eval "$setup" >/tmp/e2e-setup.log 2>&1; then
      echo "✗ $probe — fixture setup failed:"; tail -5 /tmp/e2e-setup.log; fail=$((fail+1)); failed+=("$probe ($extra)"); rm -rf "$tmpdir"; continue
    fi
    [ -f "$DECK" ] || { echo "✗ $probe — setup did not produce $DECK"; fail=$((fail+1)); failed+=("$probe ($extra)"); rm -rf "$tmpdir"; continue; }
  else
    [ -f "$ROOT/$deck" ] || { echo "✗ $probe — source deck missing: $deck"; fail=$((fail+1)); failed+=("$probe"); rm -rf "$tmpdir"; continue; }
    cp "$ROOT/$deck" "$DECK"
  fi
  rm -f "$DECK-wal" "$DECK-shm"
  # Keep a pristine copy: probes EDIT and save their deck, so every attempt below
  # must start from the fixture, not from the previous attempt's leftovers.
  # (Reusing the edited deck let a deterministic failure "pass" on the retry.)
  cp "$DECK" "$tmpdir/.pristine.eigendeck"

  # Expand $DECK / $DECKDIR refs in extra-env.
  extra_expanded="$(eval echo "$extra")"
  label="$probe"; [ -n "$extra" ] && label="$probe [$extra_expanded]"
  echo "──── $label  ($deck) ────"
  # Retry on failure. Driving 30+ heavyweight WebKitGTK sessions back-to-back in
  # one run periodically leaves the rig unable to START the next session for a
  # ~1-2 min window (the probe reports "open"/"no seam"/"S1 open" or a connection
  # error) — a transient, not a real assertion failure. A genuinely broken probe
  # fails EVERY attempt; a flake passes once the window clears. We try up to 3×
  # with a GROWING backoff so a retry lands AFTER the bad window, not inside it.
  rc=1; tries=3
  for try in $(seq 1 $tries); do
    cp "$tmpdir/.pristine.eigendeck" "$DECK"; rm -f "$DECK-wal" "$DECK-shm"
    env $extra_expanded PROBE="$ROOT/e2e/$probe" E2E_DECK="$DECK" bash "$ROOT/e2e/run-probe.sh" 2>&1 | tail -80
    rc=${PIPESTATUS[0]}
    [ "$rc" -eq 0 ] && break
    if [ "$try" -lt "$tries" ]; then
      back=$((try*8))   # 8s, 16s — ride out the degraded window before retrying
      echo "  … $label rc=$rc — retry $((try+1))/$tries in ${back}s"
      sleep "$back"
    fi
  done
  rm -rf "$tmpdir"
  if [ "$rc" -eq 0 ]; then echo "  ✓ $label"; pass=$((pass+1)); else echo "  ✗ $label (rc=$rc)"; fail=$((fail+1)); failed+=("$label"); fi
done
unset DECK DECKDIR

# ── live-kernel probes (default; multi-language) ────────────────────────────
if [ "${E2E_NO_LIVE_JUPYTER:-}" != "1" ] && { [ -z "${E2E_FILTER:-}" ] || printf 'nb-live-run-persist' | grep -Eq "$E2E_FILTER"; }; then
  # shellcheck source=/dev/null
  source "$ROOT/e2e/_live-kernels.sh"
  for cfg in "${LIVE_KERNEL_CONFIGS[@]}"; do
    IFS='|' read -r lang kernel disp src expect <<< "$cfg"
    label="live-kernel:$lang ($kernel)"
    echo "──── $label ────"
    if ! live_kernel_available "$kernel"; then
      echo "  ⊘ SKIP — '$kernel' tooling not installed (uv$([ "$kernel" != python3 ] && echo " + $kernel kernelspec") required)"
      continue
    fi
    # One retry — the live path boots a fresh jupyter + WebKit session; ride out a
    # transient rig hiccup like the manifest loop does.
    rc=1
    for try in 1 2; do
      run_live_kernel "$lang" "$kernel" "$disp" "$src" "$expect"; rc=$?
      [ "$rc" -eq 0 ] && break
      [ "$try" -lt 2 ] && { echo "  … $label rc=$rc — retry 2/2 in 10s"; sleep 10; }
    done
    if [ "$rc" -eq 0 ]; then echo "  ✓ $label"; pass=$((pass+1)); else echo "  ✗ $label (rc=$rc)"; fail=$((fail+1)); failed+=("$label"); fi
  done
fi

echo "════════════════════════════"
echo "e2e: $pass passed, $fail failed (of $((pass+fail)))"
if [ "$fail" -ne 0 ]; then printf '  FAILED: %s\n' "${failed[@]}"; exit 1; fi
echo "ALL E2E PASS"
