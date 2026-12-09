// #36 multiwindow, plan Task 3.4: closing and quitting each deck window on its own
// (MW-17, MW-49). Linux has no native unsaved-changes dialog, so the app's in-app
// prompt appears and the probe clicks its real buttons. Quit is triggered through
// request_quit, the same Rust path the Quit menu item takes.
import { openApp, exec, execA, sleep, quit as endSession, handles, switchTo } from './_ui.mjs';
import { dirname, join } from 'node:path';
import { copyFileSync } from 'node:fs';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck');
const C = join(dirname(A), 'c.eigendeck'); copyFileSync(B, C);
const fail = (m) => { console.error('MW_QUIT_FAIL:', m); process.exit(1); };

const tauri = (sid, cmd, args = {}) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
const label = (sid) => exec(sid, 'return window.__TAURI_INTERNALS__.metadata.currentWebview.label');
const openRecent = (sid, p) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__eigendeck.openRecent(${JSON.stringify(p)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
const dirty = (sid) => exec(sid, `const s = window.__eigendeck.store.getState(); s.selectSlide(0);
  s.addElement({ id: 'x' + Date.now(), type: 'text', preset: 'body', html: 'unsaved', position: { x: 50, y: 50, width: 300, height: 80 } });
  return s.isDirty || window.__eigendeck.store.getState().isDirty;`);
const promptShown = (sid) => exec(sid, `return [...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Cancel')
  && [...document.querySelectorAll('button')].some((b) => /^Don.t Save$/.test(b.textContent.trim()));`);
const click = (sid, re) => exec(sid, `const b = [...document.querySelectorAll('button')].find((b) => ${re}.test(b.textContent.trim()));
  if (!b) return 'none'; b.click(); return 'ok';`);
async function waitFor(fn, what, tries = 30) {
  for (let i = 0; i < tries; i++) { let v; try { v = await fn(); } catch { v = null; } if (v) return v; await sleep(500); }
  fail(typeof what === 'function' ? await what() : what);
}
async function openSecond(sid, path) {
  const before = await handles(sid);
  if ((await openRecent(sid, path)) !== 'ok') fail(`openRecent(${path}) failed`);
  const h = await waitFor(async () => (await handles(sid)).find((x) => !before.includes(x)), `no window for ${path}`);
  await switchTo(sid, h);
  await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'second deck never opened');
  return { h, l: await label(sid) };
}

// --- Closing one deck window (clean, then dirty with Cancel and Don't Save) ----------
const sid = await openApp(APP, A); if (!sid) fail('launch');
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'A never opened');
const hA = (await handles(sid))[0];
let b = await openSecond(sid, B);
await switchTo(sid, hA);
await tauri(sid, 'plugin:window|close', { label: b.l });
await waitFor(async () => (await handles(sid)).length === 1, 'a clean deck window did not close');
if (!(await exec(sid, 'return !!window.__eigendeck.store.getState().projectPath'))) fail('closing B affected A');
console.log('  ✓ a clean deck window closes on its own');

b = await openSecond(sid, B);
if (!(await dirty(sid))) fail('could not make B dirty');
await switchTo(sid, hA);
await tauri(sid, 'plugin:window|close', { label: b.l });
await switchTo(sid, b.h);
await waitFor(() => promptShown(sid), 'closing a dirty deck window showed no unsaved prompt');
await click(sid, /^Cancel$/);
await sleep(1000);
if ((await handles(sid)).length !== 2) fail('Cancel closed the dirty window anyway');
await switchTo(sid, hA);
await tauri(sid, 'plugin:window|close', { label: b.l });
await switchTo(sid, b.h);
await waitFor(() => promptShown(sid), 'second close showed no prompt');
await click(sid, /^Don.t Save$/);
await waitFor(async () => (await handles(sid)).length === 1, "Don't Save did not close the window");
console.log('  ✓ a dirty deck window asks; Cancel keeps it, Don\'t Save closes it');

// --- Quit with two dirty decks: each asked in turn, Cancel stops the quit (MW-17) ----
await switchTo(sid, hA);
if (!(await dirty(sid))) fail('could not make A dirty');
b = await openSecond(sid, B);
await dirty(sid);
await switchTo(sid, hA);
if ((await tauri(sid, 'request_quit')) !== 'ok') fail('request_quit failed');
await waitFor(() => promptShown(sid), 'quit did not ask about deck A first');
await click(sid, /^Don.t Save$/);
await waitFor(async () => (await handles(sid)).length === 1, 'A did not close after its answer');
await switchTo(sid, b.h);
await waitFor(() => promptShown(sid), 'quit did not go on to ask about deck B');
await click(sid, /^Cancel$/);
await sleep(1500);
const left = await handles(sid);
if (left.length !== 1 || left[0] !== b.h) fail('Cancel on B did not stop the quit with B open');
console.log('  ✓ quit asks each deck in turn, and Cancel stops it');
await endSession(sid);

// --- A deck whose save fails stops the quit and keeps its window (MW-49) -------------
// An open deck saves through its open connection, so a read-only file or folder does
// not stop it; the probe makes the save fail by closing that deck's database first.
const sid2 = await openApp(APP, A); if (!sid2) fail('second launch');
await waitFor(() => exec(sid2, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'A never opened (2)');
const hA2 = (await handles(sid2))[0];
const c = await openSecond(sid2, C);
await dirty(sid2);
if (!String(await tauri(sid2, 'db_close')).startsWith('ok')) fail('could not close C\'s database to make its save fail');
await switchTo(sid2, hA2);
await tauri(sid2, 'request_quit');
await waitFor(async () => (await handles(sid2)).length === 1, 'clean A did not close during quit');
await switchTo(sid2, c.h);
await waitFor(() => promptShown(sid2), 'quit did not ask about the deck that cannot save');
await click(sid2, /^Save$/);
await sleep(3000);
if ((await handles(sid2)).length !== 1) fail('the deck whose save failed was closed anyway');
if (!(await exec(sid2, 'return !!window.__eigendeck.store.getState().projectPath'))) fail('the unsavable deck lost its deck');
console.log('  ✓ a deck whose save fails stops the quit and keeps its window');
await endSession(sid2);

// --- Only the deck the quit asked moves it on (final review #4) ---------------------
// While quit waits on dirty A's prompt, a deck window that is not part of the quit
// opens and closes on its own. Its answer must not move the quit on to B and exit.
const sid3 = await openApp(APP, A); if (!sid3) fail('third launch');
await waitFor(() => exec(sid3, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'A never opened (3)');
const hA3 = (await handles(sid3))[0];
if (!(await dirty(sid3))) fail('could not make A dirty (3)');
const b3 = await openSecond(sid3, B);
await switchTo(sid3, hA3);
await tauri(sid3, 'request_quit');
await waitFor(() => promptShown(sid3), 'quit did not ask about deck A (3)');
await switchTo(sid3, b3.h);
const c3 = await openSecond(sid3, C);
await tauri(sid3, 'plugin:window|close', { label: c3.l });
await sleep(3000);
let hs3 = [];
try { const v = await handles(sid3); if (Array.isArray(v)) hs3 = v; } catch { /* the app exited */ }
if (hs3.length === 0) fail("the app exited: another window's close moved the quit on while A's prompt was up");
if (hs3.includes(c3.h)) fail('the extra deck window did not close');
if (!hs3.includes(hA3) || !hs3.includes(b3.h)) fail("another window's close moved the quit on while A's prompt was up");
await switchTo(sid3, hA3);
if (!(await promptShown(sid3))) fail("A's unsaved prompt went away");
await click(sid3, /^Cancel$/);
await sleep(1000);
if ((await handles(sid3)).length !== 2) fail('Cancel on A did not stop the quit with A and B open');
console.log("  ✓ only the deck the quit asked moves the quit on");
await endSession(sid3);

console.log('MW_QUIT_PASS: deck windows close and quit on their own, asking about each unsaved deck');
process.exit(0);
