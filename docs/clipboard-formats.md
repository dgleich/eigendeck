# Clipboard formats: what a copy puts where

<!-- Rewritten 2026-12-16 for the native clipboard (#217). The code is the source of
truth: src-tauri/src/clipfmt.rs (format), nativeclip.rs (platform clipboards),
clipimport.rs (assets), clipcmd.rs (commands), slidedrag.rs (dragging slides
between decks), and src/lib/clipCopy.ts (the frontend). Update this file when any
of them changes. -->

Rust owns Eigendeck's clipboard. Every copy of an element, a multi-selection or a
slide is one write to the platform clipboard that carries two kinds of content. The
private formats carry the copy itself, so it pastes back into this deck or another
deck with full fidelity. The public formats carry a picture, plain text and HTML, so
the copy also pastes into other apps. Text selected inside a text box being edited is
the one exception: the browser copies it, as described at the end.

Because one write replaces the whole clipboard, freshness needs no counter. When
another app copies something, Eigendeck's private formats disappear with everything
else, so a later paste takes the other app's content. An Eigendeck copy is current
exactly while its envelope is on the clipboard.

## The private formats

`dev.eigendeck.clip.v1` holds the **envelope**, a JSON object:

| Field | Meaning |
|---|---|
| `v` | The format version, 1. A newer version is left alone, and the paste falls back to the public formats. |
| `kind` | `elements` or `slides`. |
| `payload` | The copied clip as the paste code has always used it (`clipboardModel.EigendeckClip`): the elements, or the slide, with the slide id and index it came from and the copying window's paste identity. |
| `source` | The source deck's identity token, its path, and the paste identity of the window that copied. |
| `assets` | One entry per asset the copy uses: id, SHA-256 hash, MIME type, size, original path, and the owning element for a sidecar. |
| `preamble` | The source deck's math preamble, for the macro offer on paste. |
| `hasBlob` | Whether the asset blob is on the clipboard too. |

`dev.eigendeck.clip-assets.v1` holds the **blob**: the bytes `EDBLOB1\n`, a
little-endian u32 header length, a JSON header listing each asset and its cached
previews with offsets, then the data. The blob is written only when everything fits
in 25 MB; a bigger copy carries the envelope alone, and the paste then reads missing
assets from the source deck if it is still open.

Assets are found by key. `assetId`, `captionsAssetId` and `recordingAssetId` anywhere
in the copied JSON name an asset, and each copied element's owned sidecars come along
too (`clipimport::ASSET_KEYS`). A new asset field is one line in that list.

Clipboard content is untrusted. The envelope must be under 16 MB and the blob under
its limit before either is parsed; every asset's bytes must match their declared hash
and their declared type; and pasted elements and slides go through the same
normalizing and sanitizing as any untrusted deck content. A malformed or tampered copy
falls back to the public formats, or counts its bad assets as missing.

## The public formats

| Copy | Picture | Plain text | HTML |
|---|---|---|---|
| A text element | the element, rendered | its text | styled HTML with math as SVG, carrying the Eigendeck marker |
| An html element | the element, rendered | its text | its source, sanitized |
| An image element | its own image: a PNG for a raster, the SVG alone for an SVG, the PDF and a PNG of its first page for a PDF | none | none |
| Any other element, a multi-selection, or a slide | the selection or slide, rendered | the text of the text and html elements | none |

The picture is captured from the editor canvas at 1280 by 720, and cropped to the
selection unless the whole slide was copied.

The platform names are these:

| Format | macOS (NSPasteboard type) | Linux (GTK target) | Windows (clipboard format) |
|---|---|---|---|
| envelope | `dev.eigendeck.clip.v1` | `dev.eigendeck.clip.v1` | registered `dev.eigendeck.clip.v1` |
| blob | `dev.eigendeck.clip-assets.v1` | `dev.eigendeck.clip-assets.v1` | registered `dev.eigendeck.clip-assets.v1` |
| PNG | `public.png` | `image/png` | registered `image/png` |
| text | `public.utf8-plain-text` | `UTF8_STRING`, `text/plain;charset=utf-8`, `text/plain`, `STRING` | `CF_UNICODETEXT` |
| HTML | `public.html` | `text/html` | registered `text/html` |
| SVG | `public.svg-image` | `image/svg+xml` | registered `image/svg+xml` |
| PDF | `com.adobe.pdf` | `application/pdf` | registered `application/pdf` |

On macOS the write is one `declareTypes` followed by the data for each type. On Linux
GTK serves the data from the app when another app asks, so a copy is gone once
Eigendeck quits. Windows code is compiled and checked in CI only.

## Paste

The window's paste handler (`SlideEditor`) asks Rust for an Eigendeck copy first
(`clip_paste`). Rust reads the envelope and blob and brings the assets into the deck
being pasted into:

- **The same deck** (the copy's paste identity is this window's): everything is
  reused, and nothing is stored.
- **Another deck**: each asset is matched by content hash against this deck's shared
  assets and reused when found; otherwise it is stored, under a new id if its id is
  taken, with its cached previews. Owned sidecars keep their owner and are never
  matched by hash. Pasting the same thing twice stores each asset once.
- **Assets not in the blob** are read from the source deck when it is open. The source
  is found by its identity token, or, for a deck without one, by the window it was
  copied in while that window still holds the same file; never by path. Assets that
  cannot be found are counted, and the paste says how many.

Rust returns the payload with asset ids remapped, and `pasteInternalClip` installs it
with the rules it has always used: join or link on another slide, offset on the same
slide, a slide as an independent slide after the current one (see
`docs/copy-and-paste.md`). Images take the same path as every other element. When the
copy's math uses macros the source preamble defines and this deck's does not, a note
offers to add them.

With no Eigendeck copy, the handler goes on to the public formats: a copy from an
older Eigendeck in `text/html`, then vector and raster images, files, HTML tables and
rich HTML, and finally plain text as a text box.

## Dragging slides between deck windows

All deck windows live in one process, so a slide dragged out of one deck's slide list
and released over another's does not use the system clipboard or an OS drag session.
Rust packs the slide with the same copy code into a clipboard held in memory, and the
target takes it with the same paste code, at the drop point (`slidedrag.rs`).

## Text inside a text box being edited

A copy of selected text while editing a text box is the browser's own copy. The text
box writes the selection's HTML, marked with `<!--eigendeck-copy:v1-->`, and its plain
text. A paste into a text box inserts marked HTML through the rich-text allowlist and
anything else as plain text. A slide copy pasted into a text box goes in as the next
slide instead.

## Known gaps

- On Windows, the PNG and HTML go out under the names `image/png` and `text/html`.
  Windows apps read `PNG` and `HTML Format`, so they will likely see only the plain
  text until those are added.
- On Linux, the copy is gone when Eigendeck quits, because GTK cannot hand the
  data to a clipboard manager through the bindings Eigendeck uses.
- Math in a text element's HTML is SVG; Keynote and PowerPoint drop it from a paste.

## Testing

`clip_debug_envelope` and `clip_debug_write_text` exist only in debug builds. Probes
use them through `e2e/_clip.mjs` to read what a copy wrote and to stand in for another
app's copy. The test MCP server's `clipboard_read`, `clipboard_write` and
`clipboard_types` tools do the same for the scenarios in `e2e/scenarios/`, which run
on Linux and macOS.
