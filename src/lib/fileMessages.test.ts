import { describe, it, expect } from 'vitest';
import * as m from './fileMessages';

// David's wording for the file dialogs (2026-12-14 review, E1 to E11). The raw
// error decides which text shows; anything unforeseen ends with the system's words.
const P = '/talks/2026/kdd.eigendeck';

describe('file dialog messages', () => {
  it('E1: a deck that cannot be opened, by cause', () => {
    expect(m.openFailed(P, 'file is not a database')).toEqual({
      title: 'Cannot open presentation',
      body: '“kdd.eigendeck” can’t be opened because it does not seem to be an Eigendeck presentation. It may have been damaged.',
    });
    expect(m.openFailed(P, 'this presentation was saved by a newer version of Eigendeck (file format 99; this version reads up to 7). Update Eigendeck to open it.').body)
      .toBe('“kdd.eigendeck” was saved by a newer version of Eigendeck. Update Eigendeck to open it.');
    expect(m.openFailed(P, 'open in another copy of Eigendeck').body)
      .toBe('“kdd.eigendeck” is open in another copy of Eigendeck. Close it there, then open it here.');
    expect(m.openFailed(P, new Error('disk I/O error')).body)
      .toBe('“kdd.eigendeck” can’t be opened and it\'s an uncommon reason. The system reported: disk I/O error');
  });

  it('E2: a recent deck that is gone', () => {
    expect(m.recentMissing(P)).toEqual({
      title: 'Old Presentation Not In the Same Place.',
      body: '“kdd.eigendeck” can’t be opened because it was moved or deleted. It has been removed from Open Recent.',
    });
  });

  it('E3 and E6: a target open in another window, from either Rust message', () => {
    expect(m.createFailed(P, 'That file is open in a window ("deck-1").')).toEqual({
      title: 'Cannot create presentation',
      body: '“kdd.eigendeck” is open in another window, so it can’t be replaced. Choose another name, or close it there first.',
    });
    expect(m.saveAsFailed(P, '"kdd.eigendeck" is open in another window. Close it there first, or save under another name.')).toEqual({
      title: 'Cannot save presentation',
      body: '“kdd.eigendeck” is open in another window, so it can’t be saved over. Choose another name, or close the other window first.',
    });
    expect(m.createFailed(P, 'permission denied').body)
      .toBe('“kdd.eigendeck” can’t be created and it\'s an uncommon reason. The system reported: permission denied');
    expect(m.saveAsFailed(P, 'Error: permission denied').body)
      .toBe('“kdd.eigendeck” can’t be saved and it\'s an uncommon reason. The system reported: permission denied');
  });

  it('E4, E5 and E7: scratch deck and unwritable changes', () => {
    expect(m.scratchFailed('No such file or directory').body)
      .toBe('A new presentation can’t be created in Documents/Eigendeck. The folder may be missing, or you may not be able to write to it. The system reported: No such file or directory');
    expect(m.saveFailed(P)).toEqual({
      title: 'Cannot save presentation',
      body: 'Your latest changes can’t be written to “kdd.eigendeck”, so your presentation will stay open with them. The disk may be full or the file may be locked. Free some space and save again, or choose File > Save As to save a copy somewhere else.',
    });
    expect(m.closeSaveFailed(P).body)
      .toBe('Your latest changes can’t be written to “kdd.eigendeck”, so your presentation will stay open and Eigendeck did not quit. The disk may be full, or the file may be locked or read only. Free some space and close it again, or choose File > Save As to save a copy somewhere else.');
  });

  it('E8 to E11: export and import', () => {
    expect(m.exportFailed(P, 'boom')).toEqual({
      title: 'Cannot export presentation',
      body: '“kdd.eigendeck” can’t be exported as HTML and it\'s an uncommon reason. The system reported: boom',
    });
    const H = '/Downloads/talk.html';
    expect(m.importDamaged(H).body).toBe('“talk.html” has an Eigendeck presentation inside it, but it does not seem to be readable. It may have been damaged.');
    expect(m.importNoDeck(H).body).toBe('“talk.html” does not seem to have been exported from Eigendeck, so there is no presentation in it to import. To put an HTML file on a slide, use Insert > HTML Element from File instead.');
    expect(m.importFailed(H, 'boom')).toEqual({
      title: 'Cannot import presentation',
      body: '“talk.html” can’t be imported and it\'s an uncommon reason. The system reported: boom',
    });
  });
});
