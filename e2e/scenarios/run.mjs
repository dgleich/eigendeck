// Scenario runner over the debug-only test MCP server (#217, plan Task 1.2).
// The same scenarios run on Linux (under xvfb) and macOS (a hosted CI runner or
// the Mac VM). For each scenario the runner builds its fixture decks with
// eigendeck-cli in a throwaway home folder, serves dist/ on :1420 (the debug
// build loads devUrl), launches the debug app with EIGENDECK_TEST_MCP set, waits
// for the server, runs the scenario, and stops the app.
//
// Usage: node e2e/scenarios/run.mjs [name-filter]
//   EIGENDECK_APP  the debug app binary   (default: src-tauri/target/debug/eigendeck)
//   EIGENDECK_CLI  eigendeck-cli          (default: next to the app)
// On Linux run it under xvfb: xvfb-run -a node e2e/scenarios/run.mjs
import { spawn, spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, readFileSync, readdirSync, rmSync, existsSync, copyFileSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname, extname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { randomBytes } from 'node:crypto';
import { McpClient, sleep } from './lib.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const PLATFORM = process.platform === 'darwin' ? 'macos' : process.platform === 'win32' ? 'windows' : 'linux';
const APP = process.env.EIGENDECK_APP || join(ROOT, 'src-tauri/target/debug/eigendeck');
const CLI = process.env.EIGENDECK_CLI || join(dirname(APP), 'eigendeck-cli');
const filter = process.argv[2] || '';

const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png',
  '.json': 'application/json', '.woff2': 'font/woff2', '.ttf': 'font/ttf', '.otf': 'font/otf', '.wasm': 'application/wasm' };
function serveDist() {
  const dist = join(ROOT, 'dist');
  if (!existsSync(join(dist, 'index.html'))) throw new Error('dist/ is missing: run VITE_EIGENDECK_SEAM=1 npm run build');
  const server = createServer((req, res) => {
    let p = decodeURIComponent((req.url || '/').split('?')[0]);
    if (p.endsWith('/')) p += 'index.html';
    const file = join(dist, p);
    if (!file.startsWith(dist) || !existsSync(file) || statSync(file).isDirectory()) { res.writeHead(404); res.end(); return; }
    res.writeHead(200, { 'Content-Type': MIME[extname(file)] || 'application/octet-stream' });
    res.end(readFileSync(file));
  });
  return new Promise((ok, bad) => server.once('error', bad).listen(1420, '127.0.0.1', () => ok(server)));
}

/** Build a fixture deck: { json: 'e2e/fixtures/x.json' } or { copy: 'examples/x.eigendeck' }. */
function buildDeck(spec, dest) {
  if (spec.copy) { copyFileSync(join(ROOT, spec.copy), dest); return; }
  const r = spawnSync(CLI, [dest, 'import', 'json', join(ROOT, spec.json)], { encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`could not build ${dest}: ${r.stderr || r.stdout}`);
}

async function runScenario(mod, file) {
  const home = mkdtempSync(join(tmpdir(), 'eigendeck-scn-'));
  const decks = {};
  for (const [name, spec] of Object.entries(mod.decks || {})) {
    decks[name] = join(home, `${name}.eigendeck`);
    buildDeck(spec, decks[name]);
  }
  const port = 47000 + Math.floor(Math.random() * 2000);
  const token = randomBytes(12).toString('hex');
  const env = { ...process.env, HOME: home, EIGENDECK_TEST_MCP: `${port}:${token}` };
  if (PLATFORM === 'linux') {
    env.XDG_CACHE_HOME = mkdtempSync(join(tmpdir(), 'eigendeck-xc-'));
    env.XDG_DATA_HOME = mkdtempSync(join(tmpdir(), 'eigendeck-xd-'));
    env.XDG_CONFIG_HOME = mkdtempSync(join(tmpdir(), 'eigendeck-xg-'));
    Object.assign(env, { WEBKIT_DISABLE_COMPOSITING_MODE: '1', WEBKIT_DISABLE_DMABUF_RENDERER: '1', LIBGL_ALWAYS_SOFTWARE: '1' });
  }
  const first = mod.launch ? decks[mod.launch] : Object.values(decks)[0];
  const log = [];
  const app = spawn(APP, first ? [first] : [], { env, stdio: ['ignore', 'pipe', 'pipe'] });
  app.stdout.on('data', (d) => log.push(String(d)));
  app.stderr.on('data', (d) => log.push(String(d)));
  const mcp = new McpClient(port, token);
  const started = Date.now();
  try {
    await mcp.waitReady(60000);
    const ctx = {
      mcp, decks, home, platform: PLATFORM, sleep,
      call: (tool, args) => mcp.call(tool, args),
      eval: (label, js) => mcp.call('eval', { label, js }),
      expect(cond, message) { if (!cond) throw new Error(message); },
      async until(fn, message, timeoutMs = 10000) {
        const end = Date.now() + timeoutMs;
        for (;;) { const v = await fn().catch(() => null); if (v) return v; if (Date.now() > end) throw new Error(message); await sleep(250); }
      },
    };
    await mod.run(ctx);
    return { ok: true, ms: Date.now() - started };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e), log: log.join('').slice(-4000) };
  } finally {
    app.kill('SIGTERM');
    await new Promise((r) => { const t = setTimeout(() => { app.kill('SIGKILL'); r(); }, 5000); app.once('exit', () => { clearTimeout(t); r(); }); });
    for (const d of [home, env.XDG_CACHE_HOME, env.XDG_DATA_HOME, env.XDG_CONFIG_HOME]) if (d) rmSync(d, { recursive: true, force: true });
  }
}

const dir = dirname(fileURLToPath(import.meta.url));
const files = readdirSync(dir).filter((f) => f.endsWith('.scn.mjs') && f.includes(filter)).sort();
if (!existsSync(APP)) { console.error(`no app at ${APP} (set EIGENDECK_APP)`); process.exit(2); }
const server = await serveDist();
let failed = 0, ran = 0;
for (const f of files) {
  const mod = await import(join(dir, f));
  const name = mod.name || f;
  if (mod.platforms && !mod.platforms.includes(PLATFORM)) { console.log(`- ${name} (not on ${PLATFORM})`); continue; }
  ran++;
  const r = await runScenario(mod, f);
  if (r.ok) console.log(`✓ ${name} (${(r.ms / 1000).toFixed(1)}s)`);
  else { failed++; console.log(`✗ ${name}: ${r.error}\n--- app log (tail) ---\n${r.log}\n---`); }
}
server.close();
console.log(`scenarios on ${PLATFORM}: ${ran - failed} passed, ${failed} failed (of ${ran})`);
process.exit(failed ? 1 : 0);
