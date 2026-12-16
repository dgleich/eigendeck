import { describe, it, expect, vi, beforeEach } from 'vitest';

// --- Mock external boundaries -------------------------------------------------
// Theme + font + mathjax boundaries: stub so textElementClipboardHtml's string
// building is deterministic and doesn't pull in real font/mathjax machinery.
vi.mock('./themes', () => ({
  resolveTheme: vi.fn(() => ({ background: '#fff', foreground: '#000' })),
  themeColorForPreset: vi.fn(() => '#123456'),
}));
vi.mock('./fonts', () => ({
  fontForPreset: vi.fn(() => ({ id: 'pt-sans' })),
  fontFamilyForPreset: vi.fn(() => 'PT Sans Fallback'),
}));
const renderMathInHtmlSync = vi.fn();
const containsMath = vi.fn();
vi.mock('./mathjaxRenderer', () => ({
  renderMathInHtmlSync: (...a: unknown[]) => renderMathInHtmlSync(...a),
  containsMath: (...a: unknown[]) => containsMath(...a),
}));

import { textElementClipboardHtml } from './elementClipboard';
import type { TextElement, Slide, PresentationConfig } from '../types/presentation';

beforeEach(() => {
  renderMathInHtmlSync.mockReset();
  containsMath.mockReset();
  containsMath.mockReturnValue(false);
});

// -----------------------------------------------------------------------------
describe('textElementClipboardHtml', () => {
  const slide = { theme: undefined } as unknown as Slide;
  const config = {} as unknown as PresentationConfig;
  function textEl(overrides: Partial<TextElement> = {}): TextElement {
    return {
      id: 'tx', type: 'text', preset: 'body', html: 'Hello',
      x: 0, y: 0, width: 5, height: 5,
      ...overrides,
    } as unknown as TextElement;
  }

  it('wraps non-math html in a styled div using the resolved font/size/color', () => {
    const { styledHtml } = textElementClipboardHtml(textEl({ html: '<b>Hi</b>' }), slide, config, 'light');
    expect(styledHtml).toContain('<b>Hi</b>');
    expect(styledHtml).toMatch(/^<div style="font-family:PT Sans Fallback;/);
    expect(styledHtml).toContain('font-weight:normal');
    expect(styledHtml).toContain('line-height:1.3;');
    // renderMathInHtmlSync must NOT run when there's no math.
    expect(renderMathInHtmlSync).not.toHaveBeenCalled();
  });

  it('prefers an explicit element.fontFamily over the preset fallback', () => {
    const { styledHtml } = textElementClipboardHtml(textEl({ fontFamily: 'Courier' }), slide, config, 'light');
    expect(styledHtml).toContain('font-family:Courier;');
  });

  it('renders math through mathjax when the html contains math', () => {
    containsMath.mockReturnValue(true);
    renderMathInHtmlSync.mockReturnValue('<svg>rendered</svg>');
    const { styledHtml } = textElementClipboardHtml(textEl({ html: '$x$' }), slide, config, 'light');
    expect(renderMathInHtmlSync).toHaveBeenCalled();
    expect(styledHtml).toContain('<svg>rendered</svg>');
  });

  it('falls back to the raw html when the math renderer returns null', () => {
    containsMath.mockReturnValue(true);
    renderMathInHtmlSync.mockReturnValue(null);
    const { styledHtml } = textElementClipboardHtml(textEl({ html: '$y$' }), slide, config, 'light');
    expect(styledHtml).toContain('$y$');
  });

  it('produces plain text: strips tags, decodes entities, converts breaks to newlines', () => {
    const { plain } = textElementClipboardHtml(
      textEl({ html: 'a<br>b<br/>c<p>d</p><div>e</div>' }), slide, config, 'light',
    );
    // Only CLOSING block tags become newlines; the opening <p> is just stripped,
    // so "c" and "d" merge into "cd".
    expect(plain).toBe('a\nb\ncd\ne');
  });

  it('decodes named entities and collapses whitespace in plain text', () => {
    const { plain } = textElementClipboardHtml(
      textEl({ html: 'x&nbsp;&amp;&lt;y&gt;   z' }), slide, config, 'light',
    );
    expect(plain).toBe('x &<y> z');
  });

  it('handles empty html without throwing', () => {
    const { styledHtml, plain } = textElementClipboardHtml(textEl({ html: '' }), slide, config, 'light');
    expect(plain).toBe('');
    expect(styledHtml).toContain('<div style=');
  });
});

// -----------------------------------------------------------------------------
