// Copy and paste between two deck windows: behaviors that work today and must keep
// working through the native-clipboard rewrite (docs/copy-paste-regression-catalog.md).
//   CP-21: an image copied in deck A and pasted in deck B brings its bytes: B stores
//          the asset, so the pasted image resolves in B.
//   CP-48: an element pasted from another deck window is an independent copy
//          (fresh id, no link or sync with anything in the source deck).
// Behavior only: the probe carries whatever the copy event wrote to its DataTransfer
// over to the paste, as the system clipboard would, and never reads the format.
import { openApp, exec, execA, sleep, handles, switchTo, quit } from './_ui.mjs';
import { dirname, join } from 'node:path';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck');
const fail = (m) => { console.error('MW_PASTE_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, A); if (!sid) fail('launch');
const waitDeck = async (what) => { for (let i = 0; i < 30; i++) { if (await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)')) return; await sleep(500); } fail(what); };
await waitDeck('A never opened');
const hA = (await handles(sid))[0];
await execA(sid, `const done = arguments[arguments.length - 1]; window.__eigendeck.openRecent(${JSON.stringify(B)}).then(() => done(1), () => done(0));`);
let hB = null;
for (let i = 0; i < 30 && !hB; i++) { await sleep(500); hB = (await handles(sid)).find((h) => h !== hA); }
if (!hB) fail('B did not open in a second window');
await switchTo(sid, hB); await waitDeck('B never opened');

const st = (js) => exec(sid, `const s = window.__eigendeck.store.getState(); ${js}`);
const assets = async () => JSON.parse(await execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('db_export_json_with_assets').then((j) => done(JSON.stringify(JSON.parse(j).assets.map((a) => a.assetId))), () => done('[]'));`));
const copy = () => exec(sid, `const dt = new DataTransfer();
  document.body.dispatchEvent(new ClipboardEvent('copy', { clipboardData: dt, bubbles: true, cancelable: true }));
  return { html: dt.getData('text/html'), plain: dt.getData('text/plain') };`);
const paste = (c) => exec(sid, `const dt = new DataTransfer(); if (${JSON.stringify(c.html)}) dt.setData('text/html', ${JSON.stringify(c.html)}); if (${JSON.stringify(c.plain)}) dt.setData('text/plain', ${JSON.stringify(c.plain)});
  document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return 1;`);

// CP-21: copy the image in A, paste it into B.
await switchTo(sid, hA);
await st(`s.selectSlide(0); s.selectObject({ type: 'element', id: 'img0' }); return 1;`);
const imgClip = await copy();
await sleep(1500); // the image copy finishes asynchronously in Rust
await switchTo(sid, hB);
const bAssets0 = await assets();
await st(`s.selectObject({ type: 'slide' }); return 1;`);
await paste(imgClip);
let pasted = null;
for (let i = 0; i < 20 && !pasted; i++) { await sleep(300); pasted = await st(`return s.presentation.slides[0].elements.find((e) => e.type === 'image') || null;`); }
if (!pasted) fail('the image did not paste into deck B');
const bAssets1 = await assets();
if (!bAssets1.includes(pasted.assetId)) fail(`the pasted image's asset ${pasted.assetId} is not stored in deck B (${bAssets1})`);
if (bAssets1.length !== bAssets0.length + 1) fail(`deck B should gain exactly one asset (${bAssets0.length} -> ${bAssets1.length})`);
if (pasted.linkId || pasted.syncId) fail('an image pasted from another deck must not be linked or synced');
console.log('  ✓ CP-21: an image pasted from another deck window brings its bytes into that deck');

// CP-48: copy the text element in B, paste it into A: an independent copy.
await st(`s.selectObject({ type: 'element', id: 't0' }); return 1;`);
const textClip = await copy();
await sleep(500);
await switchTo(sid, hA);
await st(`s.selectSlide(1); s.selectObject({ type: 'slide' }); return 1;`);
const n0 = await st(`return s.presentation.slides[1].elements.length;`);
await paste(textClip);
let got = null;
for (let i = 0; i < 20 && !got; i++) { await sleep(300); got = await st(`const e = s.presentation.slides[1].elements; return e.length > ${n0} ? e[e.length - 1] : null;`); }
if (!got) fail('the text element did not paste into deck A');
if (got.id === 't0' || got.linkId || got.syncId) fail(`an element pasted from another deck must be an independent copy: ${JSON.stringify({ id: got.id, linkId: got.linkId, syncId: got.syncId })}`);
console.log('  ✓ CP-48: an element pasted from another deck window is an independent copy');

await quit(sid);
console.log('MW_PASTE_PASS: copy and paste between deck windows');
process.exit(0);
