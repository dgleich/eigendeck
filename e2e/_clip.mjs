// Native-clipboard helpers for probes (#217).
//
// A copy now goes through Rust to the real system clipboard (clipcmd.rs), so a
// probe can no longer read the copy out of the event's DataTransfer. These helpers
// fire the same DOM copy and paste events the Edit menu does, and read the real
// clipboard through the debug-only commands clip_debug_envelope and
// clip_debug_write_text. Each takes the probe's own exec(sid, script) function.

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const invoke = (cmd, args) => `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args || {})})`;

/** Put plain text on the native clipboard, as another app's copy would. */
export async function writeForeignText(exec, sid, text) {
  const r = await exec(sid, `return ${invoke('clip_debug_write_text', { text })}.then(() => 'ok', (e) => 'ERR:' + e);`);
  if (r !== 'ok') throw new Error(`clip_debug_write_text failed: ${r}`);
}

/** The Eigendeck copy on the clipboard (envelope JSON plus blobBytes), or null. */
export async function readEnvelope(exec, sid) {
  return exec(sid, `return ${invoke('clip_debug_envelope')}.catch((e) => ({ error: String(e) }));`);
}

/** Copy the current selection the way Edit > Copy does, and wait until Rust has
 *  written it. Returns the envelope. The clipboard is marked with foreign text
 *  first, so a leftover copy can't pass for this one. */
export async function nativeCopy(exec, sid, { timeoutMs = 10000 } = {}) {
  await writeForeignText(exec, sid, `e2e-before-copy-${Date.now()}`);
  await exec(sid, `document.body.dispatchEvent(new ClipboardEvent('copy', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true }));`);
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    const env = await readEnvelope(exec, sid);
    if (env && env.error) throw new Error(`clip_debug_envelope: ${env.error}`);
    if (env) return env;
    await sleep(200);
  }
  throw new Error('the copy never reached the native clipboard');
}

/** Paste the way Edit > Paste does. The event carries no data: Eigendeck reads
 *  its own copy from the native clipboard. Extra flavors (other apps' data)
 *  can be passed as { 'text/plain': '...' }. */
export async function nativePaste(exec, sid, flavors = {}) {
  await exec(sid, `
    const dt = new DataTransfer();
    for (const [k, v] of Object.entries(${JSON.stringify(flavors)})) dt.setData(k, v);
    document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
  `);
}
