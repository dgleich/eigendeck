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
