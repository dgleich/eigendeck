// Open (or focus) the deck-wide "Linked files & security" window.
//
// Mirrors the presenter-window pattern (src/lib/multiMonitor.ts): create a
// WebviewWindow pointing at security.html, wait for its `security:ready` handshake,
// then push the current deck (presentation + projectPath) via `security:init` so the
// window's store can build the report. Each deck window has its own Security window
// (#36), labelled for its owner and titled with the deck; opening it again focuses it.

import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { createAppWindow } from './appWindow';
import { emitTo } from '@tauri-apps/api/event';
import { usePresentationStore } from '../store/presentation';
import { childLabel, listenHere } from './windowLabels';

/** The Security window's title: names its deck by title, else by file name. */
export function securityWindowTitle(deckTitle: string | undefined, projectPath: string | null): string {
  const file = projectPath?.split(/[\\/]/).pop()?.replace(/\.eigendeck$/, '');
  const name = deckTitle?.trim() || file;
  return name ? `Security & linked files — ${name}` : 'Security & linked files';
}

const SECURITY_WIDTH = 760;

/** Where a new Security window goes: over the deck window that opens it, centred
 *  across it and a little below its top, so two decks' Security windows never
 *  open on the same spot (#36). Left to the system when the frame is unknown. */
async function spotOverOwner(): Promise<{ x?: number; y?: number }> {
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    const owner = getCurrentWindow();
    const k = await owner.scaleFactor();
    const pos = (await owner.outerPosition()).toLogical(k);
    const size = (await owner.outerSize()).toLogical(k);
    return { x: Math.round(pos.x + (size.width - SECURITY_WIDTH) / 2), y: Math.round(pos.y + 60) };
  } catch {
    return {};
  }
}

export async function openSecurityWindow(): Promise<void> {
  const store = usePresentationStore.getState();
  const payload = { presentation: store.presentation, projectPath: store.projectPath };
  const title = securityWindowTitle(store.presentation.title, store.projectPath);

  const existing = await WebviewWindow.getByLabel(childLabel('security'));
  if (existing) {
    // Raise it to the top: unminimize (if minimized) + show (if hidden) + focus.
    // These require core:window:allow-{unminimize,show,set-focus} in the capability
    // (default.json) — without them the calls are DENIED by the ACL, which is what
    // made this silently do nothing before. Don't swallow errors: a rejected call
    // means a missing permission, and we want that to surface, not hide.
    await existing.unminimize();
    await existing.show();
    await existing.setFocus();
    await existing.setTitle(title);  // the deck may have been renamed since it opened
    await emitTo(childLabel('security'), 'security:init', payload);
    return;
  }

  // Register the ready-handshake listener BEFORE creating the window. The child
  // emits `security:ready` on mount; if we only start listening after creating it,
  // a fast child can fire first and we miss it — leaving the window stuck on
  // "Loading…" until a retrigger (the transient blank).
  //
  // Send `security:init` EXACTLY ONCE. Each init bumps the child's initKey and
  // REMOUNTS the app, so a second (redundant) init makes the window visibly blink.
  // The 1500ms timer is a FALLBACK for a missed ready event only — it no-ops once
  // the handshake has already sent.
  let sent = false;
  const sendInit = () => { if (sent) return; sent = true; void emitTo(childLabel('security'), 'security:init', payload).catch(() => {}); };
  const unlisten = await listenHere('security:ready', () => sendInit());
  setTimeout(() => { unlisten(); }, 15000);

  createAppWindow(childLabel('security'), {
    url: '/security.html',
    title,
    width: SECURITY_WIDTH,
    height: 660,
    ...(await spotOverOwner()),
    resizable: true,
    focus: true,
  });

  setTimeout(() => sendInit(), 1500);  // fallback ONLY if `security:ready` never arrived
}
