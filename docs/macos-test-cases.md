# macOS test cases

Cases for the macOS test driver we plan to build in a separate macOS VM. They cover what
the Linux e2e rig cannot reach (see "What genuinely needs a Mac" in
`docs/headless-verification.md`): the shared menu bar, the native toolbar, the Dock, the
real NSPasteboard, Finder, and multi-window behaviour in the shipped WebKit. Cases that
the Linux rig can also run are marked "also Linux"; the Mac driver runs them anyway,
because macOS window and clipboard behaviour differs.

Each case says what to do and what must hold. Run every case on a packaged, signed build
(`npm run tauri build`), not only `tauri dev`, since pdfium, the About panel and Install
LLM Tools only work in a packaged app.

## Driving the app in a VM (lessons from the Tauri 2.12 check, 2026-11-16)

AppleScript through System Events can open menus and read window titles. Synthetic
accessibility clicks do not make the WebView first responder, so Cmd+C and Cmd+V do
nothing until a real pointer click lands in the window; use a small CGEvent click helper
for that. The WebKit inspector console of a Vite dev build exposes the
`window.__eigendeck` seam for reading state, but a test should act through the real menus,
toolbar and keyboard. Finder in a VM may not answer AppleEvents (the DMG layout step timed
out), so keep Finder-dependent cases separate and expect that environment to need setup.
Use a Cargo target directory whose last component is `target`, or dev builds cannot find
their bundled resources (pdfium).

## Multiwindow (#36, branch feat/multiwindow)

### MW-1. Two decks stay separate (also Linux)
Open deck A, then deck B. Each opens in its own window. Edit a text box in each, undo in
one, and check the other is untouched. Wait for autosave, quit, reopen both, and check each
kept only its own edits.

### MW-2. Opening an already open deck brings it to the front (also Linux)
With deck A open, open A again through File → Open, Open Recent, and a Finder double-click.
No second window appears; A's window comes to the front.

### MW-3. An untouched new deck is replaced (also Linux)
Start with a new, unedited deck and open a file. The file replaces the empty deck in the
same window instead of opening a second one. Edit the new deck first and repeat: now the
file opens in a new window.

### MW-4. Comparing two versions of a talk
Open two copies of a deck with the same file name from different folders. Both open, and
the window titles show the folder name so they can be told apart.

### MW-5. Copy a slide with images to another deck, source open (also Linux)
Copy a slide that holds an image, a PDF and a demo from deck A and paste it into deck B.
Every element renders in B, and B's file contains the assets (check after closing A).

### MW-6. Paste after the source deck is closed (also Linux)
Copy the same slide, close deck A, then paste into B. Everything arrives, read from A's
saved file.

### MW-7. Paste after the source deck is deleted or moved
Copy the slide, close A, move A's file to the Trash, then paste into B. The self-contained
clipboard copy supplies the assets; nothing is broken. Repeat with a slide whose assets
exceed the self-contained size limit: the paste goes in and a message says how many items
could not be brought over.

### MW-8. Paste from an unsaved deck that was closed
Copy from a new deck that was never saved, close it without saving, then paste into another
deck. The self-contained copy supplies the content.

### MW-9. Universal Clipboard
Copy a slide on one Mac and paste it into Eigendeck on another Mac signed in to the same
Apple ID. The self-contained copy supplies the content even though the source path does not
exist on the second Mac.

### MW-10. Clipboard data survives quitting
Copy a slide, quit Eigendeck, relaunch, and paste. The content arrives. With lazy clipboard
promises, this checks that Eigendeck fills them in before it quits.

### MW-19. Quit, delete the source file, then paste
Copy a slide with images, a PDF and a demo from deck A. Quit Eigendeck, move A's file to the
Trash and empty it, relaunch, and paste into another deck. Everything arrives, supplied
entirely by the clipboard: with lazy clipboard promises, this checks that Eigendeck filled
in the full self-contained copy before quitting, not just a reference to A. Repeat with a
slide over the self-contained size limit: the paste goes in, falls back to the picture of the
slide, and a message says what could not be brought over. On Linux the clipboard is only
kept after quitting if a clipboard manager is running, so this case is macOS (and Windows)
only.

### MW-11. Pasting into other apps
Copy a slide and paste it into Keynote, Mail and TextEdit. Each gets something sensible:
a picture of the slide and its text.

### MW-12. Present one deck while another stays editable (also Linux, single screen)
Present deck A, both in-window and with a second display attached. Deck B's window stays
fully editable; A's slide changes, speaker view and Escape act only on A. Starting a
presentation from B while A presents shows a message instead.

### MW-13. Menus and shortcuts follow the front window
With two deck windows, use menu items, toolbar buttons and shortcuts (Cmd+S, Cmd+Z, Add
Slide, Present) in each. Every action applies to the deck in front.

### MW-14. The Window menu lists the open decks
The Window menu shows each open deck by title, and choosing one brings it to the front.

### MW-15. Security and Settings windows
Open the Security window from each of two decks: each gets its own window, titled with its
deck, showing that deck's linked files. Settings opens once for the whole app.

### MW-16. Closing the last window keeps the app running
Close every deck window. The app keeps running with no windows. Cmd+N and File → Open start
again, and clicking the Dock icon opens a new deck.

### MW-17. Quit with two unsaved decks
Edit two decks so both have unsaved changes and quit. A prompt appears for each deck in
turn, and each choice (save, discard, cancel) is honoured. Cancel stops the quit.

### MW-18. Native toolbar per window
Each deck window has its own toolbar, and its buttons act on that window's deck.

## Copy and paste across decks: the combination matrix

A cross-deck paste can draw on three clipboard layers (see the #36 design): a reference to
the source deck's file, a self-contained copy of the content with its assets, and a picture
plus text of what was copied. Which layer must succeed depends on four things, and the
driver should run the combinations, not only the single cases above.

The source deck at paste time can be: (S1) open in another window; (S2) the same window as
the target; (S3) closed, file unchanged; (S4) closed, file moved or renamed; (S5) closed,
file deleted; (S6) a new deck that was never saved, now closed; (S7) still open but edited
after the copy, the copied element changed; (S8) still open, but the copied asset deleted
and the deck compacted; (S9) saved under a new name (Save As) after the copy; (S10) closed,
and its file replaced by a different deck with the same name (a sync service, or a restore
from backup); (S11) on a disk that has since been ejected or a network share that dropped.

Between copy and paste: (E1) nothing; (E2) the source window closed; (E3) Eigendeck quit and
relaunched; (E4) Eigendeck force-quit or crashed; (E5) the Mac slept or restarted; (E6)
Eigendeck updated to a newer version; (E7) another app copied something, then Eigendeck's
copy was restored from a clipboard history manager.

The size of the copy: (Z1) small; (Z2) just under the self-contained limit; (Z3) just over
it; (Z4) many small assets that only together exceed the limit; (Z5) one asset larger than
the limit on its own (a long video).

The target: (T1) another deck; (T2) the source deck itself; (T3) a deck that already has
the same asset with identical bytes; (T4) a deck that has an asset with the same ID but
different bytes; (T5) a deck in a different theme, fonts and type scale; (T6) a deck whose
LaTeX preamble lacks macros the copied math uses; (T7) a deck with Typeset math off. (Every
Eigendeck deck has the same slide size, so slide size is not a dimension.)

What must hold. With the source reachable (S1, S2, S3, S7, S9) every combination pastes
completely from the reference layer. For S7 and S9 the paste is what was copied, not what
the source holds now: element content comes from the clipboard as copied, and assets are
taken as they were at copy time (the self-contained copy, or the source's asset only when
its bytes still match). With the source unreachable (S4, S5, S6, S8, S10, S11) the paste must come from
the self-contained copy when the size is Z1 or Z2, and fall back to the picture with a
message saying what could not be brought over for Z3, Z4 and Z5. S10 must never paste
assets from the different deck that now sits at the old path: the clipboard has to carry
the deck's identity, not only its path. E4 is the dangerous event: a crash cannot fill in
lazy clipboard promises, so the small self-contained copy must already be on the clipboard
when the copy happens, not promised. E6 needs the clipboard format to carry a version, and
an older Eigendeck must refuse a newer format cleanly (falling back to the picture) rather
than misread it. T3 must not duplicate the asset; T4 must give the incoming asset a new ID.
T5 to T7 are content cases, below.

## Content that crosses decks

### MW-20. Math that depends on the source deck's preamble (also Linux)
Copy a text box whose math uses a `\newcommand` macro defined only in the source deck's
preamble, and paste it into a deck without that macro. Eigendeck offers to add the missing
macro definitions to the target's preamble; accepting makes the math render, declining
pastes anyway and the math shows as failed with its usual red marker. Check a macro the
target already defines differently: the target's definition is kept and the user is told.
The paste must never silently show broken math with no explanation.

### MW-21. Deck properties stay with the deck (also Linux)
Copy slides from a deck with an author and venue footer and slide numbers into a deck with a
different author, venue and numbering, and into one with the footer turned off. The pasted
slides show the target deck's footer and numbering; the source's author and venue are never
copied, because they are deck properties.

### MW-22. Different theme, fonts and type scale
Paste into a deck with another theme, default fonts and text sizes. Text that uses the
preset defaults takes the target's look; text with explicit colours, fonts and sizes keeps
them; named sizes resolve against the target's scale; "accent" colours follow the target's
theme.

### MW-23. Typeset math setting
Paste a box with math into a deck whose Typeset math is off: the box keeps its own explicit
setting if it has one, and otherwise follows the target deck. Paste a box set to No into a
deck that typesets: it stays No. `\$` stays a literal dollar either way.

### MW-24. Slide groups and builds
Copy one slide of a build group, a whole group, and a selection that spans two groups.
Pasting a whole group keeps it a group with its shared numbering; pasting part of a group
makes ordinary slides; nothing in the target's existing groups changes.

### MW-25. Synced and linked elements
Copy slides that hold a synced element and an animation link between two of the copied
slides. Inside the target, links among the copied slides are kept, links to slides that
were not copied are dropped, and nothing joins or links to anything in the target. Pasting
the same slides twice gives two independent sets.

### MW-26. Demos and demo pieces
Copy a demo piece without its demo, the demo without its pieces, and both together. A piece
must still find its demo's code (the asset comes along); a demo carries its parameters and
state.

### MW-27. Notebooks
Copy a notebook with an edited overlay and a running kernel. The pasted notebook carries
its cells and overlay; it starts with no kernel and never attaches to the source's kernel.

### MW-28. Videos
Copy a slide with a file video and one with a YouTube embed. The embed always works; the
file video follows the size rules (often Z5), and its playback settings come along.

### MW-29. Watched files and trust
Copy an image that the source deck watches on disk into a deck that does not trust that
folder, and into one that does. It arrives as an embedded copy, not watched, and the target's
trust settings are unchanged. Copy from a deck on another machine (Universal Clipboard) whose
watched path does not exist here: no file access is attempted.

### MW-30. Undo and the copied assets
Paste slides with assets, then undo, redo and undo again. The slides go and come back
intact. After undo, compacting the target removes the assets that nothing uses any more,
and redo before compacting still works.

### MW-31. Pasting a slide while editing text (also Linux)
With a text box in editing mode and some new text typed, paste a slide clip. The slide goes
in as the next slide and the window moves to it; nothing of the clip lands in the box. Undo:
the pasted slide goes away, the window returns to the original slide, and the text box is
back in editing mode with the typed text intact and the caret where it was. Undo again: the
typing is taken back. Redo twice restores the typing and then the pasted slide.

### MW-32. Pasting the same thing many times, and big selections
Paste one copied slide ten times, and copy forty slides at once. Assets are stored once in
the target, and the paste finishes without freezing the window, with progress shown if it
takes long.

## Windows and files

### MW-33. The same file under another name
Open a deck, then open it again through a different path to the same file: a symlink, a
different letter case of the name (macOS disks are usually case-insensitive), or an alias.
The existing window comes to the front; a second window on the same file must never open.

### MW-34. Save As onto a deck that is open
In window A, Save As to the path of deck B, which is open in window B. Eigendeck must
refuse (or close B first after asking); it must never overwrite a database another window
has open. Also Save As in A to a new path, then open A's old path: that opens in a new
window as a separate deck.

### MW-35. Renaming, moving or deleting an open deck's file in Finder (general, #216)
While a deck is open, rename it in Finder, move it to another folder, and move it to the
Trash. Check what the window title, the next save and Open Recent do, and that no edits are
lost (a save must not silently write to a deleted file or recreate a stray copy).

### MW-36. The deck file changed by someone else (general, #216)
While a deck is open, let a sync service replace its file with another version. The window
must notice and offer to reload or keep the open version, not keep writing over it.

### MW-37. A deck that fails to open
Open a corrupted file, a non-Eigendeck file renamed to `.eigendeck`, and a file from a newer
Eigendeck, while two good decks are open. Each fails with a message in its own place and the
open decks are unaffected.

### MW-38. Many decks
Open ten decks. Each opens, switching between them stays responsive, and memory use is
recorded for the release notes on resource use.

### MW-39. Dropping files
Drop a deck file onto the Dock icon, onto an open deck window and onto the empty desktop
area of the app. A deck opens in its own window (or comes to the front); dropping an image
onto a deck window still inserts the image into that deck.

### MW-40. Reopening windows after relaunch
Quit with three decks open and relaunch: all three reopen in their window positions. Turn on
"Close windows when quitting an application" (System Settings, Desktop & Dock) and repeat:
nothing reopens. Delete one of the three files before relaunching: the other two reopen and a
message says the third could not be found.

### MW-41. Full screen and Spaces
Put one deck window in full screen and another on a different desktop. Opening, switching
through the Window menu and Cmd+` reach both.

### MW-42. The same asset file watched by two decks
Two open decks both watch the same image on disk. Edit the image: both reload it, each
under its own trust settings, and revoking trust in one leaves the other watching.

### MW-43. A preference changed while several decks are open
Change a global setting (Typeset math in new presentations, default text sizes, the grid)
with two deck windows open. Settings that only seed new decks change no open deck; settings
that apply live update every window.

## Presenting with several windows

### MW-44. Closing a deck window while it presents
Present deck A on a second display, then close A's editor window. The presentation ends
cleanly (or the close is refused while presenting); no orphan presenter window stays on the
projector.

### MW-45. Editing a deck while it presents
Present deck A and edit A in its editor window during the talk. The presenter follows the
edits as it does today; another deck's edits never reach A's presenter.

### MW-46. Second display unplugged during a talk
Present deck A on a projector while deck B is open, then unplug the projector. A's
presentation recovers to the main screen or ends; B is unaffected.

### MW-47. Cmd+C while presenting (general, #216)
Press Cmd+C during a talk of deck A, then paste into deck B. The copy handler does not check
whether a presentation runs, so this probably copies the current slide today; check it
against the behaviour #216 decides, and that it never disturbs the talk.

## Quitting, crashing and saving

### MW-48. Crash with several decks open
Force-quit Eigendeck with three decks open, each with unsaved edits. Relaunch: each deck
recovers what its autosave had written, and nothing from one deck appears in another.

### MW-49. One deck cannot save while quitting
Quit with two edited decks where one file sits on a full or read-only disk. The deck that
cannot save says so and keeps its window open; the other saves and closes; the app does not
quit until the user decides about the failing deck.

### MW-50. Quit from a dialog in another window
With deck A showing its unsaved-changes prompt, choose Quit from the menu while deck B is in
front. Nothing is lost and no prompt is skipped.

### MW-51. Quit while a paste is running
Start a large cross-deck paste and quit before it finishes. The target ends up with the
whole paste or none of it, never a half-written slide.

### MW-52. Sleep and wake
Put the Mac to sleep with two decks open and a copy on the clipboard, then wake it. Both
decks keep working, autosave resumes, and the paste still works.

## Robustness and security

### MW-53. A crafted clipboard
Put a hand-made Eigendeck clipboard item on the pasteboard: a path to a file that is not a
deck, a path outside the user's files, an oversized self-contained copy, an asset whose
declared type does not match its bytes, and HTML with scripts. Eigendeck must reject or
sanitize each without crashing, must only ever read a deck file it can verify, and must
never execute anything from the clipboard.

### MW-54. Clipboard history and privacy
Copy a slide, then check what a clipboard history manager stores: the self-contained copy
holds the deck's content and images. Record this for the documentation, and check that
marking a copy as private (if offered) keeps it out of history.

### MW-55. Two copies of Eigendeck
Run a second Eigendeck (another version, or the same app launched from a different folder)
while the first has a deck open, and open the same deck in it. The second must not write to
a deck the first has open.

## Native clipboard (#217, branch feat/native-clipboard)

The scenarios workflow runs the copy, paste, paste-while-editing and drag scenarios on a
macOS runner through the test MCP server. These cases need a person, or the Mac agent
with computer use, because they depend on a real mouse, the real menu, or other apps.

### MW-56. A real mouse drag of a slide into another deck
With decks A and B side by side, drag a slide from A's slide list onto B's slide list.
While the pointer is over B's list, a blue line shows where the slide will land; release
puts it there, with its images, and A keeps its slide. Release over B's canvas, over the
desktop, or back over A: nothing is added anywhere. Repeat with B partly covering A.

### MW-57. Option-drag in the slide list
Drag a slide with Option held at the drop: the cursor shows a copy and the slide is copied
to the drop point. Release Option before dropping: the slide moves instead. The deck's file
does not grow.

### MW-58. Cut, Copy and Paste from the menu, the keyboard and the right-click menu
Edit > Cut, ⌘X and right-click Cut each remove the selected element and put it on the
clipboard, and paste brings it back; one ⌘Z undoes a cut. Right-click Paste with another
app's text on the clipboard opens Paste as….

### MW-59. A slide pasted while editing text
Copy a slide, double-click a text box, type a word, and paste with ⌘V and with Edit > Paste.
The slide goes in after the current one and the window moves to it. ⌘Z (and Edit > Undo)
returns to the text box with the caret where it was; ⌘Z again removes the typed word.

### MW-60. What other apps receive
Copy an SVG image, a PDF image, a text box with math, a multi-selection and a slide, and
paste each into Keynote, Pages, Mail, Preview (New from Clipboard) and TextEdit. Each gets
the element's own image, or a picture, or its text. Then copy in Safari and paste into
Eigendeck: Safari's content arrives, never the earlier Eigendeck copy.

### MW-61. Math macros from another deck
Copy a text box whose math uses `\R` from a deck that defines it, and paste it into a deck
that does not. A note offers to add the definition; Add makes the math render. Paste into
a deck that defines `\R` differently: the math keeps that deck's definition and a note says
so.
