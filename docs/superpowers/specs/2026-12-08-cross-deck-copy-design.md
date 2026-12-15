# Cross-deck copy: slides and elements arrive with every file they use

Status: design, for review. Tracks #167 (items 1 and 2) and the copy cases in
`docs/macos-test-cases.md` (MW-5 to MW-11, MW-19 to MW-32, MW-53, MW-54). Independent of
multiwindow (`2026-12-07-multiwindow-design.md`): copying between decks works today by
copying, opening the other deck and pasting.

## Problem

Copying a slide, or a selection with images, and pasting it into another deck brings the
slide's description but not its files. The clipboard carries the slides and elements as JSON
naming their assets (images, PDFs, SVGs, videos, demos, notebooks), and those assets live
inside the source deck file. The paste in the other deck has nothing to load, so the elements
come in broken (#167).

## The clipboard carries three layers

1. **A reference to the source deck**: its identity token (`config.deckToken`), its file path,
   and a content hash for every asset the copy uses, beside the copied slides or elements as
   JSON. This is the fast path when the source is still open or still on disk.
2. **A self-contained copy**: the copied content with every asset it uses, including their
   cached previews, packed into one blob in a private, versioned format. A paste can come
   entirely from it, with the source gone.
3. **A picture and the text** of what was copied, so a paste into Keynote, Mail or a document
   gets something useful, and so a paste into Eigendeck has a last resort.

### Native private formats on each platform

All three layers go on the system clipboard in one write, as separate formats, through each
platform's own clipboard API. This is the usual pattern for apps that copy rich content.

- **macOS**: NSPasteboard, with private types for the reference and the self-contained copy
  next to PNG and plain text. Eigendeck already writes several types at once on macOS
  (`mac_write_multi` in `clip.rs`). Universal Clipboard carries them to another Mac.
- **Windows**: the Win32 clipboard through the `clipboard-win` crate, with registered custom
  formats for the private layers. Data written to the Windows clipboard belongs to the system
  and survives Eigendeck quitting.
- **Linux**: GTK's clipboard (Tauri already runs on GTK), with private targets, on both X11
  and Wayland. On Linux the clipboard is served live by the app that copied, so a copy is gone
  once Eigendeck quits or crashes, unless a clipboard manager kept it; on a normal quit GTK
  offers the data to a running clipboard manager. This is accepted: it is how every Linux app
  behaves.

These replace `arboard` for Eigendeck's own copies; `arboard` cannot hold private formats.

### Size and timing

The self-contained copy is written at copy time whenever its assets total under a limit
(25 MB to start). It is written immediately, not promised, so a crash on macOS or Windows
does not lose it. Copies over the limit carry the reference and the picture only. A later
step can add lazy promises on macOS (NSPasteboardItemDataProvider) and Windows (delayed
rendering) for large copies, filled in when Eigendeck quits, which lifts the limit.

The clipboard format carries a version. An Eigendeck that sees a newer version than it
understands ignores the private layers and pastes the picture rather than misreading them.

## Paste is what was copied

A paste reproduces the content as it was at copy time, even if the source changed since. The
slides and elements come from the clipboard's JSON. An asset comes from the source deck only
when the source is the same deck (its identity token matches) and that asset's bytes still
match the hash in the clipboard; otherwise it comes from the self-contained copy. A different
file that now sits at the old path can never supply the wrong images, and an image replaced
in the source after the copy does not change the paste. A source open in Eigendeck is read
through its open connection; once multiwindow lands that includes a deck open in another
window.

## Into the target deck

Assets the target already has with identical bytes are not duplicated. An incoming asset
whose ID the target already uses for different bytes gets a new ID, and the pasted elements
are updated to match. The pasted content is always an independent copy: sync groups and
animation links never reach across decks. Links among slides copied together are kept; links
to slides that were not copied are dropped.

Deck properties stay with the deck. The author and venue footer, slide numbering, theme,
default fonts, type scale and Typeset math setting are the target deck's; pasted slides take
them on. Text with explicit colours, fonts or sizes keeps them, and named sizes and accent
colours resolve against the target. Someone who wants the source's footer on a slide can
paste a picture of it.

**Math macros.** When pasted math uses `\newcommand` macros that the source deck's preamble
defines and the target's does not, Eigendeck offers to add those definitions to the target's
preamble (the clipboard carries the source preamble). Accepting makes the math render;
declining pastes anyway, and the math shows its usual failed-math marker. A macro the target
already defines differently keeps the target's definition, and the user is told.

**Pasting slides while editing text.** A slide clip pasted while a text box is being edited
goes in as the next slide, and the window moves to it, exactly as when no text box is being
edited; it never drops the clip's JSON or text into the box. Whatever was typed in the box is
committed first, as its own undo step. Undoing the paste removes the slide, returns to the
original slide and puts that text box back into editing, with the text as it was and the
caret where it was when possible; a further undo takes back the typing.

A watched (linked) image arrives as an embedded copy, not a watched link; trust stays per deck
and nothing from the clipboard touches the target's trust settings or reads a path the target
did not approve.

If nothing can supply an asset (the source is unreachable and the copy was over the size
limit, or on Linux after Eigendeck quit), the paste still goes in and a message says how many
items could not be brought over.

## Safety

Clipboard content is untrusted. Pasted elements go through the existing normalizers and the
rich-text sanitizer; a self-contained copy is size-checked before it is unpacked, and each
asset's declared type is checked against its bytes. A path from the clipboard is only opened
read-only, and only if it is a deck whose identity token matches the clipboard's. The
self-contained copy puts deck content on the system clipboard, where clipboard history
managers may keep it; the documentation says so.

## Testing

Rust unit tests: the clipboard format and its version, the asset import rules (same deck,
open source, closed source, source edited after the copy, a different deck at the old path,
an ID collision, the self-contained copy only, nothing), the size limit, and malformed or
oversized input. Vitest: the clipboard model, the preamble macro finder, the paste and undo
sequence while editing text. Linux e2e: copying slides with assets between decks with the
source open, closed and deleted (within the limit), deck properties, macros, and pasting while
editing. macOS and Windows cases (Universal Clipboard, quit and crash, pasting into other
apps) wait for the macOS test driver and a Windows check.

This closes #167 items 1 and 2.
