# Native clipboard: copy, cut, paste and drag, within a deck and between decks

Status: design, for review (revised 2026-12-15). Tracks #217, #167 (items 1 and 2),
#188, #193 and #233, and the copy cases in `docs/macos-test-cases.md` (MW-5 to MW-11,
MW-19 to MW-32, MW-53, MW-54).

## Problem

Eigendeck's copy and paste grew in stages and now runs on three separate channels: the
system clipboard, a per-deck private format hidden in `text/html`, and a process-wide
Rust store for one image at a time (`docs/copy-paste-regression-catalog.md` describes
each). That arrangement has three costs. First, a copied slide, or a selection with
images, brings its description to another deck but not its files, so the paste comes
in broken (#167). Second, on macOS the private format survives only for text, html
elements and images; for every other element type WebKit writes an empty `public.html`,
so copy and paste inside one deck fails (#188, #193). Third, Cut does not exist, and
right-click Cut deletes the element without copying it (#233).

This design moves all of Eigendeck's own copies onto the platform's native clipboard,
with private formats, so one copy can be pasted into the same deck, another deck, or
another app. It adds dragging slides between decks. It keeps everything that works
today: the regression catalog lists those behaviors (CP-1 to CP-50), and each one
becomes an automated test before the code it depends on changes.

## One clipboard, written once per copy

A copy or a cut writes everything to the system clipboard in one write, through the
platform's own clipboard API. It carries three layers.

1. **A private Eigendeck format**: the copied slides or elements as JSON, the source
   deck's identity token (`config.deckToken`) and file path, a content hash for every
   asset the copy uses, and the source deck's math preamble.
2. **A private self-contained copy**: every asset the copied content uses, with its
   cached previews, packed into one blob in a versioned format. A paste can come
   entirely from it, with the source gone.
3. **Public formats for other apps**: a picture of the copied slide or selection, plain
   text, styled HTML for text (as today, CP-2), and PDF or SVG for an image element
   (CP-4, now on every platform, which fixes G8 and G12).

This replaces the private format in `text/html`, the per-window clipboard, and the Rust
internal clip. Copying text inside a text box or a field stays the editor's own copy
(CP-6, CP-36).

### Native private formats on each platform

- **macOS**: NSPasteboard, with private types next to the public ones. Eigendeck already
  writes several types at once on macOS (`mac_write_multi` in `clip.rs`). Universal
  Clipboard carries them to another Mac.
- **Windows**: the Win32 clipboard through the `clipboard-win` crate, with registered
  custom formats. Data on the Windows clipboard survives Eigendeck quitting.
- **Linux**: GTK's clipboard, with private targets, on X11 and Wayland. The copying app
  serves a Linux clipboard, so a copy is gone once Eigendeck quits unless a clipboard
  manager kept it. This is accepted; every Linux app behaves this way.

`arboard`, which cannot hold private formats, stops being used for Eigendeck's own
copies.

**Freshness.** A copy in another app replaces the whole system clipboard, so the
presence of Eigendeck's private format is itself proof that the latest copy was
Eigendeck's. That keeps the no-stale-paste rule (CP-8) on every platform without a
change counter.

### Size and timing

The self-contained copy is written at copy time when its assets total under a limit
(25 MB to start). It is written at once, not promised, so a crash on macOS or Windows
does not lose it. Larger copies carry the reference and the picture only. A later step
can add lazy promises on macOS and Windows for large copies, filled in when Eigendeck
quits.

The format carries a version. An Eigendeck that sees a newer version than it
understands ignores the private layers and pastes the picture.

## Cut

Cut is copy followed by delete, as one undo step. Edit > Cut, ⌘X and the right-click Cut
all run the same code as Edit > Copy, and so do the right-click Copy and Paste items;
none of them sends a synthetic key press (#233). Cut deletes only after the copy has
been written, so a failed copy never loses the element.

## Paste is what was copied

A paste reproduces the content as it was at copy time, even if the source has changed
since. The slides and elements come from the private format. An asset comes from the
source deck only when the source is the same deck (its identity token matches) and the
asset's bytes still match the hash in the clipboard; otherwise it comes from the
self-contained copy. A different file now sitting at the old path can never supply the
wrong images. A source open in another window is read through its open connection.

## Assets without bloat

A paste must never grow a deck with copies of what it already has.

- **Into the same deck**: the pasted elements point at the same asset ids and reuse
  the cached previews. Nothing is stored. This holds for pasting within a slide,
  across slides, and for Option-drag copies.
- **Into another deck**: each incoming asset is matched by content hash against the
  target's assets. A match reuses the target's asset; only assets the target lacks are
  stored. Cached previews come along only for assets the target did not have. This
  also extends de-duplication to every paste, which fixes G13.
- **An ID collision**: an incoming asset whose id the target already uses for different
  bytes gets a new id, and the pasted elements are updated to match.
- **The self-contained copy is never stored in a deck.** Only the assets the pasted
  elements actually use are stored, and only when they are new to the deck.
- **The source changed after the copy**: when a same-deck asset no longer matches the
  clipboard hash, the copied bytes are stored, de-duplicated by hash against the deck's
  earlier versions, so an asset that was replaced and then pasted back usually stores
  nothing new.

## Into the target deck

The pasted content is always an independent copy across decks: sync groups and
animation links never reach across decks (CP-12). Links among slides copied together
are kept; links to slides that were not copied are dropped. Within one deck, today's
rules stay: a slide paste inserts the copied slide after the current slide or its
whole build (CP-18), and an element paste joins, links or copies by `pasteDecision`
(CP-11), now including images, which fixes G4.

Deck properties stay with the deck. The author and venue footer, slide numbering,
theme, default fonts, type scale and Typeset math setting are the target deck's, and
pasted slides take them on. Text with explicit colours, fonts or sizes keeps them; named
sizes and accent colours resolve against the target.

**Math macros.** When pasted math uses `\newcommand` macros that the source deck's
preamble defines and the target's does not, Eigendeck offers to add those definitions
to the target's preamble. Accepting makes the math render; declining pastes anyway, and
the math shows its usual failed-math marker. A macro the target already defines
differently keeps the target's definition, and the user is told.

**Pasting slides while editing text.** A slide clip pasted while a text box is being
edited goes in as the next slide, and the window moves to it; it never drops the clip
into the box. Whatever was typed is committed first, as its own undo step. Undoing the
paste removes the slide, returns to the original slide and puts the text box back into
editing, with the caret where it was when possible.

A watched (linked) image arrives as an embedded copy, not a watched link. Trust stays
per deck, and nothing from the clipboard touches the target's trust settings or reads a
path the target did not approve. If nothing can supply an asset, the paste still goes in
and a message says how many items could not be brought over (this also replaces the
silent failure in G7).

## Dragging slides

In the slide list, a plain drag still reorders slides (CP-47), and Option-drag (Ctrl on
Windows and Linux) copies them to the drop point. An Option-drag copy is an independent
slide, as a slide paste is (CP-18), not a synced one as Duplicate Slide makes, and it
stores no new assets.

Dragging slides from one deck's slide list into another deck's slide list copies them
there at the drop point; the source keeps them. Each window has its own web view, and
the browser's drag and drop cannot cross between web views, so a drag that leaves the
window becomes a native drag session that carries the same private formats as the
clipboard (the drag pasteboard on macOS, a GTK drag on Linux, OLE drag on Windows). The
target window reads them through the same paste code, by the same asset rules. Eigendeck
already reads macOS drag-pasteboard types (`pasteboard_list_drag_types`).

Dragging slides out to other apps (Finder, Mail, Keynote) and onto another deck's
canvas are not part of this design.

## Safety

Clipboard and drag content is untrusted. Pasted elements go through the existing
normalizers and the rich-text sanitizer (CP-14, now including slide clips). The
self-contained copy is size-checked before it is unpacked, and each asset's declared
type is checked against its bytes. A path from the clipboard is only opened read-only,
and only when it is a deck whose identity token matches the clipboard's. An html
element's source is sanitized before it goes on the clipboard (G5). The self-contained
copy puts deck content on the system clipboard, where clipboard history managers may
keep it; the manual says so.

## Testing

The tests come first. Each behavior in `docs/copy-paste-regression-catalog.md` gets an
automated test, on the platforms it applies to, before the code it depends on changes;
the ones that test today's private format in `text/html` are rewritten against the new
format as each part moves. The new behaviors in this design get their own cases in the
same catalog, each marked Linux, macOS or both.

The tests run in four layers.

1. **Rust unit tests**: the clipboard format and its version, the asset import rules
   (same deck, open source, closed source, source edited after the copy, a different
   deck at the old path, an ID collision, the self-contained copy only, nothing), the
   size limit, and malformed or oversized input. The platform backends are tested
   against real clipboards without any UI: a private, uniquely named NSPasteboard on
   macOS, and the GTK clipboard under xvfb on Linux.
2. **Vitest**: the clipboard model, the preamble macro finder, and the paste and undo
   sequence while editing text.
3. **Scenarios through a test MCP server.** Debug builds get an MCP server, started only
   in debug builds or with an explicit environment variable, listening only on
   localhost with a random token. Its tools open decks and windows, select, copy, cut,
   paste, start and drop a slide drag between windows through the app's own drag code,
   read a deck's slides, assets and cached previews, and take screenshots. Each tool
   triggers the app's real path (menu actions, real events, the real clipboard and drag
   code) and never reimplements app logic, the same rule as the e2e seam. A Node runner
   works through the scenario catalog with it, and agents can call the same tools
   directly. Scenarios check results in the saved deck files: for example, that a
   same-deck paste adds no asset or cache rows. The tools are designed so a later,
   user-facing version can reuse them; nothing ships to users in this work.
4. **Interop checks**: what other apps see, read with `pbpaste` and `osascript` on macOS
   and `xclip` on Linux, inside the scenarios.

**Where they run.** The repo is public, so GitHub's macOS runners cost nothing. CI gains
a macOS job that runs `cargo test`, vitest and the scenario suite against a debug build
on every push, and the existing Linux CI runs the Linux scenarios under xvfb; both
upload the app log and screenshots when a case fails. The first task of the plan is a
small trial job that proves a Tauri app with windows and the clipboard runs on a hosted
macOS runner; if it cannot, the scenario suite runs in the Mac VM and CI keeps the Rust
and vitest layers on macOS. The Mac VM agent can also run the suite on demand
(`npm run test:scenarios`), from its own clone rather than the shared folder.

A short list still needs a person, or the Mac agent with computer use: a real mouse drag
of a slide across windows, Universal Clipboard between two Macs, how a pasted slide
looks inside Keynote, and sleep and wake. Windows gets a manual check until a Windows
runner joins.

## Documentation

`docs/clipboard-formats.md`, `docs/manual/clipboard.md`, the relevant sections of
`docs/copy-and-paste.md`, `docs/sync-and-link.md` and
`docs/manual/keyboard-shortcuts.md` are rewritten to match, which resolves D1 to D9 in
the catalog.

## Not in this design

Video interop (#172), Paste and Keep Style, a native Paste as… popup (#168), html
elements rendering in serif (#169), math pasted into Keynote or PowerPoint, keeping
every image beside a table in a Google Docs paste (G6, #162), dragging slides out to
other apps, and dropping slides onto another deck's canvas.

This closes #217, #167 items 1 and 2, #188, #193 and #233.
