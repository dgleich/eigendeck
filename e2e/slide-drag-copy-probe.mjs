// Dragging slides in the slide list (Task 4.1 of the native clipboard plan).
//   - Option-drag (Ctrl-drag on Linux and Windows) copies the slide to the drop
//     point as an independent slide, reusing its assets (no new asset rows)
//   - a plain drag still reorders (CP-47)
// Drives the slide list's real pointer handlers with pointer events.
// Fixture: e2e/fixtures/slide-drag-deck.json (s0 with image img0 on asset a1,
// s1 to s3 with text SLIDE-B to SLIDE-D).
import { openApp, exec, execA, sleep, quit } from './_ui.mjs';

const APP = process.env.E2E_APP, DECK = process.env.E2E_DECK;
const fail = (m) => { console.error('SLIDE_DRAG_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, DECK); if (!sid) fail('launch');
let ready = false;
for (let i = 0; i < 25 && !ready; i++) { await sleep(800); ready = await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'); }
if (!ready) fail('deck never opened');

const slides = () => exec(sid, `return window.__eigendeck.store.getState().presentation.slides.map((s) => ({ id: s.id,
  els: s.elements.map((e) => ({ id: e.id, assetId: e.assetId || null, html: e.html || '' })) }));`);
const label = (s) => s.els[0]?.assetId ? 'IMG' : (s.els[0]?.html.match(/SLIDE-[A-D]/) || ['?'])[0];
const assetCount = async () => JSON.parse(await execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('db_export_json_with_assets').then((j) => done(JSON.stringify(JSON.parse(j).assets.length)), () => done('-1'));`));

/** Drag thumbnail `from` onto thumbnail `to`, with the copy modifier held or not. */
async function drag(from, to, copy, { beside = false } = {}) {
  const r = await exec(sid, `
    const thumbs = document.querySelectorAll('.sidebar-slides .slide-thumbnail');
    const list = document.querySelector('.sidebar-slides');
    const a = thumbs[${from}].getBoundingClientRect(), b = thumbs[${to}].getBoundingClientRect();
    const x = a.left + a.width / 2, y0 = a.top + a.height / 2, y1 = b.top + b.height / 2;
    const mods = { altKey: ${copy}, ctrlKey: ${copy}, bubbles: true, cancelable: true, pointerId: 1, button: 0, isPrimary: true };
    thumbs[${from}].dispatchEvent(new PointerEvent('pointerdown', { ...mods, clientX: x, clientY: y0 }));
    window.dispatchEvent(new PointerEvent('pointermove', { ...mods, clientX: x, clientY: y0 + 20 }));
    return { x: ${beside} ? list.getBoundingClientRect().right + 200 : x, y1 };`);
  await sleep(150); // let the drag state render
  await exec(sid, `const list = document.querySelector('.sidebar-slides');
    const mods = { altKey: ${copy}, ctrlKey: ${copy}, bubbles: true, cancelable: true, pointerId: 1, button: 0, isPrimary: true, clientX: ${r.x}, clientY: ${r.y1} };
    list.dispatchEvent(new PointerEvent('pointermove', mods)); return 1;`);
  await sleep(150);
  await exec(sid, `const list = document.querySelector('.sidebar-slides');
    const mods = { altKey: ${copy}, ctrlKey: ${copy}, bubbles: true, cancelable: true, pointerId: 1, button: 0, isPrimary: true, clientX: ${r.x}, clientY: ${r.y1} };
    list.dispatchEvent(new PointerEvent('pointerup', mods)); window.dispatchEvent(new PointerEvent('pointerup', mods)); return 1;`);
  await sleep(400);
}

await sleep(800);
const s0 = await slides();
const assets0 = await assetCount();
if (s0.map(label).join() !== 'IMG,SLIDE-B,SLIDE-C,SLIDE-D') fail(`unexpected fixture: ${s0.map(label)}`);

// Option-drag the image slide down onto SLIDE-C: a copy lands after it.
await drag(0, 2, true);
const s1 = await slides();
if (s1.map(label).join() !== 'IMG,SLIDE-B,SLIDE-C,IMG,SLIDE-D') fail(`copy-drag gave ${s1.map(label)}`);
const copy = s1[3];
if (copy.id === s0[0].id || copy.els[0].id === 'img0') fail('the copy shares ids with the original');
if (copy.els[0].assetId !== 'a1') fail(`the copy should reuse asset a1, has ${copy.els[0].assetId}`);
if ((await assetCount()) !== assets0) fail('copying a slide stored new assets');
if ((await exec(sid, 'return window.__eigendeck.store.getState().currentSlideIndex')) !== 3) fail('the copy should be selected');
console.log('  ✓ Option-drag copies the slide to the drop point, with no new assets');

// A plain drag of SLIDE-D up onto SLIDE-B moves it (CP-47).
await drag(4, 1, false);
const s2 = await slides();
if (s2.map(label).join() !== 'IMG,SLIDE-D,SLIDE-B,SLIDE-C,IMG') fail(`plain drag gave ${s2.map(label)}`);
if (s2.length !== s1.length) fail('a plain drag changed the slide count');
console.log('  ✓ a plain drag still reorders (CP-47)');

// Released beside the list, over the canvas, a drag does nothing.
await drag(0, 2, false, { beside: true });
const s3 = await slides();
if (s3.map(label).join() !== s2.map(label).join()) fail(`a drag released over the canvas changed the slides: ${s3.map(label)}`);
console.log('  ✓ a drag released over the canvas does nothing');

await quit(sid);
console.log('SLIDE_DRAG_PASS');
process.exit(0);
