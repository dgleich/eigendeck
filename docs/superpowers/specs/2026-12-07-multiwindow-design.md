# Multiwindow: several decks open at once (#36)

Status: design, for review. Branch `feat/multiwindow`. Test cases:
`docs/macos-test-cases.md` (MW-1 to MW-55).

## Goal

Today opening a second presentation closes the first. This design lets several decks be
open at once, each in its own window, the way Keynote and PowerPoint work. It serves four
uses David named: reusing old material while building a new talk (copying slides and
elements across, with their images and other files), working on two talks without closing
and reopening, comparing two versions of a talk side by side, and presenting one deck while
another stays open. Copying slides between decks, with everything they need, is part of the
goal, not a follow-up.

Principle: on macOS Eigendeck behaves like a Mac app (the shared menu bar, the Window menu,
the app staying open with no windows, reopening windows after a relaunch); on Windows and
Linux it follows their conventions.

Not in scope: the same deck open in two windows; dragging slides between windows (copy and
paste covers it; drag and drop can follow); tabs.

## Architecture: one process, one window per deck

Each deck window is a separate webview, so it already runs its own copy of the frontend:
its own Zustand store, undo history, dirty tracking and autosave timer. The work is mostly
in Rust, plus the places that assume a single window named `main`.

**Storage.** The global connection (`static DB` in `storage.rs`) becomes a map from deck
window label to that window's open connection. Every Tauri command that touches the deck
takes the calling window as a parameter (Tauri injects it, so the frontend's `invoke` calls
do not change) and resolves its connection through it. The same applies to the other Rust
code that reads the deck (pdfium rendering, the clipboard, the file watcher, the trust
ledger). The CLI keeps a single default slot, since it only ever has one deck.

**Window labels and permissions.** The first window keeps the label `main`; new deck
windows get `deck-<id>`. The capability file, which lists exact labels for security, gains
the pattern `deck-*`. The checks that confine filesystem commands to `main`
(`require_main` in `fscmds.rs`) become "a deck window"; the Security and Settings windows
still cannot call them.

**Child windows belong to a deck.** A presenter or Security window is opened for one deck
window and Rust records that ownership, so its commands reach that deck's database and its
events go to that deck window. Settings stays one window for the whole app, since
preferences are app wide.

**Opening a deck.** One Rust command handles every way of opening a file: File → Open, Open
Recent, a Finder double-click, a drop on the Dock icon, and the single-instance plugin when
the app is already running. If the deck is already open, its window comes to the front. If
the current window holds an untouched new deck, the file replaces it. Otherwise a new window
opens. "Already open" compares the file itself (device and inode, or the canonical path),
not the path string, so a symlink, an alias or a different letter case on a
case-insensitive disk cannot open one deck twice. Each open deck file is locked, so a second
copy of Eigendeck cannot write to it either.

**Save As** to the path of a deck that is open in another window is refused with a message.
Save As to a new path makes this window's deck that file; the old path, opened again, is a
separate deck in a new window.

**Closing and quitting.** Closing a deck window flushes and closes that deck's database
alone, with the unsaved-changes prompt for that deck if needed. Quitting flushes every deck
window and asks about each deck with unsaved changes in turn; a deck that cannot save (a full
or read-only disk) says so, keeps its window, and stops the quit until the user decides. On
macOS closing the last window leaves the app running with no windows (Cmd+N, File → Open or
the Dock icon start again); on Windows and Linux it quits.

**Menus and toolbar.** On macOS the menu bar is shared, so menu actions and shortcuts go to
the deck window in front. On Windows and Linux each window has its own menu bar. The native
macOS toolbar belongs to each window. The Window menu lists the open decks by title; titles
include the folder name when two open decks share a file name. Open Recent is shared.

## Copying between decks

### The clipboard carries three layers

1. **A reference to the source deck**: its identity token (`config.deckToken`) and its
   file path, beside the copied slides or elements as JSON (the private flavor that exists
   today). This is the fast path when the source is still open or still on disk.
2. **A self-contained copy**: the copied content with every asset it uses (images, PDFs,
   SVGs, videos, demos, notebooks, with their cached previews), packed into one blob in a
   private, versioned format. A paste can come entirely from it, with the source gone.
3. **A picture and the text** of what was copied, so a paste into Keynote, Mail or a document
   gets something useful, and so a paste into Eigendeck has a last resort.

The self-contained copy goes on the clipboard at copy time whenever its assets total under a
size limit (25 MB to start). It must be written immediately, not promised: a crash cannot
fill in a lazy clipboard promise. Copies over the limit carry only the reference and the
picture. A later step can add lazy promises on macOS (NSPasteboardItemDataProvider) and
Windows (delayed rendering) for large copies, filled in when Eigendeck quits, which lifts the
limit; until then the limit is a known gap.

The clipboard format carries a version. An Eigendeck that sees a newer version than it
understands ignores layers 1 and 2 and pastes the picture, rather than misreading them.

### Paste is what was copied

A paste reproduces the content as it was at copy time, even if the source changed since.
The slides and elements come from the clipboard's JSON. An asset comes from the source deck
only when the source is the same deck (its identity token matches) and that asset's bytes
still match what was copied (the clipboard records a content hash for every asset it
refers to); otherwise it comes from the self-contained copy. So a different
file that now sits at the old path can never supply the wrong images, and an image replaced
in the source after the copy does not change the paste.

### Into the target deck

Assets the target already has with identical bytes are not duplicated. An incoming asset
whose ID the target already uses for different bytes gets a new ID, and the pasted elements
are updated to match. The pasted content is always an independent copy: sync groups and
animation links never reach across decks. Links among slides copied together are kept;
links to slides that were not copied are dropped.

Deck properties stay with the deck. The author and venue footer, slide numbering, theme,
default fonts, type scale and Typeset math setting are the target deck's; pasted slides take
them on. Text with explicit colours, fonts or sizes keeps them, and named sizes and accent
colours resolve against the target. Someone who wants the source's footer on a slide can
paste a picture of it.

**Math macros.** When pasted math uses `\newcommand` macros that the source deck's preamble
defines and the target's does not, Eigendeck offers to add those definitions to the target's
preamble. Accepting makes the math render; declining pastes anyway, and the math shows its
usual failed-math marker. A macro the target already defines differently keeps the target's
definition, and the user is told.

**Pasting slides while editing text.** A slide clip pasted while a text box is being edited
goes in as the next slide, and the window moves to it, exactly as when no text box is being
edited; it never drops the clip's JSON or text into the box. Whatever was typed in the box
is committed first, as its own undo step. Undoing the paste removes the slide, returns to the
original slide and puts that text box back into editing, with the text as it was and the
caret where it was when possible; a further undo takes back the typing.

A watched (linked) image arrives as an embedded copy, not a watched link; trust stays per
deck and nothing from the clipboard touches the target's trust settings or reads a path the
target did not approve.

If nothing can supply an asset (the source is unreachable and the copy was over the size
limit), the paste still goes in and a message says how many items could not be brought over.

### Safety

Clipboard content is untrusted. Pasted elements go through the existing normalizers and the
rich-text sanitizer; a self-contained copy is size-checked before it is unpacked, and each
asset's declared type is checked against its bytes. A path from the clipboard is only opened
read-only, and only if it is a deck whose identity token matches the clipboard's. The
self-contained copy puts deck content on the system clipboard, where clipboard history
managers may keep it; the documentation says so.

This replaces the two cross-deck gaps in #167 (a pasted slide, and a multi-selection with
images, losing their files).

## Presenting

Each deck window presents its own deck. The presenter or screen-share window belongs to the
deck that started it: slide changes, the speaker view and Escape stay with that deck, and the
other deck windows keep working. One presentation runs at a time; asking a second deck to
present shows a message. Closing a deck's editor window while it presents ends the
presentation cleanly, so no presenter window is left on the projector.

## Testing

Linux e2e probes (the rig drives several windows by handle) cover the cases marked "also
Linux" in `docs/macos-test-cases.md`: two decks staying separate, opening an open deck,
replacing an untouched new deck, copying slides with assets with the source open and closed,
deck properties and math macros on paste, presenting one deck while another stays editable.
Rust unit tests cover the per-window connection map, deck identity, the clipboard format and
its version, the asset collision rules and the size limit. The macOS cases (shared menu bar,
Window menu, Dock, NSPasteboard, Universal Clipboard, quit and crash, Finder) wait for the
macOS test driver.

## Reopening after a relaunch

On macOS, Eigendeck behaves like a Mac app. Relaunching reopens every deck that was open when
it quit, in the same window positions, unless the system setting "Close windows when quitting
an application" (System Settings, Desktop & Dock) is on, in which case it reopens nothing. A
deck whose file has since gone is skipped with a message. On Windows and Linux, launching
behaves as it does today.

## Outside this design

What happens when an open deck's file is renamed, moved, deleted or replaced by a sync
service, and whether Cmd+C should copy while a presentation runs, are questions for the app
as it is today, with or without several windows. They are tracked in #216 (test cases MW-35,
MW-36 and MW-47).
