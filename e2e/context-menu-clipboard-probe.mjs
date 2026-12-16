// Right-click Cut, Copy and Paste use the real clipboard (#233, Task 3.3 of the
// native clipboard plan). Drives the element and canvas context menus through
// their real DOM, and checks the native clipboard through the debug commands:
//   - element menu Copy writes Eigendeck's copy to the system clipboard
//   - canvas menu Paste on another slide adds it there
//   - element menu Cut writes the copy, then deletes the element (#233: the old
//     Cut sent a synthetic key press that never copied, so the element was lost)
//   - canvas menu Paste brings the cut element back
//   - with another app's text on the clipboard, right-click Paste opens Paste as…
// Fixture: e2e/fixtures/internal-paste-deck.json (t0 on slide 0, slide 1 empty).
import { openApp, exec, sleep, quit } from './_ui.mjs';
import { readEnvelope, writeForeignText } from './_clip.mjs';

const APP = process.env.E2E_APP, DECK = process.env.E2E_DECK;
const fail = (m) => { console.error('CTXCLIP_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, DECK); if (!sid) fail('launch');
let ready = false;
for (let i = 0; i < 25 && !ready; i++) { await sleep(800); ready = await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'); }
if (!ready) fail('deck never opened');

const st = (js) => exec(sid, `const s = window.__eigendeck.store.getState(); ${js}`);
const elsOn = (i) => st(`return s.presentation.slides[${i}].elements.map((e) => e.id);`);
async function rightClick(selector) {
  const r = await exec(sid, `const n = document.querySelector(${JSON.stringify(selector)}); if (!n) return 'missing';
    const b = n.getBoundingClientRect();
    n.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: b.left + 8, clientY: b.top + 8 })); return 'ok';`);
  if (r !== 'ok') fail(`nothing to right-click at ${selector}`);
  await sleep(250);
}
async function menu(label) {
  const ok = await exec(sid, `const it = [...document.querySelectorAll('.context-menu .context-menu-item')]
    .find((x) => (x.textContent || '').replace(x.querySelector('.context-menu-shortcut')?.textContent || '', '').trim() === ${JSON.stringify(label)});
    if (it) { it.click(); return true; } return false;`);
  if (!ok) fail(`no context menu item "${label}"`);
}
async function until(what, test, tries = 30) {
  for (let i = 0; i < tries; i++) { const v = await test(); if (v) return v; await sleep(200); }
  fail(what);
}

// Copy t0 from the element's context menu.
await st(`s.selectSlide(0); return 1;`);
await sleep(300);
await writeForeignText(exec, sid, 'ctxclip-before-copy');
await rightClick('[data-element-id="t0"]');
await menu('Copy');
const env = await until('right-click Copy never reached the native clipboard', () => readEnvelope(exec, sid));
if (env.payload?.elements?.[0]?.id !== 't0') fail(`right-click Copy wrote the wrong clip: ${JSON.stringify(env).slice(0, 160)}`);
console.log('  ✓ element menu Copy writes the native clipboard');

// Paste it on slide 1 from the canvas context menu.
await st(`s.selectSlide(1); s.selectObject({ type: 'slide' }); return 1;`);
await sleep(400);
await rightClick('.slide-canvas');
await menu('Paste');
const pasted = await until('canvas menu Paste added nothing to slide 1', async () => { const e = await elsOn(1); return e.length === 1 ? e[0] : null; });
console.log('  ✓ canvas menu Paste adds the copy to another slide');

// Cut the pasted element from its context menu: copied, then deleted (#233).
await sleep(300); // past the undo debounce
await writeForeignText(exec, sid, 'ctxclip-before-cut');
await rightClick(`[data-element-id="${pasted}"]`);
await menu('Cut');
await until('right-click Cut did not delete the element', async () => (await elsOn(1)).length === 0);
const cutEnv = await until('right-click Cut deleted the element without copying it', () => readEnvelope(exec, sid));
if (cutEnv.payload?.elements?.[0]?.id !== pasted) fail('right-click Cut copied the wrong element');
console.log('  ✓ element menu Cut copies to the native clipboard, then deletes');

// Paste brings it back.
await rightClick('.slide-canvas');
await menu('Paste');
await until('Paste after Cut added nothing', async () => (await elsOn(1)).length === 1);
console.log('  ✓ canvas menu Paste brings the cut element back');

// With another app's text on the clipboard, right-click Paste opens Paste as….
await writeForeignText(exec, sid, 'text from another app');
await rightClick('.slide-canvas');
await menu('Paste');
await until('right-click Paste of foreign text did not open Paste as…', () => exec(sid, 'return !!document.querySelector(\'[role="dialog"][aria-label="Paste as"]\');'));
if ((await elsOn(1)).length !== 1) fail('right-click Paste of foreign text pasted without asking');
console.log('  ✓ right-click Paste of another app\'s data opens Paste as…');

await quit(sid);
console.log('CTXCLIP_PASS: right-click Cut, Copy and Paste use the real clipboard');
process.exit(0);
