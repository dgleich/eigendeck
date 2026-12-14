import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { usePresentationStore } from './presentation';

// A deck window created for one file has nothing else to show. When that file
// fails to open (missing, corrupt, from a newer Eigendeck), the window closes
// after the error instead of lingering as an empty Welcome window (#36). The
// main window stays, since it is the Welcome window when nothing else is open.
const win = vi.hoisted(() => ({ label: 'deck-x1', close: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({ getCurrentWebviewWindow: () => win }));

import { openLaunchFile } from './fileOps';

describe('openLaunchFile', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    usePresentationStore.setState({ projectPath: null, isDirty: false });
  });

  const failToOpen = () => vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === 'path_exists') return true as never;
    if (cmd === 'open_deck') return { action: 'here', label: win.label } as never;
    throw new Error(`${cmd} failed`);
  });

  it('closes a deck window whose file could not be opened', async () => {
    win.label = 'deck-x1';
    failToOpen();
    await openLaunchFile({ path: '/d/broken.eigendeck', fresh: false });
    expect(win.close).toHaveBeenCalledTimes(1);
  });

  it('keeps the main window, which then shows Welcome', async () => {
    win.label = 'main';
    failToOpen();
    await openLaunchFile({ path: '/d/broken.eigendeck', fresh: false });
    expect(win.close).not.toHaveBeenCalled();
  });

  it('keeps a deck window whose deck opened', async () => {
    win.label = 'deck-x1';
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === 'path_exists') return true as never;
      if (cmd === 'open_deck') {
        usePresentationStore.setState({ projectPath: '/d/good' });
        return { action: 'focused', label: 'deck-x2' } as never;
      }
      return undefined as never;
    });
    await openLaunchFile({ path: '/d/good.eigendeck', fresh: false });
    expect(win.close).not.toHaveBeenCalled();
  });
});
