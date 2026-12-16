// Task 3.4 (Review Focus 4): a slide pasted while editing text goes in as the next
// slide; undo takes the slide away and returns to the text box with the caret where
// it was; a second undo takes back the typing. Element clips still paste as text.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { usePresentationStore, undoWithNav, getPasteIdentity, startNewUndoStep } from './presentation';
import { createDefaultPresentation } from '../types/presentation';
import type { Presentation, SlideElement } from '../types/presentation';
import { pasteSlideWhileEditing, caretOffset, placeCaret } from '../lib/pasteWhileEditing';
import { takeResume } from '../lib/editingResume';

const text = (id: string, html: string): SlideElement => ({
  id, type: 'text', preset: 'body', html, position: { x: 10, y: 20, width: 300, height: 100 },
} as SlideElement);

function seed() {
  const p: Presentation = {
    ...createDefaultPresentation(),
    slides: [
      { id: 's0', notes: '', elements: [text('t1', 'old')] },
      { id: 's1', notes: '', elements: [] },
    ],
  };
  usePresentationStore.setState({ presentation: p, currentSlideIndex: 0, selectedObject: { type: 'element', id: 't1' } as never });
  usePresentationStore.temporal.getState().clear();
}

function clipboardHolds(kind: 'slides' | 'elements') {
  const payload = kind === 'slides'
    ? { v: 1, kind: 'slide', slide: { id: 'src', notes: '', elements: [text('x1', 'from the copied slide')] }, fromSlideId: 'src', fromSlideIndex: 0, fromDeck: getPasteIdentity() }
    : { v: 1, kind: 'elements', elements: [text('x1', 'an element')], fromSlideId: 'src', fromSlideIndex: 0, fromDeck: getPasteIdentity() };
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === 'clip_peek') return { kind, newer: false } as never;
    if (cmd === 'clip_paste') return { kind, payload, missing: 0, preamble: null, sameDeck: true } as never;
    return null as never;
  });
}

const slideIds = () => usePresentationStore.getState().presentation.slides.map((s) => s.id);
const html = (id: string) => (usePresentationStore.getState().presentation.slides
  .flatMap((s) => s.elements).find((e) => e.id === id) as { html?: string } | undefined)?.html;

describe('pasting a slide while editing text', () => {
  beforeEach(() => { vi.clearAllMocks(); seed(); });

  it('commits the typing, inserts the slide after the current one, and moves there', async () => {
    clipboardHolds('slides');
    const commitTyping = vi.fn(() => usePresentationStore.getState().updateElement('t1', { html: 'typed' }));
    expect(await pasteSlideWhileEditing({ elementId: 't1', caret: 3, commitTyping })).toBe(true);
    expect(commitTyping).toHaveBeenCalledOnce();
    const st = usePresentationStore.getState();
    expect(st.presentation.slides).toHaveLength(3);
    expect(st.currentSlideIndex).toBe(1);
    expect((st.presentation.slides[1].elements[0] as { html?: string }).html).toBe('from the copied slide');
    expect(html('t1')).toBe('typed');
  });

  it('undo removes the slide and returns to the text box with the caret; a second undo takes back the typing', async () => {
    clipboardHolds('slides');
    await pasteSlideWhileEditing({
      elementId: 't1', caret: 3,
      commitTyping: () => usePresentationStore.getState().updateElement('t1', { html: 'typed' }),
    });
    undoWithNav();
    expect(slideIds()).toEqual(['s0', 's1']);
    expect(html('t1')).toBe('typed');
    const st = usePresentationStore.getState();
    expect(st.currentSlideIndex).toBe(0);
    expect(st.selectedObject).toEqual({ type: 'element', id: 't1' });
    expect(takeResume('t1')).toBe(3);
    expect(takeResume('t1')).toBeNull(); // taken once
    undoWithNav();
    expect(html('t1')).toBe('old');
  });

  it('forgets the text box once the pasted slide is gone some other way', async () => {
    clipboardHolds('slides');
    await pasteSlideWhileEditing({
      elementId: 't1', caret: 3,
      commitTyping: () => usePresentationStore.getState().updateElement('t1', { html: 'typed' }),
    });
    startNewUndoStep();
    usePresentationStore.getState().deleteSlide(1); // the pasted slide, deleted by hand
    startNewUndoStep();
    usePresentationStore.getState().updateElement('t1', { html: 'later' });
    undoWithNav(); // undoes the later edit, not the paste
    expect(takeResume('t1')).toBeNull();
    expect(usePresentationStore.getState().selectedObject).not.toEqual({ type: 'element', id: 't1' });
  });

  it('leaves an element copy to paste as text at the caret (CP-36)', async () => {
    clipboardHolds('elements');
    const commitTyping = vi.fn();
    expect(await pasteSlideWhileEditing({ elementId: 't1', caret: 0, commitTyping })).toBe(false);
    expect(commitTyping).not.toHaveBeenCalled();
    expect(slideIds()).toEqual(['s0', 's1']);
    expect(vi.mocked(invoke).mock.calls.map((c) => c[0])).toEqual(['clip_peek']);
  });

  it('leaves a clipboard without an Eigendeck copy alone', async () => {
    vi.mocked(invoke).mockResolvedValue(null as never);
    expect(await pasteSlideWhileEditing({ elementId: 't1', caret: 0, commitTyping: vi.fn() })).toBe(false);
  });
});

describe('caret offsets in a text box', () => {
  it('counts characters across lines and puts the caret back', () => {
    const root = document.createElement('div');
    root.innerHTML = '<div>ab<b>cd</b></div><div>ef</div>';
    document.body.appendChild(root);
    const ef = root.querySelectorAll('div')[1].firstChild!;
    const sel = window.getSelection()!;
    sel.collapse(ef, 1);
    expect(caretOffset(root)).toBe(5);
    sel.collapse(root, 0);
    placeCaret(root, 3);
    expect(sel.anchorNode?.textContent).toBe('cd');
    expect(sel.anchorOffset).toBe(1);
    placeCaret(root, 99); // past the end: the caret goes to the end
    expect(caretOffset(root)).toBe(6);
    root.remove();
  });
});
