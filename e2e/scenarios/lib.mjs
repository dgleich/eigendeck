// A small MCP client for the debug-only test server (src-tauri/src/testmcp.rs).
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export class McpClient {
  constructor(port, token) { this.url = `http://127.0.0.1:${port}/mcp`; this.token = token; this.id = 0; }

  async rpc(method, params) {
    const r = await fetch(this.url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${this.token}` },
      body: JSON.stringify({ jsonrpc: '2.0', id: ++this.id, method, params }),
    });
    if (r.status !== 200) throw new Error(`${method}: HTTP ${r.status}`);
    const body = await r.json();
    if (body.error) throw new Error(`${method}: ${body.error.message}`);
    return body.result;
  }

  /** Call a tool; returns its parsed JSON result, or throws with the tool's error. */
  async call(name, args = {}) {
    const res = await this.rpc('tools/call', { name, arguments: args });
    const text = res?.content?.[0]?.text ?? 'null';
    if (res?.isError) throw new Error(`${name}: ${text}`);
    return JSON.parse(text);
  }

  /** Wait until the app is up and its first deck window has opened a deck. */
  async waitReady(timeoutMs) {
    const end = Date.now() + timeoutMs;
    for (;;) {
      try {
        const wins = await this.call('windows');
        if (wins.length && wins.every((w) => w.deckPath)) {
          const ok = await this.call('eval', { label: wins[0].label, js: 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath);' });
          if (ok) return wins;
        }
      } catch { /* not up yet */ }
      if (Date.now() > end) throw new Error('the app never became ready (no MCP answer or no deck)');
      await sleep(500);
    }
  }
}
