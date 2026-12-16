// Returning to the text box after undoing a slide paste (Task 3.4, #217).
//
// A slide pasted while editing text goes in as the next slide. Undoing that paste
// should put the user back where they were: editing the same text box, with the
// caret where it was. The paste arms a resume; undoWithNav checks it after each
// undo, and once the pasted slide is gone, it hands the caret to the text box.
// This module holds no store imports, so the store can import it.

type Armed = { slideId: string; elementId: string; caret: number; pastedSlideId: string };

let armed: Armed | null = null;
let pending: { elementId: string; caret: number } | null = null;

export const RESUME_EVENT = 'eigendeck:resume-editing';

/** A slide was pasted while editing: remember the text box and caret. */
export function armResume(r: Armed): void {
  armed = r;
  pending = null;
}

/** After an undo: when that undo took away the pasted slide, the text box to
 *  return to. A pasted slide already gone before the undo (deleted by hand) ends
 *  the offer. */
export function checkResume(
  before: readonly { id: string }[],
  after: readonly { id: string }[],
): { slideId: string; elementId: string } | null {
  if (!armed) return null;
  const pasted = armed.pastedSlideId;
  if (!before.some((s) => s.id === pasted)) { armed = null; return null; }
  if (after.some((s) => s.id === pasted)) return null;
  const { slideId, elementId, caret } = armed;
  armed = null;
  pending = { elementId, caret };
  if (typeof window !== 'undefined') window.dispatchEvent(new CustomEvent(RESUME_EVENT, { detail: { elementId } }));
  return { slideId, elementId };
}

/** The caret to resume editing at, taken once, for this text box only. */
export function takeResume(elementId: string): number | null {
  if (!pending || pending.elementId !== elementId) return null;
  const { caret } = pending;
  pending = null;
  return caret;
}
