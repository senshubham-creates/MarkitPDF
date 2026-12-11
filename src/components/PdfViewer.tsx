import React, { useMemo, useRef, useState } from 'react';
import {
  ActiveTool,
  AreaAnnotation,
  BoundingBox,
  ContinuousExcerpt,
  ExcerptSegment,
  HighlightColor,
  InPageTextBox,
  MarginComment,
} from '../types/pdf';
import { CSS_UNITS, ViewerDocument } from '../lib/pdf';
import { PageHighlight, PdfPage, textLayerNodes } from './PdfPage';
import { buildCharIndex, locateText, rectsToPagePercent, stripWhitespace, strippedOffsetAt } from '../utils/textAnchor';
import { SelectionPopover } from './SelectionPopover';
import { InPageCommentBox } from './InPageCommentBox';

interface PdfViewerProps {
  document: ViewerDocument;
  currentPage: number;
  onPageChange: (page: number) => void;
  zoom: number;
  viewMode: 'single' | 'continuous' | 'two-page';
  isInvertedDocument: boolean;
  excerpts: ContinuousExcerpt[];
  comments: MarginComment[];
  textBoxes?: InPageTextBox[];
  areas: AreaAnnotation[];
  activeExcerpt?: ContinuousExcerpt;
  activeColor: HighlightColor;
  onColorChange: (color: HighlightColor) => void;
  isContinuousMode: boolean;
  activeTool?: ActiveTool;
  onAppendSegmentToExcerpt: (excerptId: string, segment: NewSegment) => void;
  onCreateNewExcerptWithSegment: (segment: NewSegment & { color: HighlightColor }) => void;
  onSetActiveExcerpt: (id: string | undefined) => void;
  onAddComment: (comment: Omit<MarginComment, 'id' | 'createdAt'>) => void;
  onAddTextBox?: (box: Omit<InPageTextBox, 'id' | 'createdAt'>) => void;
  onUpdateTextBox?: (box: InPageTextBox) => void;
  onDeleteTextBox?: (id: string) => void;
}

/** A text selection turned into a highlight segment. Offsets count non-whitespace characters on the page. */
export interface NewSegment {
  text: string;
  pageNumber: number;
  startOffset?: number;
  endOffset?: number;
  sectionId?: string;
  rects?: BoundingBox[];
  style?: 'highlight' | 'underline';
}

export const PdfViewer: React.FC<PdfViewerProps> = ({
  document,
  currentPage,
  onPageChange,
  zoom,
  viewMode,
  isInvertedDocument,
  excerpts,
  comments,
  textBoxes = [],
  areas,
  activeExcerpt,
  activeColor,
  onColorChange,
  isContinuousMode,
  activeTool = 'highlight',
  onAppendSegmentToExcerpt,
  onCreateNewExcerptWithSegment,
  onSetActiveExcerpt,
  onAddComment,
  onAddTextBox,
  onUpdateTextBox,
  onDeleteTextBox,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const [popoverState, setPopoverState] = useState<{
    visible: boolean;
    x: number;
    y: number;
    text: string;
    pageNumber: number;
    startOffset?: number;
    endOffset?: number;
    sectionId?: string;
    rects?: BoundingBox[];
  }>({
    visible: false,
    x: 0,
    y: 0,
    text: '',
    pageNumber: 1,
  });

  const [hoveredExcerptId, setHoveredExcerptId] = useState<string | null>(null);

  // Handle text selection in the document
  const handleMouseUp = (pageNumber: number) => {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed) {
      return;
    }

    let text = selection.toString().trim();
    if (!text || text.length < 2) return;

    const range = selection.getRangeAt(0);
    const rect = range.getBoundingClientRect();
    const anchor = describeSelection(range, text, pageNumber);
    const { startOffset, endOffset, rects } = anchor;
    text = anchor.text;
    const sectionId = undefined;

    // If Continuous Mode is ON:
    // Automatically join the current continuous excerpt (or start one)!
    const segmentStyle: 'highlight' | 'underline' = activeTool === 'underline' ? 'underline' : 'highlight';

    if (isContinuousMode) {
      if (activeExcerpt) {
        onAppendSegmentToExcerpt(activeExcerpt.id, {
          text,
          pageNumber,
          startOffset,
          endOffset,
          sectionId,
          rects,
          style: segmentStyle,
        });
      } else {
        onCreateNewExcerptWithSegment({
          text,
          pageNumber,
          color: activeColor,
          startOffset,
          endOffset,
          sectionId,
          rects,
          style: segmentStyle,
        });
      }
      selection.removeAllRanges();
      setPopoverState(prev => ({ ...prev, visible: false }));
      return;
    }

    // If Continuous Mode is OFF, show the floating popover right above the selection
    setPopoverState({
      visible: true,
      x: rect.left + rect.width / 2,
      y: rect.top - 8,
      text,
      pageNumber,
      startOffset,
      endOffset,
      sectionId,
      rects,
    });
  };

  const handleAppendFromPopover = () => {
    if (!activeExcerpt) return;
    onAppendSegmentToExcerpt(activeExcerpt.id, {
      text: popoverState.text,
      pageNumber: popoverState.pageNumber,
      startOffset: popoverState.startOffset,
      endOffset: popoverState.endOffset,
      sectionId: popoverState.sectionId,
      rects: popoverState.rects,
    });
    setPopoverState(prev => ({ ...prev, visible: false }));
    window.getSelection()?.removeAllRanges();
  };

  const handleStartNewFromPopover = () => {
    onCreateNewExcerptWithSegment({
      text: popoverState.text,
      pageNumber: popoverState.pageNumber,
      color: activeColor,
      startOffset: popoverState.startOffset,
      endOffset: popoverState.endOffset,
      sectionId: popoverState.sectionId,
      rects: popoverState.rects,
    });
    setPopoverState(prev => ({ ...prev, visible: false }));
    window.getSelection()?.removeAllRanges();
  };

  const handleStandaloneHighlightFromPopover = () => {
    onCreateNewExcerptWithSegment({
      text: popoverState.text,
      pageNumber: popoverState.pageNumber,
      color: activeColor,
      startOffset: popoverState.startOffset,
      endOffset: popoverState.endOffset,
      sectionId: popoverState.sectionId,
      rects: popoverState.rects,
      style: 'highlight',
    });
    setPopoverState(prev => ({ ...prev, visible: false }));
    window.getSelection()?.removeAllRanges();
  };

  const handleUnderlineFromPopover = () => {
    onCreateNewExcerptWithSegment({
      text: popoverState.text,
      pageNumber: popoverState.pageNumber,
      color: activeColor,
      startOffset: popoverState.startOffset,
      endOffset: popoverState.endOffset,
      sectionId: popoverState.sectionId,
      rects: popoverState.rects,
      style: 'underline',
    });
    setPopoverState(prev => ({ ...prev, visible: false }));
    window.getSelection()?.removeAllRanges();
  };

  const handleAddTextBoxFromPopover = () => {
    if (onAddTextBox) {
      onAddTextBox({
        pageNumber: popoverState.pageNumber,
        x: 55,
        y: 20,
        text: `"${popoverState.text.substring(0, 80)}"`,
        isBold: false,
        isItalic: true,
        isUnderline: false,
        fontFamily: 'sans',
        fontSize: 'sm',
        color: '#1e1e1e',
        bgColor: '#fef9c3',
        borderColor: '#fde047',
      });
    }
    setPopoverState(prev => ({ ...prev, visible: false }));
    window.getSelection()?.removeAllRanges();
  };

  const handleAddMarginNoteFromPopover = () => {
    onCreateNewExcerptWithSegment({
      text: popoverState.text,
      pageNumber: popoverState.pageNumber,
      color: activeColor,
      startOffset: popoverState.startOffset,
      endOffset: popoverState.endOffset,
      sectionId: popoverState.sectionId,
      rects: popoverState.rects,
    });
    setPopoverState(prev => ({ ...prev, visible: false }));
    window.getSelection()?.removeAllRanges();
  };

  // Works out where a selection sits in the page's text layer, so the highlight
  // can be re-attached to the same text later, plus its rects as a fallback.
  function describeSelection(range: Range, selectedText: string, pageNumber: number) {
    let text = selectedText;
    const pageEl = containerRef.current?.querySelector<HTMLElement>(`[data-page-number="${pageNumber}"]`);
    const layer = pageEl?.querySelector<HTMLElement>('.textLayer');
    let startOffset: number | undefined;
    let endOffset: number | undefined;
    let rects: BoundingBox[] | undefined;
    if (pageEl && layer) {
      const nodes = textLayerNodes(layer);
      text = textLayerRangeText(range, nodes) || text;
      const texts = nodes.map(n => n.data);
      const startNode = nodes.indexOf(range.startContainer as Text);
      const needleLength = stripWhitespace(text).length;
      if (startNode !== -1) {
        startOffset = strippedOffsetAt(texts, startNode, range.startOffset);
        // Selection may start in whitespace; snap to where the text actually begins.
        const located = locateText(buildCharIndex(texts), text, startOffset);
        if (located) startOffset = located[0];
      } else {
        startOffset = locateText(buildCharIndex(texts), text)?.[0];
      }
      if (startOffset !== undefined) endOffset = startOffset + needleLength;
      const pageBox = pageEl.getBoundingClientRect();
      rects = rectsToPagePercent(
        Array.from(range.getClientRects()).filter(
          r => r.top >= pageBox.top - 1 && r.bottom <= pageBox.bottom + 1
        ),
        pageBox
      );
    }
    return { text, startOffset, endOffset, rects };
  }

  // Determine pages to display according to viewMode
  const totalPages = document.meta.totalPages;
  let pageNumbers: number[];
  if (viewMode === 'single') {
    pageNumbers = [Math.min(Math.max(1, currentPage), totalPages)];
  } else if (viewMode === 'two-page') {
    pageNumbers = [currentPage, currentPage + 1].filter(p => p >= 1 && p <= totalPages);
  } else {
    pageNumbers = Array.from({ length: totalPages }, (_, i) => i + 1);
  }

  // Highlights grouped by page. Memoized so hover changes don't re-anchor every page.
  const highlightsByPage = useMemo(() => {
    const map = new Map<number, PageHighlight[]>();
    excerpts.forEach(exc => {
      exc.segments.forEach((seg, sIdx) => {
        const list = map.get(seg.pageNumber) ?? [];
        list.push({
          excerptId: exc.id,
          segmentId: seg.id,
          title: exc.title,
          text: seg.text,
          color: exc.color,
          style: seg.style || 'highlight',
          startOffset: seg.startOffset,
          rects: seg.rects,
          segmentIndex: sIdx + 1,
          totalSegments: exc.segments.length,
        });
        map.set(seg.pageNumber, list);
      });
    });
    return map;
  }, [excerpts]);
  const noHighlights = useMemo<PageHighlight[]>(() => [], []);

  // Handle direct click on PDF page to place comment box
  const handlePageClick = (e: React.MouseEvent<HTMLDivElement>, pageNumber: number) => {
    if (activeTool !== 'text-box' || !onAddTextBox) return;
    const target = e.target as HTMLElement;
    if (target.closest('textarea, button, select, input, [role="button"], [title="Drag note across page"]')) {
      return;
    }
    const rect = e.currentTarget.getBoundingClientRect();
    const clickX = Math.round(((e.clientX - rect.left) / rect.width) * 100);
    const clickY = Math.round(((e.clientY - rect.top) / rect.height) * 100);

    onAddTextBox({
      pageNumber,
      x: Math.max(4, Math.min(68, clickX)),
      y: Math.max(4, Math.min(80, clickY)),
      text: '',
      isBold: false,
      isItalic: false,
      isUnderline: false,
      fontFamily: 'sans',
      fontSize: 'base',
      color: '#1e1e1e',
      bgColor: '#fef9c3', // Pale yellow default note
      borderColor: '#fde047',
    });
  };

  const scale = zoom * CSS_UNITS;

  return (
    <div
      ref={containerRef}
      className={`flex-1 overflow-auto bg-[var(--bg-app)] p-4 sm:p-8 flex items-start transition-colors relative ${
        isInvertedDocument ? 'invert contrast-125' : ''
      }`}
      aria-label="PDF Document Canvas"
    >
      {/* Floating Selection Popover */}
      {popoverState.visible && (
        <SelectionPopover
          position={{ x: popoverState.x, y: popoverState.y }}
          selectedText={popoverState.text}
          activeExcerpt={activeExcerpt}
          activeColor={activeColor}
          onColorChange={onColorChange}
          onAppendToActiveExcerpt={handleAppendFromPopover}
          onStartNewContinuousExcerpt={handleStartNewFromPopover}
          onStandaloneHighlight={handleStandaloneHighlightFromPopover}
          onUnderline={handleUnderlineFromPopover}
          onAddTextBox={handleAddTextBoxFromPopover}
          onAddMarginNote={handleAddMarginNoteFromPopover}
          onClose={() => setPopoverState(prev => ({ ...prev, visible: false }))}
        />
      )}

      {/* Pages Container */}
      <div
        className={`flex ${
          viewMode === 'two-page' ? 'flex-row gap-6' : 'flex-col gap-8'
        } items-center mx-auto`}
      >
        {pageNumbers.map(pageNumber => (
          <div key={pageNumber} className="flex flex-col items-center gap-1.5">
            <PdfPage
              pdf={document.pdf}
              pageNumber={pageNumber}
              scale={scale}
              highlights={highlightsByPage.get(pageNumber) ?? noHighlights}
              emphasizedExcerptIds={[hoveredExcerptId, activeExcerpt?.id]}
              onHighlightClick={onSetActiveExcerpt}
              onHighlightHover={setHoveredExcerptId}
              onMouseUp={() => handleMouseUp(pageNumber)}
              onClick={e => handlePageClick(e, pageNumber)}
              className={`rounded-sm ${activeTool === 'text-box' ? 'cursor-crosshair ring-2 ring-[var(--accent)]/30' : ''}`}
            >
              {/* In-Page Text Boxes / Comment Boxes directly on the PDF */}
              {textBoxes
                .filter(tb => tb.pageNumber === pageNumber)
                .map(box => (
                  <InPageCommentBox
                    key={box.id}
                    box={box}
                    onUpdate={onUpdateTextBox || (() => {})}
                    onDelete={onDeleteTextBox || (() => {})}
                  />
                ))}
            </PdfPage>
            <span className="text-[10px] text-[var(--text-secondary)] select-none no-print">
              Page {pageNumber} of {totalPages}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
};

/**
 * Text of a selection inside a pdf.js text layer. Range.toString() runs lines
 * together ("over" + "the" -> "overthe") because line ends are <br> elements,
 * so put a space wherever a line break sits between two text spans.
 */
function textLayerRangeText(range: Range, nodes: Text[]): string {
  let out = '';
  let prev: Text | null = null;
  for (const node of nodes) {
    if (!range.intersectsNode(node)) continue;
    const start = node === range.startContainer ? range.startOffset : 0;
    const end = node === range.endContainer ? range.endOffset : node.data.length;
    if (prev) {
      let sib = prev.parentElement?.nextSibling ?? null;
      let lineBreak = false;
      while (sib && sib !== node.parentElement) {
        if (sib.nodeName === 'BR') lineBreak = true;
        sib = sib.nextSibling;
      }
      if (lineBreak && !/\s$/.test(out)) out += ' ';
    }
    out += node.data.slice(start, end);
    prev = node;
  }
  return out.replace(/\s+/g, ' ').trim();
}
