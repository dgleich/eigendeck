import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { usePresentationStore, getPasteIdentity } from '../store/presentation';
import { createDefaultPresentation } from '../types/presentation';
import type { Presentation, SlideElement } from '../types/presentation';
import { currentClip, plainTextOf, copySelection, cutSelection, pasteFromClipboard } from './clipCopy';

const el = (id: string, over: Partial<SlideElement> = {}): SlideElement => ({
  id, type: 'text', preset: 'body', html: 'hi',
  position: { x: 10, y: 20, width: 300, height: 100 }, ...over,
} as SlideElement);

function seed(sel: unknown) {
  const p: Presentation = {
    ...createDefaultPresentation(),
    config: { ...createDefaultPresentation().config, deckToken: 'tok', mathPreamble: '\\newcommand{\\R}{\\mathbb{R}}' } as Presentation['config'],
    slides: [
      { id: 's0', notes: '', elements: [el('t1', { html: '<p>Hello</p><p>world</p>' }), el('h1', { type: 'html', html: '<b>ok</b><script>bad()</script>' } as Partial<SlideElement>)] },
      { id: 's1', notes: '', elements: [] },
    ],
  };
  usePresentationStore.setState({ presentation: p, currentSlideIndex: 0, projectPath: '/decks/talk', selectedObject: sel as never });
}
const calls = () => vi.mocked(invoke).mock.calls;

describe('clipCopy', () => {
  beforeEach(() => { vi.clearAllMocks(); });

  it('copies an element, a multi-selection, or the slide', () => {
    seed({ type: 'element', id: 't1' });
    expect(currentClip(usePresentationStore.getState())?.clip.kind).toBe('elements');
    seed({ type: 'multi', ids: ['t1', 'h1'] });
    expect(currentClip(usePresentationStore.getState())?.elementIds).toEqual(['t1', 'h1']);
    seed({ type: 'slide' });
    const c = currentClip(usePresentationStore.getState());
    expect(c?.clip.kind).toBe('slide');
    expect(c?.elementIds).toEqual(['t1', 'h1']);
  });

  it('gives other apps the plain text of text and html elements', () => {
    seed({ type: 'slide' });
    expect(plainTextOf(usePresentationStore.getState().presentation.slides[0].elements)).toBe('Hello\nworld\n\nok');
  });

  it('writes the copy through Rust with the deck identity and preamble; html is sanitized (G5)', async () => {
    seed({ type: 'element', id: 'h1' });
    vi.mocked(invoke).mockResolvedValue({ assets: 0, blob: true } as never);
    expect(await copySelection()).toBe(true);
    const [cmd, { request: args }] = calls()[0] as [string, { request: Record<string, unknown> }];
    expect(cmd).toBe('clip_copy');
    expect(args.kind).toBe('elements');
    expect((args.payload as { elements: SlideElement[] }).elements[0].id).toBe('h1');
    expect(args.source).toEqual({ deckToken: 'tok', path: '/decks/talk.eigendeck', pasteIdentity: getPasteIdentity() });
    expect(args.preamble).toBe('\\newcommand{\\R}{\\mathbb{R}}');
    expect(String(args.html)).toContain('<b>ok</b>');
    expect(String(args.html)).not.toMatch(/script/i);
  });

  it('a cut whose copy fails deletes nothing (Review Focus 5, #233)', async () => {
    seed({ type: 'element', id: 't1' });
    vi.mocked(invoke).mockRejectedValue(new Error('clipboard unavailable'));
    expect(await cutSelection({ slideListFocused: false })).toBe(false);
    expect(usePresentationStore.getState().presentation.slides[0].elements.map((e) => e.id)).toEqual(['t1', 'h1']);
  });

  it('a cut deletes what it copied once the copy is written', async () => {
    seed({ type: 'multi', ids: ['t1', 'h1'] });
    vi.mocked(invoke).mockResolvedValue({ assets: 0, blob: true } as never);
    expect(await cutSelection({ slideListFocused: false })).toBe(true);
    expect(usePresentationStore.getState().presentation.slides[0].elements).toHaveLength(0);
  });

  it('cuts a slide only from the slide list', async () => {
    seed({ type: 'slide' });
    vi.mocked(invoke).mockResolvedValue({ assets: 0, blob: true } as never);
    expect(await cutSelection({ slideListFocused: false })).toBe(false);
    expect(usePresentationStore.getState().presentation.slides).toHaveLength(2);
    expect(await cutSelection({ slideListFocused: true })).toBe(true);
    expect(usePresentationStore.getState().presentation.slides.map((s) => s.id)).toEqual(['s1']);
  });

  it('pastes an Eigendeck copy from the clipboard; nothing there means fall back', async () => {
    seed({ type: 'slide' });
    usePresentationStore.getState().selectSlide(1);
    vi.mocked(invoke).mockResolvedValueOnce({
      kind: 'elements', missing: 0, preamble: null, sameDeck: true,
      payload: { v: 1, kind: 'elements', elements: [el('t1')], fromSlideId: 's0', fromSlideIndex: 0, fromDeck: getPasteIdentity() },
    } as never);
    expect(await pasteFromClipboard()).toBe(true);
    expect(calls()[0]).toEqual(['clip_paste', { pasteIdentity: getPasteIdentity() }]);
    expect(usePresentationStore.getState().presentation.slides[1].elements).toHaveLength(1);
    vi.mocked(invoke).mockResolvedValueOnce(null as never);
    expect(await pasteFromClipboard()).toBe(false);
  });
});
