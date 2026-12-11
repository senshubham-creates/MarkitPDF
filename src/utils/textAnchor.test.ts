import test from 'node:test';
import assert from 'node:assert/strict';
import { buildCharIndex, locateText, rectsToPagePercent, strippedOffsetAt, hitTest } from './textAnchor';

// pdf.js text layers split lines into separate spans and may drop the space at line ends.
const nodes = ['In classical transformer implementations, compute scales', 'quadratically with sequence length.', ' The end.'];

test('indexes non-whitespace characters across text nodes', () => {
  const idx = buildCharIndex(['a b', 'c']);
  assert.equal(idx.stripped, 'abc');
  assert.deepEqual(idx.positions, [
    { node: 0, offset: 0 },
    { node: 0, offset: 2 },
    { node: 1, offset: 0 },
  ]);
});

test('finds text that wraps across spans regardless of whitespace', () => {
  const idx = buildCharIndex(nodes);
  const hit = locateText(idx, 'compute scales quadratically with');
  assert.ok(hit);
  const [start, end] = hit;
  assert.equal(idx.stripped.slice(start, end), 'computescalesquadraticallywith');
  assert.deepEqual(idx.positions[start], { node: 0, offset: nodes[0].indexOf('compute') });
  assert.deepEqual(idx.positions[end - 1], { node: 1, offset: nodes[1].indexOf('with') + 3 });
});

test('prefers the stored offset when it still matches, so repeated phrases stay put', () => {
  const idx = buildCharIndex(['the cat and the cat']);
  const second = idx.stripped.lastIndexOf('thecat');
  assert.deepEqual(locateText(idx, 'the cat', second), [second, second + 6]);
  // A stale offset falls back to the first match.
  assert.deepEqual(locateText(idx, 'the cat', 3), [0, 6]);
  assert.equal(locateText(idx, 'missing'), null);
});

test('computes stripped offsets from a DOM-style (node, offset) position', () => {
  assert.equal(strippedOffsetAt(nodes, 1, 0), 'Inclassicaltransformerimplementations,computescales'.length);
  assert.equal(strippedOffsetAt(['a b c'], 0, 4), 2);
});

test('merges per-span rects on one line and converts to page percent', () => {
  const page = { left: 100, top: 50, width: 400, height: 800 };
  const rects = rectsToPagePercent(
    [
      { left: 120, top: 90, width: 100, height: 12 },
      { left: 222, top: 91, width: 80, height: 12 },
      { left: 120, top: 110, width: 60, height: 12 },
      { left: 150, top: 200, width: 0, height: 12 }, // empty rects are dropped
    ],
    page
  );
  assert.equal(rects.length, 2);
  assert.equal(rects[0].x, 5);
  assert.equal(rects[0].y, 5);
  assert.equal(rects[0].width, 45.5);
  assert.ok(hitTest(rects, 10, 6));
  assert.ok(!hitTest(rects, 90, 90));
});

test('keeps two columns on the same line as separate rects', () => {
  const page = { left: 0, top: 0, width: 600, height: 800 };
  const rects = rectsToPagePercent(
    [
      { left: 50, top: 100, width: 200, height: 10 },
      { left: 350, top: 100, width: 200, height: 10 },
    ],
    page
  );
  assert.equal(rects.length, 2);
});
