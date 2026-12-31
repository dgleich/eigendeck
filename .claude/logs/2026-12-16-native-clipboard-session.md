# Copy and paste on the native clipboard — 2026-12-15 → 12-16

This arc follows the v26.12.15 beta, which shipped multiwindow. It moves all of
Eigendeck's own copy, cut and paste onto the platform clipboard (#217) on the branch
`feat/native-clipboard`, adds Cut, and adds dragging slides within a deck and between
decks. The macOS and Windows clipboard code still needs a run on those platforms.

## What David asked for

After trying multiwindow, David wanted to copy slides between decks. He named two
details the first design missed: dragging a slide into another deck's slide list, and
copying a slide within its own deck without growing the asset cache. He asked to move
the existing copy, cut and paste onto native formats rather than keep the text/html
trick, and to have many tests that run without a person on Linux and on macOS. Because
copy and paste took several rounds to get right, he asked first for a catalog of what
works today, so the rewrite would keep it; that became
`docs/copy-paste-regression-catalog.md` (CP-1 to CP-50). For macOS testing he chose a
test MCP server for agents first and users later, plus CI on GitHub's macOS runners. He
also decided that #233 (right-click Cut loses data) is fixed in this refresh rather than
in a separate beta. The spec is `docs/superpowers/specs/2026-12-08-cross-deck-copy-design.md`
and the plan is `docs/superpowers/plans/2026-12-16-native-clipboard.md`.

## How it is built

Rust owns the clipboard. A copy is one envelope, the copied JSON with the source deck's
identity and math preamble, and one blob holding every asset the copy uses, written as
two private formats next to public formats for other apps in a single clipboard write.
Because another app's copy replaces the whole clipboard, freshness needs no counter,
which removed the staleness hash and the internal clip that had caused stale pastes.
A paste reads the private formats first, and Rust brings in only the assets the target
lacks, matched by content hash; into its own deck a paste stores nothing. The frontend's
paste rules (join, link, offset, slide insertion) did not change, only where the clip
comes from, so images now follow the same rules as every other element.

Dragging a slide into another deck window does not use an OS drag session, unlike the
spec. All deck windows share one process since multiwindow, so the source window keeps
the pointer, Rust finds the deck window under it, and the drop reuses the copy and paste
code through a clipboard held in memory. This is simpler and testable headlessly; it
cannot drag slides to other apps, which the spec left out anyway.

## What the tests found

Writing the regression tests found #234: assets imported through the CLI had no content
hash, so a same-deck paste stored duplicates. The e2e probes found two more problems
before they shipped. Legacy decks have no identity token until asset security makes
one, so a copy from them could not find its source deck; Rust now also remembers which
window each copy came from. And starting to edit a text box from an effect, as undo does
when it returns to the box after a slide paste, could run before React rendered the box
as editable.

A fresh reviewer then read the whole branch and found five real problems, all fixed
with tests. A copy renders its picture before it is written, so a quick paste read the
previous clipboard; copies now run in order and a paste waits for them. A cut of a
slide deleted whichever slide was current when its copy finished. A slide dragged past
its own window's title bar could drop into a deck window hidden behind it. A text
element's HTML had lost the marker that lets it paste into a text box with its
formatting. And the macOS test called a method objc2-app-kit does not bind.

Verifying those fixes turned up one more. On Linux the last image fallback in the paste
ladder read the clipboard with arboard in a synchronous command, on the main thread.
Now that Eigendeck owns the clipboard after its own copies, GTK has to answer that read
on the same thread, so the paste froze for about four seconds until arboard gave up. A
probe had hidden it behind a fixed wait and looked flaky. The command is async now.

## Still open

The macOS clipboard and the scenarios on the macOS runner have not run yet; the branch
needs a push for the workflow. The Windows clipboard code is checked only by
compiling it in CI. The rustfmt drift in the rest of the crate predates this work; the
files this branch wrote are formatted.
