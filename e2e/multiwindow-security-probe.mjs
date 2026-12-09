// #36 multiwindow, plan Task 4.3 (MW-15): each deck opens its own Security window,
// titled with that deck's title. Opening it again from the same deck raises the one it
// has instead of adding another, and closing a deck closes its Security window.
import { openApp, exec, execA, sleep, handles, switchTo, quit } from './_ui.mjs';
import { dirname, join } from 'node:path';
const APP = process.env.E2E_APP, A = process.env.E2E_DECK;
const B = join(dirname(A), 'b.eigendeck');
const fail = (m) => { console.error('MW_SECURITY_FAIL:', m); process.exit(1); };

const label = (sid) => exec(sid, 'return window.__TAURI_INTERNALS__.metadata.currentWebview.label');
const nativeTitle = (sid, l) => execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('plugin:window|title', { label: ${JSON.stringify(l)} }).then(done, (e) => done('ERR ' + e));`);
const deckTitle = (sid) => exec(sid, 'return window.__eigendeck.store.getState().presentation.title');
async function waitFor(fn, what, tries = 30) {
  for (let i = 0; i < tries; i++) { let v; try { v = await fn(); } catch { v = null; } if (v) return v; await sleep(500); }
  fail(what);
}
// Open the Security window through the real inspector button of the deck window `h`,
// and return the handle of the window that appears (or null when none does).
async function openSecurity(sid, h) {
  const before = await handles(sid);
  await switchTo(sid, h);
  await exec(sid, "const s=window.__eigendeck.store.getState();if(!s.showProperties)s.toggleProperties();s.setInspectorTab('presentation');return 1;");
  await sleep(1200);
  await exec(sid, "const b=[...document.querySelectorAll('button')].find(x=>(x.textContent||'').includes('Linked files'));if(b)b.click();return 1;");
  for (let i = 0; i < 12; i++) { await sleep(700); const n = (await handles(sid)).find((x) => !before.includes(x)); if (n) return n; }
  return null;
}

const sid = await openApp(APP, A); if (!sid) fail('launch');
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'A never opened');
const hA = (await handles(sid))[0];
const titleA = await deckTitle(sid);
await execA(sid, `const done = arguments[arguments.length - 1]; window.__eigendeck.openRecent(${JSON.stringify(B)}).then(() => done(1), () => done(0));`);
const hB = await waitFor(async () => (await handles(sid)).find((h) => h !== hA), 'B did not open in a second window');
await switchTo(sid, hB);
await waitFor(() => exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'), 'B never opened');
const titleB = await deckTitle(sid);
const lB = await label(sid);
if (!titleA || !titleB || titleA === titleB) fail(`the two fixture decks need different titles (${titleA}, ${titleB})`);

// Each deck opens its own Security window, titled with its deck.
const sA = await openSecurity(sid, hA); if (!sA) fail("A's Security window did not open");
const sB = await openSecurity(sid, hB); if (!sB) fail("B's Security window did not open (it reused A's?)");
await switchTo(sid, sA); const lsA = await label(sid);
await switchTo(sid, sB); const lsB = await label(sid);
if (lsA !== 'security-main' || lsB !== `security-${lB}`) fail(`Security window labels are ${lsA} and ${lsB}`);
const tA = await nativeTitle(sid, lsA), tB = await nativeTitle(sid, lsB);
if (!String(tA).includes(titleA)) fail(`A's Security window title "${tA}" does not name "${titleA}"`);
if (!String(tB).includes(titleB)) fail(`B's Security window title "${tB}" does not name "${titleB}"`);
await switchTo(sid, sA);
if (!(await exec(sid, 'return document.title')).includes(titleA)) fail("A's Security window document title does not name its deck");
console.log('  ✓ each deck opens its own Security window, titled with its deck');

// Opening it again from A raises A's window; no third one appears.
const again = await openSecurity(sid, hA);
if (again) fail('opening Security again from A added another window');
console.log('  ✓ opening it again from the same deck adds no window');

// Closing B closes B's Security window and leaves A's.
await switchTo(sid, hB);
await execA(sid, `const done = arguments[arguments.length - 1];
  window.__TAURI_INTERNALS__.invoke('plugin:window|close', { label: ${JSON.stringify(lB)} }).then(() => done(1), (e) => done('ERR ' + e));`);
await switchTo(sid, hA);
await waitFor(async () => { const hs = await handles(sid); return !hs.includes(hB) && !hs.includes(sB) && hs.includes(sA); },
  "closing B did not close B's Security window alone");
console.log("  ✓ closing a deck closes its Security window and leaves the other deck's");

await quit(sid);
console.log('MW_SECURITY_PASS: one Security window per deck');
process.exit(0);
