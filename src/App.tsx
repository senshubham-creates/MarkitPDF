import React, { useState, useEffect, useRef, useCallback, SetStateAction } from 'react';
import confetti from 'canvas-confetti';
import { TitleBar } from './components/TitleBar';
import { CommandRibbon, RibbonTab } from './components/CommandRibbon';
import { LeftSidebar } from './components/LeftSidebar';
import { MarginNotesPanel } from './components/MarginNotesPanel';
import { NewSegment, PdfViewer } from './components/PdfViewer';
import { NotionExportModal } from './components/NotionExportModal';
import { SearchModal } from './components/SearchModal';
import {
  ActiveTool,
  ContinuousExcerpt,
  HighlightColor,
  InPageTextBox,
  MarginComment,
  PriorityLevel,
  ThemeMode,
} from './types/pdf';
import {
  SAMPLE_PDFS,
  INITIAL_EXCERPTS,
  INITIAL_COMMENTS,
} from './data/sampleDocuments';
import {
  appendSegmentToExcerpt,
  createContinuousExcerpt,
  removeSegmentFromExcerpt,
  updateExcerptMarginNote,
  addCommentToExcerpt,
  deleteCommentFromExcerpt,
  toggleCommentResolvedInExcerpt,
  getColorPriority,
} from './utils/excerptManager';
import {
  generateNotionCSV,
  generateNotionMarkdown,
  generateNotionBlocksJSON,
  generateNotionQuickPasteText,
} from './utils/notionExport';
import { saveDocumentAsPdf } from './utils/pdfSaveService';
import { AuthProvider, useAuth } from './context/AuthContext';
import { DocumentMeta } from './types/pdf';
import { openPdf, PdfSource, ViewerDocument } from './lib/pdf';
import { buildTextPdf, plainTextToBlocks } from './utils/textToPdf';
import {
  DocAnnotations,
  EMPTY_ANNOTATIONS,
  annotationIds,
  annotationsFromCloud,
  loadLocalDoc,
  loadPrefs,
  mergeAnnotations,
  migrateLegacySave,
  sameAnnotations,
  saveLocalDoc,
  savePrefs,
} from './lib/docState';
import { deleteLibraryFile, getLibraryFile, listLibrary, putLibraryFile, touchLibraryFile } from './lib/pdfLibrary';

/** Demo note box shown on the first sample PDF until the user changes it. */
const SAMPLE_TEXT_BOXES: InPageTextBox[] = [
  {
    id: 'tb-demo-1',
    pageNumber: 1,
    x: 60,
    y: 18,
    text: 'Crucial insight: Disentangling key/value representations prevents quadratic computational blowup.',
    isBold: true,
    isItalic: false,
    isUnderline: false,
    fontFamily: 'sans',
    fontSize: 'sm',
    color: '#1e1e1e',
    bgColor: '#fef9c3',
    borderColor: '#fde047',
    createdAt: '2026-10-01T00:00:00.000Z',
  },
];

/** Annotations of the open document, tagged with that document's id so they can never be saved under another one. */
type LoadedAnnotations = DocAnnotations & { docId: string | null };

const pickAnnotations = (a: DocAnnotations): DocAnnotations => ({
  excerpts: a.excerpts,
  comments: a.comments,
  textBoxes: a.textBoxes,
});

function applyUpdate<T>(update: SetStateAction<T>, prev: T): T {
  return typeof update === 'function' ? (update as (p: T) => T)(prev) : update;
}

function AppContent() {
  // Theme state
  const [theme, setTheme] = useState<ThemeMode>(() => {
    const legacyTheme = migrateLegacySave();
    return (loadPrefs().theme || legacyTheme || 'win11-light') as ThemeMode;
  });
  useEffect(() => savePrefs({ theme }), [theme]);

  // Documents state
  // The open PDF. Starts with the bundled sample; uploads replace it.
  const [currentDoc, setCurrentDoc] = useState<ViewerDocument | null>(null);
  const [docStatus, setDocStatus] = useState<{ loading: boolean; error?: string }>({ loading: true });
  const docMeta: DocumentMeta = currentDoc?.meta ?? SAMPLE_PDFS[0].meta;
  const openDocRef = useRef<ViewerDocument | null>(null);
  const loadSeqRef = useRef(0);
  // PDFs the user opened before, kept in the browser so they survive a reload.
  const [library, setLibrary] = useState<DocumentMeta[]>([]);
  const refreshLibrary = useCallback(() => {
    listLibrary()
      .then(entries => setLibrary(entries.map(e => e.meta)))
      .catch(err => console.warn('Could not read saved PDFs:', err));
  }, []);

  // Viewer navigation state
  const [currentPage, setCurrentPage] = useState(1);
  const [zoom, setZoom] = useState(1.0);
  const [viewMode, setViewMode] = useState<'single' | 'continuous' | 'two-page'>('single');
  const [isInvertedDocument, setIsInvertedDocument] = useState(false);
  const [activeRibbonTab, setActiveRibbonTab] = useState<RibbonTab>('home');

  // Tool & Continuous Excerpt state
  const [activeTool, setActiveTool] = useState<ActiveTool>('highlight');
  const [activeColor, setActiveColor] = useState<HighlightColor>('yellow');
  const [isContinuousMode, setIsContinuousMode] = useState(true); // ON by default as requested!
  const [activeExcerptId, setActiveExcerptId] = useState<string | undefined>(undefined);

  // Excerpts & annotations of the open document. Kept in one state object with the
  // document id so switching documents swaps them atomically.
  const [annot, setAnnot] = useState<LoadedAnnotations>({ docId: null, ...EMPTY_ANNOTATIONS });
  const annotRef = useRef(annot);
  annotRef.current = annot;
  const { excerpts, comments, textBoxes } = annot;
  const setExcerpts = useCallback(
    (u: SetStateAction<ContinuousExcerpt[]>) => setAnnot(a => ({ ...a, excerpts: applyUpdate(u, a.excerpts) })),
    []
  );
  const setComments = useCallback(
    (u: SetStateAction<MarginComment[]>) => setAnnot(a => ({ ...a, comments: applyUpdate(u, a.comments) })),
    []
  );
  const setTextBoxes = useCallback(
    (u: SetStateAction<InPageTextBox[]>) => setAnnot(a => ({ ...a, textBoxes: applyUpdate(u, a.textBoxes) })),
    []
  );
  // Per document: ids of everything present after the last cloud sync (see mergeAnnotations).
  const syncedIdsRef = useRef(new Map<string, string[] | null>());

  // Panels & Modals - responsive defaults: collapse on smaller screens
  const [isLeftSidebarOpen, setIsLeftSidebarOpen] = useState(() => typeof window !== 'undefined' && window.innerWidth >= 1024);
  const [isMarginNotesOpen, setIsMarginNotesOpen] = useState(() => typeof window !== 'undefined' && window.innerWidth >= 1280);
  const [isNotionModalOpen, setIsNotionModalOpen] = useState(false);
  const [isSearchOpen, setIsSearchOpen] = useState(false);

  // Toast feedback
  const [toastMessage, setToastMessage] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  // Cloud Auth & Sync state
  const {
    user,
    signInWithGoogle,
    signOut,
    getIdToken,
    cloudSyncStatus,
    setCloudSyncStatus,
    lastCloudSync,
    setLastCloudSync,
  } = useAuth();

  // Auto-Save State & Timer
  const [saveStatus, setSaveStatus] = useState<'saved' | 'saving' | 'ready'>('saved');
  const [lastSavedTime, setLastSavedTime] = useState<Date | null>(() => new Date());

  // Save the open document's notes locally whenever they change, under that document's id.
  useEffect(() => {
    if (!annot.docId) return;
    try {
      saveLocalDoc({
        docId: annot.docId,
        ...pickAnnotations(annot),
        currentPage,
        savedAt: new Date().toISOString(),
        syncedIds: syncedIdsRef.current.get(annot.docId) ?? null,
      });
      setSaveStatus('saved');
      setLastSavedTime(new Date());
    } catch (e) {
      console.warn('Failed to save notes locally:', e);
      setSaveStatus('ready');
    }
  }, [annot, currentPage]);

  // Cloud sync: pull the cloud copy, merge it with local notes (nothing is overwritten),
  // push the merged result back, then fold it into whatever the user typed meanwhile.
  const syncRunningRef = useRef(false);
  const syncAgainRef = useRef(false);
  const syncWithCloud = useCallback(
    async (options: { announce?: boolean } = {}): Promise<boolean> => {
      if (!user) return false;
      if (syncRunningRef.current) {
        syncAgainRef.current = true;
        return false;
      }
      syncRunningRef.current = true;
      const snapshot = annotRef.current;
      const docId = snapshot.docId;
      let ok = false;
      try {
        if (!docId) return false;
        const idToken = await getIdToken();
        if (!idToken) return false;
        setCloudSyncStatus('syncing');
        const url = `/api/sync/doc/${encodeURIComponent(docId)}`;
        const res = await fetch(url, { headers: { Authorization: `Bearer ${idToken}` } });
        const data = await res.json();
        if (!res.ok || !data.success) throw new Error(data.error || `Cloud pull failed (${res.status})`);

        const local = pickAnnotations(snapshot);
        const remote = data.state ? annotationsFromCloud(data.state) : EMPTY_ANNOTATIONS;
        const merged = mergeAnnotations(local, remote, syncedIdsRef.current.get(docId) ?? null);

        if (!data.state || !sameAnnotations(merged, remote)) {
          const push = await fetch(url, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${idToken}` },
            body: JSON.stringify({ ...merged, theme, currentPage }),
          });
          const pushed = await push.json();
          if (!push.ok || !pushed.success) throw new Error(pushed.error || `Cloud save failed (${push.status})`);
        }

        const mergedIds = annotationIds(merged);
        syncedIdsRef.current.set(docId, mergedIds);
        const stored = loadLocalDoc(docId);
        if (stored) saveLocalDoc({ ...stored, syncedIds: mergedIds });

        // Fold the merged copy into the current state, keeping edits made while we were waiting.
        const snapshotIds = annotationIds(local);
        setAnnot(cur => {
          if (cur.docId !== docId) return cur;
          const next = mergeAnnotations(pickAnnotations(cur), merged, snapshotIds);
          return sameAnnotations(next, pickAnnotations(cur)) ? cur : { docId, ...next };
        });

        setCloudSyncStatus('synced');
        setLastCloudSync(new Date());
        if (options.announce && !sameAnnotations(merged, local)) {
          showToast('Merged notes from the cloud with the notes on this device.');
        }
        ok = true;
      } catch (err) {
        console.error('Cloud sync failed:', err);
        setCloudSyncStatus('error');
      } finally {
        syncRunningRef.current = false;
        if (syncAgainRef.current) {
          syncAgainRef.current = false;
          setTimeout(() => syncWithCloud(), 0);
        }
      }
      return ok;
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [user, getIdToken, setCloudSyncStatus, setLastCloudSync, theme, currentPage]
  );
  const syncWithCloudRef = useRef(syncWithCloud);
  syncWithCloudRef.current = syncWithCloud;

  // On sign-in and whenever another document is opened: merge with the cloud copy.
  useEffect(() => {
    if (!user || !annot.docId) return;
    syncWithCloudRef.current({ announce: true });
  }, [user, annot.docId]);

  // While signed in, push edits to the cloud a few seconds after the last change.
  useEffect(() => {
    if (!user || !annot.docId) return;
    const timer = setTimeout(() => syncWithCloudRef.current(), 4000);
    return () => clearTimeout(timer);
  }, [user, annot]);

  // Manual save: notes are already saved locally on every change; this also syncs now.
  const performSave = async (isManual = false) => {
    const docId = annotRef.current.docId;
    if (!docId) return;
    setSaveStatus('saving');
    saveLocalDoc({
      docId,
      ...pickAnnotations(annotRef.current),
      currentPage,
      savedAt: new Date().toISOString(),
      syncedIds: syncedIdsRef.current.get(docId) ?? null,
    });
    const cloudOk = user ? await syncWithCloud() : false;
    const now = new Date();
    setSaveStatus('saved');
    setLastSavedTime(now);
    if (isManual) {
      const where = !user ? 'on this device' : cloudOk ? 'on this device and in the cloud' : 'on this device (cloud sync failed)';
      showToast(
        `Saved ${where} at ${now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })}`
      );
    }
  };

  const showToast = (msg: string) => {
    setToastMessage(msg);
    setTimeout(() => {
      setToastMessage(prev => (prev === msg ? null : prev));
    }, 3200);
  };

  const activeExcerpt = excerpts.find(e => e.id === activeExcerptId);

  // Keyboard shortcuts
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        setIsSearchOpen(true);
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'e') {
        e.preventDefault();
        setIsNotionModalOpen(true);
      }
      if (e.key === 'ArrowRight' && !isSearchOpen && (e.target as HTMLElement)?.tagName !== 'INPUT' && (e.target as HTMLElement)?.tagName !== 'TEXTAREA') {
        setCurrentPage(p => Math.min(docMeta.totalPages, p + 1));
      }
      if (e.key === 'ArrowLeft' && !isSearchOpen && (e.target as HTMLElement)?.tagName !== 'INPUT' && (e.target as HTMLElement)?.tagName !== 'TEXTAREA') {
        setCurrentPage(p => Math.max(1, p - 1));
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [docMeta.totalPages, isSearchOpen]);

  // Handler: Append segment to excerpt
  const handleAppendSegment = (
    excerptId: string,
    segment: NewSegment
  ) => {
    setExcerpts(prev =>
      prev.map(exc => {
        if (exc.id === excerptId) {
          const updated = appendSegmentToExcerpt(exc, {
            pageNumber: segment.pageNumber,
            text: segment.text,
            color: activeColor,
            startOffset: segment.startOffset,
            endOffset: segment.endOffset,
            sectionId: segment.sectionId,
            rects: segment.rects,
            style: segment.style || (activeTool === 'underline' ? 'underline' : 'highlight'),
          });
          showToast(
            `Appended ${segment.style === 'underline' ? 'underlined ' : ''}segment to "${exc.title}" (Part ${updated.segments.length}). Continuous quote merged!`
          );
          return updated;
        }
        return exc;
      })
    );
  };

  // Handler: Start new continuous excerpt
  const handleCreateNewExcerpt = (segment: NewSegment & { color: HighlightColor }) => {
    const newExc = createContinuousExcerpt({
      pageNumber: segment.pageNumber,
      text: segment.text,
      color: segment.color,
      startOffset: segment.startOffset,
      endOffset: segment.endOffset,
      sectionId: segment.sectionId,
      rects: segment.rects,
      style: segment.style || (activeTool === 'underline' ? 'underline' : 'highlight'),
    });
    setExcerpts(prev => [newExc, ...prev]);
    setActiveExcerptId(newExc.id);
    showToast(`Created new ${segment.style === 'underline' ? 'Underlined ' : 'Continuous '}Excerpt: "${newExc.title}"`);
  };

  // Handler: Remove a single segment from an excerpt
  const handleRemoveSegment = (excerptId: string, segmentId: string) => {
    setExcerpts(prev =>
      prev
        .map(exc => {
          if (exc.id === excerptId) {
            const updated = removeSegmentFromExcerpt(exc, segmentId);
            return updated;
          }
          return exc;
        })
        .filter(exc => exc.segments.length > 0)
    );
    showToast('Removed segment from continuous excerpt.');
  };

  // Handler: Delete excerpt entirely
  const handleDeleteExcerpt = (id: string) => {
    setExcerpts(prev => prev.filter(e => e.id !== id));
    if (activeExcerptId === id) {
      setActiveExcerptId(undefined);
    }
    showToast('Deleted excerpt.');
  };

  // Handler: Update excerpt note
  const handleUpdateExcerptNote = (id: string, note: string) => {
    setExcerpts(prev =>
      prev.map(e => (e.id === id ? updateExcerptMarginNote(e, note) : e))
    );
  };

  // Handler: Update excerpt title
  const handleUpdateExcerptTitle = (id: string, title: string) => {
    setExcerpts(prev =>
      prev.map(e => (e.id === id ? { ...e, title, updatedAt: new Date().toISOString() } : e))
    );
  };

  // Handler: Tag management
  const handleAddExcerptTag = (id: string, tag: string) => {
    setExcerpts(prev =>
      prev.map(e => {
        if (e.id === id && !e.tags.includes(tag)) {
          return { ...e, tags: [...e.tags, tag], updatedAt: new Date().toISOString() };
        }
        return e;
      })
    );
  };

  const handleRemoveExcerptTag = (id: string, tag: string) => {
    setExcerpts(prev =>
      prev.map(e => {
        if (e.id === id) {
          return { ...e, tags: e.tags.filter(t => t !== tag), updatedAt: new Date().toISOString() };
        }
        return e;
      })
    );
  };

  // Standalone comment handlers
  const handleAddComment = (commentData: Omit<MarginComment, 'id' | 'createdAt'>) => {
    const newComment: MarginComment = {
      ...commentData,
      id: 'com-' + Math.random().toString(36).substring(2, 9),
      createdAt: new Date().toISOString(),
    };
    setComments(prev => [newComment, ...prev]);
    showToast('Added margin note.');
  };

  const handleDeleteComment = (id: string) => {
    setComments(prev => prev.filter(c => c.id !== id));
  };

  const handleToggleCommentResolved = (id: string) => {
    setComments(prev =>
      prev.map(c => (c.id === id ? { ...c, isResolved: !c.isResolved, updatedAt: new Date().toISOString() } : c))
    );
  };

  // In-Page Comment Boxes / Text on PDF handlers
  const handleAddTextBox = (boxData: Omit<InPageTextBox, 'id' | 'createdAt'>) => {
    const newBox: InPageTextBox = {
      ...boxData,
      id: 'tb-' + Math.random().toString(36).substring(2, 9),
      createdAt: new Date().toISOString(),
    };
    setTextBoxes(prev => [...prev, newBox]);
    showToast('Added comment box directly on PDF! Type your notes and customize styling.');
  };

  const handleUpdateTextBox = (updated: InPageTextBox) => {
    const stamped = { ...updated, updatedAt: new Date().toISOString() };
    setTextBoxes(prev => prev.map(b => (b.id === updated.id ? stamped : b)));
  };

  const handleDeleteTextBox = (id: string) => {
    setTextBoxes(prev => prev.filter(b => b.id !== id));
    showToast('Deleted note box.');
  };

  // Sub-comments in Margin Notes
  const handleAddSubCommentToExcerpt = (excerptId: string, content: string, author = 'Reader') => {
    setExcerpts(prev =>
      prev.map(e => (e.id === excerptId ? addCommentToExcerpt(e, content, author) : e))
    );
    showToast('Added comment to margin note discussion.');
  };

  const handleDeleteSubCommentFromExcerpt = (excerptId: string, commentId: string) => {
    setExcerpts(prev =>
      prev.map(e => (e.id === excerptId ? deleteCommentFromExcerpt(e, commentId) : e))
    );
    showToast('Removed comment.');
  };

  const handleToggleSubCommentResolved = (excerptId: string, commentId: string) => {
    setExcerpts(prev =>
      prev.map(e => (e.id === excerptId ? toggleCommentResolvedInExcerpt(e, commentId) : e))
    );
  };

  const handleUpdateExcerptPriority = (excerptId: string, priority: PriorityLevel) => {
    setExcerpts(prev =>
      prev.map(e => (e.id === excerptId ? { ...e, priority, updatedAt: new Date().toISOString() } : e))
    );
    showToast(`Updated excerpt priority to ${priority}.`);
  };

  const handleUpdateExcerptColor = (excerptId: string, color: HighlightColor) => {
    setExcerpts(prev =>
      prev.map(e =>
        e.id === excerptId
          ? {
              ...e,
              color,
              priority: getColorPriority(color),
              updatedAt: new Date().toISOString(),
            }
          : e
      )
    );
    showToast(`Updated highlight color to ${color}.`);
  };

  // Save As PDF Permanently
  const handleSaveAsPdf = async () => {
    showToast('Generating permanent PDF with all highlights and notes...');
    try {
      await saveDocumentAsPdf(docMeta.title, msg => showToast(msg));
      try {
        confetti({
          particleCount: 50,
          spread: 70,
          origin: { y: 0.3 },
        });
      } catch {}
      showToast('Successfully exported permanent annotated PDF!');
    } catch (err) {
      console.error('Error saving PDF:', err);
      window.print();
    }
  };

  // Notion Quick Copy
  const handleQuickCopyNotion = () => {
    const text = generateNotionQuickPasteText(docMeta, excerpts, comments);
    navigator.clipboard.writeText(text);
    try {
      confetti({
        particleCount: 40,
        spread: 60,
        origin: { y: 0.2 },
      });
    } catch {}
    showToast('Copied Notion Markdown! Press Ctrl+V inside any Notion page.');
  };

  // Notion Downloads
  const downloadFileHelper = (filename: string, content: string, mime: string) => {
    const blob = new Blob([content], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    showToast(`Downloaded ${filename}!`);
  };

  const handleDownloadMarkdown = () => {
    const content = generateNotionMarkdown(docMeta, excerpts, comments);
    downloadFileHelper('reading-notes-notion.md', content, 'text/markdown');
  };

  const handleDownloadCSV = () => {
    const content = generateNotionCSV(docMeta, excerpts, comments);
    downloadFileHelper('reading-database-notion.csv', content, 'text/csv');
  };

  const handleDownloadJSON = () => {
    const content = generateNotionBlocksJSON(docMeta, excerpts, comments);
    downloadFileHelper('notion-blocks.json', content, 'application/json');
  };

  // Open a PDF (replacing the current one) and load that document's own notes.
  const loadDocument = async (
    source: PdfSource,
    meta: Omit<DocumentMeta, 'totalPages'>,
    fallbackTitle?: string
  ) => {
    const seq = ++loadSeqRef.current;
    setDocStatus({ loading: true });
    try {
      const doc = await openPdf(source, meta);
      if (fallbackTitle && (!doc.meta.title.trim() || doc.meta.title === 'Untitled PDF')) {
        doc.meta = { ...doc.meta, title: fallbackTitle };
      }
      if (seq !== loadSeqRef.current) {
        // A newer open started while this one was loading.
        doc.pdf.loadingTask.destroy();
        return doc;
      }
      const previous = openDocRef.current;
      openDocRef.current = doc;

      const id = doc.meta.id;
      const local = loadLocalDoc(id);
      const isFirstSample = id === SAMPLE_PDFS[0].meta.id;
      const initial: DocAnnotations = local
        ? pickAnnotations(local)
        : isFirstSample
          ? { excerpts: INITIAL_EXCERPTS, comments: INITIAL_COMMENTS, textBoxes: SAMPLE_TEXT_BOXES }
          : EMPTY_ANNOTATIONS;
      syncedIdsRef.current.set(id, local?.syncedIds ?? null);

      setAnnot({ docId: id, ...initial });
      setActiveExcerptId(initial.excerpts[0]?.id);
      setCurrentPage(Math.min(Math.max(1, local?.currentPage ?? 1), doc.meta.totalPages));
      setCurrentDoc(doc);
      setDocStatus({ loading: false });
      savePrefs({ lastDocId: id });
      if (previous && previous !== doc) previous.pdf.loadingTask.destroy();
      return doc;
    } catch (err) {
      const message =
        (err as { name?: string })?.name === 'PasswordException'
          ? 'This PDF is password-protected.'
          : (err as Error)?.message || String(err);
      // Keep showing the current document if one is open; the toast reports the failure.
      setDocStatus({ loading: false, error: openDocRef.current ? undefined : message });
      throw err;
    }
  };

  // Open a sample or a previously opened PDF by its id.
  const openDocumentById = async (id: string) => {
    if (id === openDocRef.current?.meta.id) return;
    const sample = SAMPLE_PDFS.find(p => p.meta.id === id);
    if (sample) {
      await loadDocument({ url: sample.url }, sample.meta);
      return;
    }
    const entry = await getLibraryFile(id);
    if (!entry) throw new Error('That PDF is no longer saved in this browser.');
    // pdf.js takes ownership of the bytes it is given, so hand it a copy.
    await loadDocument({ data: entry.data.slice(0) }, entry.meta);
    touchLibraryFile(id).then(refreshLibrary).catch(() => {});
  };

  const handleSwitchDocument = (id: string) => {
    openDocumentById(id).catch(err => {
      console.error('Failed to switch document:', err);
      showToast(`Could not open that document: ${(err as Error)?.message || err}`);
    });
  };

  const handleRemoveDocument = async (id: string) => {
    try {
      await deleteLibraryFile(id);
      refreshLibrary();
      if (openDocRef.current?.meta.id === id) await openDocumentById(SAMPLE_PDFS[0].meta.id);
      showToast('Removed the PDF from this browser. Its notes are kept in case you open it again.');
    } catch (err) {
      console.error('Failed to remove document:', err);
      showToast('Could not remove that PDF.');
    }
  };

  // On startup reopen the last document (falling back to the first sample).
  useEffect(() => {
    refreshLibrary();
    const lastId = loadPrefs().lastDocId;
    const first = SAMPLE_PDFS[0];
    const openFirst = () =>
      loadDocument({ url: first.url }, first.meta).catch(err => console.error('Failed to load sample PDF:', err));
    if (lastId && lastId !== first.meta.id) {
      openDocumentById(lastId).catch(err => {
        console.warn('Could not reopen the last document:', err);
        openFirst();
      });
    } else {
      openFirst();
    }
    return () => {
      openDocRef.current?.pdf.loadingTask.destroy();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // File Upload: PDFs open directly; plain text files are converted to a PDF first.
  // Opened files are kept in the browser so they can be reopened later.
  const handleFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = ''; // allow re-opening the same file
    if (!file) return;

    const isPdf = file.type === 'application/pdf' || /\.pdf$/i.test(file.name);
    const title = file.name.replace(/\.[^/.]+$/, '');
    const meta = {
      // Stable per file so its notes (local and cloud) find it again.
      id: `doc-upload-${file.name}-${file.size}`,
      title: isPdf ? '' : title,
      author: isPdf ? '' : 'Local File',
      source: 'uploaded' as const,
      filename: file.name,
    };

    try {
      showToast(`Opening "${file.name}"...`);
      const data = isPdf
        ? await file.arrayBuffer()
        : buildTextPdf({ title, author: 'Local File', blocks: plainTextToBlocks(await file.text()) });
      const doc = await loadDocument({ data: data.slice(0) }, meta, title);
      try {
        await putLibraryFile({ meta: doc.meta, data, lastOpenedAt: new Date().toISOString() });
        refreshLibrary();
      } catch (storeErr) {
        console.warn('Could not keep the PDF for next time:', storeErr);
        showToast(`Loaded "${file.name}", but the browser could not keep a copy for next time.`);
        return;
      }
      showToast(`Loaded "${file.name}" (${doc.meta.totalPages} pages).`);
    } catch (err) {
      console.error('Failed to open file:', err);
      showToast(`Could not open "${file.name}": ${(err as Error)?.message || 'not a readable PDF'}`);
    }
  };

  const allDocuments: DocumentMeta[] = [...library, ...SAMPLE_PDFS.map(p => p.meta)];

  return (
    <div
      data-theme={theme}
      className="flex flex-col h-screen w-screen overflow-hidden bg-[var(--bg-app)] text-[var(--text-primary)] font-sans transition-colors"
    >
      {/* Hidden File Input for PDF / text file loading */}
      <input
        type="file"
        ref={fileInputRef}
        onChange={handleFileUpload}
        accept=".pdf,.txt,.md,.json"
        className="hidden"
      />

      {/* Windows 11 / macOS Title Bar */}
      <TitleBar
        theme={theme}
        onThemeChange={setTheme}
        documentMeta={docMeta}
        activeExcerptTitle={activeExcerpt?.title}
        isContinuousMode={isContinuousMode}
        onToggleContinuousMode={() => {
          setIsContinuousMode(!isContinuousMode);
          showToast(
            !isContinuousMode
              ? 'Continuous Highlighting ON: Highlights will merge automatically into one excerpt.'
              : 'Continuous Highlighting OFF: Regular highlight selection popup active.'
          );
        }}
        onOpenFileClick={() => fileInputRef.current?.click()}
        documents={allDocuments}
        onSwitchDocument={handleSwitchDocument}
        onRemoveDocument={handleRemoveDocument}
        currentPage={currentPage}
        totalPages={docMeta.totalPages}
        saveStatus={saveStatus}
        lastSavedTime={lastSavedTime}
        onManualSave={() => performSave(true)}
        user={user}
        onSignIn={signInWithGoogle}
        onSignOut={signOut}
        cloudSyncStatus={cloudSyncStatus}
        onManualCloudSync={() => performSave(true)}
        lastCloudSyncTime={lastCloudSync}
      />

      {/* Windows Fluent Command Ribbon */}
      <CommandRibbon
        activeTab={activeRibbonTab}
        onTabChange={setActiveRibbonTab}
        activeTool={activeTool}
        onToolChange={setActiveTool}
        activeColor={activeColor}
        onColorChange={setActiveColor}
        theme={theme}
        onThemeChange={setTheme}
        isContinuousMode={isContinuousMode}
        onToggleContinuousMode={() => {
          setIsContinuousMode(!isContinuousMode);
          showToast(
            !isContinuousMode
              ? 'Continuous Highlighting ON: Highlights will merge automatically into one excerpt.'
              : 'Continuous Highlighting OFF: Regular highlight selection popup active.'
          );
        }}
        onNewContinuousExcerpt={() => {
          setActiveExcerptId(undefined);
          showToast('Ready for new continuous excerpt thread. Highlight any text to begin!');
        }}
        activeExcerptTitle={activeExcerpt?.title}
        currentPage={currentPage}
        totalPages={docMeta.totalPages}
        onPageChange={setCurrentPage}
        zoom={zoom}
        onZoomChange={setZoom}
        viewMode={viewMode}
        onViewModeChange={setViewMode}
        onOpenSearch={() => setIsSearchOpen(true)}
        onOpenNotionModal={() => setIsNotionModalOpen(true)}
        onQuickCopyNotion={handleQuickCopyNotion}
        onDownloadMarkdown={handleDownloadMarkdown}
        onDownloadCSV={handleDownloadCSV}
        onDownloadJSON={handleDownloadJSON}
        onRotatePage={() => showToast('Rotated page view 90°')}
        onToggleInvertDocument={() => setIsInvertedDocument(!isInvertedDocument)}
        isInvertedDocument={isInvertedDocument}
        onSaveAsPdf={handleSaveAsPdf}
      />

      {/* Workspace Body: Left Sidebar + PDF Canvas + Right Margin Notes */}
      <div className="flex-1 flex overflow-hidden relative">
        {/* Left Navigation Sidebar */}
        <LeftSidebar
          documentMeta={docMeta}
          totalPages={docMeta.totalPages}
          currentPage={currentPage}
          onSelectPage={setCurrentPage}
          excerpts={excerpts}
          isOpen={isLeftSidebarOpen}
          onToggleOpen={() => setIsLeftSidebarOpen(!isLeftSidebarOpen)}
        />

        {/* Central PDF Viewer */}
        {!currentDoc ? (
          <div className="flex-1 flex items-center justify-center bg-[var(--bg-app)] text-xs text-[var(--text-secondary)] p-8 text-center">
            {docStatus.error ? (
              <span className="text-red-600">Could not open the PDF: {docStatus.error}</span>
            ) : (
              <span className="animate-pulse">Loading PDF…</span>
            )}
          </div>
        ) : (
        <PdfViewer
          document={currentDoc}
          currentPage={currentPage}
          onPageChange={setCurrentPage}
          zoom={zoom}
          viewMode={viewMode}
          isInvertedDocument={isInvertedDocument}
          excerpts={excerpts}
          comments={comments}
          textBoxes={textBoxes}
          areas={[]}
          activeExcerpt={activeExcerpt}
          activeColor={activeColor}
          onColorChange={setActiveColor}
          isContinuousMode={isContinuousMode}
          activeTool={activeTool}
          onAppendSegmentToExcerpt={handleAppendSegment}
          onCreateNewExcerptWithSegment={handleCreateNewExcerpt}
          onSetActiveExcerpt={setActiveExcerptId}
          onAddComment={handleAddComment}
          onAddTextBox={handleAddTextBox}
          onUpdateTextBox={handleUpdateTextBox}
          onDeleteTextBox={handleDeleteTextBox}
        />
        )}

        {/* Right Margin Notes Gutter */}
        <MarginNotesPanel
          excerpts={excerpts}
          comments={comments}
          activeExcerptId={activeExcerptId}
          onSetActiveExcerpt={setActiveExcerptId}
          onUpdateExcerptNote={handleUpdateExcerptNote}
          onUpdateExcerptTitle={handleUpdateExcerptTitle}
          onAddExcerptTag={handleAddExcerptTag}
          onRemoveExcerptTag={handleRemoveExcerptTag}
          onRemoveSegment={handleRemoveSegment}
          onDeleteExcerpt={handleDeleteExcerpt}
          onAddComment={handleAddComment}
          onDeleteComment={handleDeleteComment}
          onToggleCommentResolved={handleToggleCommentResolved}
          onAddSubCommentToExcerpt={handleAddSubCommentToExcerpt}
          onDeleteSubCommentFromExcerpt={handleDeleteSubCommentFromExcerpt}
          onToggleSubCommentResolved={handleToggleSubCommentResolved}
          onUpdateExcerptPriority={handleUpdateExcerptPriority}
          onUpdateExcerptColor={handleUpdateExcerptColor}
          currentPage={currentPage}
          onJumpToPage={setCurrentPage}
          isOpen={isMarginNotesOpen}
          onToggleOpen={() => setIsMarginNotesOpen(!isMarginNotesOpen)}
          onManualSave={() => performSave(true)}
        />
      </div>

      {/* Notion Export Center Modal */}
      <NotionExportModal
        isOpen={isNotionModalOpen}
        onClose={() => setIsNotionModalOpen(false)}
        documentMeta={docMeta}
        excerpts={excerpts}
        comments={comments}
      />

      {/* Document Text Search Modal */}
      <SearchModal
        isOpen={isSearchOpen}
        onClose={() => setIsSearchOpen(false)}
        document={currentDoc}
        currentPage={currentPage}
        onJumpToPage={setCurrentPage}
      />

      {/* Windows Fluent Toast Notification Banner */}
      {toastMessage && (
        <div
          className="fixed bottom-4 right-4 z-50 bg-[var(--card-bg)] text-[var(--text-primary)] border border-[var(--border-strong)] shadow-xl rounded-lg px-3.5 py-2 text-xs flex items-center gap-2 animate-in fade-in slide-in-from-bottom-3 duration-200"
          role="status"
        >
          <span className="w-2 h-2 rounded-full bg-[var(--accent)] animate-ping" />
          <span>{toastMessage}</span>
        </div>
      )}
    </div>
  );
}

export default function App() {
  return (
    <AuthProvider>
      <AppContent />
    </AuthProvider>
  );
}
