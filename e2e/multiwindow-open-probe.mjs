// #36 multiwindow, plan Task 3.2: each deck opens in its own window (MW-1, MW-2, MW-3).
// Deck A is the launch deck; B and C sit next to it (copied by the manifest setup).
// Opening goes through Open Recent (the seam's openRecent stands in for clicking a
// recent-file menu item: same app code, path as the only input).
import { openApp, exec, execA, sleep, quit, handles, switchTo } from './_ui.mjs';
import { dirname, join } from 'node:path';
import { symlinkSync } from 'node:fs';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck'), C = join(dirname(A), 'c.eigendeck');
const fail = (m) => { console.error('MW_OPEN_FAIL:', m); process.exit(1); };

const label = (sid) => exec(sid, 'return window.__TAURI_INTERNALS__.metadata.currentWebview.label');
// The store's projectPath is the deck path without its .eigendeck extension.
const deckPath = (sid) => exec(sid, 'return window.__eigendeck ? window.__eigendeck.store.getState().projectPath : null');
const bare = (p) => p.replace(/\.eigendeck$/, '');
const openRecent = (sid, p) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__eigendeck.openRecent(${JSON.stringify(p)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
const texts = (sid) => exec(sid, `return JSON.stringify(window.__eigendeck.store.getState().presentation.slides[0].elements
  .filter((e) => e.type === 'text').map((e) => e.html))`).then((j) => JSON.parse(j));
async function waitFor(fn, what, tries = 30) {
  for (let i = 0; i < tries; i++) { const v = await fn(); if (v) return v; await sleep(500); }
  fail(typeof what === 'function' ? await what() : what);
}

// --- Two decks, two windows -------------------------------------------------------
const sid = await openApp(APP, A); if (!sid) fail('launch');
await waitFor(async () => (await deckPath(sid)) === bare(A), async () => `deck A never opened (app reports ${JSON.stringify(await deckPath(sid))}, expected ${A})`);
const hA = (await handles(sid))[0];
if ((await label(sid)) !== 'main') fail('first window should be main');

if ((await openRecent(sid, B)) !== 'ok') fail('openRecent(B) failed');
const hB = await waitFor(async () => (await handles(sid)).find((h) => h !== hA), 'opening B did not create a second window');
await switchTo(sid, hB);
await waitFor(async () => (await deckPath(sid)) === bare(B), 'the second window never opened deck B');
const lB = await label(sid);
if (!/^deck-./.test(lB)) fail(`second window label should be deck-<id>, got ${lB}`);
await switchTo(sid, hA);
if ((await deckPath(sid)) !== bare(A)) fail('the first window lost deck A when B opened');
console.log(`  ✓ B opened in its own window (${lB}); A stayed in main`);

// --- Edits and undo stay in their own deck (MW-1) -----------------------------------
const add = (sid, id, html) => exec(sid, `const s = window.__eigendeck.store.getState(); s.selectSlide(0);
  s.addElement({ id: '${id}', type: 'text', preset: 'body', html: '${html}', position: { x: 100, y: 100, width: 400, height: 100 } }); return 1;`);
await switchTo(sid, hB); await add(sid, 'only-b', 'ONLY-IN-B');
await switchTo(sid, hA); await add(sid, 'only-a', 'ONLY-IN-A');
let ta = await texts(sid);
if (!ta.includes('ONLY-IN-A') || ta.includes('ONLY-IN-B')) fail(`deck A texts wrong: ${JSON.stringify(ta)}`);
await sleep(400); // undo snapshots are grouped over a short window
await exec(sid, "document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', metaKey: true, ctrlKey: true, bubbles: true })); return 1;");
await waitFor(async () => !(await texts(sid)).includes('ONLY-IN-A'), 'undo in A did not remove A\'s text');
await switchTo(sid, hB);
const tb = await texts(sid);
if (!tb.includes('ONLY-IN-B') || tb.includes('ONLY-IN-A')) fail(`undo in A changed deck B: ${JSON.stringify(tb)}`);
console.log('  ✓ edits and undo stay in their own deck');

// --- Opening an open deck brings it forward, never a second window (MW-2, MW-33) -----
if ((await openRecent(sid, A)) !== 'ok') fail('openRecent(A) from B failed');
await sleep(2500);
if ((await handles(sid)).length !== 2) fail('opening the already open deck A made another window');
if ((await deckPath(sid)) !== bare(B)) fail('B\'s window was replaced by A');
const alias = join(dirname(A), 'alias-of-a.eigendeck');
symlinkSync(A, alias);
await openRecent(sid, alias);
await sleep(2500);
if ((await handles(sid)).length !== 2) fail('opening A through a symlink made another window');
console.log('  ✓ an open deck (directly or through a symlink) is not opened twice');

// --- Save As onto a deck open in another window is refused (MW-34) -----------------
const tauri = (cmd, args) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
for (const cmd of ['db_check_save_target', 'db_save_as_to_file', 'db_save_to_file']) {
  const r = await tauri(cmd, { path: A });
  if (!String(r).includes('open in another window')) fail(`${cmd} onto A from B's window should be refused, got ${r}`);
}
await switchTo(sid, hA);
const tAfter = await texts(sid);
if ((await deckPath(sid)) !== bare(A) || tAfter.includes('ONLY-IN-B')) fail('deck A changed after a refused save from B');
console.log('  ✓ saving onto a deck open in another window is refused');
await quit(sid);

// --- A window with no deck (Welcome) takes the file instead of a new window (MW-3) ---
const sid2 = await openApp(APP, ''); if (!sid2) fail('launch without a deck');
await waitFor(() => exec(sid2, 'return !!window.__eigendeck'), 'seam never appeared without a deck');
if ((await deckPath(sid2)) !== null) fail('launched without a deck but one is open');
if ((await openRecent(sid2, C)) !== 'ok') fail('openRecent(C) failed');
await waitFor(async () => (await deckPath(sid2)) === bare(C), 'the Welcome window never opened deck C');
await sleep(1500);
if ((await handles(sid2)).length !== 1) fail('opening from the Welcome window made a new window');
console.log('  ✓ the Welcome window takes the opened deck itself');
await quit(sid2);

console.log('MW_OPEN_PASS: decks open in their own windows, stay separate, and are never opened twice');
process.exit(0);
