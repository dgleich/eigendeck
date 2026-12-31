// A copied slide pasted while editing text goes in as the next slide (Task 3.4 of
// the native clipboard plan, Review Focus 4). In the real app:
//   - the typing is committed, the slide goes in after the current one, and the
//     editor moves there; nothing is pasted into the text box (CP-37)
//   - Cmd+Z removes the slide and returns to the text box, editing, caret in place
//   - a second Cmd+Z, typed in that box, takes back the typing
// Fixture: e2e/fixtures/internal-paste-deck.json (t0 on slide 0, slide 1 empty).
import { openApp, exec, sleep, quit } from './_ui.mjs';
import { nativeCopy } from './_clip.mjs';

const APP = process.env.E2E_APP, DECK = process.env.E2E_DECK;
const fail = (m) => { console.error('PASTE_WHILE_EDITING_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, DECK); if (!sid) fail('launch');
let ready = false;
for (let i = 0; i < 25 && !ready; i++) { await sleep(800); ready = await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'); }
if (!ready) fail('deck never opened');

const st = (js) => exec(sid, `const s = window.__eigendeck.store.getState(); ${js}`);
const state = () => st(`return { n: s.presentation.slides.length, cur: s.currentSlideIndex,
  t0: (s.presentation.slides.flatMap((x) => x.elements).find((e) => e.id === 't0') || {}).html || '' };`);
const editingT0 = () => exec(sid, `const a = document.activeElement;
  return !!(a && a.closest && a.closest('[contenteditable="true"]') && a.closest('[data-element-id="t0"]'));`);
const caret = () => exec(sid, `const a = document.activeElement, sel = getSelection(); if (!sel.rangeCount) return -1;
  const r = document.createRange(); r.selectNodeContents(a); r.setEnd(sel.anchorNode, sel.anchorOffset); return r.toString().length;`);
const cmdZ = (onActive) => exec(sid, `(${onActive ? 'document.activeElement' : 'document.body'}).dispatchEvent(new KeyboardEvent('keydown',
  { key: 'z', code: 'KeyZ', metaKey: true, ctrlKey: true, bubbles: true, cancelable: true })); return 1;`);
async function until(what, test, tries = 30) {
  for (let i = 0; i < tries; i++) { const v = await test(); if (v) return v; await sleep(200); }
  fail(what);
}

// Copy slide 1 (a slide copy), then go back to slide 0.
await st(`s.selectSlide(1); s.selectObject({ type: 'slide' }); return 1;`);
await sleep(300);
const env = await nativeCopy(exec, sid).catch((e) => fail(String(e)));
if (env.kind !== 'slides') fail(`expected a slide copy, got ${env.kind}`);
await st(`s.selectSlide(0); s.selectObject({ type: 'element', id: 't0' }); return 1;`);
await sleep(400);
const before = await state();

// Edit t0: type at the end, then move the caret back two characters.
await exec(sid, `const host = document.querySelector('[data-element-id="t0"]');
  for (const c of [host.querySelector('div div'), host.querySelector('div'), host]) if (c) c.dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }));
  return 1;`);
await until('could not enter text editing', editingT0);
await sleep(300);
await exec(sid, `document.execCommand('insertText', false, 'TYPED'); getSelection().modify('move', 'backward', 'character'); getSelection().modify('move', 'backward', 'character'); return 1;`);
const caretAt = await caret();
await sleep(300); // past the undo debounce

// Paste: the event also carries the copy's plain text, as a real paste would.
await exec(sid, `const dt = new DataTransfer(); dt.setData('text/plain', 'SHOULD-NOT-APPEAR');
  document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return 1;`);
const pasted = await until('the slide was not pasted', async () => { const s = await state(); return s.n === before.n + 1 ? s : null; });
if (pasted.cur !== 1) fail(`the editor should move to the pasted slide (index 1), is on ${pasted.cur}`);
if (!pasted.t0.includes('TYPED')) fail('the typing was not committed before the paste');
if (pasted.t0.includes('SHOULD-NOT-APPEAR')) fail('the copy was also pasted into the text box (CP-37)');
console.log('  ✓ a slide pasted while editing goes in as the next slide, typing committed');

// Cmd+Z: the slide goes, and we are back in t0, editing, caret in place.
await sleep(300);
await cmdZ(false);
const undone = await until('Cmd+Z did not remove the pasted slide', async () => { const s = await state(); return s.n === before.n ? s : null; });
if (undone.cur !== 0) fail(`undo should return to slide 0, is on ${undone.cur}`);
if (!undone.t0.includes('TYPED')) fail('the first undo also took back the typing');
for (let i = 0; i < 30 && !(await editingT0()); i++) await sleep(200);
if (!(await editingT0())) fail('undo did not return to editing the text box: ' + JSON.stringify(await exec(sid, `const s = window.__eigendeck.store.getState(); const a = document.activeElement;
  const host = document.querySelector('[data-element-id="t0"]');
  return { sel: s.selectedObject, cur: s.currentSlideIndex, active: a && (a.tagName + '.' + a.className), host: !!host, ce: host && !!host.querySelector('[contenteditable="true"]') };`)));
const caretBack = await caret();
if (caretBack !== caretAt) fail(`the caret should be back at ${caretAt}, is at ${caretBack}`);
console.log('  ✓ Cmd+Z removes the slide and returns to the text box, caret in place');

// A second Cmd+Z, typed in the text box, takes back the typing.
await cmdZ(true);
await until('the second Cmd+Z did not take back the typing', async () => !(await state()).t0.includes('TYPED'));
if ((await state()).t0 !== before.t0) fail('the second undo did not restore the text exactly');
console.log('  ✓ a second Cmd+Z takes back the typing');

await quit(sid);
console.log('PASTE_WHILE_EDITING_PASS');
process.exit(0);
