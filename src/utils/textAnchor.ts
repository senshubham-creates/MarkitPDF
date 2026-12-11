import { BoundingBox } from '../types/pdf';

/**
 * Highlights are anchored to a page's text layer by character offsets that
 * ignore whitespace. pdf.js splits text into many spans and drops or adds
 * spaces at line ends, so counting only non-whitespace characters gives
 * offsets that survive re-rendering, zoom changes and line wrapping.
 */

const WS = /\s/;

export function stripWhitespace(s: string): string {
  return s.replace(/\s+/g, '');
}

/** Position of one non-whitespace character: which text node, and where in it. */
export interface CharPosition {
  node: number;
  offset: number;
}

export interface CharIndex {
  stripped: string;
  positions: CharPosition[];
}

/** Indexes every non-whitespace character across the given text node contents. */
export function buildCharIndex(nodeTexts: string[]): CharIndex {
  let stripped = '';
  const positions: CharPosition[] = [];
  nodeTexts.forEach((text, node) => {
    for (let offset = 0; offset < text.length; offset++) {
      const ch = text[offset];
      if (!WS.test(ch)) {
        stripped += ch;
        positions.push({ node, offset });
      }
    }
  });
  return { stripped, positions };
}

/** Number of non-whitespace characters before `offset` in the given node. */
export function strippedOffsetAt(nodeTexts: string[], node: number, offset: number): number {
  let count = 0;
  for (let n = 0; n < node; n++) count += stripWhitespace(nodeTexts[n]).length;
  count += stripWhitespace(nodeTexts[node]?.slice(0, offset) ?? '').length;
  return count;
}

/**
 * Finds a highlight's text on the page. Uses the stored offset when it still
 * points at the same text, otherwise falls back to the first match.
 * Returns [start, end) in stripped coordinates, or null when not on the page.
 */
export function locateText(index: CharIndex, text: string, hintStart?: number): [number, number] | null {
  const needle = stripWhitespace(text);
  if (!needle) return null;
  if (hintStart !== undefined && hintStart >= 0 && index.stripped.startsWith(needle, hintStart)) {
    return [hintStart, hintStart + needle.length];
  }
  const found = index.stripped.indexOf(needle);
  return found === -1 ? null : [found, found + needle.length];
}

interface RectLike {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Converts client rects to percentages of the page box, merging the many
 * per-span rects of one line into a single rect.
 */
export function rectsToPagePercent(rects: RectLike[], page: RectLike): BoundingBox[] {
  const usable = rects
    .filter(r => r.width > 0.5 && r.height > 0.5)
    .map(r => ({ left: r.left, top: r.top, right: r.left + r.width, bottom: r.top + r.height }))
    .sort((a, b) => a.top - b.top || a.left - b.left);

  const lines: typeof usable = [];
  for (const r of usable) {
    const line = lines.find(l => {
      const overlap = Math.min(l.bottom, r.bottom) - Math.max(l.top, r.top);
      const h = Math.min(l.bottom - l.top, r.bottom - r.top);
      // Same line, and close enough horizontally (so two columns stay apart).
      return overlap > 0.5 * h && r.left - l.right < 2 * h && l.left - r.right < 2 * h;
    });
    if (line) {
      line.left = Math.min(line.left, r.left);
      line.right = Math.max(line.right, r.right);
      line.top = Math.min(line.top, r.top);
      line.bottom = Math.max(line.bottom, r.bottom);
    } else {
      lines.push({ ...r });
    }
  }

  return lines.map(l => ({
    x: ((l.left - page.left) / page.width) * 100,
    y: ((l.top - page.top) / page.height) * 100,
    width: ((l.right - l.left) / page.width) * 100,
    height: ((l.bottom - l.top) / page.height) * 100,
  }));
}

/** True when a point (in page percent) falls inside any of the rects. */
export function hitTest(rects: BoundingBox[], x: number, y: number): boolean {
  return rects.some(r => x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height);
}
