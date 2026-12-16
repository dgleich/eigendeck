// Text element HTML for the clipboard: the styled HTML other apps get when a text
// element is copied (deck font, size and colour, math rendered inline), with
// Eigendeck's markers. Copy and paste themselves live in clipCopy.ts (#217).

import type { TextElement, Slide, PresentationConfig } from '../types/presentation';
import { TEXT_PRESET_STYLES, effectiveFontSize, resolveColor } from '../types/presentation';
import { resolveTheme, themeColorForPreset } from './themes';
import { fontForPreset, fontFamilyForPreset } from './fonts';
import { renderMathInHtmlSync, containsMath } from './mathjaxRenderer';
import { elementMathHtml, mathSourcePlain } from './mathSource.mjs';

function plainTextFromHtml(html: string): string {
  return html
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<\/(p|div|li|h[1-6])>/gi, '\n')
    .replace(/<[^>]+>/g, '')
    .replace(/&nbsp;/g, ' ').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>')
    .replace(/[ \t]+/g, ' ').replace(/\n{3,}/g, '\n\n').trim();
}

/** The visible (foreign-app-facing) styled HTML + plain text for a copied text
 *  element. Returns the RAW styled markup — the caller wraps it with the marker
 *  + private JSON flavor via encodeClipHtml (clipboardModel). */
export function textElementClipboardHtml(
  el: TextElement, slide: Slide, config: PresentationConfig, theme: string,
): { styledHtml: string; plain: string } {
  const preset = TEXT_PRESET_STYLES[el.preset];
  const pkg = fontForPreset(el.preset, slide, config);
  const fontFamily = el.fontFamily || fontFamilyForPreset(pkg, el.preset);
  const fontSize = effectiveFontSize(el, config);
  const clipTheme = resolveTheme(theme, slide.theme);
  const color = resolveColor(el.color, clipTheme, themeColorForPreset(clipTheme, el.preset));
  // The "Typeset math" setting and the \$ escape (#208), as in the editor.
  const source = elementMathHtml(el, config);
  const rendered = containsMath(source)
    ? (renderMathInHtmlSync(source, pkg.id, config.mathPreamble) ?? source)
    : source;
  const styled =
    `<div style="font-family:${fontFamily};font-size:${fontSize}px;font-weight:${preset.fontWeight};` +
    `font-style:${preset.fontStyle};color:${color};line-height:1.3;">${rendered}</div>`;
  return { styledHtml: styled, plain: plainTextFromHtml(mathSourcePlain(el.html)) };
}

/** Is there a FRESH internal asset clip right now? (staleness-checked in Rust).
 *  The image-paste handler uses this to defer to the internal-clip paste. */
