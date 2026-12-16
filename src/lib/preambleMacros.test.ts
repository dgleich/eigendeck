// Task 3.5: offering the source deck's math macros on paste (#217).
import { describe, it, expect } from 'vitest';
import { parseMacros, macrosToAdd } from './preambleMacros';

describe('parseMacros', () => {
  it('reads newcommand, renewcommand, DeclareMathOperator and def, with arguments', () => {
    const m = parseMacros([
      '\\newcommand{\\R}{\\mathbb{R}}',
      '\\newcommand\\vx{\\mathbf{x}}',
      '\\newcommand{\\norm}[1]{\\left\\| #1 \\right\\|}',
      '\\newcommand{\\opt}[2][x]{#1^{*}_{#2}}',
      '\\renewcommand{\\vec}[1]{\\mathbf{#1}}',
      '\\DeclareMathOperator{\\tr}{tr}',
      '\\DeclareMathOperator*{\\argmin}{arg\\,min}',
      '\\def\\eps{\\varepsilon}',
      '\\def\\pair#1#2{(#1,#2)}',
      '% \\newcommand{\\commented}{no}',
    ].join('\n'));
    expect([...m.keys()]).toEqual(['R', 'vx', 'norm', 'opt', 'vec', 'tr', 'argmin', 'eps', 'pair']);
    expect(m.get('norm')).toBe('\\newcommand{\\norm}[1]{\\left\\| #1 \\right\\|}');
    expect(m.get('argmin')).toBe('\\DeclareMathOperator*{\\argmin}{arg\\,min}');
    expect(m.get('pair')).toBe('\\def\\pair#1#2{(#1,#2)}');
  });

  it('keeps nested braces in a body, and ignores a broken definition', () => {
    const m = parseMacros('\\newcommand{\\set}[1]{\\{\\, #1 \\,\\}}\n\\newcommand{\\broken}{\\frac{1}');
    expect(m.get('set')).toBe('\\newcommand{\\set}[1]{\\{\\, #1 \\,\\}}');
    expect(m.has('broken')).toBe(false);
  });
});

describe('macrosToAdd', () => {
  const source = '\\newcommand{\\R}{\\mathbb{R}}\n\\newcommand{\\Rn}{\\R^n}\n\\newcommand{\\unused}{u}\n\\newcommand{\\tr}{\\operatorname{trace}}';
  const text = (html: string) => ({ type: 'text', html });

  it('offers what the pasted math uses and the target lacks, with what those use, in source order', () => {
    const plan = macrosToAdd(source, '', { kind: 'elements', elements: [text('<p>$x \\in \\Rn$</p>')] });
    expect(plan.add).toEqual(['\\newcommand{\\R}{\\mathbb{R}}', '\\newcommand{\\Rn}{\\R^n}']);
    expect(plan.conflicts).toEqual([]);
  });

  it('skips what the target already defines the same way, and reports a different definition', () => {
    const target = '\\newcommand{\\R}{\\mathbb{R}}\n\\newcommand{\\tr}{\\mathrm{tr}}';
    const plan = macrosToAdd(source, target, { kind: 'slide', slide: { elements: [text('$\\R$ and $\\tr A$')] } });
    expect(plan.add).toEqual([]);
    expect(plan.conflicts).toEqual(['tr']);
  });

  it('does not match a longer name that starts with a macro name', () => {
    const plan = macrosToAdd(source, '', { kind: 'elements', elements: [text('$\\Real$ and $\\trace$')] });
    expect(plan.add).toEqual([]);
  });

  it('finds math in notes and nested element fields too', () => {
    const plan = macrosToAdd(source, '', { kind: 'slide', slide: { notes: 'say $\\R$', elements: [] } });
    expect(plan.add).toEqual(['\\newcommand{\\R}{\\mathbb{R}}']);
  });

  it('offers nothing without a source preamble', () => {
    expect(macrosToAdd(null, '', { kind: 'elements', elements: [text('$\\R$')] })).toEqual({ add: [], conflicts: [] });
  });
});
