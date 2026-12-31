import { describe, it, expect } from 'vitest';
import { runEvalSnippet } from './testmcp';

describe('runEvalSnippet (test MCP eval)', () => {
  it('runs an async body and returns its JSON result', async () => {
    expect(await runEvalSnippet('await null; return { a: 1, b: [2] };')).toEqual({ ok: true, value: { a: 1, b: [2] } });
  });
  it('reports a thrown error instead of throwing', async () => {
    expect(await runEvalSnippet('throw new Error("boom");')).toEqual({ ok: false, value: 'boom' });
  });
  it('returns null for no result', async () => {
    expect(await runEvalSnippet('const x = 1;')).toEqual({ ok: true, value: null });
  });
});
