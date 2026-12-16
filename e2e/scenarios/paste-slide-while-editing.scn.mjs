// A copied slide pasted while editing text goes in as the next slide; Cmd+Z takes
// it away and returns to the text box with the caret in place; a second Cmd+Z takes
// back the typing (plan Task 3.4, Review Focus 4). Run in each platform's WebKit.
export const name = 'paste: a slide pasted while editing text, and undo';
export const platforms = ['linux', 'macos'];
export const decks = { a: { json: 'e2e/fixtures/internal-paste-deck.json' } };

const b64 = (s) => Buffer.from(s).toString('base64');

export async function run(ctx) {
  const ev = (js) => ctx.eval('main', js);
  const state = () => ev(`const s = window.__eigendeck.store.getState();
    return { n: s.presentation.slides.length, cur: s.currentSlideIndex,
      t0: (s.presentation.slides.flatMap((x) => x.elements).find((e) => e.id === 't0') || {}).html || '' };`);
  const editingT0 = () => ev(`const a = document.activeElement;
    return !!(a && a.closest && a.closest('[contenteditable="true"]') && a.closest('[data-element-id="t0"]'));`);
  const caret = () => ev(`const a = document.activeElement, sel = getSelection(); if (!sel.rangeCount) return -1;
    const r = document.createRange(); r.selectNodeContents(a); r.setEnd(sel.anchorNode, sel.anchorOffset); return r.toString().length;`);
  const cmdZ = (onActive) => ev(`(${onActive ? 'document.activeElement' : 'document.body'}).dispatchEvent(new KeyboardEvent('keydown',
    { key: 'z', code: 'KeyZ', metaKey: true, ctrlKey: true, bubbles: true, cancelable: true })); return 1;`);

  // Copy slide 1.
  await ctx.call('clipboard_write', { formats: { text: b64('before') } });
  await ev(`const s = window.__eigendeck.store.getState(); s.selectSlide(1); s.selectObject({ type: 'slide' }); return 1;`);
  await ctx.sleep(300);
  await ev(`document.body.dispatchEvent(new ClipboardEvent('copy', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true })); return 1;`);
  await ctx.until(() => ctx.call('clipboard_read', { format: 'envelope' }), 'the slide copy never reached the clipboard');

  // Edit t0 on slide 0: type, move the caret back two characters.
  await ev(`const s = window.__eigendeck.store.getState(); s.selectSlide(0); s.selectObject({ type: 'element', id: 't0' }); return 1;`);
  await ctx.sleep(400);
  const before = await state();
  await ev(`const host = document.querySelector('[data-element-id="t0"]');
    for (const c of [host.querySelector('div div'), host.querySelector('div'), host]) if (c) c.dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }));
    return 1;`);
  await ctx.until(editingT0, 'could not start editing t0');
  await ctx.sleep(300);
  await ev(`document.execCommand('insertText', false, 'TYPED'); getSelection().modify('move', 'backward', 'character'); getSelection().modify('move', 'backward', 'character'); return 1;`);
  const caretAt = await caret();
  await ctx.sleep(300);

  // Paste in the text box.
  await ev(`const dt = new DataTransfer(); dt.setData('text/plain', 'SHOULD-NOT-APPEAR');
    document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return 1;`);
  const pasted = await ctx.until(async () => { const s = await state(); return s.n === before.n + 1 ? s : null; }, 'the slide was not pasted');
  ctx.expect(pasted.cur === 1, `the editor should move to the pasted slide, is on ${pasted.cur}`);
  ctx.expect(pasted.t0.includes('TYPED'), 'the typing was not committed first');
  ctx.expect(!pasted.t0.includes('SHOULD-NOT-APPEAR'), 'the copy was also pasted as text (CP-37)');

  // Cmd+Z: back in t0, editing, caret in place.
  await ctx.sleep(300);
  await cmdZ(false);
  const undone = await ctx.until(async () => { const s = await state(); return s.n === before.n ? s : null; }, 'Cmd+Z did not remove the slide');
  ctx.expect(undone.cur === 0 && undone.t0.includes('TYPED'), `the first undo should keep the typing on slide 0: ${JSON.stringify(undone)}`);
  await ctx.until(editingT0, 'undo did not return to editing t0');
  ctx.expect((await caret()) === caretAt, 'the caret did not come back where it was');

  // A second Cmd+Z in the text box takes back the typing.
  await cmdZ(true);
  await ctx.until(async () => !(await state()).t0.includes('TYPED'), 'the second Cmd+Z did not take back the typing');
  ctx.expect((await state()).t0 === before.t0, 'the text did not return exactly');
}
