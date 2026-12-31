// Smoke: two decks open in their own windows, both listed, and a menu item reaches
// the deck in front only.
export const name = 'smoke: two decks, menu goes to the front deck';
export const platforms = ['linux', 'macos'];
export const decks = { a: { json: 'e2e/fixtures/image-link-deck.json' }, b: { json: 'e2e/fixtures/caret-paste-deck.json' } };
export const launch = 'a';

export async function run(ctx) {
  await ctx.eval('main', `await window.__eigendeck.openRecent(${JSON.stringify(ctx.decks.b)}); return true;`);
  const wins = await ctx.until(async () => { const w = await ctx.call('windows'); return w.length === 2 && w.every((x) => x.deckPath) ? w : null; }, 'deck B did not open in a second window');
  const b = wins.find((w) => w.deckPath.endsWith('b.eigendeck'));
  ctx.expect(b && b.label !== 'main', `B should be in its own window: ${JSON.stringify(wins)}`);
  const count = (label) => ctx.eval(label, 'return window.__eigendeck.store.getState().presentation.slides.length;');
  const a0 = await count('main'), b0 = await count(b.label);
  await ctx.call('focus', { label: b.label });
  await ctx.call('menu', { id: 'slide-new' });
  await ctx.until(async () => (await count(b.label)) === b0 + 1, 'New Slide did not reach the deck in front');
  ctx.expect((await count('main')) === a0, 'New Slide also changed the deck behind');
}
