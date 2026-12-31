// Task 4.1: Option-drag (Ctrl-drag off macOS) in the slide list copies the slide to
// the drop point, as an independent slide like a slide paste (CP-18), with no new
// assets; a plain drag still reorders (CP-47).
import { describe, it, expect, beforeEach } from 'vitest';
import { usePresentationStore, undoWithNav, startNewUndoStep } from './presentation';
import { createDefaultPresentation } from '../types/presentation';
import type { Presentation, Slide, SlideElement } from '../types/presentation';

const img = (id: string): SlideElement => ({
  id, type: 'image', assetId: 'asset-1', syncId: 'sy', linkId: 'ln', position: { x: 0, y: 0, width: 10, height: 10 },
} as unknown as SlideElement);
const slide = (id: string, groupId?: string): Slide => ({ id, notes: id, groupId, elements: [img(`${id}-e`)] } as Slide);

function seed(slides: Slide[]) {
  const p: Presentation = { ...createDefaultPresentation(), slides };
  usePresentationStore.setState({ presentation: p, currentSlideIndex: 0, selectedObject: { type: 'slide' } as never });
  usePresentationStore.temporal.getState().clear();
  startNewUndoStep(); // the seed itself must not swallow the next change's undo step
}
const ids = () => usePresentationStore.getState().presentation.slides.map((s) => s.notes);

describe('copySlide', () => {
  beforeEach(() => seed([slide('a'), slide('b'), slide('c')]));

  it('dragged down, the copy lands after the drop target, and is selected', () => {
    usePresentationStore.getState().copySlide(0, 2);
    expect(ids()).toEqual(['a', 'b', 'c', 'a']);
    expect(usePresentationStore.getState().currentSlideIndex).toBe(3);
  });

  it('dragged up, the copy lands before the drop target', () => {
    usePresentationStore.getState().copySlide(2, 0);
    expect(ids()).toEqual(['c', 'a', 'b', 'c']);
    expect(usePresentationStore.getState().currentSlideIndex).toBe(0);
  });

  it('is an independent copy that reuses the same assets', () => {
    usePresentationStore.getState().copySlide(0, 1);
    const [orig, , copy] = usePresentationStore.getState().presentation.slides;
    expect(copy.id).not.toBe(orig.id);
    const e = copy.elements[0] as unknown as Record<string, unknown>;
    expect(e.id).not.toBe(orig.elements[0].id);
    expect(e.assetId).toBe('asset-1');
    expect(e.syncId).toBeUndefined();
    expect(e.linkId).toBeUndefined();
  });

  it('never splits a build, and the copy joins none', () => {
    seed([slide('a'), slide('g1', 'G'), slide('g2', 'G'), slide('b')]);
    usePresentationStore.getState().copySlide(0, 1); // would land between g1 and g2
    expect(ids()).toEqual(['a', 'g1', 'g2', 'a', 'b']);
    expect(usePresentationStore.getState().presentation.slides[3].groupId).toBeUndefined();
  });

  it('is one undo step', () => {
    usePresentationStore.getState().copySlide(0, 2);
    undoWithNav();
    expect(ids()).toEqual(['a', 'b', 'c']);
  });
});
