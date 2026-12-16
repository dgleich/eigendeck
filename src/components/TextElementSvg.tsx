/**
 * Display-only renderer for a TextElement: <svg><foreignObject> with the
 * element's HTML composed inside (math pre-rendered via the per-preset
 * iframe pool).
 *
 * Used by:
 *   - SlideElementRenderer's TextContent (display mode, when not editing)
 *   - SlideSidebar thumbnails
 *   - PresentMode and presenter (when wired up)
 *
 * The SVG approach is what makes per-preset math fonts coexist on the same
 * slide (each math expression is rendered with the bundle that matches its
 * surrounding text element's preset).
 */
import { useEffect, useState } from 'react';
import type { TextElement, Slide, PresentationConfig } from '../types/presentation';
import { TEXT_PRESET_STYLES, effectiveFontSize, textBackgroundResolved, textShadowCss, textBoxShadowCss, textPresetBoxCss, textPaddingCss, resolveColor } from '../types/presentation';
import { elementValign } from '../lib/textElementHtml.mjs';
import { resolveTheme, themeColorForPreset } from '../lib/themes';
import { applyCodeFont } from '../lib/textStyle.mjs';
import { fontForPreset, fontFamilyForPreset, resolveMonoFontPackage } from '../lib/fonts';
import {
  renderMathInHtml as renderMathInIframe,
  renderMathInHtmlSync,
  containsMath as containsMathExpr,
} from '../lib/mathjaxRenderer';
import { elementMathHtml, mathSourcePlain } from '../lib/mathSource.mjs';

function valignToCss(valign?: string): string {
  if (valign === 'middle') return 'display:flex;flex-direction:column;justify-content:center';
  if (valign === 'bottom') return 'display:flex;flex-direction:column;justify-content:flex-end';
  return '';
}

/**
 * Strip HTML tags but keep math source ($..$ / $$..$$) — produces readable
 * alt-text for accessibility. The result preserves "text $\\alpha + 1$ more"
 * as "text $\alpha + 1$ more" so screen readers can announce the equation
 * source intelligibly.
 */
function altTextFromHtml(html: string): string {
  if (!html) return '';
  // Replace block tags with newlines, then strip remaining tags. Decode
  // common entities. Collapse whitespace.
  return html
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<\/(p|div|li|h[1-6])>/gi, '\n')
    .replace(/<[^>]+>/g, '')
    .replace(/&nbsp;/g, ' ')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/[ \t]+/g, ' ')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

/** Escape XML special characters for use in an attribute value. */
function escAttr(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/**
 * Build the SVG/foreignObject markup string for a text element.
 * Pure function — no React, no DOM. The iframe pool must already have
 * pre-rendered math (passed in as `renderedHtml`).
 *
 * Used by:
 *   - TextElementSvg (React display component)
 *   - HTML export (fileOps.ts, via exportCore renderTextElement callback)
 *
 * The output is fully self-contained — math SVGs have inlined glyph paths
 * (fontCache:'none') so they can be moved across documents.
 *
 * Accessibility: the SVG carries role="img" + aria-label with the source
 * text (math marker syntax preserved), which screen readers read. There is
 * deliberately no inner <title> element: WebKit shows an SVG <title> as a
 * native hover tooltip, which covered the text under the presenter's cursor
 * (#203).
 */
// applyCodeFont (mono family for <code> runs) lives in lib/textStyle.mjs, shared
// with the HTML export; imported above.

export function buildTextElementSvgMarkup(
  element: TextElement,
  renderedHtml: string,
  ctx: { fontFamily: string; fontSize: number; fontWeight: string; fontStyle: string; color: string; valign?: string; mono?: string },
): string {
  const textShadow = textShadowCss(element, ctx.color);
  const box = textPresetBoxCss(element.preset);
  const w = element.position.width;
  const h = element.position.height;
  // Alt text comes from the SOURCE element.html (with $..$), not the
  // post-render html (which would have lost the math source to inline SVGs).
  const alt = altTextFromHtml(mathSourcePlain(element.html));
  // Clip the OUTER box to its bounds (overflow="hidden" attribute, not just CSS —
  // WebKit's UA stylesheet already forces overflow:hidden on <svg>/<foreignObject>,
  // and only the presentation attribute can change it). Content that overflows the
  // box is cut off, matching edit mode (SlideElementRenderer's edit wrapper) and
  // the editor — true WYSIWYG. This also kills the present-mode "pop" (#79): with
  // nothing overflowing, the opacity-fade's box-clipped compositor buffer has no
  // out-of-box ink to reveal late. Italic/integral GLYPH ink overhang is preserved
  // by the INNER MathJax <svg> keeping overflow:visible (see mathjaxRenderer.ts) —
  // that ink stays within the box, so this outer clip doesn't touch it.
  // Escape EVERY dynamic value spliced into an attribute or the style="" string:
  // neutralize " < > & — the characters that break out of the quoted attribute. A
  // crafted property (padding/fontFamily/color/geometry, or a size that came from an
  // unvalidated config.textSizes) can't then inject markup into this privileged
  // dangerouslySetInnerHTML output (audit C-2). escAttr leaves single-quotes alone, so
  // legit CSS (single-quoted font stacks, #hex, px numbers) is byte-identical — WYSIWYG
  // preserved. This is the sink defense that backs up the ingress normalizer and also
  // protects the headless export, which shares this builder.
  const e = (v: unknown): string => escAttr(String(v));
  const eW = e(w), eH = e(h);
  const outerStyle = `width:${eW}px;height:${eH}px;${e(valignToCss(ctx.valign))};overflow:hidden;box-sizing:border-box;`;
  const innerStyle =
    `width:100%;font-family:${e(ctx.fontFamily)};font-size:${e(ctx.fontSize)}px;` +
    `font-weight:${e(ctx.fontWeight)};font-style:${e(ctx.fontStyle)};color:${e(ctx.color)};` +
    `line-height:${e(box.lineHeight)};padding:${e(textPaddingCss(element, element.preset))};` +
    `${textShadow ? `text-shadow:${e(textShadow)};` : ''}`;
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${eW} ${eH}" preserveAspectRatio="none" width="${eW}" height="${eH}" overflow="hidden" role="img" aria-label="${escAttr(alt)}" style="display:block;overflow:hidden;">` +
      `<foreignObject x="0" y="0" width="${eW}" height="${eH}" overflow="hidden">` +
        `<div xmlns="http://www.w3.org/1999/xhtml" style="${outerStyle}">` +
          `<div style="${innerStyle}">` +
            applyCodeFont(renderedHtml || '', ctx.mono) +
          `</div>` +
        `</div>` +
      `</foreignObject>` +
    `</svg>`
  );
}

interface Props {
  element: TextElement;
  slide: Slide;
  presentationTheme: string;
  presentationConfig: PresentationConfig;
  /** Optional CSS class on the wrapper (for hover/preset selectors). */
  className?: string;
  /** Optional z-index on the wrapper (for layering in slide canvases). */
  zIndex?: number;
  /** Optional style override (e.g. interpolated transform from animations). */
  styleOverride?: React.CSSProperties;
}

export function TextElementSvg({
  element, slide, presentationTheme, presentationConfig,
  className, zIndex, styleOverride,
}: Props) {
  const presetStyle = TEXT_PRESET_STYLES[element.preset];
  const theme = resolveTheme(presentationTheme, slide.theme);
  const themeColor = themeColorForPreset(theme, element.preset);
  const presetFontPkg = fontForPreset(element.preset, slide, presentationConfig);
  const presetFontFamily = fontFamilyForPreset(presetFontPkg, element.preset);

  const fontFamily = element.fontFamily || presetFontFamily;
  const fontSize = effectiveFontSize(element, presentationConfig);
  const fontWeight = presetStyle.fontWeight;
  const fontStyle = presetStyle.fontStyle;
  const color = resolveColor(element.color, theme, themeColor);
  const mathBundleId = presetFontPkg.id;

  const valign = elementValign(element);

  // Pre-render math via per-preset iframe pool. The INITIAL value pulls any
  // already-cached SVGs synchronously (renderMathInHtmlSync) so warmed math
  // paints in the FIRST frame — no "slide appears, then math fades in" flash
  // (the projector warms its cache from SQLite, so this is a full hit there).
  // Uncached expressions stay raw and the async effect below fills them in.
  //
  // sourceHtml applies the "Typeset math" setting and the \$ escape (#208): literal
  // dollars arrive as &#36;, so the math finders below only see real delimiters.
  const sourceHtml = elementMathHtml(element, presentationConfig);
  const [renderedHtml, setRenderedHtml] = useState<string>(() => {
    if (!containsMathExpr(sourceHtml)) return sourceHtml;
    return renderMathInHtmlSync(sourceHtml, mathBundleId, presentationConfig.mathPreamble) ?? sourceHtml;
  });
  useEffect(() => {
    let cancelled = false;
    if (!containsMathExpr(sourceHtml)) {
      setRenderedHtml(sourceHtml);
      return () => { cancelled = true; };
    }
    renderMathInIframe(sourceHtml, mathBundleId, presentationConfig.mathPreamble).then((html) => {
      if (!cancelled) setRenderedHtml(html);
    }).catch(() => {
      if (!cancelled) setRenderedHtml(sourceHtml);
    });
    return () => { cancelled = true; };
    // The preamble too: adding macros (Settings, or a paste's offer) must re-render
    // the math here, which draws thumbnails and present mode (#236).
  }, [sourceHtml, mathBundleId, presentationConfig.mathPreamble]);

  const svgMarkup = buildTextElementSvgMarkup(element, renderedHtml, {
    fontFamily, fontSize, fontWeight, fontStyle, color, valign,
    mono: resolveMonoFontPackage(presentationConfig.defaultMonoFont).family,
  });

  return (
    <div
      className={className}
      style={{
        position: 'absolute', left: element.position.x, top: element.position.y,
        width: element.position.width, height: element.position.height,
        backgroundColor: textBackgroundResolved(element, theme),
        boxShadow: textBoxShadowCss(element),
        ...(element.borderRadius ? { borderRadius: element.borderRadius } : {}),
        ...(element.rotation ? { transform: `rotate(${element.rotation}deg)` } : {}),
        ...(zIndex !== undefined ? { zIndex } : {}),
        ...styleOverride,
      }}
      dangerouslySetInnerHTML={{ __html: svgMarkup }}
    />
  );
}
