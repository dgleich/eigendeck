import { describe, it, expect, beforeEach, vi } from 'vitest';
import { open, save, message } from '@tauri-apps/plugin-dialog';
import { invoke } from '@tauri-apps/api/core';
import { openProject, saveProject, createProject, openRecentProject, getRecentProjects } from './fileOps';
import { closeSqliteProject, setSqliteDbPath, usePresentationStore } from './presentation';
import { createDefaultPresentation } from '../types/presentation';
import type { Slide } from '../types/presentation';

const mockOpen = vi.mocked(open);
const mockSave = vi.mocked(save);

describe('file operations (SQLite only)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    usePresentationStore.setState({
      presentation: createDefaultPresentation(),
      currentSlideIndex: 0,
      isPresenting: false,
      isDirty: false,
      projectPath: null,
      selectedObject: { type: 'slide' },
      showProperties: true, // #145: inspector defaults on (persisted pref, default true)
    });
  });

  describe('openProject', () => {
    it('does nothing if dialog is cancelled', async () => {
      mockOpen.mockResolvedValue(null);
      await openProject();
      // No invoke calls should happen
    });

    it('shows .eigendeck filter in dialog', async () => {
      mockOpen.mockResolvedValue(null);
      await openProject();
      expect(mockOpen).toHaveBeenCalledWith(expect.objectContaining({
        filters: expect.arrayContaining([
          expect.objectContaining({ extensions: ['eigendeck'] }),
        ]),
      }));
    });
  });

  describe('createProject', () => {
    it('does nothing if save dialog is cancelled', async () => {
      mockSave.mockResolvedValue(null);
      await createProject();
    });

    it('defaults to .eigendeck extension', async () => {
      mockSave.mockResolvedValue(null);
      await createProject();
      expect(mockSave).toHaveBeenCalledWith(expect.objectContaining({
        defaultPath: 'Untitled.eigendeck',
      }));
    });
  });

  describe('createProject — which window the new deck opens in (#231)', () => {
    const calls = () => vi.mocked(invoke).mock.calls.map((c) => c[0] as string);
    beforeEach(() => {
      vi.mocked(invoke).mockImplementation(async (cmd: string) =>
        (cmd === 'open_deck' ? { action: 'new', label: 'deck-n1' } : undefined) as never);
    });

    it('from a window showing a deck, writes the file aside and opens it in a new window', async () => {
      usePresentationStore.setState({ projectPath: '/decks/talk', isDirty: false });
      mockSave.mockResolvedValue('/decks/fresh.eigendeck');
      await createProject();
      expect(calls()).toContain('db_create_deck_file');
      // This window's deck is never closed or replaced.
      expect(calls()).not.toContain('db_open_memory');
      expect(calls()).not.toContain('db_close');
      expect(vi.mocked(invoke)).toHaveBeenCalledWith('open_deck',
        { path: '/decks/fresh.eigendeck', canReplace: false, fresh: true });
      expect(usePresentationStore.getState().projectPath).toBe('/decks/talk');
    });

    it('from the Welcome window, builds the new deck in this window', async () => {
      usePresentationStore.setState({ projectPath: null });
      mockSave.mockResolvedValue('/decks/fresh.eigendeck');
      await createProject();
      expect(calls()).toContain('db_open_memory');
      expect(calls()).not.toContain('db_create_deck_file');
    });
  });

  describe('saveProject', () => {
    it('is a no-op with no project open (no untitled-first-save dialog) (#66)', async () => {
      mockSave.mockResolvedValue(null);
      usePresentationStore.setState({ projectPath: null });
      await saveProject();
      // Sessions are file-anchored from the start now; Save never prompts.
      expect(mockSave).not.toHaveBeenCalled();
    });
  });

  describe('saveProject — a write that fails (MW-49)', () => {
    it('keeps the deck dirty, does not checkpoint, and says so', async () => {
      usePresentationStore.setState({
        presentation: {
          ...createDefaultPresentation(),
          slides: [{ id: 's-full', notes: '', elements: [{
            id: 'e-full', type: 'image', assetId: 'a1',
            position: { x: 0, y: 0, width: 100, height: 100 },
          }] } as Slide],
        },
        projectPath: '/Volumes/full/deck',
      });
      setSqliteDbPath('/Volumes/full/deck.eigendeck');
      vi.mocked(invoke).mockImplementation(async (cmd: string) => {
        if (cmd === 'db_write_slide') throw new Error('database or disk is full');
        return undefined;
      });
      usePresentationStore.getState().updateElement('e-full', {
        position: { x: 10, y: 0, width: 100, height: 100 },
      });
      expect(usePresentationStore.getState().isDirty).toBe(true);

      await saveProject();

      expect(usePresentationStore.getState().isDirty).toBe(true);
      expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === 'db_checkpoint')).toBe(false);
      expect(vi.mocked(message)).toHaveBeenCalled();

      vi.mocked(invoke).mockImplementation(async () => undefined);
      await closeSqliteProject();
    });
  });

  describe('openRecentProject — missing file (#103)', () => {
    it('prunes the dead entry, shows an error, and does NOT blank the document', async () => {
      const DEAD = '/gone/deck.eigendeck';
      localStorage.setItem('eigendeck-recent-projects',
        JSON.stringify([{ path: DEAD, title: 'Gone', lastOpened: 'x' }]));
      const before = usePresentationStore.getState().presentation;
      // existsNative → invoke('path_exists'); the dead recent file doesn't exist.
      vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === 'path_exists' ? false : undefined));

      await openRecentProject(DEAD);

      expect(getRecentProjects().some((r) => r.path === DEAD)).toBe(false); // pruned
      expect(vi.mocked(message)).toHaveBeenCalled();                        // error surfaced
      expect(usePresentationStore.getState().presentation).toBe(before);    // doc untouched (not blanked)
    });
  });
});
