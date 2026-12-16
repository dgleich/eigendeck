// Dragging a slide from one deck window's slide list into another's (Task 4.2 of
// the native clipboard plan; src-tauri/src/slidedrag.rs). Drives deck A's real
// slide list with pointer events: a drag that leaves the window, hovers over
// deck B's slide list, and is released there. Checks that:
//   - B shows the drop point while the drag hovers
//   - the slide lands in B at the drop point, as an independent slide
//   - its image's bytes come along: B stores the asset, once, even if dropped twice
//   - A keeps its slides
// Fixtures: A is slide-drag-deck.json (s0 holds image img0 on asset a1), B is
// caret-paste-deck.json (one text slide, no assets).
import { openApp, exec, execA, sleep, handles, switchTo, quit } from './_ui.mjs';
import { dirname, join } from 'node:path';

const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck');
const fail = (m) => { console.error('SLIDE_DRAG_DECKS_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, A); if (!sid) fail('launch');
const waitDeck = async (what) => { for (let i = 0; i < 30; i++) { if (await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)')) return; await sleep(500); } fail(what); };
await waitDeck('A never opened');
const hA = (await handles(sid))[0];
await execA(sid, `const done = arguments[arguments.length - 1]; window.__eigendeck.openRecent(${JSON.stringify(B)}).then(() => done(1), () => done(0));`);
let hB = null;
for (let i = 0; i < 30 && !hB; i++) { await sleep(500); hB = (await handles(sid)).find((h) => h !== hA); }
if (!hB) fail('B did not open in a second window');
await switchTo(sid, hB); await waitDeck('B never opened');
await sleep(800);

const slidesHere = () => exec(sid, `return window.__eigendeck.store.getState().presentation.slides.map((s) => ({ id: s.id,
  els: s.elements.map((e) => ({ id: e.id, type: e.type, assetId: e.assetId || null })) }));`);
const assetsHere = async () => JSON.parse(await execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('db_export_json_with_assets').then((j) => done(JSON.stringify(JSON.parse(j).assets.map((a) => a.assetId))), () => done('[]'));`));

/** In B: the screen point (logical pixels) over the upper half of thumbnail i, or
 *  below the last thumbnail when i is past the end. */
async function pointInB(i) {
  return execA(sid, `const done = arguments[arguments.length - 1];
    (async () => {
      const T = window.__TAURI_INTERNALS__, label = T.metadata.currentWindow.label;
      const s = await T.invoke('plugin:window|scale_factor', { label });
      const ph = await T.invoke('plugin:window|inner_position', { label }), p = { x: ph.x / s, y: ph.y / s };
      const thumbs = document.querySelectorAll('.sidebar-slides .slide-thumbnail');
      const t = thumbs[Math.min(${i}, thumbs.length - 1)].getBoundingClientRect();
      const y = ${i} < thumbs.length ? t.top + 10 : t.bottom + 20;
      done({ x: p.x + t.left + t.width / 2, y: p.y + y });
    })().catch((e) => done({ error: String(e) }));`);
}

/** In A: press thumbnail 0, drag out of the window to screen point `to`, release. */
async function dragOutOfA(to, { release = true } = {}) {
  await switchTo(sid, hA);
  const ev = (type, target, extra) => `${target}.dispatchEvent(new PointerEvent('${type}', Object.assign({ bubbles: true, cancelable: true, pointerId: 1, button: 0, isPrimary: true }, ${JSON.stringify(extra)})));`;
  await exec(sid, `const t = document.querySelectorAll('.sidebar-slides .slide-thumbnail')[0]; const r = t.getBoundingClientRect();
    window.__dragT = t;
    ${ev('pointerdown', 't', {})}
    window.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, pointerId: 1, clientX: r.left + 10, clientY: r.top + 40 }));
    return 1;`);
  await sleep(150); // the drag state renders
  await exec(sid, ev('pointermove', 'window.__dragT', { clientX: -40, clientY: 50, screenX: to.x, screenY: to.y }) + 'return 1;');
  await sleep(400); // the hover reaches B
  if (release) await exec(sid, ev('pointerup', 'window.__dragT', { clientX: -40, clientY: 50, screenX: to.x, screenY: to.y }) + 'return 1;');
}

// Put B beside A, clear of A's frame, as a user would to drag between them: A's
// frame hides any window behind it from a drop.
await switchTo(sid, hB);
await execA(sid, `const done = arguments[arguments.length - 1];
  (async () => { const T = window.__TAURI_INTERNALS__, label = T.metadata.currentWindow.label;
    const s = await T.invoke('plugin:window|scale_factor', { label: 'main' });
    const p = await T.invoke('plugin:window|outer_position', { label: 'main' });
    const z = await T.invoke('plugin:window|outer_size', { label: 'main' });
    await T.invoke('plugin:window|set_position', { label, value: { Logical: { x: (p.x + z.width) / s + 20, y: p.y / s } } });
    done(true); })().catch((e) => done(String(e)));`);
await sleep(500);

// Where B's first thumbnail is, then hover there from A.
const bAssets0 = await assetsHere();
const bSlides0 = await slidesHere();
const to = await pointInB(0);
if (to?.error) fail(`could not place the drop in B: ${to.error}`);
await dragOutOfA(to, { release: false });
await switchTo(sid, hB);
let shown = false;
for (let i = 0; i < 15 && !shown; i++) { shown = await exec(sid, 'return !!document.querySelector(".slide-thumbnail.drop-before")'); if (!shown) await sleep(200); }
if (!shown) fail('B did not show the drop point while the drag hovered over its slide list');
console.log('  ✓ B shows the drop point while the drag hovers over it');

// Release: the slide lands in B before its first slide, with its image's bytes.
await switchTo(sid, hA);
await exec(sid, `window.__dragT.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, cancelable: true, pointerId: 1, button: 0,
  clientX: -40, clientY: 50, screenX: ${to.x}, screenY: ${to.y} })); return 1;`);
const aSlides = await slidesHere();
await switchTo(sid, hB);
let bSlides = bSlides0;
for (let i = 0; i < 25 && bSlides.length === bSlides0.length; i++) { await sleep(300); bSlides = await slidesHere(); }
if (bSlides.length !== bSlides0.length + 1) fail(`B should gain one slide, has ${bSlides.length}`);
const landed = bSlides[0];
if (landed.els[0]?.type !== 'image') fail(`the dropped slide should land first in B: ${JSON.stringify(bSlides)}`);
if (landed.id === aSlides[0].id || landed.els[0].id === 'img0') fail('the dropped slide shares ids with the source');
const bAssets1 = await assetsHere();
if (!bAssets1.includes(landed.els[0].assetId)) fail(`the dropped image's asset ${landed.els[0].assetId} is not stored in B (${bAssets1})`);
if (bAssets1.length !== bAssets0.length + 1) fail(`B should gain exactly one asset (${bAssets0.length} -> ${bAssets1.length})`);
if (await exec(sid, 'return !!document.querySelector(".slide-thumbnail.drop-before, .sidebar-slides.drop-at-end")')) fail('B still shows a drop point after the drop');
console.log('  ✓ the slide lands in B at the drop point, with its image');

// A keeps its slides.
await switchTo(sid, hA);
if ((await slidesHere()).length !== aSlides.length) fail('the source deck lost or gained slides');
console.log('  ✓ the source deck keeps its slides');

// Dropping the same slide again, at the end, stores no second copy of the asset.
await switchTo(sid, hB);
const end = await pointInB(99);
await dragOutOfA(end);
await switchTo(sid, hB);
let bSlides2 = bSlides;
for (let i = 0; i < 25 && bSlides2.length === bSlides.length; i++) { await sleep(300); bSlides2 = await slidesHere(); }
if (bSlides2.length !== bSlides.length + 1) fail('the second drop did not land');
if (bSlides2[bSlides2.length - 1].els[0]?.type !== 'image') fail('the second drop should land at the end');
if ((await assetsHere()).length !== bAssets1.length) fail('dropping the same slide twice stored its asset twice');
console.log('  ✓ a second drop of the same slide stores no new asset');

await quit(sid);
console.log('SLIDE_DRAG_DECKS_PASS');
process.exit(0);
