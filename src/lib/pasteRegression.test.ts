// Behaviors that work today and must keep working through the native-clipboard
// rewrite (docs/copy-paste-regression-catalog.md). These tests drive the paste
// entry point with a clip object and check the deck, not the clipboard format, so
// they stay valid when the clip starts coming from the native clipboard.
import { describe, it, expect, beforeEach } from 'vitest';
import { usePresentationStore } from '../store/presentation';
import { createDefaultPresentation } from '../types/presentation';
import type { Presentation, Slide, SlideElement } from '../types/presentation';
import { pasteInternalClip } from './pasteClip';

const el = (id: string, over: Partial<SlideElement> = {}): SlideElement => ({
  id, type: 'text', preset: 'body', html: 'hi',
  position: { x: 10, y: 20, width: 300, height: 100 }, ...over,
} as SlideElement);

function seed(slides: Slide[], currentSlideIndex: number) {
  const p: Presentation = { ...createDefaultPresentation(), slides };
  usePresentationStore.setState({
    presentation: p, currentSlideIndex,
    isPresenting: false, isDirty: false, projectPath: null,
    selectedObject: { type: 'slide' }, showProperties: true,
  });
  usePresentationStore.temporal.getState().clear();
}
const state = () => usePresentationStore.getState();
const slideById = (id: string) => state().presentation.slides.find((s) => s.id === id)!;

describe('paste regressions (catalog)', () => {
  beforeEach(() => seed([
    { id: 's0', notes: '', elements: [el('e0', { position: { x: 111, y: 222, width: 300, height: 100 } })] },
    { id: 's1', notes: '', elements: [] },
  ], 1));

  it('CP-10: a paste onto another slide keeps the source position', () => {
    pasteInternalClip({ v: 1, kind: 'elements', elements: [slideById('s0').elements[0]], fromSlideId: 's0', fromSlideIndex: 0 });
    const p = slideById('s1').elements[0].position;
    expect([p.x, p.y]).toEqual([111, 222]);
  });

  it('CP-10: an image pasted onto another slide keeps the source position too', () => {
    const img = el('img0', { type: 'image', assetId: 'a1', position: { x: 33, y: 44, width: 200, height: 150 } } as Partial<SlideElement>);
    seed([{ id: 's0', notes: '', elements: [img] }, { id: 's1', notes: '', elements: [] }], 1);
    pasteInternalClip({ v: 1, kind: 'elements', elements: [img], fromSlideId: 's0', fromSlideIndex: 0 });
    const p = slideById('s1').elements[0].position;
    expect([p.x, p.y]).toEqual([33, 44]);
  });

  it('CP-13: the link target is found by slide id after the slides were reordered', () => {
    const clip = { v: 1, kind: 'elements' as const, elements: [slideById('s0').elements[0]], fromSlideId: 's0', fromSlideIndex: 0 };
    // Reorder between copy and paste: s0 moves after s1, so index 0 is now s1.
    usePresentationStore.setState((s) => ({
      presentation: { ...s.presentation, slides: [s.presentation.slides[1], s.presentation.slides[0]] },
      currentSlideIndex: 0,
    }));
    pasteInternalClip(clip);
    const pasted = slideById('s1').elements[0];
    const src = slideById('s0').elements[0];
    expect(pasted.linkId).toBeTruthy();
    expect(pasted.linkId).toBe(src.linkId);
  });

  it('CP-14: a pasted slide clip is normalized: unsafe html is sanitized', () => {
    pasteInternalClip({
      v: 1, kind: 'slide', fromSlideId: 'sX', fromSlideIndex: 0,
      slide: { id: 'sX', notes: '', elements: [el('x', { html: '<img src=x onerror="window.__PWNED=1"><b>ok</b>' } as Partial<SlideElement>)] },
    });
    const pasted = state().presentation.slides[state().currentSlideIndex];
    const html = (pasted.elements[0] as { html?: string }).html || '';
    expect(html).not.toMatch(/onerror|<img/i);
    expect(html).toContain('ok');
  });

  it('CP-17: one undo removes a whole multi-element paste', async () => {
    seed([
      { id: 's0', notes: '', elements: [el('e0'), el('e1', { html: 'two' })] },
      { id: 's1', notes: '', elements: [] },
    ], 1);
    // Undo snapshots use a leading-edge debounce: wait out the seeding burst so
    // the paste starts its own undo step, as a user's paste would.
    await new Promise((r) => setTimeout(r, 400));
    pasteInternalClip({ v: 1, kind: 'elements', elements: slideById('s0').elements, fromSlideId: 's0', fromSlideIndex: 0 });
    expect(slideById('s1').elements).toHaveLength(2);
    usePresentationStore.temporal.getState().undo();
    expect(slideById('s1').elements).toHaveLength(0);
  });

  it('CP-35: an element copy keeps its own colour', () => {
    const red = el('r0', { color: '#ff0000' } as Partial<SlideElement>);
    seed([{ id: 's0', notes: '', elements: [red] }, { id: 's1', notes: '', elements: [] }], 1);
    pasteInternalClip({ v: 1, kind: 'elements', elements: [red], fromSlideId: 's0', fromSlideIndex: 0 });
    expect((slideById('s1').elements[0] as { color?: string }).color).toBe('#ff0000');
  });

  it('CP-18: a slide pasted inside a build goes in after the whole build', () => {
    seed([
      { id: 'b1', notes: '', groupId: 'g', elements: [] },
      { id: 'b2', notes: '', groupId: 'g', elements: [] },
      { id: 'after', notes: '', elements: [] },
    ], 0);
    pasteInternalClip({ v: 1, kind: 'slide', fromSlideId: 'sX', fromSlideIndex: 0, slide: { id: 'sX', notes: '', elements: [el('t')] } });
    const ids = state().presentation.slides.map((s) => s.id);
    expect(ids.slice(0, 2)).toEqual(['b1', 'b2']);
    expect(ids[3]).toBe('after');
    expect(state().currentSlideIndex).toBe(2);
    expect(state().presentation.slides[2].groupId).toBeUndefined();
  });
});
