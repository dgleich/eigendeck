// The debug-only test MCP server (#217, plan Task 1.1) answers in the real app:
// the token is required, tools/list names the tools, `windows` lists the deck
// window, `eval` reads its state, `menu` runs a real menu item, and `deck_file`
// reads the saved deck. The manifest sets EIGENDECK_TEST_MCP=port:token, which
// run-probe.sh hands to the app.
import { openApp, exec, sleep, quit } from './_ui.mjs';
const APP = process.env.E2E_APP, DECK = process.env.E2E_DECK;
const [PORT, TOKEN] = (process.env.EIGENDECK_TEST_MCP || '').split(':');
const fail = (m) => { console.error('TESTMCP_FAIL:', m); process.exit(1); };
if (!PORT || !TOKEN) fail('EIGENDECK_TEST_MCP is not set for this probe');

let rpcId = 0;
async function rpc(method, params, token = TOKEN) {
  const r = await fetch(`http://127.0.0.1:${PORT}/mcp`, {
    method: 'POST', headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
    body: JSON.stringify({ jsonrpc: '2.0', id: ++rpcId, method, params }),
  });
  return { status: r.status, body: r.status === 200 ? await r.json() : null };
}
async function call(name, args = {}) {
  const { body } = await rpc('tools/call', { name, arguments: args });
  const item = body?.result?.content?.[0]?.text;
  if (body?.result?.isError) throw new Error(`${name}: ${item}`);
  return JSON.parse(item);
}

const sid = await openApp(APP, DECK); if (!sid) fail('launch');
let ready = false;
for (let i = 0; i < 25 && !ready; i++) { await sleep(800); ready = await exec(sid, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath)'); }
if (!ready) fail('deck never opened');

if ((await rpc('tools/list', {}, 'wrong-token-xyz')).status !== 403) fail('a request with the wrong token was not refused');
const tools = (await rpc('tools/list', {})).body?.result?.tools?.map((t) => t.name) || [];
for (const t of ['windows', 'open_deck', 'focus', 'menu', 'eval', 'deck_file']) if (!tools.includes(t)) fail(`tools/list lacks ${t}: ${tools}`);
console.log('  ✓ the server needs the token and lists its tools');

const wins = await call('windows');
if (wins.length !== 1 || wins[0].label !== 'main' || !String(wins[0].deckPath).endsWith('.eigendeck')) fail(`windows: ${JSON.stringify(wins)}`);
const n0 = await call('eval', { label: 'main', js: 'return window.__eigendeck.store.getState().presentation.slides.length;' });
await call('focus', { label: 'main' });
await call('menu', { id: 'slide-new' });
let n1 = n0;
for (let i = 0; i < 20 && n1 === n0; i++) { await sleep(250); n1 = await call('eval', { label: 'main', js: 'return window.__eigendeck.store.getState().presentation.slides.length;' }); }
if (n1 !== n0 + 1) fail(`menu slide-new through the server did not add a slide (${n0} -> ${n1})`);
console.log('  ✓ eval reads a window and menu runs a real menu item');

await call('eval', { label: 'main', js: 'await window.__eigendeck.save(); return true;' });
const file = await call('deck_file', { path: wins[0].deckPath });
if (file.slides.length !== n1) fail(`deck_file shows ${file.slides.length} slides, expected ${n1}`);
console.log('  ✓ deck_file reads the saved deck');

await quit(sid);
console.log('TESTMCP_PASS: the test MCP server drives the real app');
process.exit(0);
