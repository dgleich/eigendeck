// A copy writes Eigendeck's private formats and public formats for other apps, in
// one write to the real clipboard (plan Task 3.1, #217). Checked on the platform's
// own clipboard: NSPasteboard on macOS, the GTK clipboard on Linux.
export const name = 'copy: private and public formats on the system clipboard';
export const platforms = ['linux', 'macos'];
export const decks = { a: { json: 'e2e/fixtures/slide-drag-deck.json' } };

const b64 = (s) => Buffer.from(s).toString('base64');
const unb64 = (s) => Buffer.from(s, 'base64');

async function copy(ctx, select) {
  await ctx.call('clipboard_write', { formats: { text: b64('before the copy') } });
  await ctx.eval('main', `const s = window.__eigendeck.store.getState(); ${select} return 1;`);
  await ctx.sleep(300);
  await ctx.eval('main', `document.body.dispatchEvent(new ClipboardEvent('copy', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true })); return 1;`);
  const env = await ctx.until(async () => { const e = await ctx.call('clipboard_read', { format: 'envelope' }); return e ? JSON.parse(unb64(e).toString()) : null; }, 'the copy never reached the clipboard');
  const read = async (format) => { const v = await ctx.call('clipboard_read', { format }); return v ? unb64(v) : null; };
  return { env, read };
}

export async function run(ctx) {
  // An image: the clip, the image's bytes, and a PNG for other apps.
  const img = await copy(ctx, `s.selectSlide(0); s.selectObject({ type: 'element', id: 'img0' });`);
  ctx.expect(img.env.kind === 'elements' && img.env.payload.elements[0].id === 'img0', `wrong clip: ${JSON.stringify(img.env).slice(0, 200)}`);
  ctx.expect(img.env.assets.length === 1 && img.env.assets[0].id === 'a1' && img.env.assets[0].hash, `the copy should list asset a1: ${JSON.stringify(img.env.assets)}`);
  ctx.expect((await img.read('assets'))?.subarray(0, 8).toString() === 'EDBLOB1\n', 'the asset blob is missing');
  const png = await img.read('png');
  ctx.expect(png && png[0] === 0x89 && png.subarray(1, 4).toString() === 'PNG', 'no PNG for other apps');
  ctx.expect(!(await img.read('text'))?.toString().includes('before the copy'), 'the earlier clipboard text survived the copy');

  // A text slide: the clip, plain text, and a picture.
  const slide = await copy(ctx, `s.selectSlide(1); s.selectObject({ type: 'slide' });`);
  ctx.expect(slide.env.kind === 'slides', `a slide copy should be kind slides, is ${slide.env.kind}`);
  ctx.expect((await slide.read('text'))?.toString().includes('SLIDE-B'), 'the slide copy has no plain text');
  const pic = await slide.read('png');
  ctx.expect(pic && pic[0] === 0x89, 'the slide copy has no picture');
}

