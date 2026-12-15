// The dialogs for files that cannot be opened, created, saved, exported or
// imported. David chose this wording in the 2026-12-14 review (E1 to E11); keep it
// as written. Following docs/USER-FACING-MESSAGES.md, each says what happened, why,
// and what to do. Where several causes reach one dialog, the raw error picks the
// text, and anything unforeseen ends with the system's own words.

export interface DialogText {
  title: string;
  body: string;
}

/** The file name without its folder, as the dialogs name it. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

/** The raw error as text, without a leading "Error: ". */
function details(err: unknown): string {
  const text = err instanceof Error ? err.message : String(err);
  return text.replace(/^Error:\s*/, '');
}

type Cause = 'not-a-deck' | 'newer' | 'other-copy' | 'other-window' | 'uncommon';

/** Which known cause a raw error from Rust or SQLite names. */
function causeOf(err: unknown): Cause {
  const text = details(err);
  if (/newer version of Eigendeck/i.test(text)) return 'newer';
  if (/another copy of Eigendeck/i.test(text)) return 'other-copy';
  if (/open in another window|is open in a window|already open in window/i.test(text)) return 'other-window';
  if (/not a database|malformed|file is encrypted/i.test(text)) return 'not-a-deck';
  return 'uncommon';
}

const q = (path: string) => `“${fileName(path)}”`;

/** E1. */
export function openFailed(path: string, err: unknown): DialogText {
  const title = 'Cannot open presentation';
  switch (causeOf(err)) {
    case 'not-a-deck':
      return { title, body: `${q(path)} can’t be opened because it does not seem to be an Eigendeck presentation. It may have been damaged.` };
    case 'newer':
      return { title, body: `${q(path)} was saved by a newer version of Eigendeck. Update Eigendeck to open it.` };
    case 'other-copy':
      return { title, body: `${q(path)} is open in another copy of Eigendeck. Close it there, then open it here.` };
    default:
      return { title, body: `${q(path)} can’t be opened and it's an uncommon reason. The system reported: ${details(err)}` };
  }
}

/** E2. */
export function recentMissing(path: string): DialogText {
  return {
    title: 'Old Presentation Not In the Same Place.',
    body: `${q(path)} can’t be opened because it was moved or deleted. It has been removed from Open Recent.`,
  };
}

/** E3. */
export function createFailed(path: string, err: unknown): DialogText {
  const title = 'Cannot create presentation';
  if (causeOf(err) === 'other-window') {
    return { title, body: `${q(path)} is open in another window, so it can’t be replaced. Choose another name, or close it there first.` };
  }
  return { title, body: `${q(path)} can’t be created and it's an uncommon reason. The system reported: ${details(err)}` };
}

/** E4. */
export function scratchFailed(err: unknown): DialogText {
  return {
    title: 'Cannot create presentation',
    body: `A new presentation can’t be created in Documents/Eigendeck. The folder may be missing, or you may not be able to write to it. The system reported: ${details(err)}`,
  };
}

/** E5. */
export function saveFailed(path: string): DialogText {
  return {
    title: 'Cannot save presentation',
    body: `Your latest changes can’t be written to ${q(path)}, so your presentation will stay open with them. The disk may be full or the file may be locked. Free some space and save again, or choose File > Save As to save a copy somewhere else.`,
  };
}

/** E6. */
export function saveAsFailed(path: string, err: unknown): DialogText {
  const title = 'Cannot save presentation';
  if (causeOf(err) === 'other-window') {
    return { title, body: `${q(path)} is open in another window, so it can’t be saved over. Choose another name, or close the other window first.` };
  }
  return { title, body: `${q(path)} can’t be saved and it's an uncommon reason. The system reported: ${details(err)}` };
}

/** E7. */
export function closeSaveFailed(path: string): DialogText {
  return {
    title: 'Cannot save presentation',
    body: `Your latest changes can’t be written to ${q(path)}, so your presentation will stay open and Eigendeck did not quit. The disk may be full, or the file may be locked or read only. Free some space and close it again, or choose File > Save As to save a copy somewhere else.`,
  };
}

/** E8. */
export function exportFailed(path: string, err: unknown): DialogText {
  return {
    title: 'Cannot export presentation',
    body: `${q(path)} can’t be exported as HTML and it's an uncommon reason. The system reported: ${details(err)}`,
  };
}

/** E9. */
export function importDamaged(path: string): DialogText {
  return {
    title: 'Cannot import presentation',
    body: `${q(path)} has an Eigendeck presentation inside it, but it does not seem to be readable. It may have been damaged.`,
  };
}

/** E10. */
export function importNoDeck(path: string): DialogText {
  return {
    title: 'Cannot import presentation',
    body: `${q(path)} does not seem to have been exported from Eigendeck, so there is no presentation in it to import. To put an HTML file on a slide, use Insert > HTML Element from File instead.`,
  };
}

/** E11. */
export function importFailed(path: string, err: unknown): DialogText {
  return {
    title: 'Cannot import presentation',
    body: `${q(path)} can’t be imported and it's an uncommon reason. The system reported: ${details(err)}`,
  };
}
