// The source deck's math macros, offered on paste (Task 3.5, #217).
//
// A copy carries its deck's math preamble. When pasted math uses macros that the
// source preamble defines and the target's does not, the paste offers to add those
// definitions (and any they use in turn). A macro the target defines differently
// keeps the target's definition; the caller tells the user.

const DEFINERS = /\\(newcommand|renewcommand|providecommand|DeclareMathOperator|def)(?![A-Za-z])/g;

/** Drop % comments (an escaped \% stays). */
function stripComments(tex: string): string {
  return tex.split('\n').map((line) => {
    for (let i = 0; i < line.length; i++) {
      if (line[i] === '\\') { i++; continue; }
      if (line[i] === '%') return line.slice(0, i);
    }
    return line;
  }).join('\n');
}

const skipSpace = (s: string, i: number) => { while (i < s.length && /\s/.test(s[i])) i++; return i; };

/** The index just past the group that opens at s[i] ('{' or '['), or -1. */
function groupEnd(s: string, i: number): number {
  const open = s[i], close = open === '{' ? '}' : open === '[' ? ']' : '';
  if (!close) return -1;
  let depth = 0;
  for (let j = i; j < s.length; j++) {
    const c = s[j];
    if (c === '\\') { j++; continue; }
    if (c === open) depth++;
    else if (c === close && --depth === 0) return j + 1;
  }
  return -1;
}

/** A macro name at s[i], bare (\name) or braced ({\name}). */
function readName(s: string, i: number): { name: string; end: number } | null {
  i = skipSpace(s, i);
  const braced = s[i] === '{';
  const m = /^\\([A-Za-z]+|.)/.exec(s.slice(braced ? skipSpace(s, i + 1) : i));
  if (!m) return null;
  if (!braced) return { name: m[1], end: i + m[0].length };
  const end = groupEnd(s, i);
  return end < 0 ? null : { name: m[1], end };
}

/** Macro name to its full definition text, in preamble order. */
export function parseMacros(preamble: string): Map<string, string> {
  const s = stripComments(preamble);
  const out = new Map<string, string>();
  DEFINERS.lastIndex = 0;
  for (let m = DEFINERS.exec(s); m; m = DEFINERS.exec(s)) {
    const start = m.index;
    let i = m.index + m[0].length;
    if (s[i] === '*') i++;
    const name = readName(s, i);
    if (!name) continue;
    i = name.end;
    if (m[1] === 'def') {
      while (i < s.length && s[i] !== '{' && /[#0-9\s]/.test(s[i])) i++; // #1#2 parameters
    } else if (m[1] !== 'DeclareMathOperator') {
      for (let k = 0; k < 2; k++) { // [arguments][default]
        const j = skipSpace(s, i);
        if (s[j] !== '[') break;
        const end = groupEnd(s, j);
        if (end < 0) break;
        i = end;
      }
    }
    i = skipSpace(s, i);
    const end = s[i] === '{' ? groupEnd(s, i) : -1;
    if (end < 0) continue;
    out.set(name.name, s.slice(start, end));
    DEFINERS.lastIndex = end;
  }
  return out;
}

/** Every macro name used in the strings of a pasted clip. */
function namesUsed(value: unknown, into = new Set<string>()): Set<string> {
  if (typeof value === 'string') {
    for (const m of value.matchAll(/\\([A-Za-z]+)/g)) into.add(m[1]);
  } else if (Array.isArray(value)) {
    for (const v of value) namesUsed(v, into);
  } else if (value && typeof value === 'object') {
    for (const v of Object.values(value)) namesUsed(v, into);
  }
  return into;
}

const sameDefinition = (a: string, b: string) => a.replace(/\s+/g, ' ').trim() === b.replace(/\s+/g, ' ').trim();

/** The source definitions to offer, and the names the target defines differently. */
export function macrosToAdd(
  sourcePreamble: string | null | undefined,
  targetPreamble: string | null | undefined,
  clip: unknown,
): { add: string[]; conflicts: string[] } {
  if (!sourcePreamble) return { add: [], conflicts: [] };
  const source = parseMacros(sourcePreamble);
  const target = parseMacros(targetPreamble || '');
  // The macros the clip uses, and the source macros those use in turn.
  const needed = new Set<string>();
  const queue = [...namesUsed(clip)].filter((n) => source.has(n));
  while (queue.length) {
    const n = queue.pop()!;
    if (needed.has(n)) continue;
    needed.add(n);
    for (const dep of namesUsed(source.get(n)!)) if (dep !== n && source.has(dep) && !needed.has(dep)) queue.push(dep);
  }
  const add: string[] = [], conflicts: string[] = [];
  for (const [name, def] of source) {
    if (!needed.has(name)) continue;
    const mine = target.get(name);
    if (mine === undefined) add.push(def);
    else if (!sameDefinition(mine, def)) conflicts.push(name);
  }
  return { add, conflicts };
}
