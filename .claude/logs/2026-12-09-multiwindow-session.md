# Several decks at once: multiwindow on one process — 2026-12-07 → 12-09

This arc follows the v26.11.30 beta. It covers the design and the cross-platform
implementation of multiwindow (#36) on the branch `feat/multiwindow`. The macOS-only
parts still need a session on a Mac.

## What David asked for

David wanted several decks open at once. He named four uses: reusing old material,
working on two talks, comparing versions, and presenting one deck while others stay
open. He chose one app process with one window per deck. He also asked to copy
slides between decks, which we later split into its own design and issue (#217)
because it does not depend on multiwindow. On the Mac he wants Eigendeck to behave
like a Mac app, including reopening decks after a relaunch when the system setting
asks for it. The spec is `docs/superpowers/specs/2026-12-07-multiwindow-design.md`
and the plan is `docs/superpowers/plans/2026-12-08-multiwindow.md`.

Before writing code we started `docs/macos-test-cases.md`, a catalog of cases for a
future macOS test driver that will run in a separate VM. David asked for many more
edge cases and combinations than the first draft had, including quitting and then
deleting a deck's file (MW-19). The catalog now runs from MW-1 to MW-55.

## How it is built

The largest change was in storage. Rust used to keep one global SQLite connection;
it now keeps one per deck, keyed by the window label. Every storage command takes
the calling window and resolves its deck, and an inner function does the work so the
CLI and the tests can call it with their own deck key. Child windows carry their
owner in the label (`presenter-<owner>`, `security-<owner>`), so a Security window
reads its own deck's files. Tauri 2 broadcasts events to every window by default, so
every listener that belongs to one window now uses `listenHere`, and Rust sends with
`emit_to`.

Eigendeck identifies an open deck by its file, not its path, so a symlink cannot open
the same deck twice. It also takes an advisory lock on Unix so a second copy of the
app refuses a deck the first has open. Windows locks are mandatory and would block
SQLite's own handle, so Windows relies on the in-app registry alone. A test found
that the atomic save replaces the file, which silently dropped the lock after the
first save. The app now registers the deck again after every save.

Opening routes through one function that raises a window that already has the deck,
reuses a window holding an untouched new deck, or opens a new window. Closing asks
each deck about its own unsaved changes. Quit visits the decks in turn, main first,
and a cancel or a failed save stops it. Menu items act on the deck window in front.
One deck presents at a time, and a second deck that tries is refused with a message.
Each deck has its own Security window, titled with the deck.

## Testing

Five new e2e probes drive two or three decks in the real app by switching WebDriver
window handles. The full suite passed after every task. Along the way the e2e
runners turned out to leak about 5,600 temporary folders, which filled the disk and
let WebKit drop an 840 MB core file in the repo. The runners now remove each run's
folders.

## What the final review found

A fresh reviewer read the whole branch at the end and found problems the tests
could not see. The worst was the lock. It used flock on the deck file, which
Linux keeps apart from SQLite's fcntl locks, but macOS does not, so on a Mac every
deck would have failed to open. The lock now sits on a separate lock file in the
app's data folder. Quit also moved on when any window answered, so a deck closing
on its own during a quit could make the app exit with main's unsaved prompt still
up. An e2e probe reproduced that before the fix. On macOS, a second deck window
drove main's native toolbar and could rename main's deck, and a file opened from
Finder after every window closed was lost. With a Security window in front, menu
items went to the wrong deck. Each fix has a test that failed first. Four smaller
findings wait, and are listed below.

## What is left

The native toolbar for every deck window, the Window menu list of decks, folder names
in window titles (MW-4), and every `#[cfg(target_os = "macos")]` path, including
relaunch restore, need a session on a Mac. Linux cannot compile that code. The
macOS cases in `docs/macos-test-cases.md` are the acceptance list. Issue #36 stays
open until they pass.

The review's smaller findings are not fixed yet. A failed open removes the
window's registration of the file it had before, which the frontend avoids today
by closing first. A pending open outlives a window destroyed before it booted, so
that file then looks open in a window that is gone. File watchers keep running
after their deck window closes. A second launch with main closed focuses nothing,
File menu items do nothing on Linux and Windows when only Settings is open, and
menu_action and request_quit accept any window.
