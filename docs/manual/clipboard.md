# Cut, copy, and paste

## The rule

What a paste does depends on **where** you paste and **what's on the clipboard**.

**Pasting onto the canvas** (nothing being edited) adds a new element:

- **An image, SVG, or PDF** copied from another app (Excel, Pages, Preview, a
  browser, a screenshot) → inserted as an image element. Eigendeck reads the
  richest form available, preferring **vector (SVG) → PDF → PNG/JPEG**, so a
  chart copied from Office comes in as crisp vector art rather than a bitmap when
  the app offers both.
- **A file copied in Finder / Explorer / Files** (select an image, SVG, or PDF
  file in the file manager and copy it) → inserted from the file's bytes, exactly
  like dragging the file onto the slide.
- **A table, a code block, math, or an embedded picture in HTML**, with no image
  on the clipboard, such as a **Google Sheets or Excel range** → Eigendeck renders
  that HTML **in your deck's font** and drops it in as a **picture** (see below).
  This is how you get a spreadsheet table onto a slide.
- **Text**, including other formatted text from Docs, Word or a web page → a new
  text box holding the text.

**Pasting into a text box** (double-click to edit first) inserts **text**.
Formatting from outside Eigendeck is dropped — you get clean plain text in the
box's own style — *unless* the clipboard came from Eigendeck itself (copying a
selection inside another text box keeps its bold/italic/super-/subscript/color).

Copying and pasting **whole elements** (select, ⌘C, ⌘V) duplicates them; across
slides this is also how you set up animations — see
[Sync and link](sync-and-link.md). **Cut** (⌘X, or Cut in the right-click menu)
copies the selection and then removes it, as one undo step; if the copy fails,
nothing is removed.

## Copying between decks and to other apps

A copy in Eigendeck goes to the system clipboard with everything it needs. Paste it
into **another deck** and its images, PDFs, videos, demos and notebook files come
along and are stored in that deck, once, however many times you paste. Paste it
into **its own deck** and nothing new is stored. If the deck it came from is closed
and the copy was too large to carry its files, a note says how many could not be
brought over.

Pasted slides take on the target deck's theme, fonts, footer and numbering. When
pasted math uses macros that the source deck defines in its math preamble and the
target does not, a note offers to add them; if the target already defines a macro
differently, it keeps its own and the note says so.

Other apps get a **picture** of what you copied, its **plain text**, and for a text
box its formatted **HTML**. A copied image goes out as itself: a PNG, an SVG, or a
PDF with a PNG beside it. If you copy something in another app afterwards, the next
paste takes that, never the older Eigendeck copy.

**Pasting a slide while editing a text box** adds the slide after the current one
and moves to it, instead of pasting into the box. ⌘Z removes the slide and puts you
back in the text box where you were; ⌘Z again takes back what you had typed.

## Dragging slides

In the slide list, drag a slide to move it. Hold **Option** (Ctrl on Windows and
Linux) when you drop to **copy** it there instead; the copy is an independent slide
that uses the same images, so nothing new is stored. Drag a slide out of one deck's
window onto **another deck's slide list** to copy it into that deck at the spot
you drop it; its files come along as with a paste.

## HTML pastes become a picture

When you paste a table, a code block, math or a picture in HTML onto the canvas,
Eigendeck:

1. lays the HTML out in your **deck body font** (so it looks on-brand, not like
   whatever font the source used), then
2. **screenshots it to an image** and inserts that, centered.

So a pasted table is a normal image element: it scales, moves, exports, and
shows up in thumbnails like any other picture — no live spreadsheet, no surprise
reflow when you present.

What carries over: the cell text, **bold / italic**, text and background colors,
alignment, and the **borders you actually set** in the source. What's
intentionally replaced: the **typeface** (always your deck font).

One honest caveat for Google Sheets: Sheets includes its faint **default
gridlines** in the copied HTML even when you haven't set any borders, so an
"unbordered" range pastes *with* that light grey grid. To control the lines,
set (or clear) real borders in Sheets before copying — those render exactly as
you set them.

## The reasoning

A picture, not a live table, is a deliberate choice. A slide needs to look the
same every time you present it and when you export to PDF or HTML; a rasterized
snapshot is frozen and predictable, and it travels inside the deck with no
external dependency. Rendering through the browser (rather than re-implementing
spreadsheet layout) means *any* HTML works — lists, headings, quotes, mixed
formatting — not just one app's tables. Forcing the deck font keeps pasted
content consistent with the rest of your slides.

## Workflow

- **Spreadsheet table:** select the range in Sheets/Excel, copy, click the slide
  (don't be editing a text box), paste. Resize the resulting image like any
  picture.
- **Want specific lines:** set the borders in the spreadsheet first; clear them
  for a borderless look (mind the Sheets default-gridline caveat above).
- **Updating a pasted table:** it's a snapshot, so re-copy from the source and
  paste again to replace it.
- **Just the text, no styling:** paste into a text box instead of onto the
  canvas, or use **Paste as… → Text**.
