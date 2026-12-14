import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { menuUndo, noteKeyUndo, resetUndoRouteForTests } from './undoRoute';

// #228: Edit > Undo and Redo work like other apps. They undo the typing in the
// text field or text box being edited, and otherwise the last change to the deck.
// The shortcut and the menu item do the same thing, once.
describe('menuUndo', () => {
  const deck = { undo: vi.fn(), redo: vi.fn() };
  let exec: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    resetUndoRouteForTests();
    deck.undo.mockClear(); deck.redo.mockClear();
    exec = vi.fn(() => true);
    (document as unknown as { execCommand: unknown }).execCommand = exec;
    document.body.innerHTML = '';
  });
  afterEach(() => { (document.activeElement as HTMLElement | null)?.blur?.(); });

  it('undoes and redoes the deck when no text is being edited', () => {
    menuUndo('undo', deck, 1000);
    menuUndo('redo', deck, 2000);
    expect(deck.undo).toHaveBeenCalledTimes(1);
    expect(deck.redo).toHaveBeenCalledTimes(1);
    expect(exec).not.toHaveBeenCalled();
  });

  it('undoes the typing in a focused text field, not the deck', () => {
    const input = document.createElement('input');
    document.body.appendChild(input);
    input.focus();
    menuUndo('undo', deck, 1000);
    expect(exec).toHaveBeenCalledWith('undo');
    expect(deck.undo).not.toHaveBeenCalled();
  });

  it('lets an editor with its own history take it as Cmd+Z or Shift+Cmd+Z', () => {
    const editor = document.createElement('div');
    editor.setAttribute('contenteditable', 'true');
    editor.tabIndex = 0;
    document.body.appendChild(editor);
    editor.focus();
    const seen: string[] = [];
    editor.addEventListener('keydown', (e) => { seen.push(`${e.key}${e.shiftKey ? '+shift' : ''}`); e.preventDefault(); });
    menuUndo('redo', deck, 1000);
    expect(seen).toEqual(['z+shift']);
    expect(exec).not.toHaveBeenCalled(); // the editor handled it
    expect(deck.redo).not.toHaveBeenCalled();
  });

  it('does nothing when the same key press already undid (no double undo)', () => {
    noteKeyUndo(1000);
    menuUndo('undo', deck, 1100);
    expect(deck.undo).not.toHaveBeenCalled();
    menuUndo('undo', deck, 2000);
    expect(deck.undo).toHaveBeenCalledTimes(1);
  });
});
