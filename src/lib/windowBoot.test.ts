import { describe, it, expect, vi, beforeEach } from 'vitest';
import { bootWindowOnce, resetWindowBootForTests } from './windowBoot';

// #232: React StrictMode runs the boot effect twice in development. The second
// run found no launch file (the first had taken it) and marked the launch check
// done at once, so a new deck window showed the Welcome screen until its deck
// loaded. Startup must run once, and every caller must wait for that one run.
describe('bootWindowOnce', () => {
  beforeEach(() => resetWindowBootForTests());

  it('runs startup once and makes a second caller wait for the same run', async () => {
    let finishOpen!: () => void;
    const opened = new Promise<void>((r) => { finishOpen = r; });
    const start = vi.fn(async () => { await opened; });

    let firstDone = false, secondDone = false;
    const first = bootWindowOnce(start).then(() => { firstDone = true; });
    const second = bootWindowOnce(start).then(() => { secondDone = true; });
    await Promise.resolve();
    expect(start).toHaveBeenCalledTimes(1);
    expect(secondDone).toBe(false); // must not report "checked" before the deck opens

    finishOpen();
    await Promise.all([first, second]);
    expect(firstDone && secondDone).toBe(true);
  });
});
