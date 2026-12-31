// #236: changing the deck's math preamble (e.g. adding a pasted deck's macros)
// must re-render math in TextElementSvg, which draws the slide list thumbnails and
// present mode. The editor canvas already re-rendered; the thumbnails did not.
import { describe, it, expect, vi } from 'vitest';
import { render, waitFor } from '@testing-library/react';

vi.mock('../lib/mathjaxRenderer', () => ({
  containsMath: (html: string) => html.includes('$'),
  renderMathInHtmlSync: () => null,
  // The rendering depends on the preamble, as MathJax's does: show which one was used.
  renderMathInHtml: vi.fn(async (_html: string, _bundle: string, preamble?: string) =>
    `<span class="rendered">${preamble ? 'with:' + preamble : 'no preamble'}</span>`),
}));

import { TextElementSvg } from './TextElementSvg';
import { renderMathInHtml } from '../lib/mathjaxRenderer';
import { createDefaultPresentation } from '../types/presentation';
import type { TextElement, Slide, PresentationConfig } from '../types/presentation';

const element = {
  id: 't1', type: 'text', preset: 'body', html: '<div>$\\R^n$</div>',
  position: { x: 0, y: 0, width: 400, height: 100 },
} as TextElement;
const slide = { id: 's1', notes: '', elements: [element] } as Slide;
const base = createDefaultPresentation();
const config = (mathPreamble: string) => ({ ...base.config, mathPreamble }) as PresentationConfig;

describe('TextElementSvg and the math preamble (#236)', () => {
  it('re-renders its math when the preamble changes', async () => {
    const view = render(<TextElementSvg element={element} slide={slide} presentationTheme={base.theme} presentationConfig={config('')} />);
    await waitFor(() => expect(view.container.innerHTML).toContain('no preamble'));

    const defined = '\\newcommand{\\R}{\\mathbb{R}}';
    view.rerender(<TextElementSvg element={element} slide={slide} presentationTheme={base.theme} presentationConfig={config(defined)} />);
    await waitFor(() => expect(view.container.innerHTML).toContain('with:'));
    const calls = vi.mocked(renderMathInHtml).mock.calls;
    expect(calls[calls.length - 1][2]).toBe(defined);
  });
});
