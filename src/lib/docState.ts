import { ContinuousExcerpt, InPageTextBox, MarginComment } from '../types/pdf';

/**
 * Everything the user has added to one document. Each document has its own copy,
 * stored locally under its id and (when signed in) in the cloud.
 */
export interface DocAnnotations {
  excerpts: ContinuousExcerpt[];
  comments: MarginComment[];
  textBoxes: InPageTextBox[];
}

/** What we keep in localStorage for one document. */
export interface LocalDocRecord extends DocAnnotations {
  docId: string;
  currentPage: number;
  savedAt: string;
  /**
   * Ids of every item that existed after the last successful cloud sync.
   * Lets a merge tell "deleted on this device" apart from "added on another device".
   * Null until the document has been synced once.
   */
  syncedIds: string[] | null;
}

export const EMPTY_ANNOTATIONS: DocAnnotations = { excerpts: [], comments: [], textBoxes: [] };

type Item = { id: string; createdAt?: string; updatedAt?: string };

function stamp(item: Item): number {
  const t = Date.parse(item.updatedAt || item.createdAt || '');
  return Number.isNaN(t) ? 0 : t;
}

/**
 * Three-way merge of one list by id.
 * - In both: the more recently edited copy wins (ties go to local).
 * - Only on one side: kept if it's new since the last sync, dropped if it
 *   existed at the last sync (meaning the other side deleted it).
 * With no sync history (`base` null), nothing is dropped.
 */
function mergeList<T extends Item>(local: T[], remote: T[], base: Set<string> | null): T[] {
  const remoteById = new Map(remote.map(r => [r.id, r]));
  const localIds = new Set(local.map(l => l.id));
  const out: T[] = [];

  for (const l of local) {
    const r = remoteById.get(l.id);
    if (r) out.push(stamp(r) > stamp(l) ? r : l);
    else if (!base || !base.has(l.id)) out.push(l);
  }
  for (const r of remote) {
    if (localIds.has(r.id)) continue;
    if (!base || !base.has(r.id)) out.push(r);
  }
  return out;
}

export function mergeAnnotations(
  local: DocAnnotations,
  remote: DocAnnotations,
  syncedIds: string[] | null
): DocAnnotations {
  const base = syncedIds ? new Set(syncedIds) : null;
  return {
    excerpts: mergeList(local.excerpts, remote.excerpts, base),
    comments: mergeList(local.comments, remote.comments, base),
    textBoxes: mergeList(local.textBoxes, remote.textBoxes, base),
  };
}

export function annotationIds(a: DocAnnotations): string[] {
  return [...a.excerpts, ...a.comments, ...a.textBoxes].map(i => i.id);
}

export function sameAnnotations(a: DocAnnotations, b: DocAnnotations): boolean {
  return (
    JSON.stringify(a.excerpts) === JSON.stringify(b.excerpts) &&
    JSON.stringify(a.comments) === JSON.stringify(b.comments) &&
    JSON.stringify(a.textBoxes) === JSON.stringify(b.textBoxes)
  );
}

function parseList(value: unknown): unknown[] {
  if (Array.isArray(value)) return value;
  if (typeof value === 'string') {
    try {
      const parsed = JSON.parse(value);
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }
  return [];
}

/** Reads the cloud row (lists may arrive as JSON strings) into annotations. */
export function annotationsFromCloud(state: { excerpts?: unknown; comments?: unknown; textBoxes?: unknown }): DocAnnotations {
  return {
    excerpts: parseList(state.excerpts) as ContinuousExcerpt[],
    comments: parseList(state.comments) as MarginComment[],
    textBoxes: parseList(state.textBoxes) as InPageTextBox[],
  };
}

// ---------------------------------------------------------------------------
// Local storage, one key per document.

const DOC_PREFIX = 'markitpdf_doc_v2:';
const LEGACY_KEY = 'fluentpdf_saved_state_v1';

interface KeyValueStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

export function loadLocalDoc(docId: string, store: KeyValueStore = localStorage): LocalDocRecord | null {
  try {
    const raw = store.getItem(DOC_PREFIX + docId);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return {
      docId,
      excerpts: Array.isArray(parsed.excerpts) ? parsed.excerpts : [],
      comments: Array.isArray(parsed.comments) ? parsed.comments : [],
      textBoxes: Array.isArray(parsed.textBoxes) ? parsed.textBoxes : [],
      currentPage: typeof parsed.currentPage === 'number' ? parsed.currentPage : 1,
      savedAt: parsed.savedAt || new Date(0).toISOString(),
      syncedIds: Array.isArray(parsed.syncedIds) ? parsed.syncedIds : null,
    };
  } catch {
    return null;
  }
}

export function saveLocalDoc(record: LocalDocRecord, store: KeyValueStore = localStorage): void {
  store.setItem(DOC_PREFIX + record.docId, JSON.stringify(record));
}

export function removeLocalDoc(docId: string, store: KeyValueStore = localStorage): void {
  store.removeItem(DOC_PREFIX + docId);
}

/**
 * The old app kept a single save slot for whatever document was open. Move it
 * under the document id it was saved with, unless that document already has
 * its own save. Returns the theme the old slot held, if any.
 */
export function migrateLegacySave(store: KeyValueStore = localStorage): string | undefined {
  try {
    const raw = store.getItem(LEGACY_KEY);
    if (!raw) return undefined;
    const parsed = JSON.parse(raw);
    if (parsed?.docId && !store.getItem(DOC_PREFIX + parsed.docId)) {
      saveLocalDoc(
        {
          docId: parsed.docId,
          excerpts: Array.isArray(parsed.excerpts) ? parsed.excerpts : [],
          comments: Array.isArray(parsed.comments) ? parsed.comments : [],
          textBoxes: Array.isArray(parsed.textBoxes) ? parsed.textBoxes : [],
          currentPage: typeof parsed.currentPage === 'number' ? parsed.currentPage : 1,
          savedAt: parsed.timestamp || new Date().toISOString(),
          syncedIds: null,
        },
        store
      );
    }
    store.removeItem(LEGACY_KEY);
    return typeof parsed?.theme === 'string' ? parsed.theme : undefined;
  } catch {
    return undefined;
  }
}

// App-wide preferences (not per document).
const PREFS_KEY = 'markitpdf_prefs_v1';

export interface AppPrefs {
  theme?: string;
  lastDocId?: string;
}

export function loadPrefs(store: KeyValueStore = localStorage): AppPrefs {
  try {
    return JSON.parse(store.getItem(PREFS_KEY) || '{}') || {};
  } catch {
    return {};
  }
}

export function savePrefs(update: Partial<AppPrefs>, store: KeyValueStore = localStorage): void {
  store.setItem(PREFS_KEY, JSON.stringify({ ...loadPrefs(store), ...update }));
}
