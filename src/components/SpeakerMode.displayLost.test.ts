import { describe, it, expect } from 'vitest';
import { displayWasLost } from './SpeakerMode';

describe('projector unplugged mid-talk (#36, MW-46)', () => {
  it('counts the display as lost only when a talk that had two screens drops to one', () => {
    expect(displayWasLost(2, 1)).toBe(true);
    expect(displayWasLost(3, 1)).toBe(true);
    expect(displayWasLost(2, 2)).toBe(false);
    expect(displayWasLost(3, 2)).toBe(false);
  });

  it('never fires for a one-screen talk (screen share)', () => {
    expect(displayWasLost(1, 1)).toBe(false);
    expect(displayWasLost(0, 0)).toBe(false);
  });
});
