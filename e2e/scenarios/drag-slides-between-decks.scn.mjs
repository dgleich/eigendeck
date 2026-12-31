// Dragging a slide from one deck window's slide list into another's (plan Task 4.2,
// src-tauri/src/slidedrag.rs). Drives deck A's real slide list with pointer events
// that leave the window and are released over deck B's slide list, at a screen
// point computed from B's real window position. A real mouse drag stays on the
// manual list.
export const name = 'drag: a slide into another deck window';
export const platforms = ['linux', 'macos'];
export const decks = { a: { json: 'e2e/fixtures/slide-drag-deck.json' }, b: { json: 'e2e/fixtures/caret-paste-deck.json' } };
export const launch = 'a';

export async function run(ctx) {
  await ctx.eval('main', `await window.__eigendeck.openRecent(${JSON.stringify(ctx.decks.b)}); return true;`);
  const wins = await ctx.until(async () => { const w = await ctx.call('windows'); return w.length === 2 && w.every((x) => x.deckPath) ? w : null; }, 'deck B did not open');
  const b = wins.find((w) => w.deckPath.endsWith('b.eigendeck')).label;
  await ctx.until(() => ctx.eval(b, 'return !!(window.__eigendeck && window.__eigendeck.store.getState().projectPath);'), 'deck B never loaded');
  await ctx.sleep(800);

  const slides = (label) => ctx.eval(label, `return window.__eigendeck.store.getState().presentation.slides.map((s) => ({ id: s.id,
    els: s.elements.map((e) => ({ id: e.id, type: e.type, assetId: e.assetId || null })) }));`);
  const assets = (label) => ctx.eval(label, 'return JSON.parse(await window.__TAURI_INTERNALS__.invoke("db_export_json_with_assets")).assets.map((a) => a.assetId);');

  // Put B beside A, clear of A's frame, as a user would to drag between them: A's
  // frame hides any window behind it from a drop.
  await ctx.eval(b, `const T = window.__TAURI_INTERNALS__, label = T.metadata.currentWindow.label;
    const s = await T.invoke('plugin:window|scale_factor', { label: 'main' });
    const p = await T.invoke('plugin:window|outer_position', { label: 'main' });
    const z = await T.invoke('plugin:window|outer_size', { label: 'main' });
    await T.invoke('plugin:window|set_position', { label, value: { Logical: { x: (p.x + z.width) / s + 20, y: p.y / s } } });
    return true;`);
  await ctx.sleep(500);

  // Where B's first thumbnail is on screen.
  const to = await ctx.eval(b, `const T = window.__TAURI_INTERNALS__, label = T.metadata.currentWindow.label;
    const s = await T.invoke('plugin:window|scale_factor', { label });
    const p = await T.invoke('plugin:window|inner_position', { label });
    const t = document.querySelector('.sidebar-slides .slide-thumbnail').getBoundingClientRect();
    return { x: p.x / s + t.left + t.width / 2, y: p.y / s + t.top + 10 };`);
  const b0 = await slides(b), bAssets0 = await assets(b), a0 = await slides('main');

  // In A: press the image slide's thumbnail, drag out of the window, hover, release.
  const pe = (type, target, extra) => `${target}.dispatchEvent(new PointerEvent('${type}', Object.assign({ bubbles: true, cancelable: true, pointerId: 1, button: 0, isPrimary: true }, ${JSON.stringify(extra)})));`;
  await ctx.eval('main', `const t = document.querySelectorAll('.sidebar-slides .slide-thumbnail')[0]; const r = t.getBoundingClientRect();
    window.__dragT = t;
    ${pe('pointerdown', 't', {})}
    window.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, pointerId: 1, clientX: r.left + 10, clientY: r.top + 40 }));
    return 1;`);
  await ctx.sleep(150);
  await ctx.eval('main', pe('pointermove', 'window.__dragT', { clientX: -40, clientY: 50, screenX: to.x, screenY: to.y }) + 'return 1;');
  await ctx.until(() => ctx.eval(b, 'return !!document.querySelector(".slide-thumbnail.drop-before");'), 'B did not show the drop point');
  await ctx.eval('main', pe('pointerup', 'window.__dragT', { clientX: -40, clientY: 50, screenX: to.x, screenY: to.y }) + 'return 1;');

  const b1 = await ctx.until(async () => { const s = await slides(b); return s.length === b0.length + 1 ? s : null; }, 'the slide did not land in B');
  const landed = b1[0];
  ctx.expect(landed.els[0]?.type === 'image', `the slide should land first in B: ${JSON.stringify(b1)}`);
  ctx.expect(landed.id !== a0[0].id && landed.els[0].id !== 'img0', 'the dropped slide shares ids with the source');
  const bAssets1 = await assets(b);
  ctx.expect(bAssets1.length === bAssets0.length + 1 && bAssets1.includes(landed.els[0].assetId), `B should store the image's asset: ${JSON.stringify(bAssets1)}`);
  ctx.expect((await slides('main')).length === a0.length, 'the source deck changed');
}
