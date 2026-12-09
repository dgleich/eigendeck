// #36 multiwindow, plan Task 4.2: each deck presents on its own, one talk at a time
// (MW-12 single screen, MW-44). A second deck asking to present is refused with a
// message; closing a presenting deck's window ends its talk and its presenter window.
import { openApp, exec, execA, sleep, handles, switchTo, quit } from './_ui.mjs';
import { dirname, join } from 'node:path';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck');
const fail = (m) => { console.error('MW_PRESENT_FAIL:', m); process.exit(1); };

const tauri = (sid, cmd, args = {}) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => done('ok'), (e) => done('ERR ' + e));`);
const presenting = (sid) => exec(sid, 'return window.__eigendeck.store.getState().isPresenting');
const setPresenting = (sid, on) => exec(sid, `window.__eigendeck.store.getState().setPresenting(${on}); return 1;`);
const f5 = (sid) => exec(sid, "document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'F5', bubbles: true })); return 1;");
const bodyText = (sid) => exec(sid, 'return document.body.textContent');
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

// A presents; B may not, by F5 or by any other route to present mode.
await switchTo(sid, hA);
await setPresenting(sid, true);
await waitFor(() => presenting(sid), 'A did not start presenting');
await switchTo(sid, hB);
await f5(sid);
await sleep(2000);
if (await presenting(sid)) fail('B started presenting while A was presenting (F5)');
if (!/presenting/i.test(await bodyText(sid))) fail('B was refused without a message');
await setPresenting(sid, true);
await waitFor(async () => !(await presenting(sid)), 'B entered present mode directly while A was presenting');
await switchTo(sid, hA);
if (!(await presenting(sid))) fail("B's attempt stopped A's talk");
console.log('  ✓ a second deck cannot present while another one does, and is told why');

// A stops; now B may present.
await setPresenting(sid, false);
await sleep(1000);
await switchTo(sid, hB);
await f5(sid);
await waitFor(() => presenting(sid), 'B could not present after A stopped');
await setPresenting(sid, false);
await sleep(1000);
console.log('  ✓ once a talk ends, another deck may present');

// A presents with its own presenter window; closing A's window ends that talk (MW-44).
await switchTo(sid, hA);
await exec(sid, "window.dispatchEvent(new CustomEvent('eigendeck:screen-share-present')); return 1;");
const hP = await waitFor(async () => (await handles(sid)).find((h) => h !== hA && h !== hB), 'A\'s presenter window did not open');
await tauri(sid, 'plugin:window|close', { label: 'main' });
await waitFor(async () => { const hs = await handles(sid); return !hs.includes(hA) && !hs.includes(hP); },
  'closing a presenting deck left its window or its presenter window open');
await switchTo(sid, hB);
await f5(sid);
await waitFor(() => presenting(sid), 'after the presenting deck closed, B still could not present');
await setPresenting(sid, false);
console.log('  ✓ closing a presenting deck ends its talk and closes its presenter window');

await quit(sid);
console.log('MW_PRESENT_PASS: one deck presents at a time');
process.exit(0);
