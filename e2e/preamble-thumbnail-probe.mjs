// #236: defining a macro in the deck's math preamble (as the paste macro offer's
// Add does) must re-render the slide list thumbnails, not only the canvas.
// Fixture: e2e/fixtures/preamble-thumb-deck.json (slide 0 shows $\R^n$, and the
// deck's preamble does not define \R).
import { openApp, exec, sleep, quit } from './_ui.mjs';

const APP = process.env.E2E_APP, DECK = process.env.E2E_DECK;
const fail = (m) => { console.error('PREAMBLE_THUMB_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, DECK); if (!sid) fail('launch');
let ready = false;
for (let i = 0; i < 25 && !ready; i++) { await sleep(800); ready = await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'); }
if (!ready) fail('deck never opened');

const thumb = () => exec(sid, `const t = document.querySelectorAll('.sidebar-slides .slide-thumbnail')[0];
  return t ? t.innerHTML : '';`);
const canvas = () => exec(sid, `const c = document.querySelector('.slide-canvas [data-element-id="m0"]'); return c ? c.innerHTML : '';`);
// MathJax draws an undefined macro as its name in red text (an mtext node).
const broken = (html) => /data-mml-node="mtext" fill="red"/.test(html);

let t0 = '';
for (let i = 0; i < 30; i++) { t0 = await thumb(); if (/<svg/.test(t0) && t0.includes('MATHMARK')) break; await sleep(300); }
console.log('  thumbnail before:', broken(t0) ? 'math error' : 'rendered', '| canvas:', broken(await canvas()) ? 'math error' : 'rendered');
if (!broken(t0)) fail('the fixture should show a math error before the macro is defined');

await exec(sid, `window.__eigendeck.store.getState().updateConfig({ mathPreamble: '\\\\newcommand{\\\\R}{\\\\mathbb{R}}' }); return 1;`);
let c1 = '';
for (let i = 0; i < 30; i++) { c1 = await canvas(); if (!broken(c1)) break; await sleep(300); }
if (broken(c1)) fail('the canvas did not re-render with the new macro');
let t1 = t0;
for (let i = 0; i < 30; i++) { t1 = await thumb(); if (!broken(t1)) break; await sleep(300); }
if (broken(t1)) fail('the slide list thumbnail still shows the math error after the macro was defined (#236)');
console.log('  ✓ defining the macro re-renders the canvas and the slide list thumbnail');

await quit(sid);
console.log('PREAMBLE_THUMB_PASS');
process.exit(0);
