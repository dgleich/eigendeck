// Window labels and window-scoped events for multiwindow (#36). Mirrors
// src-tauri/src/decks.rs: deck windows are `main` and `deck-<id>`, and a child
// window carries its owner deck in its label (`presenter-<owner>`,
// `security-<owner>`), so each deck's presenter and Security window talk only to
// that deck.
//
// Events: in Tauri 2 a plain `listen()` hears every event in the app, whatever
// window it was sent to. Child-window traffic therefore listens with
// `listenHere` (this window only) and sends with `emitTo` a specific label, so two
// open decks never hear each other's presenter or Security window.

import { listen as listenAnywhere, type EventCallback, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';

export type ChildKind = 'presenter' | 'security';
const CHILD_KINDS: ChildKind[] = ['presenter', 'security'];

export function isDeckLabel(label: string): boolean {
  return label === 'main' || /^deck-.+$/.test(label);
}

export function childLabelOf(kind: ChildKind, owner: string): string {
  return `${kind}-${owner}`;
}

/** The deck a window belongs to: itself for a deck window, its owner for a child, else null. */
export function ownerOf(label: string): string | null {
  if (isDeckLabel(label)) return label;
  for (const kind of CHILD_KINDS) {
    const prefix = `${kind}-`;
    if (label.startsWith(prefix) && isDeckLabel(label.slice(prefix.length))) return label.slice(prefix.length);
  }
  return null;
}

/** This window's label (`main` outside Tauri, as in unit tests). */
export function ownLabel(): string {
  try {
    return getCurrentWebviewWindow().label;
  } catch {
    return 'main';
  }
}

/**
 * Whether a window keeps the app's one remembered window frame (saved in
 * localStorage, which every window shares). Only main does: another deck window
 * takes the frame Rust gave it, offset from the window it was opened from or
 * restored from the last quit, and must not jump on top of main (#36).
 */
export function keepsSavedBounds(label: string): boolean {
  return label === 'main';
}

/** The label of this deck window's child window of `kind`. */
export function childLabel(kind: ChildKind): string {
  return childLabelOf(kind, ownLabel());
}

/** The deck window this window belongs to. */
export function ownerLabel(): string {
  return ownerOf(ownLabel()) ?? 'main';
}

/** Listen for events sent to THIS window only (falls back to app-wide outside Tauri). */
export function listenHere<T>(event: string, handler: EventCallback<T>): Promise<UnlistenFn> {
  try {
    return getCurrentWebviewWindow().listen<T>(event, handler);
  } catch {
    return listenAnywhere<T>(event, handler);
  }
}
