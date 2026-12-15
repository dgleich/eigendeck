# 2026-12-09: Multiwindow (#36), the macOS session

This session picked up `feat/multiwindow` from the Linux session's handoff
(`gitignore/2026-12-09-multiwindow-mac-handoff.md`) and did the macOS half in a
macOS 15 VM. It began with a detour: the VM's git showed an unborn branch with every
file staged as new. The virtio-fs share was serving a stale cached entry for a loose
ref (`refs/heads/fix/e2e-pdf-diag`) that `git pack-refs` had deleted on the host, and
git trusted the cached `stat` over `packed-refs`. A VM restart cleared it. Running
git on only one side of the share at a time avoids it.

## Building on the Mac

The macOS-only code compiled and passed clippy on the first try. The Rust tests pass
(129 then, 130 by the end), as do tsc and the 1994 Vitest tests. Two environment
notes: the VM had no Node, so Node 22.14 was installed under `~/.local`, and
`better-sqlite3` in the shared `node_modules` had to be rebuilt for macOS
(`npm rebuild better-sqlite3`). The Linux side needs the same rebuild before its
next Vitest run.

## Testing without clicking

Computer use was not available, but the session's process had Accessibility
permission. Small Swift helpers in the scratchpad read window titles
(CGWindowList), read and pressed menu items, buttons and toolbar items, set
toolbar text fields (AXUIElement), sent a Dock-style quit
(`NSRunningApplication.terminate`), and sent Finder open and Dock reopen Apple
Events (`odoc`, `rapp`) to the dev app by process id. That covered most of the
macOS cases without a person at the screen.

## What changed

- **Dock Quit, logout and shutdown** (`fix(macos)`, new `mac_terminate.rs`). The
  handoff worried these quits were silently refused. Reading tao showed the
  opposite: tao's app delegate has no `applicationShouldTerminate:`, so AppKit
  terminated at once. No deck was asked about unsaved changes, queued autosave
  writes were not flushed, and the open decks were not recorded. The delegate now
  gains that method. With decks open it answers "later" and runs the menu's quit;
  the end of the quit replies yes, and a cancel replies no.
- **MW-4, folder names in titles.** The Linux patch's `display_name` is wired into
  the native window title, and every deck window is retitled when a deck opens,
  moves to a new file, or closes.
- **MW-14, Window menu.** The Window menu is now AppKit's Windows menu, marked after
  every `set_menu` (muda finds it through the installed bar, and Open Recent
  rebuilds the bar).
- **MW-18, a native toolbar per deck window.** The toolbar's globals became maps
  keyed by window label, each delegate sends to its own window, and each window's
  `NSToolbar` has its own identifier so AppKit does not keep them in step. The
  main-only restriction and `native_toolbar_here` are gone.

## Results

Passed on macOS 15 (dev build, driven through Accessibility and Apple Events):

- Step 2.1, the lock: both lock tests pass on macOS, and decks open, save and
  reopen without "database is locked". MW-55 (a second copy of the app) was not
  run, because a second copy with the same identifier is forwarded to the first by
  the single-instance plugin.
- Step 2.2, the toolbar with two decks: passed, and then superseded by MW-18.
- MW-16: with no windows, a Finder open made a new window for the deck, and a Dock
  click opened a new empty deck.
- Dock Quit (step 3.1), and MW-17 with one dirty deck: a clean deck quits at once,
  and a dirty one shows the unsaved alert. Cancel keeps the app, and a second quit
  works. Don't Save and Save both quit, and Save writes the file. MW-17 with two
  dirty decks at once was not run.
- MW-40 in part: with "Close windows when quitting" off, relaunching reopened both
  decks at their saved frames, with their folder-name titles. The cold launch from
  Finder was not run (it needs a bundled build).
- MW-4, MW-14 and MW-18 as described above.

Found and not fixed: a deck opened by a second launch (single-instance forward)
opens exactly on top of the first window rather than offset from it.

Not run yet: MW-13, MW-15, MW-33, MW-34, MW-37, MW-38, MW-41, MW-43 to MW-46,
MW-48 to MW-50, MW-52, and the second-display parts of MW-40 and MW-41.

Shared code changed: `deckwindows.rs` (quit steps, toolbar install on window
creation, MW-4 helper), `lib.rs` and `App.tsx` (one line: `native_toolbar_active`).
The Linux side should rerun the e2e suite.

## Second macOS pass, with computer use (later on 2026-12-09)

A second session ran the cases left above, driving the app through computer use in
background mode (clicks, menus and toolbar presses on a window that stays behind
the user's work). Two environment notes. Building in `src-tauri/target` on the
VirtualBuddy share fails, because the share hands back empty object files, so the
build used `CARGO_TARGET_DIR=~/eigendeck-build/target`. And an unbundled
`tauri dev` binary cannot be targeted by computer use, so the app ran as a debug
bundle (`npm run tauri build -- --debug --bundles app`), with Finder opens sent as
`open -a <bundle> <file>`. Background control cannot type into the web view, drive
an Open or Save panel, or send most Cmd shortcuts, and full-screen control was not
granted, so cases that need those are marked below.

### Fixed

- **A new deck window opened exactly on top of main** (the known bug). Every deck
  window restored the one remembered window frame from localStorage, which all
  windows share, so it jumped from the offset Rust gave it onto main. It affected
  every new window, not only a second launch. Only main now keeps the remembered
  frame (`keepsSavedBounds`). Checked in the app: a second deck now opens offset.
- **A deck from a newer Eigendeck was silently downgraded** (MW-37).
  `create_schema` stamped this build's version over format 99 and the session
  kept writing. `open_db` now refuses a newer format with a message, and leaves
  the file untouched. Checked in the app.
- **A deck that could not save was closed anyway** (MW-49). `flushToSqlite`
  swallowed a failed write, so Save marked the deck clean and the quit closed it.
  On a full disk image the deck lost its last two slides without a word. The
  flush now reports failure, Save says so and keeps the deck dirty and open, and
  the quit stops. Checked in the app: the other deck saved and closed, the full
  one stayed with an error, and after freeing space the next quit saved all of it.

### Results

Passed:

- MW-13. Slide > New Slide and the native toolbar act on their own window's deck,
  and the Window menu switches the front deck. Later, with full-screen control,
  the keyboard: Cmd+Shift+N and Cmd+Z changed only the front deck (checked in each
  deck file), Cmd+S saved the front deck and left the other one dirty, F5
  presented the front deck, and Cmd+` moved between the two windows.
- MW-15. Each deck gets its own Security window titled with its deck; Settings
  opens once for the app. (Neither test deck had linked files to list.)
- MW-17 with two dirty decks. Save saved and closed d01, Cancel on d02 stopped the
  quit, and a second quit with Don't Save closed d02 and quit.
- MW-33. A symlink, a different-case name and `/tmp` against `/private/tmp` all
  brought the open window forward; no second window. Finder aliases were not
  tried, because Finder in this VM does not answer Apple Events, and Finder
  resolves an alias before it sends the open anyway.
- MW-34 (run once Documents access was allowed). In window A, Save As onto deck
  B's file, which window B has open, was refused after macOS's Replace prompt:
  "beta.eigendeck" is open in another window. B's file was untouched. Save As in A
  to a new name moved A's window to the new file, and opening A's old path then
  gave a new window with a separate deck (an edit there changed only that file).
- MW-37, with the fix above. A text file, a truncated deck and a corrupted deck
  each fail with their own message; the open decks are unaffected.
- MW-38. Eleven deck windows open, the Window menu lists them all, and switching
  is immediate. Memory grew about 1.4 GB for eight more decks, roughly 175 MB per
  deck window (app process plus its WebContent process, debug build).
- MW-40, cold launch and missing file. The real setting could not be changed from
  the session, so a throwaway build (never committed) forced
  `mac_keeps_windows()` on and logged the Finder open. A Finder-style open of a
  third deck at cold launch arrived before setup (`launched=false`), main took it,
  the four saved decks reopened at their saved positions, and none opened twice.
  With one saved file removed, the rest reopened and a message named it.
- MW-41, in part. A deck window in full screen and another on the desktop: the
  Window menu reaches both, switching Spaces each way. Cmd+` cycles the deck
  windows on the current Space but does not leave a full-screen Space, which is
  standard macOS behaviour for every app.
- MW-43. A seed setting (default title size) changed no open deck, and live
  settings (Compact toolbar, the toolbar's insert buttons) changed every window at
  once. The settings were put back afterwards.
- MW-44, single display. Closing a deck's window while it presents in that window
  ends the talk cleanly and frees the presenting slot: another deck can present
  next. Presenting a second deck while one presents shows the MW-12 message.
- Slide drag and drop in the sidebar, with two deck windows open: dragging the
  first slide below the last reordered that deck (on screen and in its file), and
  the other window's deck was unchanged. Dragging slides between deck windows
  belongs to cross-deck copy (#217) and was not tried.
- MW-48. After a force quit with three edited decks, each reopened with what its
  autosave had written, and nothing crossed between decks.
- MW-49, with the fix above.
- MW-50. With d01's unsaved prompt showing and d02 in front, Quit from the menu did
  nothing (the prompt is app-modal). Saving d01 closed it; nothing was lost or
  skipped.

Not run, needs a person or a different setup:

- MW-40 with the real "Close windows when quitting" setting turned off, and the
  Finder double-click from Finder itself: changing the global setting was refused
  in this session.
- MW-52 (sleep and wake): sleeping the VM would suspend this session too.

Found and not fixed:

- Edit > Undo and Redo chosen from the menu bar do nothing to a deck, in one
  window or several. They are AppKit's predefined items, which send `undo:` to the
  web view; the app's undo listens for the Cmd+Z key, which reaches the page only
  from the keyboard. Not specific to multiwindow.
- A file that fails to open from outside leaves a new, empty Welcome window behind
  (MW-37). Harmless, but a stray window.
- Two Security windows from different decks open at the same position, one on top
  of the other.
- A quit that is cancelled part way keeps the decks it already closed closed (the
  clean ones and any saved), like macOS document apps.
- Don't Save keeps edits that autosave already wrote to the file, in one window or
  several. This is the existing autosave design.

### A second display with BetterDisplay (2026-12-10)

VirtualBuddy cannot give a macOS guest a second display (Apple's Virtualization
framework allows one per guest). BetterDisplay 4.3.7 (the 4.x line still supports
macOS 15; version 5 needs macOS 26) creates a virtual screen inside the guest,
which macOS treats as a real second monitor. It is driven from the command line:
`BetterDisplay create -type=VirtualScreen -virtualScreenName=Projector`, then
`set -type=VirtualScreen -name=Projector -connected=on` or `=off` to plug and
unplug it. It is installed in `~/Applications`, with the Projector screen left
disconnected.

- MW-12 with a projector: projector mode opened the slides on the second screen
  and turned the deck's window into the speaker view. Another deck stayed fully
  editable (two slides added), its edits never reached the projector, and Next in
  the speaker view moved only that talk.
- MW-44 with a projector: closing the presenting deck's window closed its
  projector window too; nothing was left on the second screen.
- MW-45: while a deck presents in projector mode its window is the speaker view,
  so it cannot be edited during the talk; another deck's edits never reach it.
- MW-46, **failed, then fixed**. Unplugging the projector mid-talk left the talk
  running, and macOS moved the projector window, still 2560 by 1440 and above the
  menu bar, onto the main screen, which turned entirely white. The menu bar and the
  speaker view were hidden behind it. The speaker view now notices the display
  going away, closes the projector window and ends the talk, back in the editor on
  the same slide; another deck can present right after. Checked in the app.
- MW-40 with a second display (keep-windows forced on in a throwaway build, as
  before): a deck window moved to the projector (with Swap Displays) reopened on
  the projector after a relaunch, and with the projector unplugged it reopened on
  the main screen instead of off-screen.
- Swap Displays works: it moved the slides to the main screen and the speaker view
  to the projector.
- MW-41 with a deck in full screen on the projector and another on the main
  screen (2026-12-13): the Window menu brings each forward from either screen, and
  Cmd+` moves between them, since each screen shows its own Space. Leaving full
  screen put the deck back on the projector at its earlier frame.
- MW-41, opening a deck, **failed, then fixed** (0e163b7). With the full-screen
  deck in front, a deck opened from outside first focused that deck, switching
  Spaces, and then opened beside it with its frame: a window the size of the whole
  projector, inside the full-screen Space, covering the deck there. For
  comparison, TextEdit and Maps open the new document as a tab of the full-screen
  window (macOS's default "Prefer tabs: in full screen"). David decided against
  tabs: opening a deck must never switch Spaces. A deck from outside now goes to a
  deck window only on the screen under the pointer, on the Space it shows, and not
  in full screen; otherwise a new window opens centred on that screen at a normal
  size. From the menu of a full-screen deck it goes to the other screen. Checked:
  pointer on the main screen (new deck on its desktop), pointer on the projector
  (normal size in the Space shown there), and Open Recent from the full-screen
  deck (main screen, stepped clear of the window already centred there).
- MW-41 with a second desktop on the main screen, added and removed through
  Mission Control's accessibility actions: the Window menu reaches a deck on the
  other desktop and switches to it, each way. Cmd+` cycles the deck windows on the
  Spaces shown now (this desktop and the projector), which is normal macOS
  behaviour. A deck opened from outside opens on the desktop the user is on, in
  both directions, without switching.

Notes for the next pass: a rebuilt debug bundle asks again for Desktop folder
access and loses its computer-use grant, so test decks now live in
`~/eigendeck-test-decks`, which needs no permission. While a stale shared-folder
cache shows `src/lib/fonts.ts` padded with NUL bytes, build and run the gates
from a `git archive` copy of HEAD outside the share, with a real copy of
`node_modules` (Vite refuses files reached through a symlink out of the project).

To review (David, in one batch): the wording of the error dialogs, and the
windows they appear in. The dialogs are titled only "Error" with a body like
"Failed to save: ..." or "Failed to open: file is not a database", and the MW-49
one reads "Failed to save: Error: some changes could not be written to the file".
Messages come from `showError` in `fileOps.ts`, the clean-close path in `App.tsx`
and Rust strings such as the newer-format and "open in another window" refusals in
`storage.rs`. On windows: a failed open from outside leaves an empty Welcome
window, two Security windows open at the same spot, and the "not reopened"
notice after a restore lands on whichever deck window finishes loading first
(every window asks `take_restore_notes` on boot), not necessarily the one in front.

Shared code changed in this pass: `App.tsx`, `windowLabels.ts`, `fileOps.ts`, `SpeakerMode.tsx`,
`presentation.ts` and `storage.rs`. The Linux side should rerun the e2e suite.
Testing used the debug bundle, which shares its bundle identifier with an
installed Eigendeck, so its recent-files list now holds test decks from the
session scratch folder.
