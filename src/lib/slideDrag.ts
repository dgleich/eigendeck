// Dragging a slide from one deck window's slide list into another's (#217, plan
// Task 4.2; Rust side in src-tauri/src/slidedrag.rs).
//
// The source window keeps the pointer for the whole drag. While the pointer is
// outside the window, the source tells Rust where it is on screen, and Rust tells
// the deck window under it to show the drop point. On release there, Rust packs
// the slide exactly as Copy does, and the target takes it exactly as Paste does,
// at the drop point.

import { usePresentationStore, getPasteIdentity } from '../store/presentation';
import { CLIP_VERSION, type EigendeckClip } from './clipboardModel';
import { installPasted, type PasteResult } from './clipCopy';

/** Where in a slide list a drop at page point (x, y) lands: before the thumbnail
 *  whose upper half is there, or after the last. Null when not over the list. */
export function dropIndexAt(list: HTMLElement, x: number, y: number): number | null {
  const box = list.getBoundingClientRect();
  if (x < box.left || x >= box.right) return null;
  const thumbs = Array.from(list.querySelectorAll('.slide-thumbnail'));
  const i = thumbs.findIndex((t) => { const r = t.getBoundingClientRect(); return y < r.top + r.height / 2; });
  return i < 0 ? thumbs.length : i;
}

/** Has the pointer left this window's page? */
export function outsideWindow(e: { clientX: number; clientY: number }): boolean {
  return e.clientX < 0 || e.clientY < 0 || e.clientX >= window.innerWidth || e.clientY >= window.innerHeight;
}

/** The dragged slide, packed as a slide copy is. */
export function slideDragRequest(index: number) {
  const state = usePresentationStore.getState();
  const slide = state.presentation.slides[index];
  if (!slide) return null;
  const config = state.presentation.config as { deckToken?: string; mathPreamble?: string };
  const payload: EigendeckClip = { v: CLIP_VERSION, kind: 'slide', slide, fromSlideId: slide.id, fromSlideIndex: index, fromDeck: getPasteIdentity() };
  return {
    payload,
    elementIds: slide.elements.map((e) => e.id),
    source: { deckToken: config.deckToken ?? null, path: state.projectPath ? `${state.projectPath}.eigendeck` : null, pasteIdentity: getPasteIdentity() },
    preamble: config.mathPreamble || null,
  };
}

const invokeLater = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(cmd, args);
};

/** The pointer is outside the window during a slide drag: show the drop point in
 *  the deck window under it, if any. */
export function hoverOutside(screenX: number, screenY: number): void {
  invokeLater('slide_drag_hover', { screenX, screenY }).catch(() => {});
}

/** The drag ended without leaving the window, or came back in. */
export function endOutside(): void {
  invokeLater('slide_drag_end').catch(() => {});
}

/** The slide was released outside the window: hand it to the deck window there. */
export async function dropOutside(index: number, screenX: number, screenY: number): Promise<boolean> {
  const req = slideDragRequest(index);
  if (!req) return false;
  try {
    return await invokeLater<boolean>('slide_drag_drop', { request: { screenX, screenY, ...req } });
  } catch (e) {
    console.error('[slide drag] drop failed:', e);
    return false;
  }
}

/** This window was dropped on: take the slide at `at`. */
export async function takeDrop(dropId: number, at: number): Promise<boolean> {
  let res: PasteResult | null = null;
  try {
    res = await invokeLater<PasteResult | null>('slide_drag_take', { dropId, pasteIdentity: getPasteIdentity() });
  } catch (e) {
    console.error('[slide drag] taking the drop failed:', e);
  }
  if (!res || res.kind !== 'slides') return false;
  await installPasted(res, { slideAt: at });
  return true;
}
