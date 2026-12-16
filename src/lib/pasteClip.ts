// Paste an internal Eigendeck clip (decoded from the private clipboard flavor,
// clipboardModel.decodeClipHtml) onto the current slide/deck. Platform-agnostic:
// the caller supplies the clip regardless of where the clipboard HTML came from
// (clipboardData on Linux/Windows, the native pasteboard on macOS).
//
// Elements → objects on the current slide, re-resolving cross-slide link/sync
// (pasteDecision + docs/sync-and-link.md). Slide → a new independent slide
// built from the COPIED slide (store.pasteSlide), not a duplicate of the current.

import { usePresentationStore, getPasteIdentity } from '../store/presentation';
import { pasteDecision, detachDelta } from './syncLink';
import { offsetElement } from './offsetElement';
import { runCopyHook } from './elementLifecycle';
import { normalizeUntrustedElement } from './normalizePresentation';
import type { EigendeckClip } from './clipboardModel';
import type { SlideElement } from '../types/presentation';

// A clipboard clip is untrusted: any app can put HTML on the clipboard carrying the
// public, unauthenticated eigendeck marker (clipboardModel), so decoded elements can
// hold arbitrary html AND arbitrary properties (fontFamily/color/geometry). Run the
// same normalize boundary as deck open / undo seeding / history restore (audit H-1 +
// C-2): sanitize html and DROP any element with an out-of-safe-shape property. Mutates
// html in place; returns only the elements safe to install.
function normalizeClipElements(els: readonly SlideElement[] | undefined): SlideElement[] {
  return (els || []).filter((el) => normalizeUntrustedElement(el) !== null);
}

/** Create the cross-slide animation LINK between a freshly-pasted element and its
 *  source (shared linkId), IF the source still exists. Shared by the element
 *  paste (pasteInternalClip) and the asset (image) paste. No-op when the source
 *  slide/element is gone. */
export function linkPastedToSource(pastedId: string, fromSlideId: string | undefined, sourceId: string): void {
  const state = usePresentationStore.getState();
  const srcSlideIdx = state.presentation.slides.findIndex((s) => s.id === fromSlideId);
  if (srcSlideIdx < 0) return;
  if (!state.presentation.slides[srcSlideIdx].elements.some((s) => s.id === sourceId)) return;
  state.linkElements(pastedId, srcSlideIdx, sourceId);
}

export function pasteInternalClip(clip: EigendeckClip, opts: { slideAt?: number } = {}): void {
  const state = usePresentationStore.getState();

  if (clip.kind === 'slide') {
    // Paste the COPIED slide (clip.slide) as a new, independent slide after the
    // current slide/group — NOT a duplicate of the current slide. Same-deck this
    // is "copy slide 2, paste it"; cross-deck it inserts the slide, whose assets
    // Rust has already brought into this deck (clip_paste, #217).
    const s = clip.slide as { elements?: SlideElement[] } | undefined;
    if (s?.elements) s.elements = normalizeClipElements(s.elements); // drop unsafe els before install
    state.pasteSlide(clip.slide, opts.slideAt);
    return;
  }

  // Normalize (sanitize html + validate properties) and drop any unsafe element
  // before the loop clones/installs (audit H-1 + C-2).
  const els = normalizeClipElements((clip.elements || []) as SlideElement[]);
  if (!els.length) return;

  const targetSlide = state.presentation.slides[state.currentSlideIndex];
  // Same slide if pasting back onto the slide we copied from (by id, so slide
  // reordering doesn't fool it).
  const sameSlide = targetSlide?.id === clip.fromSlideId;
  // fromDeck is the copying window's paste identity, so a clip from another deck, or
  // from the other copy of a Save As, is never this deck. A clip without one (from
  // an app version before this field) is treated as this deck.
  const sameDeck = !clip.fromDeck || clip.fromDeck === getPasteIdentity();

  const newIds: string[] = [];
  const toLink: Array<{ pastedId: string; sourceId: string }> = [];
  for (const el of els) {
    // Same slide → independent copy; cross-slide → join the source's sync group
    // (if synced) else link to the source (animation).
    // Decided at PASTE time from the deck as it is now (copy-and-paste.md): a join
    // IS the element (same id, its current data); a link is a new element animated
    // from the source; otherwise an independent copy.
    const decision = pasteDecision(el.id, state.currentSlideIndex, state.presentation.slides, sameDeck, sameSlide);
    const link = decision === 'link';
    const newEl = decision === 'join'
      ? ({ ...state.presentation.slides.flatMap((s) => s.elements).find((e) => e.id === el.id)! } as SlideElement)
      : ({ ...JSON.parse(JSON.stringify(el)), id: crypto.randomUUID(), ...detachDelta() } as SlideElement);
    if (sameSlide) offsetElement(newEl, 40, 40);
    state.addElement(newEl);
    newIds.push(newEl.id);
    // Carry type-specific state (e.g. a notebook's recording) to the copy.
    void runCopyHook(el, newEl);
    if (link) toLink.push({ pastedId: newEl.id, sourceId: el.id });
  }
  for (const { pastedId, sourceId } of toLink) {
    linkPastedToSource(pastedId, clip.fromSlideId, sourceId);
  }
  if (newIds.length === 1) state.selectObject({ type: 'element', id: newIds[0] });
  else if (newIds.length > 1) state.selectObject({ type: 'multi', ids: newIds });
}
