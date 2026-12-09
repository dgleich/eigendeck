// #36 multiwindow, plan Task 4.1 (MW-13, Review Focus 4): menu items act on the deck
// window in front, never on every deck window. Native menus cannot be clicked from
// WebDriver, so the probe runs a menu item through menu_action, the same Rust handler
// a menu click runs; "in front" is set through the real window focus.
import { openApp, exec, execA, sleep, handles, switchTo, quit } from './_ui.mjs';
import { dirname, join } from 'node:path';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck');
const fail = (m) => { console.error('MW_MENU_FAIL:', m); process.exit(1); };

const tauri = (sid, cmd, args = {}) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
const label = (sid) => exec(sid, 'return window.__TAURI_INTERNALS__.metadata.currentWebview.label');
const slides = (sid) => exec(sid, 'return window.__eigendeck.store.getState().presentation.slides.length');
async function waitFor(fn, what, tries = 30) {
  for (let i = 0; i < tries; i++) { let v; try { v = await fn(); } catch { v = null; } if (v) return v; await sleep(500); }
  fail(what);
}

const sid = await openApp(APP, A); if (!sid) fail('launch');
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'A never opened');
const hA = (await handles(sid))[0];
await execA(sid, `const done = arguments[arguments.length - 1]; window.__eigendeck.openRecent(${JSON.stringify(B)}).then(() => done(1), () => done(0));`);
const hB = await waitFor(async () => (await handles(sid)).find((h) => h !== hA), 'B did not open in a second window');
await switchTo(sid, hB);
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'B never opened');
const lB = await label(sid);

const counts = async () => {
  await switchTo(sid, hA); const a = await slides(sid);
  await switchTo(sid, hB); const b = await slides(sid);
  return { a, b };
};
const focus = async (h, l) => { await switchTo(sid, h); await tauri(sid, 'plugin:window|set_focus', { label: l }); await sleep(800); };

// B in front: New Slide adds a slide to B only.
let before = await counts();
await focus(hB, lB);
if ((await tauri(sid, 'menu_action', { id: 'slide-new' })) !== 'ok') fail('menu_action failed');
await sleep(1500);
let after = await counts();
if (after.b !== before.b + 1) fail(`New Slide with B in front did not add a slide to B (${before.b} -> ${after.b})`);
if (after.a !== before.a) fail(`New Slide with B in front also changed A (${before.a} -> ${after.a})`);
console.log('  ✓ a menu item acts on the deck in front (B) only');

// A in front: it acts on A only.
before = after;
await focus(hA, 'main');
await tauri(sid, 'menu_action', { id: 'slide-new' });
await sleep(1500);
after = await counts();
if (after.a !== before.a + 1 || after.b !== before.b) fail(`with A in front: A ${before.a} -> ${after.a}, B ${before.b} -> ${after.b}`);
console.log('  ✓ switching the front window switches which deck a menu item acts on');

// The front window closes: the next menu item goes to the remaining deck, never a closed one.
await tauri(sid, 'plugin:window|close', { label: 'main' });
// A has unsaved slides, so it asks first: answer Don't Save.
await switchTo(sid, hA);
await waitFor(() => exec(sid, `const b = [...document.querySelectorAll('button')].find((b) => /^Don.t Save$/.test(b.textContent.trim()));
  if (!b) return false; b.click(); return true;`), 'closing A showed no unsaved prompt');
await waitFor(async () => (await handles(sid)).length === 1, 'A did not close');
await switchTo(sid, hB);
before = { b: await slides(sid) };
await tauri(sid, 'menu_action', { id: 'slide-new' });
await sleep(1500);
if ((await slides(sid)) !== before.b + 1) fail('after the front window closed, the menu item did not reach the remaining deck');
console.log('  ✓ with the front window closed, menu items go to the deck still open');

await quit(sid);
console.log('MW_MENU_PASS: menu items act on the front deck window only');
process.exit(0);
