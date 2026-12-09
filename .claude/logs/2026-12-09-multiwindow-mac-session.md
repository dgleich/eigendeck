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
