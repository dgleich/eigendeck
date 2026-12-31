// Copy, cut and paste through the native clipboard (#217, plan Tasks 3.1 to 3.3).
//
// Every element, multi-selection and slide copy goes through Rust (`clip_copy`),
// which writes the private Eigendeck formats (the copied JSON plus every asset it
// uses) and public formats for other apps in one clipboard write. The payload Rust
// carries is the same clip object the paste logic has always used
// (clipboardModel.EigendeckClip), so pasteInternalClip installs it unchanged.
// Edit > Copy and Cut, the keyboard, and the right-click menu all call these
// functions; none of them sends a synthetic key press (#233).

import { usePresentationStore, getPasteIdentity } from '../store/presentation';
import { CLIP_VERSION, type EigendeckClip } from './clipboardModel';
import { textElementClipboardHtml } from './elementClipboard';
import { markAsEigendeckForClipboard } from './clipboard';
import { sanitizeHtml } from './sanitizeHtml';
import { showToast } from './toasts';
import { macrosToAdd } from './preambleMacros';
import type { Slide, SlideElement } from '../types/presentation';

type State = ReturnType<typeof usePresentationStore.getState>;

/** What a copy of the current selection carries, or null when there is nothing to copy. */
export function currentClip(state: State): { clip: EigendeckClip; elementIds: string[]; elements: SlideElement[] } | null {
  const slide = state.presentation.slides[state.currentSlideIndex];
  if (!slide) return null;
  const sel = state.selectedObject;
  const base = { v: CLIP_VERSION, fromSlideId: slide.id, fromSlideIndex: state.currentSlideIndex, fromDeck: getPasteIdentity() };
  if (sel?.type === 'element') {
    const el = slide.elements.find((x) => x.id === sel.id);
    return el ? { clip: { ...base, kind: 'elements', elements: [el] }, elementIds: [el.id], elements: [el] } : null;
  }
  if (sel?.type === 'multi') {
    const els = slide.elements.filter((x) => sel.ids.includes(x.id));
    return els.length ? { clip: { ...base, kind: 'elements', elements: els }, elementIds: els.map((e) => e.id), elements: els } : null;
  }
  if (!sel || sel.type === 'slide') {
    return { clip: { ...base, kind: 'slide', slide }, elementIds: slide.elements.map((e) => e.id), elements: slide.elements };
  }
  return null;
}

/** The plain text of the copied elements, for apps that take only text. */
export function plainTextOf(elements: readonly SlideElement[]): string {
  const textOf = (html: string) => {
    const div = document.createElement('div');
    div.innerHTML = html.replace(/<br\s*\/?>/gi, '\n').replace(/<\/(p|div|li|h[1-6])>/gi, '\n');
    div.querySelectorAll('script, style').forEach((n) => n.remove());
    return (div.textContent || '').replace(/\n{3,}/g, '\n\n').trim();
  };
  return elements
    .filter((e) => e.type === 'text' || e.type === 'html')
    .map((e) => textOf((e as { html?: string }).html || ''))
    .filter(Boolean)
    .join('\n\n');
}

/** The HTML other apps get: a text element's styled HTML (with Eigendeck's
 *  markers, CP-2), or an html element's source, sanitized first (G5). */
async function htmlOf(elements: readonly SlideElement[], slide: Slide, state: State): Promise<string | null> {
  if (elements.length !== 1) return null;
  const el = elements[0];
  if (el.type === 'text') return markAsEigendeckForClipboard(textElementClipboardHtml(el, slide, state.presentation.config, state.presentation.theme).styledHtml);
  if (el.type === 'html') return (await sanitizeHtml((el as { html?: string }).html || '')) || null;
  return null;
}

/** A PNG of the slide, or of the copied elements' area, for other apps. */
async function capturePicture(elements: readonly SlideElement[] | null): Promise<number[] | null> {
  const canvas = document.querySelector('.slide-canvas') as HTMLElement | null;
  if (!canvas) return null;
  const W = 1920, H = 1080, scale = 2 / 3; // render at 1280 by 720
  try {
    const { domToCanvas } = await import('modern-screenshot');
    document.body.classList.add('pdf-capturing');
    let full: HTMLCanvasElement;
    try {
      full = await domToCanvas(canvas, { width: W, height: H, scale, style: { transform: 'none', transformOrigin: 'top left' } });
    } finally {
      document.body.classList.remove('pdf-capturing');
    }
    let out = full;
    if (elements && elements.length) {
      const xs = elements.map((e) => e.position);
      const x0 = Math.max(0, Math.min(...xs.map((p) => p.x))), y0 = Math.max(0, Math.min(...xs.map((p) => p.y)));
      const x1 = Math.min(W, Math.max(...xs.map((p) => p.x + p.width))), y1 = Math.min(H, Math.max(...xs.map((p) => p.y + p.height)));
      if (x1 > x0 && y1 > y0) {
        out = document.createElement('canvas');
        out.width = Math.round((x1 - x0) * scale); out.height = Math.round((y1 - y0) * scale);
        out.getContext('2d')!.drawImage(full, x0 * scale, y0 * scale, out.width, out.height, 0, 0, out.width, out.height);
      }
    }
    const blob = await new Promise<Blob | null>((r) => out.toBlob(r, 'image/png'));
    return blob ? Array.from(new Uint8Array(await blob.arrayBuffer())) : null;
  } catch {
    return null;
  }
}

/** The copy being written. Rendering its picture takes a moment, so a paste, or a
 *  later copy, waits for it: Cmd+C then Cmd+V pastes what was just copied, and two
 *  quick copies land in order. */
let copying: Promise<unknown> = Promise.resolve();

/** Resolves once every copy started so far has been written (or has failed). */
export function copiesWritten(): Promise<unknown> {
  return copying;
}

/** Copy the current selection (or the slide) to the clipboard. True when written. */
export function copySelection(): Promise<boolean> {
  const state = usePresentationStore.getState();
  const target = currentClip(state);
  if (!target) return Promise.resolve(false);
  const run = copying.then(() => writeCopy(state, target));
  copying = run.catch(() => {});
  return run;
}

async function writeCopy(state: State, target: NonNullable<ReturnType<typeof currentClip>>): Promise<boolean> {
  const slide = state.presentation.slides[state.currentSlideIndex];
  const { invoke } = await import('@tauri-apps/api/core');
  const singleImage = target.elements.length === 1 && target.clip.kind === 'elements' && target.elements[0].type === 'image';
  const picture = singleImage ? null : await capturePicture(target.clip.kind === 'slide' ? null : target.elements);
  const config = state.presentation.config as { deckToken?: string; mathPreamble?: string };
  try {
    await invoke('clip_copy', { request: {
      kind: target.clip.kind === 'slide' ? 'slides' : 'elements',
      payload: target.clip,
      elementIds: target.elementIds,
      source: {
        deckToken: config.deckToken ?? null,
        path: state.projectPath ? `${state.projectPath}.eigendeck` : null,
        pasteIdentity: getPasteIdentity(),
      },
      preamble: config.mathPreamble || null,
      picture,
      plain: plainTextOf(target.elements) || null,
      html: await htmlOf(target.elements, slide, state),
    } });
    return true;
  } catch (e) {
    console.error('[clip] copy failed:', e);
    showToast({ kind: 'error', message: 'Eigendeck couldn’t copy that to the clipboard.' });
    return false;
  }
}

/** Cut: copy, then delete what was copied, as one undo step. Nothing is deleted
 *  unless the copy was written (#233). A slide is cut only from the slide list. */
export async function cutSelection(opts: { slideListFocused: boolean }): Promise<boolean> {
  const state = usePresentationStore.getState();
  const sel = state.selectedObject;
  const isSlide = !sel || sel.type === 'slide';
  if (isSlide && !opts.slideListFocused) return false;
  const target = currentClip(state);
  if (!target) return false;
  // What was cut is fixed now: the copy takes a moment, and the user may move on.
  const slideId = state.presentation.slides[state.currentSlideIndex]?.id;
  if (!(await copySelection())) return false;
  const s = usePresentationStore.getState();
  const index = s.presentation.slides.findIndex((x) => x.id === slideId);
  if (index < 0) return false;
  if (isSlide) {
    s.deleteSlide(index);
    return true;
  }
  if (index !== s.currentSlideIndex) s.selectSlide(index);
  usePresentationStore.getState().deleteElements(target.elementIds);
  return true;
}

/** Paste an Eigendeck copy from the clipboard. False when the clipboard holds no
 *  Eigendeck copy this version can read; the caller then pastes the public formats. */
export async function pasteFromClipboard(): Promise<boolean> {
  await copiesWritten();
  const { invoke } = await import('@tauri-apps/api/core');
  let res: PasteResult | null;
  try {
    res = await invoke('clip_paste', { pasteIdentity: getPasteIdentity() });
  } catch (e) {
    console.error('[clip] paste failed:', e);
    return false;
  }
  if (!res) return false;
  await installPasted(res);
  return true;
}

/** What Rust hands back for a paste or a slide drop (clipcmd::PasteResult). */
export type PasteResult = { kind: 'elements' | 'slides'; payload: EigendeckClip; missing: number; preamble: string | null; sameDeck: boolean };

/** Install a pasted or dropped copy: the elements or slides, then a note about
 *  assets that couldn't come along, and the source deck's math macros. */
export async function installPasted(res: PasteResult, opts: { slideAt?: number } = {}): Promise<void> {
  const { pasteInternalClip } = await import('./pasteClip');
  pasteInternalClip(res.payload, opts);
  offerMacros(res.preamble, res.payload);
  if (res.missing > 0) {
    showToast({
      kind: 'warning',
      message: res.missing === 1
        ? 'One image or file couldn’t be brought over, because the deck it came from is no longer available.'
        : `${res.missing} images or files couldn’t be brought over, because the deck they came from is no longer available.`,
    });
  }
}

/** Offer the source deck's math macros that the pasted math needs (Task 3.5). */
function offerMacros(sourcePreamble: string | null, payload: unknown): void {
  const target = usePresentationStore.getState().presentation.config.mathPreamble || '';
  const { add, conflicts } = macrosToAdd(sourcePreamble, target, payload);
  if (add.length) {
    const one = add.length === 1;
    showToast({
      kind: 'info',
      ttl: 20000,
      message: `The pasted math uses ${add.length} math macro${one ? '' : 's'} from the deck it came from. Add ${one ? 'its definition' : 'their definitions'} to this deck’s math preamble?`,
      action: {
        label: 'Add',
        onClick: () => {
          const st = usePresentationStore.getState();
          const cur = st.presentation.config.mathPreamble || '';
          st.updateConfig({ mathPreamble: (cur && !cur.endsWith('\n') ? cur + '\n' : cur) + add.join('\n') });
        },
      },
    });
  }
  if (conflicts.length) {
    const names = conflicts.map((n) => `\\${n}`);
    const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
    showToast({
      kind: 'info',
      message: `This deck already defines ${list} differently, so the pasted math uses this deck’s ${names.length === 1 ? 'definition' : 'definitions'}.`,
    });
  }
}

/** The right-click Paste: an Eigendeck copy pastes directly. A right-click has no
 *  paste event carrying other apps' data, so otherwise it opens Paste as…, which
 *  reads what the clipboard holds and lets the user choose. */
export async function pasteOrPasteAs(): Promise<void> {
  if (!(await pasteFromClipboard())) window.dispatchEvent(new CustomEvent('eigendeck:open-paste-as'));
}
