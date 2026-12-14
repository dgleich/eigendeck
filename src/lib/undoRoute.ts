// Edit > Undo and Redo, like other apps (#228). They undo the typing in the text
// field or text box being edited, and otherwise the last change to the deck. The
// shortcut and the menu item do the same thing, once.
//
// The menu items are Eigendeck's own, with Cmd+Z and Shift+Cmd+Z shown. A key
// press can reach the page's keydown handler, the menu, or both, depending on the
// platform and on whether the page handled it, so an undo the keydown handler just
// ran is not repeated by the menu.
import { eventInTextEditor } from './editableTarget';

export type UndoKind = 'undo' | 'redo';

/** A key press and its menu item arrive within a few milliseconds of each other. */
const SAME_PRESS_MS = 300;
let lastKeyUndo = -Infinity;

/** The keydown handler just ran a deck undo or redo for Cmd+Z. */
export function noteKeyUndo(now: number = performance.now()): void {
  lastKeyUndo = now;
}

export function resetUndoRouteForTests(): void {
  lastKeyUndo = -Infinity;
}

/** Edit > Undo or Redo was chosen (by click, or by its shortcut reaching the menu). */
export function menuUndo(
  kind: UndoKind,
  deck: { undo: () => void; redo: () => void },
  now: number = performance.now(),
): void {
  if (now - lastKeyUndo < SAME_PRESS_MS) return;
  const active = typeof document !== 'undefined' ? document.activeElement : null;
  if (active && eventInTextEditor({ target: active })) {
    textUndo(active, kind);
    return;
  }
  if (kind === 'undo') deck.undo(); else deck.redo();
}

/** Undo or Redo in the text being edited. An editor with its own history (the
 *  notebook's code editor) takes it as the key press; anything else uses the
 *  browser's own text undo. */
function textUndo(el: Element, kind: UndoKind): void {
  const mac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
  const press = new KeyboardEvent('keydown', {
    key: 'z', code: 'KeyZ', metaKey: mac, ctrlKey: !mac, shiftKey: kind === 'redo',
    bubbles: true, cancelable: true,
  });
  if (el.dispatchEvent(press)) document.execCommand(kind);
}
