// Task 4.2: dragging a slide from one deck window's slide list into another's.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { usePresentationStore, getPasteIdentity } from '../store/presentation';
import { createDefaultPresentation } from '../types/presentation';
import type { Presentation, SlideElement } from '../types/presentation';
import { dropIndexAt, outsideWindow, slideDragRequest, takeDrop } from './slideDrag';

function list(tops: number[], left = 0, width = 180) {
  const root = document.createElement('div');
  root.getBoundingClientRect = () => ({ left, right: left + width, top: 0, bottom: 2000, width, height: 2000, x: left, y: 0, toJSON: () => ({}) });
  for (const top of tops) {
    const t = document.createElement('div');
    t.className = 'slide-thumbnail';
    t.getBoundingClientRect = () => ({ left, right: left + width, top, bottom: top + 100, width, height: 100, x: left, y: top, toJSON: () => ({}) });
    root.appendChild(t);
  }
  return root;
}

const text = (id: string): SlideElement => ({ id, type: 'text', preset: 'body', html: id, position: { x: 0, y: 0, width: 10, height: 10 } } as SlideElement);

function seed() {
  const p: Presentation = {
    ...createDefaultPresentation(),
    config: { ...createDefaultPresentation().config, deckToken: 'tok', mathPreamble: '\\def\\x{y}' } as Presentation['config'],
    slides: [
      { id: 's0', notes: '', elements: [text('a')] },
      { id: 's1', notes: '', elements: [text('b'), text('c')] },
    ],
  };
  usePresentationStore.setState({ presentation: p, currentSlideIndex: 0, projectPath: '/d/talk', selectedObject: { type: 'slide' } as never });
}

describe('slide drag between windows', () => {
  beforeEach(() => { vi.clearAllMocks(); seed(); });

  it('drops before the thumbnail whose upper half is under the pointer, else at the end', () => {
    const l = list([0, 110, 220]);
    expect(dropIndexAt(l, 50, 10)).toBe(0);
    expect(dropIndexAt(l, 50, 60)).toBe(1);   // lower half of the first
    expect(dropIndexAt(l, 50, 150)).toBe(1);
    expect(dropIndexAt(l, 50, 300)).toBe(3);  // past the last
    expect(dropIndexAt(l, 500, 10)).toBeNull(); // not over the slide list
  });

  it('knows when the pointer has left the window', () => {
    Object.defineProperty(window, 'innerWidth', { value: 800, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 600, configurable: true });
    expect(outsideWindow({ clientX: 10, clientY: 10 })).toBe(false);
    expect(outsideWindow({ clientX: -1, clientY: 10 })).toBe(true);
    expect(outsideWindow({ clientX: 10, clientY: 600 })).toBe(true);
  });

  it('carries the dragged slide as a slide copy, with the deck identity and preamble', () => {
    const r = slideDragRequest(1)!;
    expect(r.payload.kind).toBe('slide');
    expect((r.payload as { slide: { id: string } }).slide.id).toBe('s1');
    expect(r.elementIds).toEqual(['b', 'c']);
    expect(r.source).toEqual({ deckToken: 'tok', path: '/d/talk.eigendeck', pasteIdentity: getPasteIdentity() });
    expect(r.preamble).toBe('\\def\\x{y}');
  });

  it('takes a drop as an independent slide at the drop point', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({
      kind: 'slides', missing: 0, preamble: null, sameDeck: false,
      payload: { v: 1, kind: 'slide', slide: { id: 'x', notes: '', elements: [text('z')] }, fromSlideId: 'x', fromSlideIndex: 0, fromDeck: 'other' },
    } as never);
    expect(await takeDrop(7, 1)).toBe(true);
    expect(vi.mocked(invoke).mock.calls[0]).toEqual(['slide_drag_take', { dropId: 7, pasteIdentity: getPasteIdentity() }]);
    const st = usePresentationStore.getState();
    expect(st.presentation.slides.map((s) => (s.elements[0] as { html?: string } | undefined)?.html === 'z' ? 'new' : s.id)).toEqual(['s0', 'new', 's1']);
    expect(st.currentSlideIndex).toBe(1);
  });

  it('takes nothing when the drop is gone', async () => {
    vi.mocked(invoke).mockResolvedValueOnce(null as never);
    expect(await takeDrop(7, 0)).toBe(false);
    expect(usePresentationStore.getState().presentation.slides).toHaveLength(2);
  });
});
