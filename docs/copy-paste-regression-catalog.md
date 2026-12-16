# Copy and paste: what works today, and must keep working

This catalog lists every copy, cut, paste, duplicate and drag behavior that works in
Eigendeck as of 2026-12-15, so the native-clipboard rewrite
(`docs/superpowers/specs/2026-12-08-cross-deck-copy-design.md`) keeps them. Many of
them took several iterations to get right; the source column says where each was
fixed or decided. It was built from the worklogs in `.claude/logs/`, the notes in
`.claude/notes/`, the design docs, the GitHub issues, and the code and tests.

Each behavior becomes at least one automated test before the rewrite changes the code
it depends on. "Coverage" names the test that pins it today, or says "none". The test
mode says where a test can run without a person: **L** headless on Linux (vitest or
the e2e rig), **M** on a macOS runner without a person, **P** needs a person. "Gated"
means the probe runs in `e2e/run-all.sh`.

The second part lists today's bugs that the rewrite should fix rather than keep
(G1 to G13), and the third lists places where the docs and the code disagree
(D1 to D9).

## After the native clipboard (2026-12-16)

The rewrite (#217, commits 3d29145 to 05a478b on `feat/native-clipboard`) kept every
behavior below except the transport. CP-1 and CP-4 describe the old transport: a copy
now writes the private formats `dev.eigendeck.clip.v1` and
`dev.eigendeck.clip-assets.v1` through Rust, for every element type, in one write with
the public formats (`docs/clipboard-formats.md`). The tests that pinned
`data-eigendeck-json` (`internal-paste-probe`, `demo-copypaste-probe`,
`html-element-probe`, `image-link-probe`, `copypaste-reload`, `sync-hunt-probe`) now
read the real clipboard through `e2e/_clip.mjs`, and a copy from an older Eigendeck in
`text/html` still pastes (`clipboardModel.test.ts`).

Of the bugs in the second part, the rewrite fixes G2 (Cut, and the right-click menu,
#233; `clipCopy.test.ts`, `context-menu-clipboard-probe`), G3 (assets travel with
every copy, stored once; `clipimport` tests, `paste-cross-deck` scenario,
`slide-drag-between-decks-probe`), G4 (images take the element path, checked by paste
identity), G5 (`clipCopy.test.ts`), G7 (a paste says how many assets it could not
bring), G8 on Linux (SVG and PDF go out as themselves), and G12 (plain text for
multi-selections and slides). G1 should be fixed on macOS, since nothing rides in
`public.html` any more; the scenarios workflow and a Mac check confirm it. G6, G9,
G10, G11 and G13 are unchanged. D1 to D6 are fixed in the docs; D7 to D9 still stand.

New behaviors and their tests: a slide pasted while editing text
(`pasteWhileEditing.test.ts`, `paste-slide-while-editing-probe`, scenario of the same
name); the source deck's math macros (`preambleMacros.test.ts`,
`clipCopy.test.ts`); Option-drag copies (`copySlide.test.ts`,
`slide-drag-copy-probe`); dragging slides into another deck window (`slidedrag`
tests, `slideDrag.test.ts`, `slide-drag-between-decks-probe`, scenario
`drag-slides-between-decks`). The scenarios in `e2e/scenarios/` run on Linux and macOS.

## A. Copying elements and slides

**CP-1.** Copy (⌘C or Edit > Copy) writes Eigendeck's private format on the DOM `copy`
event, never on keydown, because writing on keydown loses to WebKit's own copy. Today
the format is the element or slide JSON in base64, in `data-eigendeck-json` on a
wrapper `<div>` in `text/html`. Source: redesign log (2026-07-20), Stage 1;
`clipboard-formats.md` §1. All platforms. Coverage: `clipboardModel.test.ts` (codec
round trips); gated `internal-paste-probe`, `demo-copypaste-probe` and
`html-element-probe` check that `data-eigendeck-json` is written. L.

**CP-2.** Copying a text element also writes styled HTML for other apps (deck font,
size and colour, math pre-rendered as inline SVG) plus `text/plain`. Source:
`.claude/notes/copy-paste-assets-design.md`. All. Coverage: `elementClipboard.test.ts`
› `textElementClipboardHtml` (7 tests). How it looks in Word or Docs: P.

**CP-3.** Copying an html element puts its raw source in `text/html` and `text/plain`
(#137). Coverage: `html-element-probe` checks the private format only; nothing checks
the visible source. L.

**CP-4.** Copying an image element (raster, SVG or PDF) sends the bytes, the element
payload and the link metadata to Rust `clip_copy_asset`, which keeps them in the
process-wide internal clip and writes the image to the OS clipboard: PDF plus PNG, or
SVG, or PNG on macOS; a single PNG through arboard on Linux and Windows. Source:
copy-paste-assets note; `clipboard-formats.md`. Coverage: `elementClipboard.test.ts` ›
`copyAssetElement` (mime and PDF fallbacks, identity fields stripped, unsaved deck);
gated `image-link-probe` (the clip lands). The macOS multi-type write: none, M.
Pasting into Keynote: P.

**CP-5.** With nothing selected, or a slide selected, ⌘C copies the whole slide.
Clicking the canvas background counts as selecting the slide. All. Coverage:
`internal-paste-probe` slide case. L.

**CP-6.** Copy inside a text box or an input clears the internal clip and lets the
editor's own copy run. A text-box copy writes marked HTML (a comment marker plus a data
attribute) and plain text. Source: redesign log, Stage 2; `clipboard.ts`. Coverage:
`clipboard.test.ts` covers the marker forms (5 tests); the copy handler itself: none.
L.

## B. Pasting an internal clip

**CP-7.** A canvas paste reads the private format first, before any image or text
branch, so an internal copy is never pasted as a rendered picture. macOS reads it from
the native `public.html`, because `clipboardData` is empty for a canvas paste there.
The decoder accepts single or double quotes (fix 9dfb8b1). Coverage:
`clipboardModel.test.ts` ("decodes even when the payload is embedded…");
`internal-paste-probe`. The single-quote case: none. The macOS native read: M.

**CP-8.** There is no stale paste: after you copy something else, paste gives the new
content (#25; this is why `clipboardRef` was retired). The internal image clip goes
stale through `NSPasteboard.changeCount` on macOS and a content hash on Linux and
Windows (#94). Coverage: `internal-paste-probe` stale guard; `clip.rs` ›
`generation_changes_when_clipboard_content_changes` (needs a display). macOS: M.

**CP-9.** Pasting onto the slide it came from makes an independent copy, with a fresh
id, offset by +40, +40. An arrow shifts all four endpoints. Coverage:
`pasteClip.test.ts` › "SAME-slide paste is an independent copy (offset, NO link)";
`offsetElement.test.ts` › "moves an arrow by shifting all four endpoints". L.

**CP-10.** Pasting onto another slide keeps the source position (#41); images follow
the same rule since 9dfb8b1. Coverage: none. L.

**CP-11.** A paste onto another slide is resolved at paste time by `pasteDecision`. A
synced source: the paste joins it, with the same id and current data (P1). An unsynced
source that still exists: a new element linked by `linkId`. A source that is gone: an
independent copy. A target slide that already shows the element: an independent copy
(B1). A group that has dissolved: linked (U1, U3). Source: #196; `sync-and-link.md`
join table; 2026-10-06 log. Coverage: `syncLink.test.ts` › `pasteDecision`;
`pasteClip.test.ts` › "join / link / independent at paste time" (5 tests);
`syncHunt.test.ts` B1, B2, P1, U1, U3; gated `sync-hunt-probe` modes B1, P1, U1, U3. L.

**CP-12.** A paste from another deck, or from a Save As copy, never joins or links. The
clip carries `fromDeck`, a per-window paste identity renewed on open, close and Save As;
a clip without `fromDeck` counts as the same deck. Source: 7442285. Coverage:
`pasteClip.test.ts` "a paste from another deck never joins…" and "…Save-As copy…never
joins"; `presentation.test.ts` "Save As, open and close each give the deck a new paste
identity". L.

**CP-13.** The link target is found by source slide id, so reordering slides between
copy and paste still links correctly. Source: `sync-and-link.md`. Coverage: none. L.

**CP-14.** Clips are treated as untrusted. Elements are normalized, unsafe ones are
dropped, and html is sanitized (audit H-1, e65d8da). Coverage: `pasteClip.test.ts`
"sanitizes untrusted element html on paste". Slide clips: none. L.

**CP-15.** Every element type survives copy then paste: text, image, arrow, cover,
html, demo, demo-piece, notebook, and video (embed and file). A pasted demo mounts its
iframe. Coverage: `copyPasteRoundtrip.test.ts` (both `it.each`); `demo-copypaste-probe`
(#188). L on Linux only; see G1 for macOS.

**CP-16.** Paste and ⌘D carry per-type state through `runCopyHook`: a notebook's
recording is cloned, or shared when the paste joins, and it survives save and reopen.
Coverage: gated `copypaste-reload.mjs` for paste; none for ⌘D. L.

**CP-17.** A multi-element paste adds every element and selects them as a group; a
single paste selects that element. Coverage: `pasteClip.test.ts` "multi-element paste
adds all of them". Undo after a paste: none. L.

**CP-18.** ⌘V with a slide clip inserts the copied slide as a new independent slide,
not a duplicate of the current one (#167 item 1). It gets a fresh slide id and element
ids, no sync, link or group, goes after the current slide or after its whole build,
and is selected. The clip kind decides this, not focus. Coverage: `pasteClip.test.ts`
"slide clip pastes the COPIED slide…" and "…malformed payload is a no-op";
`presentation.exercise.test.ts` › `pasteSlide`; `internal-paste-probe`. Inserting after
a build: none. L.

## C. Image clip paste

**CP-19.** A fresh internal image clip wins over the system image. Its bytes are stored
in the current deck with a new `assetId`, de-duplicated by content hash, and identity
fields are stripped. SlideEditor steps aside so the image is not pasted twice (bug 2 in
the copy-paste-assets note). Coverage: `elementClipboard.test.ts` ›
`pasteAssetElement` and `hasFreshInternalAsset`; `image-link-probe`. Content-hash
de-duplication: none. L.

**CP-20.** Pasting an image onto another slide links it to the source. The link
metadata travels in the Rust payload, because the image write wipes the private
`text/html`. Coverage: `image-link-probe`. L.

**CP-21.** Image copy works across decks and windows, because the internal clip is
process-wide. Coverage: none. L with the multiwindow rig.

## D. Pasting from other apps onto the canvas

**CP-22.** On macOS, paste reads `NSPasteboard` first, to reach vendor types WebKit
hides (`com.microsoft.image-svg-xml`, `com.adobe.pdf`). Order: SVG, PDF, PNG, JPEG,
then HEIC or TIFF. Source: worklog 2026-05-19 to 05-25. Coverage: none. M.

**CP-23.** A PDF that comes alongside rich text (Word, Pages) is skipped, so styled text
pastes as text, not as a PDF image (#161, 150f12f). macOS. Coverage: none. M.

**CP-24.** HEIC or TIFF copied from Preview is converted to PNG, and skipped if the web
view cannot decode it (#178). macOS. Coverage: none (checked by hand). M.

**CP-25.** HTML with a table, svg, pre, math or a data-URL image is rendered in the deck
font, screenshotted with no network access, and inserted centred, capped at 1600 by 900
(#78). The low-resolution bitmap browsers put beside a table is ignored (b1fe291).
Coverage: `htmlPasteCapture.test.ts`; `paste-text-probe` D and G; `editor-paste-probe`
B; the corpus in `clipboardInterop.test.ts`. L.

**CP-26.** A remote `<img>` never triggers a screenshot or a fetch. Text plus a remote
image pastes as text in about 0.3 s; before dcba08c it took about 60 s. Coverage:
`htmlNeedsScreenshot` "does NOT screenshot a remote <img>"; `captureHtmlToPng` "…network-blocking
fetchFn"; `paste-text-probe` F, which fails above 15 s. L.

**CP-27.** The screenshot uses the deck font, not a serif fallback (9678b8e). Coverage:
none. L with a pixel test.

**CP-28.** A Google Slides image arrives only as a data-URL `<img>` inside HTML, and the
original bytes are inserted (#158). Coverage: `extractPastedDataUrlImage` tests;
`gslides-paste-probe`; corpus. L. See D7 for macOS.

**CP-29.** Plain or lightly styled text becomes a new editable text box, 900 by 360,
centred and selected (#161). HTML wins over plain text; plain text is escaped and
newlines become `<br>`. macOS reaches this through a native text read (18b3fde).
Coverage: `pasteText.test.ts`; `paste-text-probe` A, B, C; `editor-paste-probe` E.
macOS: M.

**CP-30.** A one-line Word `<p>` sentence pastes as text, not a screenshot. Coverage:
`paste-text-probe` C; corpus "Microsoft Word — styled sentence". L.

**CP-31.** A file copied in Finder, Explorer or Nautilus goes through
`insertFileFromPath`, the same path as a file drag: images, SVG, PDF, `.html` (demo,
demo pieces or html element), `.ipynb` and video. This runs before the text fallbacks
(#160, e033d17). macOS reads `NSFilenamesPboardType` (real paths, several files) and
falls back to `public.file-url` (cd59873); Linux reads `text/uri-list` and
`x-special/gnome-copied-files`. Coverage: `pasteFile.test.ts`; `paste-file-probe`;
`editor-paste-probe` C and D. macOS: M. Windows: none.

**CP-32.** On Linux, a screenshot pastes through the arboard fallback when WebKitGTK
shows no image (#94). Coverage: `clip.rs` › `read_system_image_returns_decodable_png`
(needs a display). A real desktop: P.

**CP-33.** A paste that matches nothing logs the native types and clipboard items to
the console (#178). Coverage: none. L.

## E. Styles on paste

**CP-34.** A text-branch paste drops font size and family. It strips a colour that
covers the whole pasted text (one wrapper, `<font color>`, or the same colour on every
paragraph) and keeps colours on part of the text. It keeps bold, italic, strikethrough,
lists and alignment, and drops underline. Text copied from inside a text box and pasted
on the canvas becomes a new box with its baked colour stripped. Coverage:
`pasteStyles.test.ts` (matrix); `pasteText.test.ts`; `paste-text-probe` A and E. L.

**CP-35.** An element copy keeps its own colour, because the JSON carries it. Coverage:
none. L.

## F. Pasting while editing text

**CP-36.** With the caret in a text box, paste inserts at the caret. Eigendeck-marked
HTML is sanitized and inserted with bold, italic, sub, sup and colour; foreign HTML goes
in as plain text. Coverage: marker detection only; the insert itself: none. L.

**CP-37.** Paste while editing must not also create a canvas element (the "double
paste" bug, 9dfb8b1). The guard checks focus and the selection anchor, not `e.target`;
the text-box handlers stop propagation; inputs and textareas are guarded too. Coverage:
`editableTarget.test.ts` "THE BUG: target is <body> but FOCUS is in the editable…" and
"…SELECTION anchor…"; `caret-double-paste-probe`. A real key press on a Mac: P.

**CP-38.** ⌘A in a field selects the field's text; on the canvas it selects all
elements (#173, 2c54702). Coverage: `selectAll.test.ts`; `keyboard-shortcuts-probe`. L.

## G. Paste as…

**CP-39.** Edit > Paste as… and the canvas right-click Paste as… list only the formats
actually on the clipboard: Image, SVG, PDF, Simple Image (only when both HTML and text
are present), HTML element, Text. Number keys pick, Esc cancels, and the insert reuses
the normal paste helpers. Coverage: `pasteAs.test.ts`; `PasteAsModal.test.tsx`; no
e2e. L.

**CP-40.** ⌘⇧V is not bound; "Paste without Formatting" was removed in 1717530.
Coverage: none. L.

## H. Duplicate

**CP-41.** ⌘D on an element or a multi-selection duplicates in place, offset +40, with
no sync or link, selects the copies, and never touches the clipboard. Coverage:
`keyboard-shortcuts-probe` (one element); `deep-editor-gestures-probe` [11] (soft).
Multi-selection: none. L.

**CP-42.** ⌘D duplicates a slide only when the slide list has focus. Shift+⌘D does not
duplicate, ⌘D after clicking the canvas does nothing, and ⌘D inside a text box or input
is ignored (#183). Coverage: `insert-dup-keys-probe`; `keyboard-shortcuts-probe`. The
native menu shortcut: M or P (see G9).

**CP-43.** Duplicate Slide (⌘D, the slide list's D button, the context menu, the Slide
menu) keeps the element ids so the elements become synced, adds a `linkId`, clears the
remembered `_syncId` and `_linkId` (#45), inserts after the whole build (#40), updates
every copy of the element (#202), selects the new slide, and leaves a valid slide index
after undo (#201). Coverage: `presentation.test.ts` "duplicates a slide…same ids,
synced", "#45", "#202", "duplicate inserts after group…", "#201"; `sync-hunt-probe` IDX;
`html-duplicate-delete-probe`; `user-journey-probe`. L.

## I. Cut

**CP-44.** Cut is meant to be copy followed by delete. Today it does not work (G2,
#233). The only related test, `html-element-probe`, fires a copy event and then calls
`deleteElement` directly.

## J. Drag and drop

**CP-45.** Dropping a file runs Tauri's `onDragDropEvent`, then `insertFileFromPath` for
each path, and stores a watched reference to the file. The listener is guarded so it
cannot register twice (a double registration once added N copies per drop), and a DOM
drop that carries files is skipped so the file is not inserted twice. Coverage:
`htmlDropRoute.test.ts` (routing of `.html` files only); no drop e2e. M or P.

**CP-46.** An in-memory drag from another app reads the macOS drag pasteboard (SVG,
PDF, PNG, then JPEG). Tauri does not deliver PowerPoint drags at all, a known open
problem (worklog 05-19 to 05-25). Coverage: none. P.

**CP-47.** Dragging a slide thumbnail reorders slides once the pointer moves 8 px. It
moves the run of slides that share the build. A standalone slide dropped into a build
splits it, and moving it out rejoins the halves. In a multi-window session only that
window's deck changes. Coverage: `presentation.stateMachine.test.ts` "a divider splits a
build…" and "moving the divider away naturally rejoins…"; `presentation.test.ts` "moves
a slide" and "duplicate + move preserves order". The pointer gesture: none.
Multi-window: by hand on the Mac (2026-12-09 log). L.

## K. Multiple windows

**CP-48.** Each window has its own paste identity, so an element pasted from another
window is an independent copy, and images carry their bytes across windows through the
internal clip. Coverage: none. L.

## L. Platforms

**CP-49.** macOS only: the native pasteboard reads, the multi-type image write, file
paste through `NSFilenamesPboardType`, HEIC and TIFF, and skipping a PDF beside rich
text. Linux and Windows only: reading `clipboardData`, `uri-list` and GNOME file lists,
arboard, and the content-hash staleness check. No test of any kind runs on Windows
(#166 item 4).

**CP-50.** On macOS, Edit > Cut, Copy and Paste are built-in menu items that send the
native commands to the web view, which then fires the DOM events.

## Bugs to fix rather than keep

**G1.** Internal copy and paste is broken on macOS for most element types (#188, #193).
Only text, html elements and images work. Every other copy writes an empty wrapper
`<div>`, and WebKit cleans it to a 0-byte `public.html`. David confirmed demo, arrow and
whole slide; cover, notebook, video, demo-piece and multi-selection are expected to fail
the same way. The Linux probes pass because WebKitGTK keeps the empty wrapper.

**G2.** Cut does not work, and right-click Cut loses data (#233). No `cut` listener
exists, so ⌘X and Edit > Cut do nothing. The right-click Cut, Copy and Paste send a
synthetic keydown that nothing reads any more, so Copy and Paste do nothing and Cut
deletes the element 50 ms later without copying it.

**G3.** A cross-deck paste of a slide, a multi-selection, a demo, a notebook or a file
video arrives with broken `assetId`s (#167, #82, #83, #217).

**G4.** A synced image pasted onto another slide neither joins nor links (#167 item 3),
and the image path links without checking which deck the clip came from, so a Save As
copy can link (2026-10-06 log).

**G5.** An html element's source goes to the OS clipboard unsanitized (#167 item 4).

**G6.** Extracting a data-URL image drops any table or text beside it (#167 item 5),
and only the first image is taken (#162).

**G7.** If `clip_paste_asset` fails, the paste silently does nothing (#167 item 6).

**G8.** On Linux and Windows, copying an SVG image puts nothing on the OS clipboard, and
a PDF goes out only as a PNG.

**G9.** To check on a Mac: the Slide menu's Duplicate Slide has a CmdOrCtrl+D shortcut
that duplicates the current slide unconditionally. If ⌘D reaches the menu whenever the
page does not consume it, macOS would break the #183 rules (canvas focus, typing).
Unverified.

**G10.** Inferred from code: App's copy and paste listeners stay mounted during
presentation, so a fresh internal image clip plus ⌘V could add an image mid-talk.
Unverified.

**G11.** Open feature gaps, not part of this rewrite: no video interop (#172); "Paste
and Keep Style" was never built; a native Paste as… popup (#168); html elements render
in serif (#169); math in a text box drops when pasted into Keynote or PowerPoint,
because they ignore `foreignObject`.

**G12.** Multi-selection and slide copies put no `text/plain` on the clipboard, so other
apps get nothing.

**G13.** Only the internal-clip path de-duplicates assets, so pasting the same
screenshot twice stores it twice.

## Docs and code that disagree

**D1.** `docs/clipboard-formats.md` predates the redesign (last edited 2026-06-20): it
describes `clipboardRef` and copying on keydown, says Linux and Windows staleness uses
`-1` (it is a content hash, #94), and says a slide paste calls `duplicateSlide`.

**D2.** `docs/manual/clipboard.md` says plain text pasted on the canvas adds nothing and
that a Docs, Word or web selection becomes a picture; the code makes a text box unless
the HTML holds a table, svg, pre, math or data-URL image. It never mentions Cut.

**D3.** The interop table in `docs/copy-and-paste.md` says a browser selection with an
http `<img>` becomes a screenshot; the code and the corpus make it text.

**D4.** `copy-and-paste.md` contradicts itself and the code: the decision tree says
slide-list focus decides a slide paste (the code uses the clip kind); the per-type table
promises `text/plain` for embed videos, notebooks and multi-selections (none is
written) and asset bytes for video, notebook and demo copies (only images carry them);
the paste-modes table lists ⌘⇧V "Paste and Keep Style", which is unbound.

**D5.** `sync-and-link.md` says a paste of a synced source joins its group; the image
path does not.

**D6.** `keyboard-shortcuts.md` lists ⌘C but not ⌘V or ⌘X, and does not say that ⌘D on
a slide needs the slide list to have focus.

**D7.** Inferred, unverified on a Mac: `clipboardInterop.test.ts` assumes data-URL
extraction runs before the screenshot branch, but on macOS the handler reads
`public.html` natively and tries the screenshot first, so a Google Slides image probably
arrives as a re-rasterized screenshot rather than the original bytes.

**D8.** Issue #172 says pasting a video file from Finder does nothing; since e033d17 a
file paste goes through `insertFileFromPath`, which handles video.

**D9.** The #160 comment says macOS reads `public.file-url`; the code prefers
`NSFilenamesPboardType` and falls back to `public.file-url`.
