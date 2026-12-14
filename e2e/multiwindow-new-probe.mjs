// #231: File > New Project from a window that shows a deck opens the new deck in a
// new window and leaves the first deck open. From a window that holds no deck
// (Welcome) or an untouched new deck, New still uses that window (the MW-3 rule).
// The menu item runs through menu_action, the same Rust handler a click runs; the
// native Save dialog is the one stubbed step (window.__eigendeckSaveFile).
import { openApp, exec, execA, sleep, handles, switchTo, quit } from './_ui.mjs';
import { dirname, join } from 'node:path';
import { existsSync } from 'node:fs';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const NEW1 = join(dirname(A), 'new-one.eigendeck');
const NEW2 = join(dirname(A), 'new-two.eigendeck');
const fail = (m) => { console.error('MW_NEW_FAIL:', m); process.exit(1); };

const tauri = (sid, cmd, args = {}) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
const path = (sid) => exec(sid, 'return window.__eigendeck.store.getState().projectPath');
const slides = (sid) => exec(sid, 'return window.__eigendeck.store.getState().presentation.slides.length');
const newProject = async (sid, target) => {
  await exec(sid, `window.__eigendeckSaveFile = ${JSON.stringify(target)}; return 1;`);
  if ((await tauri(sid, 'menu_action', { id: 'new-project' })) !== 'ok') fail('menu_action new-project failed');
};
async function waitFor(fn, what, tries = 30) {
  for (let i = 0; i < tries; i++) { let v; try { v = await fn(); } catch { v = null; } if (v) return v; await sleep(500); }
  fail(what);
}

const sid = await openApp(APP, A); if (!sid) fail('launch');
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'A never opened');
const hA = (await handles(sid))[0];
const aPath = await path(sid);
const aSlides = await slides(sid);

// From a window showing a deck: New opens a new window, and A stays as it was.
await tauri(sid, 'plugin:window|set_focus', { label: 'main' });
await sleep(500);
await newProject(sid, NEW1);
const hN = await waitFor(async () => (await handles(sid)).find((h) => h !== hA), 'New Project opened no new window');
await switchTo(sid, hN);
await waitFor(async () => String(await path(sid) || '').endsWith('new-one'), 'the new window does not hold the new deck');
await switchTo(sid, hA);
if ((await path(sid)) !== aPath) fail(`New Project replaced the deck in the first window (now ${await path(sid)})`);
if ((await slides(sid)) !== aSlides) fail('the first deck changed');
if (!existsSync(NEW1)) fail('the new deck file was not written');
console.log('  ✓ New Project from a deck window opens the new deck in a new window');

// From the untouched new deck: New uses that window (MW-3), so no third window.
await switchTo(sid, hN);
const lN = await exec(sid, 'return window.__TAURI_INTERNALS__.metadata.currentWebview.label');
await tauri(sid, 'plugin:window|set_focus', { label: lN });
await sleep(500);
await newProject(sid, NEW2);
await waitFor(async () => String(await path(sid) || '').endsWith('new-two'), 'New from an untouched new deck did not use its window');
if ((await handles(sid)).length !== 2) fail('New from an untouched new deck opened another window');
console.log('  ✓ New Project from an untouched new deck uses that window');

await quit(sid);
console.log('MW_NEW_PASS: New Project opens a new window unless this window may be replaced');
process.exit(0);
