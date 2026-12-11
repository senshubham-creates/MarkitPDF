import test from 'node:test';
import assert from 'node:assert/strict';
import {
  DocAnnotations,
  mergeAnnotations,
  loadLocalDoc,
  saveLocalDoc,
  migrateLegacySave,
  annotationIds,
} from './docState';

const ex = (id: string, updatedAt = '2026-01-01T00:00:00Z', marginNote = '') =>
  ({ id, title: id, pageNumber: 1, segments: [], marginNote, tags: [], color: 'yellow', createdAt: '2026-01-01T00:00:00Z', updatedAt } as any);
const box = (id: string, text = '', updatedAt?: string) =>
  ({ id, pageNumber: 1, x: 0, y: 0, text, fontFamily: 'sans', fontSize: 'sm', color: '#000', bgColor: '#fff', createdAt: '2026-01-01T00:00:00Z', updatedAt } as any);
const ann = (excerpts: any[] = [], textBoxes: any[] = [], comments: any[] = []): DocAnnotations => ({ excerpts, comments, textBoxes });
const ids = (a: DocAnnotations) => annotationIds(a).sort();

test('first sync keeps both local and cloud notes instead of replacing local', () => {
  const merged = mergeAnnotations(ann([ex('local-1')]), ann([ex('cloud-1')]), null);
  assert.deepEqual(ids(merged), ['cloud-1', 'local-1']);
});

test('same note edited on both sides: the newer edit wins', () => {
  const local = ann([ex('a', '2026-01-02T00:00:00Z', 'local edit')]);
  const cloud = ann([ex('a', '2026-01-03T00:00:00Z', 'cloud edit')]);
  assert.equal(mergeAnnotations(local, cloud, ['a']).excerpts[0].marginNote, 'cloud edit');
  const newerLocal = ann([ex('a', '2026-01-04T00:00:00Z', 'local edit')]);
  assert.equal(mergeAnnotations(newerLocal, cloud, ['a']).excerpts[0].marginNote, 'local edit');
});

test('a note deleted locally since the last sync is not brought back from the cloud', () => {
  const merged = mergeAnnotations(ann([]), ann([ex('gone')]), ['gone']);
  assert.deepEqual(ids(merged), []);
});

test('a note deleted on another device is removed locally', () => {
  const merged = mergeAnnotations(ann([ex('gone'), ex('kept')]), ann([ex('kept')]), ['gone', 'kept']);
  assert.deepEqual(ids(merged), ['kept']);
});

test('notes added on another device after the last sync are pulled in', () => {
  const merged = mergeAnnotations(ann([ex('a')]), ann([ex('a'), ex('new-remote')]), ['a']);
  assert.deepEqual(ids(merged), ['a', 'new-remote']);
});

test('text boxes without updatedAt prefer the local copy', () => {
  const merged = mergeAnnotations(ann([], [box('t', 'mine')]), ann([], [box('t', 'theirs')]), ['t']);
  assert.equal(merged.textBoxes[0].text, 'mine');
  const edited = mergeAnnotations(ann([], [box('t', 'mine')]), ann([], [box('t', 'theirs', '2026-02-01T00:00:00Z')]), ['t']);
  assert.equal(edited.textBoxes[0].text, 'theirs');
});

function memoryStore() {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
    removeItem: (k: string) => void m.delete(k),
    keys: () => [...m.keys()],
  };
}

test('each document is saved under its own key', () => {
  const store = memoryStore();
  const base = { comments: [], textBoxes: [], currentPage: 1, savedAt: '', syncedIds: null };
  saveLocalDoc({ docId: 'doc-a', excerpts: [ex('a1')], ...base }, store);
  saveLocalDoc({ docId: 'doc-b', excerpts: [ex('b1')], ...base }, store);
  assert.equal(loadLocalDoc('doc-a', store)!.excerpts[0].id, 'a1');
  assert.equal(loadLocalDoc('doc-b', store)!.excerpts[0].id, 'b1');
  assert.equal(loadLocalDoc('doc-c', store), null);
});

test('the old single save slot moves under its document id', () => {
  const store = memoryStore();
  store.setItem('fluentpdf_saved_state_v1', JSON.stringify({ docId: 'doc-a', excerpts: [ex('old')], theme: 'sepia', currentPage: 3 }));
  assert.equal(migrateLegacySave(store), 'sepia');
  const rec = loadLocalDoc('doc-a', store)!;
  assert.equal(rec.excerpts[0].id, 'old');
  assert.equal(rec.currentPage, 3);
  assert.equal(store.getItem('fluentpdf_saved_state_v1'), null);
});
