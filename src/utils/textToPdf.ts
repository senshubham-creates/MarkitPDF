import { jsPDF } from 'jspdf';

/**
 * A block of text to lay out in a generated PDF.
 * `pageBreakBefore` forces the block onto a fresh page, so callers can keep
 * page numbers stable (the bundled sample relies on this so its demo
 * highlights stay on the right page).
 */
export interface TextBlock {
  type: 'heading' | 'subheading' | 'paragraph' | 'quote' | 'bullet_list' | 'callout';
  content: string | string[];
  pageBreakBefore?: boolean;
}

export interface TextPdfOptions {
  title: string;
  author?: string;
  blocks: TextBlock[];
}

const MARGIN = 64;
const STYLE: Record<TextBlock['type'], { size: number; font: 'normal' | 'bold' | 'italic'; gapAfter: number }> = {
  heading: { size: 18, font: 'bold', gapAfter: 14 },
  subheading: { size: 13, font: 'bold', gapAfter: 8 },
  paragraph: { size: 10.5, font: 'normal', gapAfter: 10 },
  quote: { size: 10.5, font: 'italic', gapAfter: 10 },
  bullet_list: { size: 10.5, font: 'normal', gapAfter: 10 },
  callout: { size: 10.5, font: 'normal', gapAfter: 10 },
};

/**
 * Lays plain text out as a real, selectable PDF (A4, Helvetica).
 * Used to build the bundled sample PDF and to turn uploaded .txt/.md files
 * into PDFs so every document goes through the same pdf.js viewer.
 */
export function buildTextPdf({ title, author, blocks }: TextPdfOptions): ArrayBuffer {
  const doc = new jsPDF({ unit: 'pt', format: 'a4' });
  doc.setProperties({ title, author: author || '', creator: 'MarkitPDF' });

  const pageWidth = doc.internal.pageSize.getWidth();
  const pageHeight = doc.internal.pageSize.getHeight();
  const textWidth = pageWidth - MARGIN * 2;
  let y = MARGIN;
  let firstBlock = true;

  const newPage = () => {
    doc.addPage('a4', 'portrait');
    y = MARGIN;
  };

  const writeLines = (lines: string[], x: number, size: number) => {
    const lineHeight = size * 1.45;
    for (const line of lines) {
      if (y + lineHeight > pageHeight - MARGIN) newPage();
      doc.text(line, x, y + size);
      y += lineHeight;
    }
  };

  for (const block of blocks) {
    if (block.pageBreakBefore && !firstBlock) newPage();
    firstBlock = false;

    const style = STYLE[block.type];
    doc.setFont('helvetica', style.font);
    doc.setFontSize(style.size);

    if (block.type === 'bullet_list') {
      const items = Array.isArray(block.content) ? block.content : [block.content];
      for (const item of items) {
        const lines = doc.splitTextToSize(item, textWidth - 16) as string[];
        if (y + style.size * 1.45 > pageHeight - MARGIN) newPage();
        doc.text('•', MARGIN + 2, y + style.size);
        writeLines(lines, MARGIN + 16, style.size);
        y += 2;
      }
    } else {
      const text = Array.isArray(block.content) ? block.content.join(' ') : block.content;
      const indent = block.type === 'quote' || block.type === 'callout' ? 16 : 0;
      const lines = doc.splitTextToSize(text, textWidth - indent) as string[];
      writeLines(lines, MARGIN + indent, style.size);
    }
    y += style.gapAfter;
  }

  return doc.output('arraybuffer');
}

/** Splits free text into paragraphs and guesses which short lines are headings. */
export function plainTextToBlocks(text: string): TextBlock[] {
  return text
    .split(/\n\s*\n/)
    .map(p => p.trim())
    .filter(Boolean)
    .map(p => {
      const cleaned = p.replace(/^#+\s*/, '');
      const isHeading = /^#+\s/.test(p) || (p.length < 60 && !/[.!?:]$/.test(p) && !p.includes('\n'));
      return { type: isHeading ? 'subheading' : 'paragraph', content: cleaned.replace(/\s*\n\s*/g, ' ') } as TextBlock;
    });
}
