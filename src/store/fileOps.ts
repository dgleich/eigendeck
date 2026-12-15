/**
 * File operations — SQLite (.eigendeck) only.
 *
 * No JSON directory support. Convert old presentations via:
 *   eigendeck-cli new.eigendeck import json old/presentation.json
 */

import { save, message } from '@tauri-apps/plugin-dialog';
import * as fileMessages from '../lib/fileMessages';
import type { DialogText } from '../lib/fileMessages';
import { invoke } from '@tauri-apps/api/core';
import { Presentation } from '../types/presentation';
import { usePresentationStore, getDeckToken, openSqliteProject, flushToSqlite, createSeededPresentation } from './presentation';
import { getPreference } from '../lib/preferences';
import { showToast } from '../lib/toasts';


/**
 * File → New / scratch: mark a freshly-CREATED local deck trusted for asset
 * watching — but only when global watching is on (off = PowerPoint model, so trust
 * is moot). Trust attaches ONLY here, never on Save/Save-As of a received deck (see
 * docs/ASSETS-SECURITY.md). Best-effort; never throws.
 */
async function markNewDeckTrusted(presentation: Presentation): Promise<void> {
  const token = presentation.config.deckToken;
  if (!token || !getPreference('autoReloadAssets')) return;
  try {
    const { createTrustedDeck } = await import('../lib/trustStore');
    await createTrustedDeck(token);
  } catch (e) {
    console.warn('[create] markNewDeckTrusted failed (non-fatal):', e);
  }
}
// @ts-ignore — pure JS module shared with the CLI tool
import { buildExportHtml, parseEigendeckSource, extractEigendeckDeckJson } from '../lib/exportCore.mjs';
import { normalizeUntrustedPresentation } from '../lib/normalizePresentation';
import { readTextFileNative, writeTextFileNative, existsNative, mkdirNative } from '../lib/nativeFs';
import {
  fontForPreset, fontFamilyForPreset, buildEmbeddedFontFacesCSS, resolveMonoFontPackage,
} from '../lib/fonts';
import {
  renderMathInHtml as renderMathPerBundle,
} from '../lib/mathjaxRenderer';
import { TEXT_PRESET_STYLES, effectiveFontSize, resolveColor } from '../types/presentation';
import { resolveTheme, themeColorForPreset } from '../lib/themes';
import { buildTextElementSvgMarkup } from '../components/TextElementSvg';
import { elementValign } from '../lib/textElementHtml.mjs';
import { demoVarsCssForSlide } from '../lib/demoThemeInject';
import { previewKey, loadPreviewDataUrl } from '../lib/previewCache';
import { pngBytesToDataUrl } from '../lib/assetCachePreview.mjs';
import { ASSET_TIER } from '../lib/assetCache';
import { renderAsset } from '../lib/assetRenderer';
import type { TextElement, Slide, SlideElement, NotebookElement } from '../types/presentation';
import { renderNotebookElementHtml } from '../lib/notebookExport';
import { elementMathHtml } from '../lib/mathSource.mjs';

/**
 * Resolve an element's preview PNG to a base64 data: URL for export, mirroring
 * what the static on-screen renderer (SlideThumbnail) shows:
 *   - image kind:'pdf' → the pdfium-rasterized PNG (asset_cache '_', rendered
 *     on demand if not yet cached);
 *   - notebook / video  → the proactively-cached preview PNG (asset_cache
 *     'preview', keyed by the element's sync identity).
 * Returns null on a miss (caller falls back to a placeholder).
 */
async function getElementPreviewDataUrl(el: SlideElement): Promise<string | null> {
  try {
    if (el.type === 'image' && el.kind === 'pdf') {
      // Render (or cache-hit) the PDF's first page at the full tier, then read
      // the cached PNG bytes back as a data URL. renderAsset returns a blob
      // URL; we want bytes that embed in the file, so read the cache directly.
      await renderAsset({
        assetId: el.assetId, kind: 'pdf',
        variant: el.snapshotVariant ?? '_',
        maxWidth: ASSET_TIER.full, maxHeight: ASSET_TIER.full,
      });
      const buf = await invoke<ArrayBuffer>('db_get_asset_cache_bytes', {
        sourceId: el.assetId, variant: el.snapshotVariant ?? '_',
        width: ASSET_TIER.full, height: ASSET_TIER.full,
      });
      const bytes = new Uint8Array(buf);
      return bytes.length ? pngBytesToDataUrl(bytes) : null;
    }
    if (el.type === 'notebook' || el.type === 'video') {
      return await loadPreviewDataUrl(previewKey(el));
    }
  } catch (e) {
    console.warn('getElementPreviewDataUrl failed:', e);
  }
  return null;
}

/** Asset-bytes resolver for the notebook export builder. Handles two
 *  kinds of keys:
 *   - a normal asset id (the .ipynb) → db_get_asset_by_id;
 *   - the `overlay-<elementKey>` convention the builder uses to ask for a
 *     notebook's recording overlay → resolve the element's OWNED overlay
 *     asset id (db_get_owned_asset_id, the same lookup useOverlay does)
 *     and fetch that, so legacy/random overlay ids still resolve.
 *  Throws on a miss (the builder treats that as "no overlay" / fails the
 *  whole notebook → caller falls back to the PNG). */
async function getNotebookAssetBytes(assetId: string): Promise<ArrayBuffer> {
  if (assetId.startsWith('overlay-')) {
    const ownerElementId = assetId.slice('overlay-'.length);
    const ownedId = await invoke<string | null>('db_get_owned_asset_id', { ownerElementId });
    if (!ownedId) throw new Error(`no overlay for ${ownerElementId}`);
    return invoke<ArrayBuffer>('db_get_asset_by_id', { assetId: ownedId });
  }
  return invoke<ArrayBuffer>('db_get_asset_by_id', { assetId });
}

async function showError(text: DialogText) {
  await message(text.body, { title: text.title, kind: 'error' });
}

// ============================================================================
// Recent projects (localStorage)
// ============================================================================
const RECENT_KEY = 'eigendeck-recent-projects';
const MAX_RECENT = 10;

export interface RecentProject {
  path: string;
  title: string;
  lastOpened: string;
}

export function getRecentProjects(): RecentProject[] {
  try {
    return JSON.parse(localStorage.getItem(RECENT_KEY) || '[]');
  } catch { return []; }
}

function addRecentProject(path: string, title: string) {
  const recents = getRecentProjects().filter((r) => r.path !== path);
  recents.unshift({ path, title, lastOpened: new Date().toISOString() });
  if (recents.length > MAX_RECENT) recents.length = MAX_RECENT;
  localStorage.setItem(RECENT_KEY, JSON.stringify(recents));
  syncRecentMenu();
}

export function removeRecentProject(path: string): void {
  const recents = getRecentProjects().filter((r) => r.path !== path);
  localStorage.setItem(RECENT_KEY, JSON.stringify(recents));
  void syncRecentMenu();
}

export async function syncRecentMenu(): Promise<void> {
  try {
    const recents = getRecentProjects();
    await invoke('update_recent_menu', { projects: recents });
  } catch { /* not in Tauri or command not available */ }
}

// ============================================================================
// Open / Create / Save
// ============================================================================

// --- Multiwindow (#36): where a deck opens ------------------------------------
// Every open goes through openDeckPath: Rust's open_deck brings an already open
// deck to the front, lets this window take the file when it may, or opens a new
// deck window for it. This window may take a file when it shows no deck, or holds
// a new deck created here this session and never edited.

let untouchedNewDeck = false;
usePresentationStore.subscribe((s) => { if (s.isDirty) untouchedNewDeck = false; });

function canReplaceThisWindow(): boolean {
  const s = usePresentationStore.getState();
  return !s.projectPath || (untouchedNewDeck && !s.isDirty);
}

/** Open the file this window was created for (#36). A fresh deck from New
 *  Project counts as an untouched new deck, so the next New or Open may replace
 *  it (MW-3, #231). A deck window whose file fails to open closes. */
export async function openLaunchFile(file: { path: string; fresh: boolean }): Promise<void> {
  await openRecentProject(file.path);
  if (usePresentationStore.getState().projectPath) {
    if (file.fresh) untouchedNewDeck = true;
    return;
  }
  // The file did not open, and the error has been shown. A deck window made for
  // this file has nothing else to show, so it closes rather than lingering as an
  // empty Welcome window. Main stays: it is the Welcome window.
  const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
  const win = getCurrentWebviewWindow();
  if (win.label !== 'main') await win.close();
}

/** Open the deck at `path` in this window (the routing decided it goes here). */
async function openHere(path: string): Promise<void> {
  untouchedNewDeck = false;
  await openSqliteProject(path);
  addRecentProject(path, usePresentationStore.getState().presentation.title);
}

/** Open a deck where it belongs: its existing window, this window, or a new one. */
export async function openDeckPath(path: string): Promise<void> {
  let outcome: { action?: 'here' | 'focused' | 'new'; label?: string } | undefined;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    outcome = await invoke('open_deck', { path, canReplace: canReplaceThisWindow() });
  } catch (e) {
    await showError(fileMessages.openFailed(path, e));
    return;
  }
  // "focused" or "new": another window has (or is opening) the deck.
  if ((outcome?.action ?? 'here') !== 'here') return;
  try {
    await openHere(path);
  } catch (e) {
    await showError(fileMessages.openFailed(path, e));
  }
}

export async function openProject(): Promise<void> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  const selected = await open({
    title: 'Open Presentation',
    filters: [{ name: 'Eigendeck', extensions: ['eigendeck'] }],
  });
  if (!selected) return;
  await openDeckPath(selected as string);
}

export async function openRecentProject(path: string): Promise<void> {
  // A Recent entry can point at a file that was moved/deleted. Opening it anyway
  // would CREATE an empty DB at that path (SQLite's open creates the file),
  // silently blanking the editor (#103). Check first: on a miss, surface an
  // error, prune the dead entry, and leave the current document untouched.
  try {
    if (!(await existsNative(path))) {
      removeRecentProject(path);
      await showError(fileMessages.recentMissing(path));
      return;
    }
  } catch { /* exists() unavailable (non-Tauri) — fall through and let open report */ }
  await openDeckPath(path);
}

export async function createProject(): Promise<void> {
  const { pickSavePath } = await import('../lib/filePicker');
  const selected = await pickSavePath({
    title: 'Create New Presentation',
    defaultPath: 'Untitled.eigendeck',
    filters: [{ name: 'Eigendeck', extensions: ['eigendeck'] }],
  });
  if (!selected) return;

  // A window showing a deck keeps it (#231): write the new deck to its file
  // without touching this window's database, then open it the way File > Open
  // does, which gives it a new window marked as an untouched new deck.
  if (!canReplaceThisWindow()) {
    try {
      const presentation = createSeededPresentation();
      await invoke('db_create_deck_file', { path: selected, json: JSON.stringify(presentation) });
      addRecentProject(selected, presentation.title);
      await markNewDeckTrusted(presentation);
      const outcome = await invoke('open_deck', { path: selected, canReplace: false, fresh: true });
      if (!outcome) throw new Error('the new deck could not be opened');
    } catch (e) {
      await showError(fileMessages.createFailed(selected, e));
    }
    return;
  }

  try {
    // Refuse a file another deck window has open before closing this deck (#36).
    await invoke('db_check_save_target', { path: selected });
    // Close previous project cleanly before creating new one
    const { closeSqliteProject } = await import('./presentation');
    await closeSqliteProject();

    // Same seeding helper the Zustand cold-start uses — keeps the two
    // "fresh presentation" entry points in sync.
    const presentation = createSeededPresentation();
    // Build the new deck in a FRESH in-memory DB, then atomically write it
    // over `selected`. Never db_open() an existing file just to clear it —
    // that "open-dirty-then-wipe" pattern caused the dca9005 stale-asset
    // bug and issue #65. The atomic save replaces any old file wholesale.
    await invoke('db_open_memory');
    await invoke('db_import_json', { json: JSON.stringify(presentation) });
    await invoke('db_save_to_file', { path: selected });
    await openSqliteProject(selected as string);
    const store = usePresentationStore.getState();
    store.markClean();
    untouchedNewDeck = true;
    addRecentProject(selected as string, presentation.title);
    await markNewDeckTrusted(presentation);
  } catch (e) {
    await showError(fileMessages.createFailed(selected as string, e));
  }
}

/**
 * "Just let me scribble" — create a disk-anchored scratch deck in the app's
 * local-data dir without prompting for a path (#66). Still file-backed, so
 * file-watching / linked assets / saves all work; the user can Save As later to
 * give it a real home.
 */
export async function createScratchProject(): Promise<void> {
  try {
    const { documentDir, join } = await import('@tauri-apps/api/path');
    // ~/Documents/Eigendeck — a real, user-visible, cross-platform home (macOS,
    // Windows, Linux XDG) so scratch decks are easy to find and keep.
    const dir = await join(await documentDir(), 'Eigendeck');
    await mkdirNative(dir).catch(() => { /* already exists */ });
    const stamp = new Date().toISOString().slice(0, 19).replace('T', ' ').replace(/:/g, '-');
    const title = `Scratch ${stamp}`;
    const path = await join(dir, `${title}.eigendeck`);

    const { closeSqliteProject } = await import('./presentation');
    await closeSqliteProject();
    const presentation = createSeededPresentation();
    presentation.title = title;
    // Build fresh in-memory, atomic-save to the scratch path, then open it
    // (same model as createProject — no open-dirty-then-wipe).
    await invoke('db_open_memory');
    await invoke('db_import_json', { json: JSON.stringify(presentation) });
    await invoke('db_save_to_file', { path });
    await openSqliteProject(path);
    usePresentationStore.getState().markClean();
    untouchedNewDeck = true;
    addRecentProject(path, title);
    await markNewDeckTrusted(presentation);
  } catch (e) {
    await showError(fileMessages.scratchFailed(e));
  }
}

export async function saveProject(): Promise<void> {
  const store = usePresentationStore.getState();

  // Every editing session is now file-anchored from the start (Welcome window /
  // #66), so there's no untitled-first-save path — just flush to the open file.
  // Guard in case Save is invoked before a project exists (e.g. the global
  // Cmd+S handler firing on the Welcome screen).
  if (!store.projectPath) return;

  try {
    // A write that failed (a full or read-only disk) leaves the edits pending: the
    // deck must stay dirty, or a quit would close it and lose them (MW-49).
    if (!(await flushToSqlite())) throw new Error('some changes could not be written to the file');
    // Durability (#190): flushToSqlite writes to the WAL; checkpoint so an explicit
    // Save folds everything (edits AND watched-asset reloads, which don't self-
    // checkpoint) into the MAIN .eigendeck file — the bytes a cloud sync propagates.
    // Without this, Save left recent work WAL-stranded until an edit's debounce or close.
    await invoke('db_checkpoint');
    store.markClean();
    // Refresh the recent-projects entry with the CURRENT title so a rename shows up
    // in the recent list + native Open Recent menu on save, instead of keeping the
    // open-time title until the app is reopened. Recent entries are keyed by the FULL
    // .eigendeck path (store.projectPath has the extension stripped — presentation.ts),
    // so re-add the extension to REPLACE the existing entry rather than duplicate it.
    addRecentProject(`${store.projectPath}.eigendeck`, store.presentation.title);
    void reconcileDeckApprovals();   // ledger hygiene: drop approvals for dropped assets
  } catch (e) {
    console.error('Save failed:', e);
    await showError(fileMessages.saveFailed(`${store.projectPath}.eigendeck`));
  }
}

/**
 * Ledger hygiene (docs/ASSETS-SECURITY.md): prune the trust ledger to exactly the
 * deck's CURRENT linked assets. Called on save + on open. Removing an element/asset
 * (or otherwise dropping a linked source) leaves an orphaned approval; this drops it
 * so a copied deck-token can never reach a path the deck no longer references. Relocate
 * doesn't need this (it re-points the asset's approval in place), but delete/re-link do.
 * No-op for an untrusted / TTL-lapsed deck (the ledger guards that too). Best-effort.
 */
export async function reconcileDeckApprovals(): Promise<void> {
  try {
    const token = getDeckToken();
    if (!token) return;
    const { isTrusted, reconcileApprovals } = await import('../lib/trustStore');
    if (!(await isTrusted(token))) return;
    const linked = await invoke<Array<{ asset_id: string }>>('db_list_linked_assets').catch(() => []);
    await reconcileApprovals(token, linked.map((a) => a.asset_id).filter(Boolean));
  } catch (e) {
    console.warn('[reconcileDeckApprovals] failed (non-fatal):', e);
  }
}

/**
 * On OPEN, surface the deck's trust status as a non-blocking, dismissible toast — never
 * a modal (docs/ASSETS-SECURITY.md, "default to silence"). Two cases only:
 *   - U-ttl (trust lapsed by the 30-day TTL) → offer one-click Re-confirm.
 *   - T-Won-E (trusted + watching on + some linked files still unapproved) → offer Review.
 * Silent otherwise (untrusted deck, watching off, or everything already approved).
 * Open-only — NOT called on save. Best-effort.
 */
export async function notifyTrustStatusOnOpen(): Promise<void> {
  try {
    const token = getDeckToken();
    const store = usePresentationStore.getState();
    if (!token) return;
    const { deckState, reconfirmDeck } = await import('../lib/trustStore');
    const state = await deckState(token);

    if (state.status === 'untrusted-ttl') {
      showToast({
        kind: 'warning', ttl: 12000, key: 'deck-trust-ttl',
        message: 'This deck’s trust expired — re-confirm to resume watching its linked files.',
        action: {
          label: 'Re-confirm',
          onClick: () => void (async () => {
            await reconfirmDeck(token);
            const { scanForChangedAssets, dirname } = await import('../lib/watcherRegistry');
            if (store.projectPath) {
              const presOverride = store.presentation.config.autoReloadAssets ?? null;
              await scanForChangedAssets(dirname(store.projectPath), presOverride).catch(() => {});
            }
            showToast({ kind: 'success', ttl: 5000, message: 'Trust restored — linked files will live-update again.' });
          })(),
        },
      });
      return;
    }

    // T-Won-E: trusted + watching on + linked files still awaiting approval. This fires
    // on EVERY open by design — a trusted deck referencing unreviewed content is the risk
    // to keep surfacing — but the message is SCOPED to acknowledge prior behavior: NEW
    // eligible paths (never surfaced before, e.g. added or a changed target) are the
    // dangerous case and are called out distinctly from ones you've already seen.
    if (state.status !== 'trusted') return;
    if (!getPreference('autoReloadAssets') || store.presentation.config.autoReloadAssets === 'off') return;
    const { buildDeckSecurityReport } = await import('../lib/securityReport');
    const rep = await buildDeckSecurityReport();
    const eligible = rep.rows.filter((r) => r.state === 'eligible' && r.resolvedPath).map((r) => r.resolvedPath as string);
    if (eligible.length === 0) return;
    const { noteEligibleOnOpen } = await import('../lib/trustStore');
    const { total, newCount } = await noteEligibleOnOpen(token, eligible);
    const message = newCount > 0
      ? `${newCount} NEW linked file${newCount === 1 ? '' : 's'} ${newCount === 1 ? 'isn’t' : 'aren’t'} watched — review to approve.`
      : `${total} linked file${total === 1 ? '' : 's'} still ${total === 1 ? 'isn’t' : 'aren’t'} watched — review to approve.`;
    showToast({
      kind: newCount > 0 ? 'warning' : 'info', ttl: 12000, key: 'deck-eligible-review',
      message,
      action: { label: 'Review', onClick: () => void import('../lib/securityWindow').then((m) => m.openSecurityWindow()) },
    });
  } catch (e) {
    console.warn('[notifyTrustStatusOnOpen] failed (non-fatal):', e);
  }
}

/**
 * Save As: prompt for a new path, copy the current in-memory DB to that
 * file, and switch the active project to it. The original file (if any)
 * is left untouched on disk.
 */
export async function saveAsProject(): Promise<void> {
  const store = usePresentationStore.getState();
  const baseName = store.presentation.title.replace(/[^a-zA-Z0-9]/g, '-') || 'Untitled';

  const selected = await save({
    title: 'Save Presentation As...',
    defaultPath: `${baseName}.eigendeck`,
    filters: [{ name: 'Eigendeck', extensions: ['eigendeck'] }],
  });
  if (!selected) return;

  try {
    // Refuse a file another deck window has open before changing anything (#36).
    await invoke('db_check_save_target', { path: selected });
    // Self-heal in case boot-time db_open_memory hasn't completed
    // yet — no-op if a DB is already open.
    await invoke('db_open_memory');
    // Make sure the in-memory DB matches the live Zustand state before
    // we serialize it to the new file.
    await flushToSqlite();
    // Import resets structure but PRESERVES assets — the open DB holds this
    // deck's images/PDFs/notebooks, which aren't in the JSON (issue #65).
    await invoke('db_import_json', { json: JSON.stringify(store.presentation) });
    await invoke('db_save_to_file', { path: selected });
    // Switch the active project to the new file going forward.
    store.setProjectPath((selected as string).replace(/\.eigendeck$/, ''));
    const { setSqliteDbPath } = await import('./presentation');
    setSqliteDbPath(selected as string);
    store.markClean();
    addRecentProject(selected as string, store.presentation.title);
  } catch (e) {
    console.error('Save As failed:', e);
    await showError(fileMessages.saveAsFailed(selected as string, e));
  }
}

// ============================================================================
// Export
// ============================================================================

/**
 * Build the per-text-element SVG renderer used by exportPresentation (and by
 * the Debug menu's batch HTML export, so batch tests THE SAME path).
 *
 * Each element's preset picks its own MathJax bundle, math is pre-rendered
 * via the iframe pool with fontCache:'none' (inlined glyph paths → fully
 * self-contained SVG), and the result is wrapped via buildTextElementSvgMarkup.
 */
export function makeTextElementRenderer(presentation: Presentation) {
  return async (el: TextElement, slide: Slide): Promise<string> => {
    const presetStyle = TEXT_PRESET_STYLES[el.preset];
    const theme = resolveTheme(presentation.theme, slide.theme);
    const presetFontPkg = fontForPreset(el.preset, slide, presentation.config);
    const fontFamily = el.fontFamily || fontFamilyForPreset(presetFontPkg, el.preset);
    const color = resolveColor(el.color, theme, themeColorForPreset(theme, el.preset));
    const valign = elementValign(el);
    // The "Typeset math" setting and the \$ escape (#208), as in the editor.
    const source = elementMathHtml(el, presentation.config);
    const renderedHtml = await renderMathPerBundle(
      source, presetFontPkg.id, presentation.config.mathPreamble || ''
    ).catch(() => source);
    return buildTextElementSvgMarkup(el, renderedHtml, {
      fontFamily,
      fontSize: effectiveFontSize(el, presentation.config),
      fontWeight: presetStyle.fontWeight,
      fontStyle: presetStyle.fontStyle,
      color,
      valign,
      mono: resolveMonoFontPackage(presentation.config.defaultMonoFont).family,
    });
  };
}

/**
 * Build the full interactive-HTML export for a presentation, with the REAL
 * callbacks: asset reads via `invoke`, per-text SVG via the iframe pool,
 * full-fidelity notebook renders, cached previews, and embedded fonts.
 *
 * Dialog-free and disk-free on purpose, so it's testable: the E2E seam
 * (`window.__eigendeck.exportHtml`) calls THIS to verify the live
 * invoke-backed pipeline end-to-end without a native save dialog.
 */
export async function buildPresentationExportHtml(
  presentation: Presentation,
): Promise<string> {
  // Embed @font-face data URLs for all fonts actually used.
  const fontFacesCss = await buildEmbeddedFontFacesCSS(presentation);

  // exportCore reads media by PATH (el.src / demo-piece's el.demoSrc), but the
  // data model stores only assetId (path lives on the asset, looked up by id).
  // Resolve each media element's assetId → path and hydrate that field, so the
  // exporter can readFile() it. Unresolved ids stay undefined → exportCore emits
  // a placeholder rather than crashing.
  const pathCache = new Map<string, string | undefined>();
  const pathFor = async (assetId?: string): Promise<string | undefined> => {
    if (!assetId) return undefined;
    if (pathCache.has(assetId)) return pathCache.get(assetId);
    let path: string | undefined;
    try {
      const meta = await invoke<{ path?: string | null } | null>('db_get_asset_meta_by_id', { assetId });
      path = meta?.path ?? undefined;
    } catch { path = undefined; }
    pathCache.set(assetId, path);
    return path;
  };
  const hydrateEl = async (e: SlideElement): Promise<SlideElement> => {
    const m = e as { assetId?: string; src?: string; demoSrc?: string; type: string; kind?: string };
    if (!m.assetId) return e;
    if (e.type === 'demo-piece') {
      return m.demoSrc ? e : ({ ...e, demoSrc: await pathFor(m.assetId) } as unknown as SlideElement);
    }
    if (e.type === 'image' || e.type === 'demo' || (e.type === 'video' && e.kind === 'file')) {
      return m.src ? e : ({ ...e, src: await pathFor(m.assetId) } as unknown as SlideElement);
    }
    return e;
  };
  const hydrated: Presentation = {
    ...presentation,
    slides: await Promise.all(presentation.slides.map(async (s) => ({
      ...s,
      elements: await Promise.all(s.elements.map(hydrateEl)),
    }))),
  };

  // The self-contained deck JSON (structure + assets[] base64) for the losslessly
  // re-importable, single-store embed (docs .claude/notes/html-export-plan.md).
  // IMPORTANT: pair the LIVE (in-memory) structure with the DB's asset bytes —
  // db_export_json_with_assets's *structure* reflects the last SQLite flush and can
  // lag unsaved store edits, whereas the display renders from the store; taking only
  // its `assets[]` keeps the embedded deck consistent with what's shown. Best-effort:
  // on failure the export still renders and falls back to the legacy source comment.
  let deckJson: string | undefined;
  try {
    const dbAssets = JSON.parse(await invoke<string>('db_export_json_with_assets')).assets || [];
    deckJson = JSON.stringify({ ...presentation, assets: dbAssets });
  } catch (e) { console.warn('with-assets embed failed; export won\'t be re-importable with assets:', e); }

  // #109: build the embedded print layer so File→Print on the exported HTML gives
  // the print view. liveCapture omitted (false) — this path must not flip slides
  // (it's called by the read-only seam/e2e too); uncached demos fall back to their
  // cached preview or a placeholder. The dedicated Print export does the live capture.
  const { preparePrintLayer } = await import('../lib/printLayer');
  const { exportPrintCss } = await import('../lib/printSlideHtml');
  const { slideHtmls: printSlideHtmls } = await preparePrintLayer(presentation);

  // Read assets from SQLite for inlining
  // The in-memory deck was already normalized on open, but run the boundary again on
  // the exact structure we're about to render (defense-in-depth, matches the CLI path).
  normalizeUntrustedPresentation(hydrated);
  return buildExportHtml({
    presentation: hydrated,
    deckJson,
    printSlideHtmls,
    printCss: exportPrintCss(),
    // Export reads ONLY embedded/cached bytes from SQLite — it NEVER touches disk.
    // Assets are always embedded (ASSETS.md: the asset table is the source of
    // truth), so there is no legitimate need for a disk read here; and resolving
    // `${projectPath}/${path}` with the deck-controlled `path` would let a crafted
    // deck exfiltrate arbitrary files into the exported artifact
    // (docs/ASSETS-SECURITY.md — "export → cached-bytes-only"). Missing → throw,
    // and exportCore emits a placeholder rather than crashing.
    readFile: async (path: string) => {
      const data = await invoke<number[]>('db_get_asset', { path });
      return new Uint8Array(data);
    },
    readTextFile: async (path: string) => {
      const data = await invoke<number[]>('db_get_asset', { path });
      return new TextDecoder().decode(new Uint8Array(data));
    },
    // Pre-render each text element to its own self-contained SVG via the
    // iframe pool — see makeTextElementRenderer.
    renderTextElement: makeTextElementRenderer(presentation),
    fontFacesCss,
    // Per-slide demo theme vars (#86): demos inherit the deck's fonts + theme
    // via injected --eigendeck-* custom properties (opt-in in demo CSS).
    demoThemeVarsCss: (slide: Slide) => demoVarsCssForSlide(presentation.config, presentation.theme, slide),
    // Rasterized/cached preview PNGs for elements that can't be rendered
    // statically from source bytes in a plain <img> (pdf images, notebooks,
    // file videos). Mirrors the static on-screen renderer (SlideThumbnail).
    getElementPreview: getElementPreviewDataUrl,
    // Full-fidelity, scrollable notebook render (recorded outputs, no
    // kernel) through the same React components as the live view. Falls
    // back to the preview PNG / placeholder when this returns null.
    renderNotebookElement: async (el: SlideElement, slide: Slide) => {
      if (el.type !== 'notebook') return null;
      const nb = el as NotebookElement;
      try {
        return await renderNotebookElementHtml(
          nb, slide, presentation, getNotebookAssetBytes,
        );
      } catch (e) {
        console.error('renderNotebookElement failed:', e);
        return null;
      }
    },
  });
}

export async function exportPresentation(): Promise<void> {
  const store = usePresentationStore.getState();
  const { presentation } = store;

  const selected = await save({
    title: 'Export Presentation',
    defaultPath: `${presentation.title.replace(/[^a-zA-Z0-9]/g, '-')}.html`,
    filters: [{ name: 'HTML', extensions: ['html'] }],
  });
  if (!selected) return;

  try {
    const html = await buildPresentationExportHtml(presentation);
    await writeTextFileNative(selected as string, html);
  } catch (e) {
    await showError(fileMessages.exportFailed(store.projectPath ? `${store.projectPath}.eigendeck` : (selected as string), e));
  }
}

// ============================================================================
// Import from exported HTML
// ============================================================================

/** Dialog-free core of import-from-HTML: decode the embedded presentation from an
 *  exported HTML string, build a FRESH deck from it, atomic-save to `savePath`,
 *  and open it. Returns the imported deck's title, or null if the HTML carried no
 *  embedded Eigendeck source. Throws on a corrupt payload / IO error. Shared by
 *  importFromHtml (which wraps it in the open + save-as dialogs) and the E2E seam,
 *  so the real read -> decode (#164) -> db_import_json -> save -> open path can be
 *  exercised without native dialogs. */
export async function importHtmlToDeck(htmlContent: string, savePath: string): Promise<string | null> {
  // Prefer the modern self-contained deck block (structure + assets[] base64) —
  // db_import_json restores the assets, so demos/images/notebooks come back
  // (docs .claude/notes/html-export-plan.md). Fall back to the legacy structure-only
  // <!-- eigendeck-source --> comment (assets not recoverable). The comment decode
  // is the exact inverse of the UTF-8-safe encode (#164 — a plain atob mangled
  // non-ASCII); the deck block is already JSON, passed straight through.
  const deckJson = extractEigendeckDeckJson(htmlContent) as string | null;
  let importJson: string;
  let title: string;
  if (deckJson) {
    importJson = deckJson;
    title = (JSON.parse(deckJson).title as string) || 'Imported Presentation';
  } else {
    const presentation = parseEigendeckSource(htmlContent) as Presentation | null;
    if (!presentation) return null;
    importJson = JSON.stringify(presentation);
    title = presentation.title;
  }
  // Build in a fresh in-memory DB and atomic-save over `savePath` rather than
  // opening (possibly an existing file) to clear it in place. See createProject for
  // why (dca9005 / issue #65). Close any open project first: db_open_memory is a
  // no-op while a DB is open, so without this we'd import into the CURRENT deck's
  // DB and carry its assets across.
  const { closeSqliteProject } = await import('./presentation');
  await closeSqliteProject();
  await invoke('db_open_memory');
  await invoke('db_import_json', { json: importJson });
  await invoke('db_save_to_file', { path: savePath });
  await openSqliteProject(savePath);
  addRecentProject(savePath, title);
  return title;
}

export async function importFromHtml(): Promise<void> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  const htmlFile = await open({
    title: 'Import from Exported HTML',
    filters: [{ name: 'HTML', extensions: ['html'] }],
  });
  if (!htmlFile) return;

  try {
    const htmlContent = await readTextFileNative(htmlFile as string);

    // Peek the title (for the save dialog's default name) + validate before asking
    // where to save — from either the modern deck block or the legacy comment.
    let title: string | null;
    try {
      const deckJson = extractEigendeckDeckJson(htmlContent) as string | null;
      title = deckJson
        ? ((JSON.parse(deckJson).title as string) || 'Imported Presentation')
        : ((parseEigendeckSource(htmlContent) as Presentation | null)?.title ?? null);
    } catch {
      await showError(fileMessages.importDamaged(htmlFile as string));
      return;
    }
    if (title == null) {
      await showError(fileMessages.importNoDeck(htmlFile as string));
      return;
    }

    const selected = await save({
      title: 'Save Imported Presentation',
      defaultPath: `${title.replace(/[^a-zA-Z0-9]/g, '-')}.eigendeck`,
      filters: [{ name: 'Eigendeck', extensions: ['eigendeck'] }],
    });
    if (!selected) return;

    await importHtmlToDeck(htmlContent, selected as string);
  } catch (e) {
    await showError(fileMessages.importFailed(htmlFile as string, e));
  }
}
