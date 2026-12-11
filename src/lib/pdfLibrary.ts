import { DocumentMeta } from '../types/pdf';

/**
 * PDFs the user has opened, kept in IndexedDB (localStorage is too small for
 * file bytes) so they can be reopened after a reload or switched between.
 */
export interface LibraryEntry {
  meta: DocumentMeta;
  data: ArrayBuffer;
  lastOpenedAt: string;
}

const DB_NAME = 'markitpdf-library';
const STORE = 'files';

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === 'undefined') return reject(new Error('IndexedDB is not available'));
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => {
      req.result.createObjectStore(STORE, { keyPath: 'meta.id' });
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function run<T>(mode: IDBTransactionMode, fn: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await openDb();
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(STORE, mode);
      const req = fn(tx.objectStore(STORE));
      tx.oncomplete = () => resolve(req.result);
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  } finally {
    db.close();
  }
}

export function putLibraryFile(entry: LibraryEntry): Promise<unknown> {
  return run('readwrite', s => s.put(entry));
}

export function getLibraryFile(id: string): Promise<LibraryEntry | undefined> {
  return run('readonly', s => s.get(id) as IDBRequest<LibraryEntry | undefined>);
}

export function deleteLibraryFile(id: string): Promise<unknown> {
  return run('readwrite', s => s.delete(id));
}

/** Metadata of every stored file, most recently opened first. */
export async function listLibrary(): Promise<{ meta: DocumentMeta; lastOpenedAt: string }[]> {
  const all = await run('readonly', s => s.getAll() as IDBRequest<LibraryEntry[]>);
  return all
    .map(e => ({ meta: e.meta, lastOpenedAt: e.lastOpenedAt }))
    .sort((a, b) => b.lastOpenedAt.localeCompare(a.lastOpenedAt));
}

export async function touchLibraryFile(id: string, meta?: DocumentMeta): Promise<void> {
  const entry = await getLibraryFile(id);
  if (entry) await putLibraryFile({ ...entry, meta: meta ?? entry.meta, lastOpenedAt: new Date().toISOString() });
}
