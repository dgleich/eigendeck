// An INTERNAL element copy round-trips through the native clipboard's private
// format (clip_copy -> dev.eigendeck.clip.v1 -> clip_paste -> pasteInternalClip).
// Drives the real copy and paste events on Linux WebKitGTK. Asserts:
//   - a copy event writes Eigendeck's private format to the system clipboard
//   - pasting onto ANOTHER slide adds the element there, linked (CP-11)
//   - a STALE case: after another app copies text, a canvas paste does NOT
//     resurrect the earlier element (CP-8)
//   - a slide copy pastes as a new slide with fresh ids (CP-18)
import { nativeCopy, nativePaste, writeForeignText } from './_clip.mjs';
const BASE = 'http://127.0.0.1:4444', APP = process.env.E2E_APP, DECK = process.env.E2E_DECK;
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function post(p, b) { const r = await fetch(BASE + p, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(b) }); const t = await r.text(); try { return JSON.parse(t) } catch { return t } }
async function exec(sid, s) { return (await post(`/session/${sid}/execute/sync`, { script: s, args: [] }))?.value; }
async function open() { for (let i = 0; i < 12; i++) { const j = await post('/session', { capabilities: { alwaysMatch: { 'tauri:options': { application: APP, args: [DECK] } } } }); if (j?.value?.sessionId) return j.value.sessionId; await sleep(1000); } return null; }
const fail = m => { console.error('FAIL:', m); process.exit(1); };

const sid = await open(); if (!sid) fail('open');
let ok = false;
for (let i = 0; i < 25; i++) { await sleep(800); if (await exec(sid, "return !!(window.__eigendeck&&window.__eigendeck.store.getState().projectPath)")) { ok = true; break; } }
if (!ok) fail('seam');
const nslides = await exec(sid, "return window.__eigendeck.store.getState().presentation.slides.length");
if (nslides < 2) fail(`need >=2 slides, deck has ${nslides}`);
const elsOn = async (i) => exec(sid, `return (window.__eigendeck.store.getState().presentation.slides[${i}].elements||[]).map(e=>({type:e.type,html:e.html||''}))`);

// --- select the text element on slide 0 and fire a real copy event ---
await exec(sid, `window.__eigendeck.store.getState().selectSlide(0);`);
const srcId = await exec(sid, `const s=window.__eigendeck.store.getState().presentation.slides[0].elements[0]; window.__eigendeck.store.getState().selectObject({type:'element',id:s.id}); return s.id;`);
if (!srcId) fail('no element on slide 0');
const env = await nativeCopy(exec, sid).catch((e) => fail(String(e)));
if (env.kind !== 'elements' || env.payload?.elements?.[0]?.id !== srcId) fail(`copy wrote the wrong clip: ${JSON.stringify(env).slice(0, 200)}`);
if (!env.source?.pasteIdentity) fail('copy did not record which deck it came from');
console.log('  copy wrote the private Eigendeck format to the system clipboard');

// --- paste it onto slide 1 → the element should appear there ---
await exec(sid, `window.__eigendeck.store.getState().selectSlide(1); window.__eigendeck.store.getState().selectObject({type:'slide'});`);
let base = (await elsOn(1)).length;
await nativePaste(exec, sid);
let els1;
for (let i = 0; i < 20; i++) { els1 = await elsOn(1); if (els1.length > base) break; await sleep(300); }
if (els1.length !== base + 1) fail(`internal paste: expected ${base + 1} els on slide 1, got ${els1.length}`);
console.log(`  internal element paste onto another slide → +1 element (${els1[els1.length-1].type})`);

// --- cross-slide paste must create an ANIMATION LINK (shared linkId src<->pasted) ---
const linkInfo = await exec(sid, `
  const s = window.__eigendeck.store.getState().presentation.slides;
  const src = s[0].elements.find(e=>e.id==='t0');
  const pasted = s[1].elements[s[1].elements.length-1];
  return { srcLink: (src&&src.linkId)||null, pastedLink: (pasted&&pasted.linkId)||null };
`);
if (!linkInfo.pastedLink || linkInfo.pastedLink !== linkInfo.srcLink) {
  fail('cross-slide paste did NOT create an animation link: ' + JSON.stringify(linkInfo));
}
console.log('  cross-slide paste created an animation link (shared linkId)');

// --- STALE guard: another app copies TEXT, canvas-paste → must NOT paste the element ---
base = (await elsOn(1)).length;
await writeForeignText(exec, sid, 'just plain foreign text');
await nativePaste(exec, sid, { 'text/plain': 'just plain foreign text' });
// Within 3 s: a paste of another app's text must not stall (it took 4 s while a
// synchronous arboard read on the main thread waited for this app's own clipboard).
const t0 = Date.now();
while (Date.now() - t0 < 2500) { els1 = await elsOn(1); if (els1.length > base) break; await sleep(100); }
const took = Date.now() - t0;
if (took > 2500) fail(`pasting another app's text stalled for ${took} ms`);
console.log(`  another app's text pasted after ${took} ms`);
await sleep(300); // and nothing else arrives after it
els1 = await elsOn(1);
// a plain-text paste creates ONE text element, and must NOT resurrect the copied element
const added = els1.slice(base);
if (added.length !== 1 || added[0].type !== 'text') fail(`stale guard: expected exactly 1 new TEXT element, got ${JSON.stringify(added)}`);
console.log('  stale guard OK — a later text paste does not resurrect the copied element');

// --- SLIDE copy/paste (Stage 5): copy slide 0, paste while on a DIFFERENT slide →
//     a NEW slide with slide 0's CONTENT (fresh ids), not a duplicate of the
//     current slide (the old pasteInternalClip bug). ---
await exec(sid, `const s=window.__eigendeck.store.getState(); s.selectSlide(0); s.selectObject({type:'slide'});`);
const slide0Sig = await exec(sid, `return JSON.stringify(window.__eigendeck.store.getState().presentation.slides[0].elements.map(e=>e.html||e.type));`);
const slideEnv = await nativeCopy(exec, sid).catch((e) => fail(String(e)));
if (slideEnv.kind !== 'slides') fail(`slide copy wrote kind ${slideEnv.kind}`);
await exec(sid, `const s=window.__eigendeck.store.getState(); s.selectSlide(1); s.selectObject({type:'slide'});`);
const nBefore = Number(await exec(sid, `return window.__eigendeck.store.getState().presentation.slides.length;`));
await nativePaste(exec, sid);
let nAfter = nBefore;
for (let i = 0; i < 20; i++) { nAfter = Number(await exec(sid, `return window.__eigendeck.store.getState().presentation.slides.length;`)); if (nAfter > nBefore) break; await sleep(300); }
if (nAfter !== nBefore + 1) fail(`slide paste: expected +1 slide, got ${nBefore} -> ${nAfter}`);
const pasted = JSON.parse(await exec(sid, `
  const s = window.__eigendeck.store.getState();
  const sl = s.presentation.slides[s.currentSlideIndex];
  const s0 = s.presentation.slides[0];
  return JSON.stringify({
    sig: sl.elements.map(e=>e.html||e.type),
    reusedSourceId: sl.elements.some(e => s0.elements.some(o => o.id === e.id)),
    sameSlideId: sl.id === s0.id,
  });
`));
if (JSON.stringify(pasted.sig) !== slide0Sig) fail(`slide paste: pasted content ${JSON.stringify(pasted.sig)} != copied slide 0 ${slide0Sig} (duplicated the wrong slide?)`);
if (pasted.sameSlideId) fail('slide paste: slide id not freshened');
if (pasted.reusedSourceId) fail('slide paste: element ids not freshened (shared with source)');
console.log('  slide copy/paste → new slide with the COPIED slide content + fresh ids');

await fetch(`${BASE}/session/${sid}`, { method: 'DELETE' }).catch(() => {});
console.log('E2E_PASS: internal-paste (element + slide copy/paste)');
process.exit(0);
