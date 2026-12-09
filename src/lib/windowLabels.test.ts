// #36: window labels in the frontend follow the same rules as src-tauri/src/decks.rs.
import { describe, it, expect } from 'vitest';
import { isDeckLabel, childLabelOf, ownerOf, keepsSavedBounds } from './windowLabels';

describe('window labels', () => {
  it('deck windows are main and deck-<id>', () => {
    expect(isDeckLabel('main')).toBe(true);
    expect(isDeckLabel('deck-a1')).toBe(true);
    for (const l of ['deck-', 'deckx', 'presenter-main', 'settings', 'security']) expect(isDeckLabel(l)).toBe(false);
  });

  it('a child window label carries its owner', () => {
    expect(childLabelOf('presenter', 'main')).toBe('presenter-main');
    expect(childLabelOf('security', 'deck-a1')).toBe('security-deck-a1');
  });

  it('the owner of a window is itself for a deck window and its owner for a child', () => {
    expect(ownerOf('main')).toBe('main');
    expect(ownerOf('deck-a1')).toBe('deck-a1');
    expect(ownerOf('presenter-main')).toBe('main');
    expect(ownerOf('security-deck-a1')).toBe('deck-a1');
  });

  it('windows without a deck have no owner', () => {
    for (const l of ['settings', 'presenter', 'security', 'presenter-settings', 'other']) expect(ownerOf(l)).toBeNull();
  });

  it('only main keeps the remembered window frame, so new deck windows stay offset', () => {
    expect(keepsSavedBounds('main')).toBe(true);
    for (const l of ['deck-a1', 'presenter-main', 'security-deck-a1', 'settings']) expect(keepsSavedBounds(l)).toBe(false);
  });
});
