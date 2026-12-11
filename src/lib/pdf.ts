import * as pdfjs from 'pdfjs-dist';
import type { PDFDocumentProxy } from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import { DocumentMeta } from '../types/pdf';

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

/** A PDF that is open in the viewer. */
export interface ViewerDocument {
  meta: DocumentMeta;
  pdf: PDFDocumentProxy;
  /** Plain text of each page (index 0 = page 1), used by search. */
  pageTexts: string[];
}

export type PdfSource = { url: string } | { data: ArrayBuffer };

export async function openPdf(source: PdfSource, meta: Omit<DocumentMeta, 'totalPages'>): Promise<ViewerDocument> {
  const task = pdfjs.getDocument(
    'url' in source
      ? { url: source.url }
      : { data: new Uint8Array(source.data) }
  );
  const pdf = await task.promise;
  const info = await pdf.getMetadata().catch(() => null);
  const infoDict = (info?.info ?? {}) as { Title?: string; Author?: string };

  const pageTexts = await Promise.all(
    Array.from({ length: pdf.numPages }, async (_, i) => {
      const page = await pdf.getPage(i + 1);
      const content = await page.getTextContent();
      return content.items
        .map(item => ('str' in item ? item.str + (item.hasEOL ? '\n' : '') : ''))
        .join('');
    })
  );

  return {
    pdf,
    pageTexts,
    meta: {
      ...meta,
      title: meta.title || infoDict.Title?.trim() || 'Untitled PDF',
      author: meta.author || infoDict.Author?.trim() || 'Unknown author',
      totalPages: pdf.numPages,
    },
  };
}

/** CSS pixels per PDF point at 100% zoom. */
export const CSS_UNITS = 96 / 72;
