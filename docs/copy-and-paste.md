# Copy & Paste — design

> Canonical design for Eigendeck's clipboard model. Written after a string of
> copy/paste desync bugs traced to a single root cause: **two clipboards that
> fall out of sync.** This doc defines the target model (one clipboard, many
> representations, private flavor read first) and the paste/styling rules.
>
> **Update 2026-12-16 (#217).** The private flavor no longer rides inside
> `text/html`. Rust writes real private clipboard formats, an envelope and a blob
> carrying every asset the copy uses, in one write with the public formats. The
> decision and styling rules below are unchanged. `docs/clipboard-formats.md` is
> the reference for the formats; this doc keeps the reasoning.

## Motivation — the bug class

Eigendeck historically kept an **App-local in-memory buffer** (`clipboardRef`)
holding a copied element/slide, *separate* from the OS clipboard. The two paste
handlers (App's element/slide paste, SlideEditor's system-clipboard paste)
couldn't see the same state, and the buffer was never invalidated when the OS
clipboard changed. That produced a family of bugs, all the same disease:

- **Stale canvas paste.** Edit a text box, copy *part* of the text (writes the
  system clipboard, not the buffer) → paste on the canvas → the buffer serves
  the *old* element/slide you copied earlier.
- **Nothing pastes.** After we cleared the buffer on an edit-mode copy, a canvas
  paste produced *nothing*, because the system-clipboard handler deferred on our
  marker and never built the text box.
- **Accidental slide duplicate.** A lingering `slide` copy in the buffer makes
  ⌘V duplicate the current slide.
- **Black text.** Pasted text keeps a `color: black` (a source-app default or
  WebKit's neutral-context baked color), invisible on a dark slide.

## Principles (how mature editors do it)

Researched across Keynote, PowerPoint, Google Slides, Figma, Illustrator/InDesign:

1. **One clipboard, many representations, private flavor first.** No mature editor
   keeps a separate authoritative in-memory buffer. They write *everything* onto
   the OS clipboard — a **private high-fidelity flavor** plus standard
   interchange fallbacks (`text/html`, `text/plain`, image) — and read the
   private flavor *first* on paste. Because the OS clipboard is atomic (any copy
   overwrites it), there is nothing to desync.
   - Figma embeds its node tree as base64 inside `text/html` comments
     (`<!--(figma)…-->`); PowerPoint registers private clipboard formats
     (`Art::GVML ClipFormat`, `PowerPoint 12.0 Internal Slides`); Illustrator
     uses AICB + PDF flavors; Google Docs uses
     `application/x-vnd.google-docs-*`.
   - Any cache is *advisory only*, validated against the OS change counter
     (`NSPasteboard.changeCount` / `GetClipboardSequenceNumber`) and re-read on
     any increment. **Prefer holding nothing** — read live from the clipboard on
     paste.
2. **Paste target is decided by cursor/modal state, not clipboard contents.** A
   live text caret (editing a text box) → insert inline. Otherwise (canvas /
   selection mode) → create a new object. Copying *part* of a text box then
   pasting on the canvas makes a **new text box** with those characters.
3. **Default paste keeps source formatting; a separate command matches the
   destination.** "Black text invisible on a dark slide" is a *documented*
   failure mode; the fix everyone ships is "Paste and Match Style" / "Use
   Destination Theme."
4. **Duplicate is its own command that never touches the clipboard** (⌘D). Slide
   vs object paste is gated on *pane focus + a private slide flavor*, not a
   clipboard branch — which is why nobody gets an accidental slide duplicate.

## The Eigendeck model

### One source of truth: the OS clipboard

**Retire `clipboardRef`.** On every copy, write to the system clipboard in one
operation:

- **Private Eigendeck formats** — `dev.eigendeck.clip.v1`, the copied
  element(s)/slide as JSON with the source deck's identity and preamble, and
  `dev.eigendeck.clip-assets.v1`, the bytes of every asset the copy uses. These
  are the high-fidelity flavor and are read **first** on paste. Rust writes them
  through `NSPasteboard`, the GTK clipboard, or registered Windows formats, so
  they never leak into plain-text editors. (Until #217 they rode inside
  `text/html` as base64, like Figma's; a paste still reads that form from an
  older Eigendeck.)
- **`text/html`** — the visible, sanitizer-allowlisted markup (for pasting into
  other apps and as the styled fallback).
- **`text/plain`** — the text, for plain destinations.
- **a picture** — the selection or slide rendered as a PNG; a single image
  element offers its own image instead.

On paste we **read live from the clipboard**, private flavor first. No separate
buffer to invalidate ⇒ the stale-paste / nothing-pastes / accidental-duplicate
bugs cannot occur by construction.

### What goes on the clipboard, per copyable thing

The **private flavor is universal**: EVERY copy (any element type, multi-select,
or slide) writes the element/slide JSON and every asset it uses, so in-app paste is
full-fidelity and *linkable*, and a paste into another deck brings the files. The
**public flavor is type-specific** (what foreign apps get). Both go out in one
clipboard write, so neither can clobber the other.

| Copyable | Public flavor (foreign apps) |
|---|---|
| **text** | a picture, `text/plain`, and `text/html` (styled, deck-rendered, math as SVG, marked) |
| **html** (#137) | a picture, `text/plain`, and `text/html` = the element's source, sanitized |
| **image** (raster/svg/pdf) | its own image: PNG for a raster, the SVG for an SVG, the PDF plus a PNG of its first page for a PDF |
| **arrow, cover, video, notebook, demo, demo-piece** | a picture of the element |
| **multi-selection** | a picture of the selection, and the `text/plain` of its text and html members |
| **slide** | a picture of the slide, and the `text/plain` of its text and html members |

- Cut = copy + delete the source, as one undo step; the clipboard contents are
  identical, and nothing is deleted when the copy fails (#233).

### Internal references (links, sync groups)

An Eigendeck element may be **linked** across slides (shared `linkId`, for
animations) or in a **sync group** (shared content). The private JSON captures
the full element(s) *plus* their link/sync metadata, so paste can re-resolve:

- **Same slide** → independent copy (fresh ids, offset position).
- **Cross-slide, same deck** → resolved at paste time by `pasteDecision`
  (`syncLink.ts`) from the deck as it is then. If the source is synced, the paste
  joins it: it is the same element (same id) and shows its current data. If the
  source exists but is not synced, the paste is a new element linked to it
  (`linkElements`, shared `linkId`). If the source is gone, or the target slide
  already shows the element, it is an independent copy.
- **Cross-deck** → independent copy; every asset the copy uses travels in the
  blob and is stored in the target deck once, by content hash, so refs don't
  dangle. The clip records the copying window's paste identity as
  `fromDeck` (`getPasteIdentity`). It is renewed on open, close and Save As and is
  never saved, so paste can tell another deck, or the other copy of a Save As
  (which shares the ids and the `deckToken`), from this one.

"Enough JSON does wonders": the payload is self-describing; the *paste context*
(same slide / cross-slide / cross-deck) decides how references resolve.

### Paste decision tree

Decided by **cursor/focus state**, then clipboard flavors:

1. **A slide copy** → insert a new **slide** after the current one, wherever the
   paste lands. While a text box is being edited, the typing is committed first
   as its own undo step, and undo returns to the box with the caret in place.
2. **Text caret active** (editing a text box) → insert **inline** into the text
   (the contentEditable path). Eigendeck-marked HTML is trusted (allowlist);
   foreign HTML falls back to `text/plain`.
3. **Canvas** (no caret) → read the private flavor first:
   - elements flavor → paste **objects** onto the current slide (with reference
     resolution above);
   - else `text/html`/`text/plain` → create a **new text box** (even for a
     partial-text copy);
   - else image → insert an **image**.

### Styling on paste — the rules

**Eigendeck text styling is dictated by the element *type*/preset, not by the
pasted content.** In a text element, **font, size, and underline are not
authorable** (Eigendeck has no underline), so they are **never** preserved —
pasted text always adopts the target preset. Preserve only what the format
toolbar can author: **bold, italic, strikethrough, lists, alignment, uppercase +
letter-spacing, and color.** (This means the paste normalizer / `sanitizeRichText`
should also drop `text-decoration: underline`, keeping only `line-through`.)

Color is the one nuance:

- **Internal** (Eigendeck→Eigendeck) → **preserve color** (it was authored
  intentionally).
- **External** (Word, browser, …) → **strip a whole-string color** (a color
  applied uniformly to the entire pasted run is a source default — Word's black,
  WebKit's baked neutral black — and goes invisible on themed/dark slides), so
  the text inherits the deck theme. **Keep sub-range colors** (a color on part of
  the text is an intentional highlight).

So the default paste normalizes to the deck: preset font/size, theme color,
authorable inline styles preserved.

### Paste modes / commands

Two commands, because a text element deliberately can't hold everything:

| Command | Result |
|---|---|
| **Paste** (⌘V) | Smart default. Best-fit into a **text element**, normalized to the deck: preset font/size, theme color (external whole-string color stripped), authorable inline styles kept. |
| **Paste as…** (Edit menu, explicit) | A **Paste-Special chooser** — the manual override for when the smart default picks the wrong representation. |

The default *is* match-destination (styling is element-type-driven), the inverse
of the platform norm, which suits a theme-driven app. A "Paste and Keep Style" on
⌘⇧V was planned and never built; ⌘⇧V does nothing.

**Paste as…** opens a small modal listing the representations *actually present*
on the clipboard (never a fixed list — only the flavors this clipboard carries),
each mapped to the element type it becomes:

| Representation | Becomes |
|---|---|
| **Text** | text element (as ⌘V) |
| **HTML** | sandboxed **`html` element** (#137) — full source formatting (font, size, color, layout) that a text element would flatten |
| **Image** (PNG/raster) | image element |
| **PDF** | image element (PDF asset) |
| **SVG** | image element (SVG asset) |

This is the industry Paste-Special escape hatch (PowerPoint's "Picture vs Keep
Text Only", InDesign's "Prefer PDF When Pasting"), generalized to whatever the
clipboard actually offers. It also gives us a clean home for "I copied a table
from Word and I *want* the crisp PDF, not text."

### Picking among representations (read order)

There is no single global type priority — the **paste target** decides which
representations it prefers, and we read our **private flavor first**:

1. **Private Eigendeck flavor** (element/slide JSON) → objects/slide. Always
   first, so an internal copy is never mis-picked as a rendered image.
2. Then, for foreign content, the **canvas is text-preferring**: rich text
   (`text/html`/`text/rtf`/non-trivial `text/plain`) → text element; a PDF that
   accompanies rich text is a *rendering* and is skipped (a text-app copy —
   Word/Pages put a PDF next to the real text).
3. **Image / vector** (SVG > PNG > TIFF), and a **PDF with no accompanying rich
   text** (a genuine vector/graphic copy) → image element.
4. `text/plain` → text element.

The `Paste as…` chooser overrides this order on demand.

**Write order matters too.** On copy, put the private flavor and the
representation we most want honored *first* — some readers (browsers, Apple
Pages) are order-sensitive despite the spec saying they shouldn't be.

### Interop — what each app puts on the clipboard

The clipboard is a bag of representations; each app fills it differently, and the
paste ladder (private flavor → data-URL image → screenshot → text) has to land
each one in the right place. The table below is the captured reference; the live
corpus is `e2e/fixtures/clipboard-corpus/corpus.json` (real macOS pasteboard type
lists + representative bodies), exercised by `src/lib/clipboardInterop.test.ts`.

| Source | Key flavors (macOS) | Body shape | Paste branch |
| --- | --- | --- | --- |
| **Eigendeck** element/slide | `dev.eigendeck.clip.v1`, `dev.eigendeck.clip-assets.v1`, a picture, plain text | private envelope + asset blob | **internal** (objects/slide) |
| **Word** — styled sentence | `public.html`, `public.rtf`, plain | `<p><span…>` wrapped run | **text** |
| **Word / Excel / Numbers / Sheets** — a table or cell range | `public.html` (+ rtf / `com.apple.iwork.*`), plain | `<table>…</table>` | **image** (screenshot) |
| **Google Docs** | `public.html`, plain, `org.chromium.web-custom-data` | `<b docs-internal-guid style=font-weight:normal>` styled run | **text** |
| **Google Slides** (copied graphic, #158) | `public.html`, plain, chromium custom | `<b docs-internal-guid><img src=data:…>` — **no image on the clipboard** | **image** (extract data-URL) |
| **Keynote** — text | `com.apple.iwork.keynote.key`, `public.rtf`, plain | (no useful html) | **text** (from rtf/plain) |
| **Browser** — rich selection | `public.html`, plain, `com.apple.webarchive` | `<span>`/`<a>`/`<strong>` | **text** |
| **Browser** — selection with an http `<img>` | `public.html`, plain | `<p>…<img src=https…></p>` | **text** (the image is not fetched) |
| **TextEdit (plain) / terminal / VS Code** | `public.utf8-plain-text` (± chromium) | none | **text** (from plain) |

Notes: a single spreadsheet cell still screenshots (it arrives as a 1×1
`<table>`) — a known, documented behavior, not a bug. A PDF that *accompanies*
rich text (Word/Pages put one next to the real text) is a rendering and is
skipped; a PDF with no rich text is a genuine graphic and pastes as an image.

### Duplicate

**⌘D duplicates the selection in place and never touches the clipboard** — the
industry guard against a stale copy causing an accidental duplicate. **Done** for
all three selection kinds: an element, a multi-selection, and a **slide**
(`duplicateSlide` — group-aware, with animation links, selects the new slide).
Each is a direct store action, so a stale clipboard can't cause a surprise paste.

⌘V is decided by the **clip kind** (which is what you copied): a **slide** clip
pastes the COPIED slide as a new, independent slide after the current one
(`store.pasteSlide` — fresh slide + element ids, no sync/link, standalone); an
**elements** clip pastes objects onto the current slide. This replaced the
interim "⌘V on a slide → duplicate the *current* slide". Cross-deck, the slide's
assets come along in the blob (#217). ⌘D on a slide needs the slide list to have
focus; on the canvas it duplicates the selected elements.

## Implementation stages

1. **Kill `clipboardRef`; unify on the clipboard.** Copy writes the private
   element/slide JSON flavor (marker + base64 in `text/html`) + fallbacks. Paste
   reads private-first, live from the clipboard. Removes the desync class.
2. **Paste decision by caret/focus state** + new-text-box-from-text (incl.
   partial-text copy). Retire the App-vs-SlideEditor split into one dispatch.
3. **Styling normalization** — preset font/size, strip external whole-string
   color, keep internal + sub-range colors, keep authorable inline styles.
4. **Paste modes** — ⌘V (normalize), ⌘⇧V "Paste and Keep Style", and the
   Edit-menu **"Paste as…"** chooser (lists the clipboard's actual
   representations → Text / HTML / Image / PDF / SVG). **Paste as… is done**
   (Edit menu + canvas context menu → `PasteAsModal`); it inspects the clipboard
   (`clipboardRepresentations` over `gatherClipboardTypes`) and, on pick, reuses
   SlideEditor's existing insert helpers via the `eigendeck:paste-as` event.
   Currently an in-webview modal; a native popup-menu version is a follow-up.
   ⌘⇧V "Keep Style" is still TODO — ⌘⇧V is now unbound ("Paste without
   Formatting" / the plain-text ⌘⇧V was removed 2026-07 as redundant with the
   in-editor default).
5. **⌘D duplicate bypasses the clipboard** — DONE (element / multi / slide,
   direct store actions). **⌘V slide-paste** now pastes the COPIED slide as a new
   independent slide (`store.pasteSlide`), not a duplicate of the current — DONE.
6. **Native clipboard** (#217) — DONE. Private formats written by Rust with
   every asset's bytes, so a cross-deck slide or multi-element paste brings its
   files (#167); Cut; slide paste while editing text; the source deck's math
   macros offered on paste; Option-drag copies in the slide list; dragging slides
   into another deck window.

## Testing

- **Round-trip matrix** (`src/lib/copyPasteRoundtrip.test.ts`): every element
  type (text/image/arrow/cover/html/demo/demo-piece/notebook/video) through the
  codec (encode → decode, lossless) and through `pasteInternalClip` (fresh id,
  cross-slide link, distinctive field preserved). A new element type without a
  row is a visible gap.
- **Style matrix** (`src/lib/pasteStyles.test.ts`): whole-string color stripped
  across hex/rgb/named/`<font>`, sub-range + nested colors kept, bold/italic/
  strike kept, underline dropped + line-through kept, font-size/family dropped.
- **Interop corpus** (`src/lib/clipboardInterop.test.ts` over
  `e2e/fixtures/clipboard-corpus/corpus.json`): each real app payload
  (Word/Docs/Slides/Sheets/Keynote/browsers/internal) lands in the right paste
  branch — mirrors the `SlideEditor.handlePaste` ladder; keep in sync.
- **Unit**: the Rust clip format, import rules and commands (`clipfmt`,
  `clipimport`, `clipcmd`, `slidedrag` tests); the legacy `text/html` codec,
  still read on paste; the styling normalizer (font/size dropped, external whole-string
  color stripped, sub-range color + bold kept, internal color preserved).
- **e2e** (real app, via the eigendeck-e2e rig): copy element → canvas paste =
  object; copy partial text → canvas paste = new text box; copy element →
  foreign copy → canvas paste = foreign content (no stale element); copy slide →
  ⌘V in sidebar = new slide, but ⌘D anywhere = duplicate without a clipboard
  read; external black text → theme color; internal colored text → color kept.

## References

- Alex Harri, "The web's clipboard" — the definitive write-up of `text/html`
  private-payload smuggling + the sync/async clipboard APIs.
- Apple: Pasteboard concepts; `NSPasteboard.types` ("richest type available").
- Microsoft: "Control the formatting when you paste text" (default = keep
  source); PowerPoint theme-color-slot flip (black↔white on paste); copy/paste
  slides (private "Internal Slides" format + pane focus).
- Figma: Copy and paste objects; Guide to text (caret vs layer paste).
- Adobe: Illustrator clipboard (AICB/PDF flavors); InDesign "Prefer PDF When
  Pasting"; paste with no insertion point → new frame at page center.
- Chromium: web custom formats ("pickling"); unsanitized HTML async read.
