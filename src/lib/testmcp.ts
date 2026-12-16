// The frontend half of the debug-only test MCP server (src-tauri/src/testmcp.rs,
// #217). Its `eval` tool asks this window to run a snippet, the way WebDriver's
// execute does, for reading state and driving input in tests. Installed only in
// dev and seam builds (see the seam block in App.tsx); never in a release build.
import { listenHere } from './windowLabels';

/** Run `js` as the body of an async function; the result must be JSON-able. */
export async function runEvalSnippet(js: string): Promise<{ ok: boolean; value: unknown }> {
  try {
    const AsyncFunction = Object.getPrototypeOf(async () => {}).constructor as new (body: string) => () => Promise<unknown>;
    const value = await new AsyncFunction(js)();
    return { ok: true, value: value === undefined ? null : JSON.parse(JSON.stringify(value)) };
  } catch (e) {
    return { ok: false, value: String(e instanceof Error ? e.message : e) };
  }
}

export function installTestMcp(): void {
  void listenHere<{ id: number; js: string }>('testmcp:eval', async (event) => {
    const { ok, value } = await runEvalSnippet(event.payload.js);
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('testmcp_reply', { id: event.payload.id, ok, value }).catch(() => {});
  });
}
