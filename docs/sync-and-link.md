# Sync and Link — element relationships across slides

> **Status: authoritative source of truth.** This document settles the
> semantics of Eigendeck's two cross-slide element relationships. Recent bugs
> came from conflating them — read the
> [Common mistakes](#common-mistakes) section before touching this code.

Eigendeck has exactly two ways an element on one slide can relate to an element
on another slide:

| Relationship | Field    | Meaning                                                       |
| ------------ | -------- | ------------------------------------------------------------ |
| **Sync**     | `syncId` | The **same** element shown on multiple slides (a mirror).    |
| **Link**     | `linkId` | An **animation** pairing between two *different* elements.   |

These are independent. An element can have a `syncId`, a `linkId`, both, or
neither. Duplicated elements get **both** (see
[Lifecycle](#lifecycle-duplicate--free--move--animate)).

The four relevant fields are declared in
`src/types/presentation.ts:157-160`:

```ts
linkId?: string;   // animation link: animate between positions in presenter
syncId?: string;   // content link: sync position/text across slides
_linkId?: string;  // stored linkId when temporarily unlinked (for re-linking)
_syncId?: string;  // stored syncId when temporarily unsynced (for re-syncing)
```

---

## Sync (`syncId`) — the same element, mirrored

Two instances that share a `syncId` are **the same element**. They have the
same content, the same style, and the **same position**. Editing one — or
**moving** one — updates all of them. A mirror, not a copy.

- **Editing propagates.** A synced element has one id on every slide that shows
  it (see the addendum below). `updateElement` (`src/store/presentation.ts`)
  replaces every instance with that id by the updated element, so content,
  position, styling, notebook display options, `linkId` and the remembered
  `_syncId`/`_linkId` are the same on every slide. Slides that do not show the
  element are left untouched.

- **Moving propagates.** `moveElementsBy` shifts every instance of each moved
  id on every slide by the same `dx, dy`. Arrows shift all four endpoints;
  everything else shifts `position`.

> **Position is governed by `syncId`, period.** A synced element mirrors
> position by construction. There is no "synced content but free position"
> state — if it has a `syncId`, moving it moves all peers.

---

## Link (`linkId`) — an animation pairing

Two elements that share a `linkId` are **different** elements on different
slides that the presenter **animates between**. The whole point of animation is
that the two have **different positions** (and possibly size/content), so the
presenter tweens from one to the other when advancing slides.

A `linkId` carries **no** positional coupling. It does *not* sync content and it
does *not* make position independent — it is purely an animation pairing. The
`LinkOverlay` UI (the "L" button, `src/components/LinkOverlay.tsx`) lets you pick
a target element on another slide; on click it calls
`linkElements(source, targetSlideIndex, target)`, which sets **only** a shared
`linkId` (via `linkPairDeltas`).

**"L" is non-destructive and never syncs.** It sets `linkId` only — the two
elements stay separate (their own position, content, and notebook recording) so
the presenter can animate between them. Collapsing two elements into one entry
(sync) is a *separate, destructive* operation: it is produced cleanly only by
**duplicate** (the junction model), because two already-existing rows cannot
become one entry without deleting/re-pointing. So "L" deliberately does not, and
must not, set `syncId`.

---

## The key insight: link does **not** free position

Because position is governed by `syncId`, a `linkId` alone cannot give you the
independent positions that animation needs. Independent position comes from
**freeing** the element — *removing its `syncId`* while keeping its `linkId`.

Duplicated elements carry a `linkId`, yet they stay position-synced until one is
freed, because they are one element: moving it moves it on every slide that
shows it. Freeing gives a copy its own id, and only then can it move alone.

---

## Lifecycle: duplicate → free → move → animate

1. **Duplicate.** `duplicateSlide` and `addBuildSlide` keep every element's
   **id**, so the copy shows the same element (one row, one more junction). The
   store derives `syncId = id` for any id on more than one slide
   (`deriveSyncIds`). Duplicate also gives the element a `linkId` if it has none,
   which stays dormant while it is synced and is what a later free uses to
   animate. Duplicate clears `_syncId`/`_linkId` to sever any old remembered
   group.

   Result: the duplicated elements are **mirrored (synced) AND
   animation-capable**. They stay mirrored (same position, edits and moves
   propagate) until you free one.

2. **Free Position.** Run "Free Position" (`freeElement`) on one instance. That
   copy becomes its own element: a new id (a new row with a copy of the data),
   with `_syncId` set to the id of the row it left. It keeps the shared
   `linkId`, so it is now a standalone element that still belongs to the
   animation pair.

3. **Move it.** Now that it has no `syncId`, moving it
   (`moveElementsBy`) affects only this instance — its peer on the other slide
   stays put.

4. **Animate.** The two instances now share a `linkId` but sit at different
   positions, so the presenter tweens between them.

```
duplicate  →  [A: id=g, syncId=g, linkId=L]   [A: id=g, syncId=g, linkId=L]   (mirrored)
free A'    →  [A: id=g, linkId=L]               [A': id=h, _syncId=g, linkId=L]
move A'    →  A' moves alone; A unaffected
present    →  advancing slide animates A → A' (shared linkId L)
```

---

## What each relationship is FOR

- **Linked elements exist only for animation.** A `linkId` pairs elements across
  slides so the presenter tweens between their (different) positions. Nothing
  else — no shared content, no shared position.
- **Synced elements exist to unify information across slides.** A `syncId` makes
  several slides show the *same* element; edit it once, every instance updates.

## How elements join a group (duplicate · copy/paste · promote)

| Action | Result |
| --- | --- |
| **Duplicate slide / Build slide** | Elements become **synced** (mirrored) and carry a `linkId` (animation-capable). One entry in storage (row + junctions). |
| **"L" / Time-Machine button** | An **animation link** only (shared `linkId`). Non-destructive; never syncs. |
| **Copy an element, paste on a DIFFERENT slide** | Decided at paste time from the deck as it is then. If the source is synced, the paste **joins** it: it is the same element (same id) and shows that element's current data. Otherwise the paste is **linked** (animation) to the source if the source still exists, or is an independent copy if it does not. A paste onto a slide that already shows the element, or from another deck, is an independent copy. |
| **Copy an element, paste on the SAME slide** | A plain **independent copy** — no link, no sync (you can't animate between two elements on one slide). Detached. |
| **Promote (greyed "S" badge on a linked element)** | Upgrades an animation link → a **sync**: the clicked element is the master; linked instances become the same single entry (shared id/content/position). DESTRUCTIVE, confirmed. `promoteToSync` (`presentation.ts`). |

> **Copy/paste status: implemented.** `pasteInternalClip` (`pasteClip.ts`)
> asks `pasteDecision(sourceId, targetSlide, slides, sameDeck, sameSlide)`
> (`syncLink.ts`) for one of three outcomes. A **join** inserts the source
> element itself (same id). A **link** inserts a detached copy with a new id and
> then links it to the source with `linkElements`. An **independent** paste
> inserts a detached copy (offset when pasted on the same slide). The clip
> carries the copying window's paste identity (`fromDeck`, renewed on open, close
> and Save As), so a paste into another deck, or into the other copy of a Save As,
> never joins or links by a shared id. Cmd+D (same-slide duplicate)
> stays a detached copy. The link targets the source slide by its **id**,
> captured at copy time, so reordering slides between copy and paste doesn't
> mislink. Images follow the same rules as every other element: until the native
> clipboard (#217), an image paste took its own path and never joined a group.
>
> **Copy carries type-specific state too.** After creating each copy, paste and
> Cmd+D call `runCopyHook(source, copy)` (`elementLifecycle.ts`); the notebook
> hook `cloneOverlay`s the source's recording to the copy's key — a real clone
> for an independent/linked copy, and a no-op (shared) when the copy joined a
> sync group (same overlay key). So copies keep everything intact, recordings
> included. Verified across a real close+reopen by `e2e/copypaste-reload.mjs`.

---

## Field reference

| Field      | Lives where      | Meaning                                                                 |
| ---------- | ---------------- | ----------------------------------------------------------------------- |
| `syncId`   | derived          | Equals the element's `id` when that id is on more than one slide, absent otherwise. Never set by hand. |
| `linkId`   | live             | Animation-pair id. Same `linkId` on different elements ⇒ presenter animates between them. |
| `_syncId`  | remembered       | The id of the row a **freed** element left, so it can re-sync.          |
| `_linkId`  | remembered       | The `linkId` of a temporarily-**unlinked** element, so it can re-link.  |

`_syncId` / `_linkId` are *not* alternate live ids. They are what a freed or
unlinked element remembers, kept so an accidental free or unlink can be undone
from the badges after Cmd+Z history has moved on. They are saved in the row's
data, and deletes never rewrite them. They never take part in animation while
remembered.

### `IDENTITY_KEYS`

`src/lib/syncLink.ts` defines the keys of an element that are not its data:

```ts
export const IDENTITY_KEYS = ['id', 'syncId'] as const;
```

Copies of one synced element are the same element (one row), so `linkId` and
the remembered `_syncId`/`_linkId` are data that every copy shares. Only the id
and the derived `syncId` are identity. `updateElement` no longer needs a
propagation strip, because it writes the same updated element to every copy; the
constant now only names the keys that are not data.

---

## Store API — call these, never hand-build deltas

All sync/link transitions go through a small store API
(`src/store/presentation.ts`). The UI must call these and **must not**
hand-assemble `{ syncId, _syncId, linkId, _linkId }` literals — diverging
hand-built deltas were the source of the link-asymmetry bug (#30) and a
strand-on-unlink bug.

| Store action            | Effect                                                                 |
| ----------------------- | ---------------------------------------------------------------------- |
| `freeElement(id)`       | This slide's copy of a synced element gets a new id and `_syncId` = the row it left. Every copy shares one `linkId` ("Free Position"). |
| `resyncElement(id)`     | This slide's element is replaced by the element in its `_syncId`, so the slide shows that row again. Changes made while freed are discarded. Only while that element is on another slide and not on this one. |
| `unlinkElement(id)`     | Drop `linkId`, remember it in `_linkId`. Refused on a synced element. |
| `relinkElement(id)`     | Restore the remembered `_linkId` back into `linkId`.                   |
| `linkElements(src, slideIdx, tgt)` | ANIMATION link only: both sides get the same shared `linkId`. Never sets `syncId`. Refused for a synced element, or when the merged group would put two of its members on one slide. |
| `promoteToSync(id)`     | Replace each link partner on other slides with this element (same id), so it becomes synced. Destructive and confirmed. |

`unlinkElement`/`relinkElement` compute the delta with a pure helper and route
through `updateElement`. `freeElement`, `resyncElement` and `promoteToSync`
change ids, so they set the slides directly and remap the selection. All of
them flush to SQLite immediately (`flushSyncLinkNow`).

### Pure helpers (`src/lib/syncLink.ts`)

No store, no side effects, trivially unit-testable. The delta helpers return a
`Partial<SlideElement>` touching only the four sync/link fields, and `{}` (no
change) when there is nothing to do.

| Helper                       | Returns                                                  |
| ---------------------------- | -------------------------------------------------------- |
| `deriveSyncIds(slides)`      | The slides with `syncId = id` on every id shown on more than one slide, and no `syncId` elsewhere. Returns the same objects when nothing changes. The store runs it on every change. |
| `pasteDecision(sourceId, targetSlideIndex, slides, sameDeck, sameSlide)` | `'join'`, `'link'` or `'independent'` for a pasted copy (see the join table). |
| `canResync(slides, slideIndex, el)` | Grey S (resync): the `_syncId` element is on another slide and not on this one. |
| `canRelink(slides, slideIndex, el)` | Grey A (relink): another slide still carries the `_linkId`. |
| `hasLinkPartner(slides, slideIndex, el)` | Purple A, and grey S (promote): a different element on another slide shares the `linkId`. |
| `unlinkDelta(el)`            | `{ linkId: undefined, _linkId: el.linkId }`              |
| `relinkDelta(el)`            | `{ linkId: el._linkId, _linkId: undefined }`             |
| `detachDelta()`              | Clears all four (Cmd+D duplicate, independent paste).    |
| `linkPairDeltas(source, target)` | The **symmetric** per-side delta both sides get when linking: shared `linkId` and cleared `_linkId` (the #30 fix). Link-only: never touches `syncId`. |

Badge visibility is computed from the current slides with `canResync`,
`canRelink` and `hasLinkPartner`, so deletes never rewrite ids and undoing a
delete brings its badge back. A synced element shows only the green S: it links
only to its own copies, so it has no A badge and no Unlink. `pasteElementDelta`
and `pruneOrphanedGroups` were removed. `freeDelta` and `resyncDelta` remain but
the store no longer uses them, because free and resync change the element's id.

### Per-type lifecycle hooks (`src/lib/elementLifecycle.ts`)

So the store stays type-agnostic, element types register hooks that fire on
sync/link transitions:

- `onFree(el, freedId)` — fired by `freeElement` **before** the id changes,
  with the freed copy's new id, so a type can seed in-memory caches synchronously.
  Notebooks clone their overlay here.
- `onResync(el)` — fired by `resyncElement`; notebooks
  discard the fork.
- `onMerge(ctx)` — fired by **`promoteToSync`** (the link→sync upgrade), NOT by
  `linkElements` (which is link-only and fires no hook). Notebooks reconcile
  recordings (keep the master's, discard the rest). Runs once per **distinct**
  type among source/target. When the linked notebooks hold DIFFERENT recordings,
  the "S"-badge promote raises a chooser (`PromoteChooser`, driven from
  `App.tsx`) to pick which copy becomes the master before promoting.
- `onCopy(source, copy)` — fired by paste / Cmd+D; notebooks clone the
  recording to the copy (no-op when the copy shares the source's key).

Hooks are registered at app boot (e.g.
`registerNotebookLifecycle`); the store calls only the type-agnostic
`runFreeHook` / `runResyncHook` / `runMergeHook` dispatchers.

---

## Storage / persistence model (`src-tauri/src/storage.rs`)

> See also `SPEC.md` → "Data model — junction table for sync".

The database separates element data from where it appears:

- **`elements`** (`storage.rs:98-107`) — one row per element: `id`, `type`,
  `data` (JSON), promoted `link_id` and `asset_id` columns, plus temporal
  `valid_from`/`valid_to`.
- **`slide_elements`** (`storage.rs:109-116`) — junction: which `element_id`
  appears on which `slide_id`, at what `z_order`.

**A synced element is ONE `elements` row referenced by multiple
`slide_elements` junctions.** That makes editing O(1): one row write, every
slide sees it.

### One id per element, in the session and in storage

An element has one id, and it is its row id. A synced element shows the same id
on every slide, in the session (the Zustand store) and in storage, so there is
no canonical instance and no alias id to translate. The save writes each dirty
slide whole with `db_write_slide(slideId, elements)`: it upserts each element's
row (a new version only when the data differs) and sets that slide's junctions to
exactly that list, in that order. `db_set_slides` writes the slide list and its
order and closes slides that are gone, with their junctions. Both are idempotent,
so writing a slide again, or after an undo restores it, updates rows instead of
inserting them again. See `SQLITE_STORAGE.md` for the commands.

### Load — `syncId` re-derivation (`db_load_presentation`)

The loader counts how many junctions on **live** slides reference each element
(junctions left on a deleted slide do not count, #199). When building each slide's elements, it reattaches the
promoted `link_id`/`asset_id` into the JSON, and — crucially — **re-derives
`syncId` as the canonical element id whenever that row is referenced by more
than one junction** (`storage.rs:1086-1092`):

```rust
if el_count.get(element_id).copied().unwrap_or(0) > 1 {
    obj.insert("syncId".to_string(), Value::String(element_id.clone()));
}
```

So `syncId` is not stored as a column; it is a derived fact of "this one row is
shown on multiple slides." The session derives it with the same rule
(`deriveSyncIds`).

### Import — dedup vs. animation-frame split (`db_import_json`, ~line 685)

Import is the inverse, and it must distinguish true sync from animation frames
(`storage.rs:685-882`):

- For each `syncId` group it tracks the canonical row's **cleaned data**
  (id-stripped, `storage.rs:781-785`).
- **True sync** — a later member with **identical** data/position
  (`storage.rs:793-805`): no new `elements` row, just an extra
  `slide_elements` junction pointing at the canonical id. The duplicate
  instance id dies.
- **Animation frame** — a member with the same `syncId` but **different**
  data/position (`storage.rs:806-827`): kept as a **separate** `elements` row so
  its distinct position survives, and tied to the canonical via a **shared
  `linkId`** so the presenter animates between them. This is issue **#32** — do
  not dedupe animation frames.

### Notebook overlays — owned by the canonical id

Notebook recordings ("overlays") are private per-element assets keyed by the
element's live key `syncId ?? id`, which equals the canonical id for a synced
notebook. On import, the dedup collapses instance ids, so import builds an
`owner_remap` and re-owns any overlay tagged with a now-dead instance id — or
with the group's `syncId` itself — to the canonical element
(`storage.rs:712-718`, `:797-799`, `:831-836`, applied at `:867-877`). Without
this the recording would be unreachable at the element's live key after the
group collapse.

---

## Addendum: SQLite is the source of truth (implemented, #194–#201)

> **Status: implemented (2026-10-06, branch `test/sync-link-hunt`).** SQLite's
> model, described above, is the truth. The in-memory store is a working copy of
> it and uses the same shape, so that saving is a plain write of that copy and
> reopening gives back exactly what was in memory. The sections above describe
> the implemented model; this addendum keeps the reasoning.

### The gap

`SPEC.md` already defines sync the way storage holds it: "Sync = one element row,
multiple slide_elements rows", and "Freeing a synced element = duplicate the
element row, update the junction." The in-session store does not hold that shape.
`duplicateSlide` gives each copied element a fresh id with a `syncId` pointing at
the original, so one synced element on three slides is three objects with three
ids. After a reopen the same element has the row id on every slide, so the store
holds two different shapes depending on whether the deck was reloaded since the
duplicate. The write-through save diffs the previous snapshot against the current
one and has to translate instance ids into row ids with a guess (`syncId ?? id`).
Every bug class found by the 2026-09-24 hunt
(`.claude/notes/sync-link-hunt-2026-09-24.md`) is that guess going wrong, or JS
state that the row cannot hold: edits written to an id nobody owns after the
original is deleted, freed or resynced (#194), undo re-inserting rows that are
already saved (#195), and per-instance state on a one-row element (#196). Smaller
bugs in the same area: remembered ids dropped on save (#198), the loader counting
junctions on deleted slides (#199), the immediate flush skipping the checkpoint
(#200), and undo leaving the slide index out of range (#201).

### Rules

1. **One id per element, and it is the row id.** An element shown on several
   slides has the same id on each of them, in the session and in storage. This is
   the shape the store already has after a reopen.
2. **No JS-only state.** Every field the session holds for an element
   round-trips through its row: its data, `link_id`, and the remembered
   `_syncId`/`_linkId`. `_syncId` is the id of the row the element was freed from;
   `_linkId` is the link it was removed from. They are kept so an accidental free
   or unlink can be undone later from the badges, after Cmd+Z history has moved on.
   All of these belong to the element, so every slide that shows it has the same
   values; copies of one element never differ.
3. **Synced is derived, never set.** An element is synced exactly when its id
   appears on more than one live slide, the rule the loader already uses. The
   session computes `syncId` with that rule in one place after every change.
4. **Write each dirty slide whole.** For a slide that changed, one Rust call
   upserts its elements' rows (a new version only when the data differs) and sets
   its junctions to exactly that list, in that order. This keeps the existing
   write-through decisions (`DESIGN_DECISIONS.md`, `SPEC.md`): only dirty slides
   are written, never the whole deck, and each edit is a new version row. What
   goes away is inferring element adds and deletes from the snapshot diff.

### How the existing decisions map

These are already decided in this document, `copy-and-paste.md` and
`DESIGN_DECISIONS.md`; the rules only change how they are represented.

- **Duplicate / build slide** (join table above): the copies keep the element's
  id, so the new slide's junctions reference the same rows and they are synced.
  They need no link to each other: the presenter (`planPresentTransition`) already
  treats the same id on consecutive slides as static. Duplicate still gives the
  row a `link_id`, which is dormant while the element is synced and is what a
  later free reuses to animate.
- **Free** (`SPEC.md`): the instance gets a new id, a new row with a copy of the
  data, and `_syncId` set to the row it left. It stays linked to that row through
  `linkId`, as in the lifecycle above.
- **Resync**: the instance takes the id in `_syncId` again, so the slide
  references that row and shows its current data (resync means "the same element
  again"; changes made while freed are discarded, per the S2 decision in
  `e2e/resync-position-probe.mjs`).
- **Badges** (`DESIGN_DECISIONS.md`, "Sync badge visibility"): the grey S badge is
  shown only while the `_syncId` row is still on another live slide, and returns
  if a deletion that removed it is undone. The grey A badge follows the same rule
  for `_linkId`. Deletes never rewrite `_syncId`, so `pruneOrphanedGroups` goes
  away.
- **Paste** (join table above; `copy-and-paste.md` resolves references at paste
  time, "if it still exists"): a cross-slide paste joins when its source is in a
  sync group at paste time, and then shows that element's current data;
  otherwise it links to the source if the source still exists, or is an
  independent copy. A paste onto a slide that already shows the element is an
  independent copy, because one row appears at most once per slide.
- **Link** ("different elements on different slides", above): a link is refused
  when it would put two members of one link group on the same slide, so promote
  can never put two copies of one row on a slide.
- **Edits and moves**: applied to every instance with that id, as sync
  propagation does today.
- **Undo / redo**: unchanged (zundo with its debounce). Restoring a snapshot just
  makes some slides dirty, and writing them upserts rows, so an element that is
  already saved is updated, not inserted again.

### Links stay on the element (decided 2026-10-06)

The original junction-model design (commit `35475c0`, 2026-04-14) put `link_id`
on the element row and defined an animation link as "two DIFFERENT elements with
the same `link_id`." That stays, so there is no schema change and no migration.
A link pairs different elements; the copies of one synced element are the same
element and are never linked to each other. `linkElements` already refuses to
link a synced element ("sync and link are mutually exclusive"), and **Unlink is
likewise only offered on an element that is not synced**: to stop a freed copy
animating, unlink that copy.

What this gives up: per-copy link control on a synced element. If a title
synced on slides 1 and 3 animates into a freed copy on slide 2, the link belongs
to the title, so both steps (1→2 and 2→3) animate or neither does. Unlinking a
single copy of a synced element was offered before, but never survived a reopen
(finding A1), so nothing that worked is lost. Moving links to the
`slide_elements` junction would allow per-copy links; it was considered and
deferred because it needs a schema migration.

### Code changes

1. **Duplicate keeps ids.** `duplicateSlide` and `addBuildSlide` keep each
   element's id instead of minting `crypto.randomUUID()`. A paste that joins
   (`pasteClip.ts`) reuses the source's id, and resync takes the `_syncId` row's
   id. Fixes #194.
2. **Replace the save.** The store subscriber's element diff, the add/delete/dirty
   /z-order queues and `flushSqliteBatch` are replaced by: for each slide that
   changed, one new Rust command `db_write_slide(slide, elements)` that upserts
   those elements' rows and sets that slide's junctions to exactly that list in
   that order; plus one command for the slide list's order and deletions. Fixes
   #195.
3. **Derive `syncId`** in one function after every change, instead of setting it
   in duplicate, paste, free and resync.
4. **Save the remembered ids**: the new write stores `_syncId`/`_linkId` in the
   row's data. Fixes #198.
5. **`IDENTITY_KEYS`** loses `linkId`, `_linkId` and `_syncId`, so edits
   propagate them to every copy and copies cannot diverge.
6. **UI**: Unlink hidden on synced elements; S/A badge visibility computed from
   the current slides; `pruneOrphanedGroups` removed.
7. **One-liners**: the loader ignores junctions on deleted slides (#199), the
   immediate sync/link flush also checkpoints (#200), and undo clamps the slide
   index (#201).

Unchanged: the file format and schema, the store's action API, undo, and the
presenter.

### Testing

The acceptance tests are on branch `test/sync-link-hunt`. They failed before
this change and pass after it: 36 unit tests in `src/store/syncHunt.test.ts`, each named with its issue, and 23
entries in `e2e/run-all.sh` (22 hunt scenarios plus `sync-durability-probe`
`mainfile` for #200). They must pass, the guard tests and full suites must stay
green, and the new Rust write commands need their own tests (idempotent, exact
junctions, no duplicate current rows, no version row when nothing changed). Some
existing unit tests assert today's id shapes (for example that a duplicate gets
a fresh id); each of those changes must be called out, not silently edited.

---

## Common mistakes

1. **"`linkId` makes position independent."** No. Position is governed by
   `syncId`. A linked element still mirrors position until you **free** it
   (drop its `syncId`). Animation needs *free* + *linked*, not just *linked*.

2. **"Duplicated elements have independent positions."** No. `duplicateSlide` /
   `addBuildSlide` keep the element's id, so the copies are the **same element**
   (synced, with a dormant `linkId`). Moves and edits propagate until one is
   freed.

3. **Hand-building `{ syncId, _syncId, linkId, _linkId }` deltas in the UI.**
   Don't. Use the store API (`freeElement` / `resyncElement` / `unlinkElement` /
   `relinkElement` / `linkElements`) or the pure helpers in `syncLink.ts`.
   Divergent hand-built deltas caused #30 and the unlink-strand bug.

4. **Letting copies of a synced element differ.** They are one element and one
   row. `linkId` and the remembered `_syncId`/`_linkId` are shared by every copy,
   and only the id and the derived `syncId` are identity (`IDENTITY_KEYS`). To
   give one copy its own position, link or data, free it.

5. **Treating `_syncId`/`_linkId` as live ids.** They are *remembered* ids
   for re-joining after a free/unlink, nothing more. They do not animate, and
   deletes never rewrite them (the badges are computed).

6. **Deduping animation frames on import.** Same `syncId` + **different**
   data/position is an animation frame (#32): keep it a separate row sharing a
   `linkId`. Only same `syncId` + **identical** data dedupes to one row.

---

## Worked example

Two slides; a title box should slide up-and-left as the talk advances.

1. Slide 1 has a `text` element `A` (`id = "a1"`).
2. **Duplicate the slide.** Slide 2 now shows the same element `A`
   (`id = "a1"`), so both copies have the derived `syncId = "a1"` and
   `linkId = "L"`. They are mirrored: edit the text on either, both update;
   move either, both move.
3. On slide 2, select `A` and run **Free Position**. Slide 2's copy becomes
   `A'` with a new id (`"a2"`), `_syncId = "a1"`, and still `linkId = "L"`.
   Slide 1's `A` is no longer synced.
4. Drag `A'` to its new spot. Only `A'` moves — `A` on slide 1 stays put,
   because `A'` no longer has a `syncId`.
5. **Present.** Advancing from slide 1 to slide 2, the presenter sees `A` and
   `A'` share `linkId = "L"` at different positions and animates between them.

On save, slide 1's `A` is one `elements` row; if it were *also* still synced
onto another slide it would carry a re-derived `syncId`. `A'`, being a
separate row sharing `linkId = "L"` with different position, is preserved as its
own animation frame (#32).
