// #228: Edit > Undo and Redo work like other apps. With no text being edited they
// undo and redo the last change to the deck; in a text field they undo the typing
// there and leave the deck alone. Native menus cannot be clicked from WebDriver, so
// the probe runs the items through menu_action, the same Rust handler a click runs.
import { openApp, exec, execA, sleep, post, quit } from './_ui.mjs';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const fail = (m) => { console.error('MENU_UNDO_FAIL:', m); process.exit(1); };

const menu = (sid, id) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('menu_action', { id: ${JSON.stringify(id)} }).then(() => done('ok'), (e) => done('ERR ' + e));`);
const slides = (sid) => exec(sid, 'return window.__eigendeck.store.getState().presentation.slides.length');
async function waitFor(fn, what, tries = 20) {
  for (let i = 0; i < tries; i++) { let v; try { v = await fn(); } catch { v = null; } if (v) return v; await sleep(400); }
  fail(typeof what === 'function' ? await what() : what);
}

const sid = await openApp(APP, A); if (!sid) fail('launch');
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'deck never opened');
await sleep(800);

// No text being edited: Undo and Redo act on the deck.
const n = await slides(sid);
await menu(sid, 'slide-new');
await waitFor(async () => (await slides(sid)) === n + 1, 'New Slide did not add a slide');
await exec(sid, 'document.activeElement && document.activeElement.blur && document.activeElement.blur(); return 1;');
await sleep(500);
await menu(sid, 'undo');
await waitFor(async () => (await slides(sid)) === n, async () => `Edit > Undo did not undo the new slide (slides: ${await slides(sid)}, expected ${n})`);
await menu(sid, 'redo');
await waitFor(async () => (await slides(sid)) === n + 1, 'Edit > Redo did not redo it');
console.log('  ✓ with no text being edited, Edit > Undo and Redo act on the deck');

// Typing in a text field: Undo takes back the typing, not the deck change.
const el = (await post(`/session/${sid}/element`, { using: 'css selector', value: 'input[placeholder="Author"]' }))?.value;
const id = el && Object.values(el)[0];
if (!id) fail('no Author field');
await post(`/session/${sid}/element/${id}/click`, {});
await post(`/session/${sid}/element/${id}/value`, { text: 'XYZ' });
await waitFor(() => exec(sid, 'return document.activeElement && document.activeElement.value.includes("XYZ")'), 'typing did not reach the Author field');
await menu(sid, 'undo');
await waitFor(() => exec(sid, 'return !document.querySelector(\'input[placeholder="Author"]\').value.includes("XYZ")'),
  async () => `Edit > Undo did not undo the typing (field: ${await exec(sid, 'return document.querySelector(\'input[placeholder="Author"]\').value')})`);
if ((await slides(sid)) !== n + 1) fail('Edit > Undo in a text field also undid a deck change');
console.log('  ✓ in a text field, Edit > Undo takes back the typing and leaves the deck alone');

await quit(sid);
console.log('MENU_UNDO_PASS: Edit > Undo and Redo work like other apps');
process.exit(0);
