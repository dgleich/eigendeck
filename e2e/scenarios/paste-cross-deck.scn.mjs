// Copy in one deck window, paste in another (plan Task 3.2, #217): the image's bytes
// come along and are stored once however often it is pasted; and when another app
// copies afterwards, a paste takes the other app's content, never the stale copy
// (Review Focus 1, CP-8).
export const name = 'paste: across decks, assets stored once, a later foreign copy wins';
export const platforms = ['linux', 'macos'];
export const decks = { a: { json: 'e2e/fixtures/image-link-deck.json' }, b: { json: 'e2e/fixtures/caret-paste-deck.json' } };
export const launch = 'a';

const b64 = (s) => Buffer.from(s).toString('base64');

export async function run(ctx) {
  await ctx.eval('main', `await window.__eigendeck.openRecent(${JSON.stringify(ctx.decks.b)}); return true;`);
  const wins = await ctx.until(async () => { const w = await ctx.call('windows'); return w.length === 2 && w.every((x) => x.deckPath) ? w : null; }, 'deck B did not open');
  const b = wins.find((w) => w.deckPath.endsWith('b.eigendeck')).label;
  await ctx.until(() => ctx.eval(b, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath);'), 'deck B never loaded');

  const els = (label) => ctx.eval(label, 'return window.__eigendeck.store.getState().presentation.slides[0].elements.map((e) => ({ id: e.id, type: e.type, assetId: e.assetId || null, html: e.html || "" }));');
  const assets = (label) => ctx.eval(label, 'return JSON.parse(await window.__TAURI_INTERNALS__.invoke("db_export_json_with_assets")).assets.map((a) => a.assetId);');
  const paste = (label) => ctx.eval(label, `document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true })); return 1;`);

  // Copy the image in A.
  await ctx.call('clipboard_write', { formats: { text: b64('before') } });
  await ctx.eval('main', `const s = window.__eigendeck.store.getState(); s.selectSlide(0); s.selectObject({ type: 'element', id: 'img0' }); return 1;`);
  await ctx.sleep(300);
  await ctx.eval('main', `document.body.dispatchEvent(new ClipboardEvent('copy', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true })); return 1;`);
  await ctx.until(() => ctx.call('clipboard_read', { format: 'envelope' }), 'the copy never reached the clipboard');

  // Paste it into B, twice.
  await ctx.call('focus', { label: b });
  const n0 = (await els(b)).length, a0 = (await assets(b)).length;
  await ctx.eval(b, `window.__eigendeck.store.getState().selectObject({ type: 'slide' }); return 1;`);
  await paste(b);
  const first = await ctx.until(async () => { const e = await els(b); return e.length === n0 + 1 ? e[e.length - 1] : null; }, 'the image did not paste into B');
  ctx.expect(first.type === 'image', `pasted a ${first.type}, not the image`);
  const a1 = await assets(b);
  ctx.expect(a1.length === a0 + 1 && a1.includes(first.assetId), `B should store the image's asset once: ${JSON.stringify(a1)}`);
  await ctx.sleep(300);
  await ctx.eval(b, `window.__eigendeck.store.getState().selectObject({ type: 'slide' }); return 1;`);
  await paste(b);
  await ctx.until(async () => (await els(b)).length === n0 + 2, 'the second paste did not land');
  ctx.expect((await assets(b)).length === a1.length, 'pasting the same image twice stored its asset twice');

  // Another app copies text: the next paste in B is that text, not the image.
  await ctx.call('clipboard_write', { formats: { text: b64('FOREIGN-TEXT') } });
  await ctx.sleep(300);
  await ctx.eval(b, `window.__eigendeck.store.getState().selectObject({ type: 'slide' });
    const dt = new DataTransfer(); dt.setData('text/plain', 'FOREIGN-TEXT');
    document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return 1;`);
  const after = await ctx.until(async () => { const e = await els(b); return e.length === n0 + 3 ? e : null; }, 'the foreign text did not paste');
  const last = after[after.length - 1];
  ctx.expect(last.type === 'text' && last.html.includes('FOREIGN-TEXT'), `a later foreign copy should win: ${JSON.stringify(last)}`);
}
