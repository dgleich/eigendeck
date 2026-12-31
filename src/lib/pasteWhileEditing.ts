// Pasting a copied slide while editing text (Task 3.4, Review Focus 4, #217).
//
// The text box's own paste handler calls this first. When the clipboard holds an
// Eigendeck slide copy, the typing is committed as its own undo step, the slide
// goes in after the current one, and the editor moves there; undo brings the user
// back to the text box (editingResume.ts). Anything else on the clipboard is left
// for the text box to paste at the caret, as before (CP-36).

import { usePresentationStore, startNewUndoStep } from '../store/presentation';
import { armResume } from './editingResume';

/** The caret's position in a text box, counted in characters of its text. */
export function caretOffset(root: HTMLElement): number {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !root.contains(sel.anchorNode)) return 0;
  const r = document.createRange();
  r.selectNodeContents(root);
  r.setEnd(sel.anchorNode!, sel.anchorOffset);
  return r.toString().length;
}

/** Put the caret at a character offset in a text box (the end if past it). */
export function placeCaret(root: HTMLElement, offset: number): void {
  const sel = window.getSelection();
  if (!sel) return;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let left = offset;
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const len = n.textContent?.length ?? 0;
    if (left <= len) { sel.collapse(n, left); return; }
    left -= len;
  }
  sel.selectAllChildren(root);
  sel.collapseToEnd();
}

/** Paste a slide copy while editing. False (and nothing done) unless the
 *  clipboard holds an Eigendeck slide copy this version can read. */
export async function pasteSlideWhileEditing(opts: {
  elementId: string;
  caret: number;
  commitTyping: () => void;
}): Promise<boolean> {
  const { copiesWritten } = await import('./clipCopy');
  await copiesWritten();
  const { invoke } = await import('@tauri-apps/api/core');
  let peek: { kind: 'slides' | 'elements'; newer: boolean } | null = null;
  try {
    peek = await invoke('clip_peek');
  } catch {
    return false;
  }
  if (!peek || peek.kind !== 'slides' || peek.newer) return false;

  const before = usePresentationStore.getState();
  const slideId = before.presentation.slides[before.currentSlideIndex]?.id;
  startNewUndoStep();
  opts.commitTyping();
  startNewUndoStep();
  const { pasteFromClipboard } = await import('./clipCopy');
  if (!(await pasteFromClipboard())) return false;
  const after = usePresentationStore.getState();
  const pastedSlideId = after.presentation.slides[after.currentSlideIndex]?.id;
  if (slideId && pastedSlideId && pastedSlideId !== slideId) {
    armResume({ slideId, elementId: opts.elementId, caret: opts.caret, pastedSlideId });
  }
  return true;
}
