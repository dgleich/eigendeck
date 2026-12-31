// Copy and paste behaviors that work today and must keep working through the
// native-clipboard rewrite (docs/copy-paste-regression-catalog.md). Behavior only:
// the probe never reads the clipboard format, so it stays valid when the clip
// moves to the native clipboard.
//   E2E_MODE=image (image-link deck): CP-19 pasting the same image twice into its
//     own deck stores no new asset; CP-41 Cmd+D on a multi-selection.
//   E2E_MODE=text (caret-paste deck): CP-36 paste at the caret inserts marked HTML
//     sanitized, with no canvas element; CP-40 Cmd+Shift+V does nothing.
import { openApp, exec, execA, sleep, quit } from './_ui.mjs';
import { nativeCopy } from './_clip.mjs';
const APP = process.env.E2E_APP, DECK = process.env.E2E_DECK, MODE = process.env.E2E_MODE || 'image';
const fail = (m) => { console.error('PASTE_REGRESSION_FAIL:', m); process.exit(1); };

const sid = await openApp(APP, DECK); if (!sid) fail('launch');
let ready = false;
for (let i = 0; i < 25 && !ready; i++) { await sleep(800); ready = await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'); }
if (!ready) fail('deck never opened');
const st = (js) => exec(sid, `const s = window.__eigendeck.store.getState(); ${js}`);
const elsOn = (i) => st(`return s.presentation.slides[${i}].elements.map((e) => ({ id: e.id, type: e.type, assetId: e.assetId || null, x: e.position.x, html: e.html || '' }));`);
const assetCount = async () => JSON.parse(await execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('db_export_json_with_assets').then((j) => done(JSON.stringify(JSON.parse(j).assets.length)), (e) => done('-1'));`));
const fire = (type, html) => exec(sid, `const dt = new DataTransfer(); ${html ? `dt.setData('text/html', ${JSON.stringify(html)});` : ''}
  document.body.dispatchEvent(new ClipboardEvent(${JSON.stringify(type)}, { clipboardData: dt, bubbles: true, cancelable: true })); return 1;`);
const key = (k, mods) => exec(sid, `document.body.dispatchEvent(new KeyboardEvent('keydown', Object.assign({ key: ${JSON.stringify(k)}, bubbles: true, cancelable: true }, ${JSON.stringify(mods)}))); return 1;`);

if (MODE === 'image') {
  // CP-19: copy the image, paste it twice onto slide 1.
  const assets0 = await assetCount();
  await st(`s.selectSlide(0); s.selectObject({ type: 'element', id: 'img0' }); return 1;`);
  await nativeCopy(exec, sid).catch((e) => fail(String(e)));
  await st(`s.selectSlide(1); s.selectObject({ type: 'slide' }); return 1;`);
  await fire('paste'); await sleep(1200);
  await st(`s.selectObject({ type: 'slide' }); return 1;`);
  await fire('paste');
  let els = [];
  for (let i = 0; i < 20; i++) { els = await elsOn(1); if (els.length >= 2) break; await sleep(300); }
  if (els.length !== 2 || els.some((e) => e.type !== 'image')) fail(`expected two pasted images, got ${JSON.stringify(els)}`);
  if (els.some((e) => e.assetId !== 'a1')) fail(`a same-deck image paste should reuse asset a1, got ${els.map((e) => e.assetId)}`);
  if ((await assetCount()) !== assets0) fail(`pasting into the same deck stored new assets (${assets0} -> ${await assetCount()})`);
  console.log('  ✓ CP-19: pasting the same image twice into its own deck stores no new asset');

  // CP-41: Cmd+D on a multi-selection duplicates both, offset, without new assets.
  await st(`s.selectObject({ type: 'multi', ids: s.presentation.slides[1].elements.map((e) => e.id) }); return 1;`);
  await key('d', { metaKey: true, ctrlKey: true });
  let after = [];
  for (let i = 0; i < 20; i++) { after = await elsOn(1); if (after.length >= 4) break; await sleep(250); }
  if (after.length !== 4) fail(`Cmd+D on two selected elements should add two, got ${after.length}`);
  const dups = after.slice(2);
  if (dups.some((d, i) => d.x !== els[i].x + 40)) fail(`duplicates should be offset by 40: ${JSON.stringify(after)}`);
  const sel = await st(`return s.selectedObject;`);
  if (sel?.type !== 'multi' || sel.ids.length !== 2 || !dups.every((d) => sel.ids.includes(d.id))) fail(`the duplicates should be selected, got ${JSON.stringify(sel)}`);
  if ((await assetCount()) !== assets0) fail('Cmd+D stored new assets');
  console.log('  ✓ CP-41: Cmd+D on a multi-selection duplicates both, offset and selected');
} else {
  // CP-40: Cmd+Shift+V is not bound: nothing is added and no dialog opens.
  const n0 = (await elsOn(0)).length;
  await st(`s.selectObject({ type: 'slide' }); return 1;`);
  await key('v', { metaKey: true, ctrlKey: true, shiftKey: true });
  await sleep(800);
  if ((await elsOn(0)).length !== n0) fail('Cmd+Shift+V added an element');
  if (await exec(sid, 'return !!document.querySelector(".paste-as-modal, [data-paste-as]")')) fail('Cmd+Shift+V opened a dialog');
  console.log('  ✓ CP-40: Cmd+Shift+V does nothing');

  // CP-36: paste at the caret inserts Eigendeck-marked HTML, sanitized, and adds no element.
  await exec(sid, `const host = document.querySelector('[data-element-id="t0"]');
    for (const c of [host.querySelector('div div'), host.querySelector('div'), host]) if (c) c.dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }));
    return 1;`);
  let editing = false;
  for (let i = 0; i < 20 && !editing; i++) { await sleep(250); editing = await exec(sid, 'const a = document.activeElement; return !!(a && a.closest && a.closest(\'[contenteditable="true"]\'));'); }
  if (!editing) fail('could not enter text editing');
  const marked = '<!--eigendeck-copy:v1--><div data-eigendeck-copy="v1"><b>BOLDPASTE</b><img src=x onerror="window.__PWNED=1"></div>';
  await exec(sid, `const a = document.activeElement; const dt = new DataTransfer(); dt.setData('text/html', ${JSON.stringify(marked)}); dt.setData('text/plain', 'BOLDPASTE');
    a.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return 1;`);
  await sleep(600);
  const dom = await exec(sid, 'return document.activeElement ? document.activeElement.innerHTML : ""');
  if (!/<b>BOLDPASTE<\/b>/.test(dom)) fail(`marked HTML was not inserted with its bold: ${dom.slice(0, 200)}`);
  if (/onerror|<img/i.test(dom) || (await exec(sid, 'return !!window.__PWNED'))) fail('pasted HTML was not sanitized');
  if ((await elsOn(0)).length !== n0) fail('pasting while editing also added a canvas element');
  console.log('  ✓ CP-36: paste at the caret inserts marked HTML, sanitized, with no new element');
}

await quit(sid);
console.log(`PASTE_REGRESSION_PASS (${MODE})`);
process.exit(0);
