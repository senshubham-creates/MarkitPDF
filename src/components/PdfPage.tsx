import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { TextLayer } from 'pdfjs-dist';
import type { PDFDocumentProxy, PDFPageProxy, RenderTask } from 'pdfjs-dist';
import { Link2 } from 'lucide-react';
import { BoundingBox, HighlightColor } from '../types/pdf';
import { buildCharIndex, hitTest, locateText, rectsToPagePercent } from '../utils/textAnchor';

/** One highlight segment to draw on this page. */
export interface PageHighlight {
  excerptId: string;
  segmentId: string;
  title: string;
  text: string;
  color: HighlightColor;
  style: 'highlight' | 'underline';
  startOffset?: number;
  rects?: BoundingBox[];
  segmentIndex: number;
  totalSegments: number;
}

interface PdfPageProps {
  pdf: PDFDocumentProxy;
  pageNumber: number;
  /** CSS pixels per PDF point. */
  scale: number;
  highlights: PageHighlight[];
  emphasizedExcerptIds: (string | undefined | null)[];
  onHighlightClick: (excerptId: string) => void;
  onHighlightHover: (excerptId: string | null) => void;
  onMouseUp: () => void;
  onClick: (e: React.MouseEvent<HTMLDivElement>) => void;
  className?: string;
  children?: React.ReactNode;
}

/** Text nodes of a text layer, in document order. */
export function textLayerNodes(layer: HTMLElement): Text[] {
  const walker = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!(n.parentElement?.closest('.endOfContent'))) nodes.push(n as Text);
  }
  return nodes;
}

/**
 * One PDF page: a canvas for the graphics, a pdf.js text layer for selection,
 * and a highlight layer whose rects are computed from the text layer.
 * The canvas and text layer render only once the page scrolls near view.
 */
export const PdfPage: React.FC<PdfPageProps> = ({
  pdf,
  pageNumber,
  scale,
  highlights,
  emphasizedExcerptIds,
  onHighlightClick,
  onHighlightHover,
  onMouseUp,
  onClick,
  className = '',
  children,
}) => {
  const wrapperRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const textLayerRef = useRef<HTMLDivElement>(null);
  const [page, setPage] = useState<PDFPageProxy | null>(null);
  const [isNearView, setIsNearView] = useState(false);
  const [textLayerVersion, setTextLayerVersion] = useState(0);
  const [resolved, setResolved] = useState<{ h: PageHighlight; rects: BoundingBox[] }[]>([]);
  const [renderError, setRenderError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setPage(null);
    pdf.getPage(pageNumber).then(
      p => !cancelled && setPage(p),
      err => !cancelled && setRenderError(String(err?.message || err))
    );
    return () => {
      cancelled = true;
    };
  }, [pdf, pageNumber]);

  // Lazy rendering: only draw pages that are on or near the screen.
  useEffect(() => {
    const el = wrapperRef.current;
    if (!el) return;
    const io = new IntersectionObserver(entries => setIsNearView(entries.some(e => e.isIntersecting)), {
      rootMargin: '600px 0px',
    });
    io.observe(el);
    return () => io.disconnect();
  }, []);

  const viewport = page?.getViewport({ scale });
  // A4 placeholder until the page's real size is known.
  const width = viewport?.width ?? 595 * scale;
  const height = viewport?.height ?? 842 * scale;

  // Canvas + text layer.
  useEffect(() => {
    if (!page || !isNearView || !viewport) return;
    const canvas = canvasRef.current;
    const layerEl = textLayerRef.current;
    if (!canvas || !layerEl) return;

    const outputScale = window.devicePixelRatio || 1;
    canvas.width = Math.floor(viewport.width * outputScale);
    canvas.height = Math.floor(viewport.height * outputScale);
    canvas.style.width = `${viewport.width}px`;
    canvas.style.height = `${viewport.height}px`;

    let renderTask: RenderTask | null = page.render({
      canvas,
      viewport,
      transform: outputScale !== 1 ? [outputScale, 0, 0, outputScale, 0, 0] : undefined,
    });
    renderTask.promise.catch(err => {
      if (err?.name !== 'RenderingCancelledException') setRenderError(String(err?.message || err));
    });

    layerEl.replaceChildren();
    const textLayer = new TextLayer({
      textContentSource: page.streamTextContent(),
      container: layerEl,
      viewport,
    });
    let cancelled = false;
    textLayer.render().then(
      () => {
        if (cancelled) return;
        const end = document.createElement('div');
        end.className = 'endOfContent';
        layerEl.append(end);
        setTextLayerVersion(v => v + 1);
      },
      () => {}
    );

    return () => {
      cancelled = true;
      renderTask?.cancel();
      renderTask = null;
      textLayer.cancel();
    };
    // viewport is derived from page + scale
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page, scale, isNearView]);

  // Attach highlights to the rendered text layer.
  useLayoutEffect(() => {
    const layerEl = textLayerRef.current;
    const wrapper = wrapperRef.current;
    if (!layerEl || !wrapper) return;
    if (textLayerVersion === 0) {
      // Text layer not ready yet; highlights appear once it is.
      setResolved([]);
      return;
    }
    const nodes = textLayerNodes(layerEl);
    const index = buildCharIndex(nodes.map(n => n.data));
    const pageBox = wrapper.getBoundingClientRect();
    const next = highlights
      .map(h => {
        const span = locateText(index, h.text, h.startOffset);
        if (span) {
          const from = index.positions[span[0]];
          const to = index.positions[span[1] - 1];
          const range = document.createRange();
          range.setStart(nodes[from.node], from.offset);
          range.setEnd(nodes[to.node], to.offset + 1);
          const rects = rectsToPagePercent(Array.from(range.getClientRects()), pageBox);
          if (rects.length) return { h, rects };
        }
        // Stored rects are only a fallback for pages without a text layer (e.g. scans).
        // If the page has text but not this text, the highlight belongs elsewhere.
        return !index.stripped && h.rects?.length ? { h, rects: h.rects } : null;
      })
      .filter(Boolean) as { h: PageHighlight; rects: BoundingBox[] }[];
    setResolved(next);
  }, [highlights, textLayerVersion]);

  const pointInPage = (e: React.MouseEvent) => {
    const box = wrapperRef.current!.getBoundingClientRect();
    return { x: ((e.clientX - box.left) / box.width) * 100, y: ((e.clientY - box.top) / box.height) * 100 };
  };
  const highlightAt = (e: React.MouseEvent) => {
    const { x, y } = pointInPage(e);
    return resolved.find(r => hitTest(r.rects, x, y))?.h.excerptId ?? null;
  };

  const lastHover = useRef<string | null>(null);
  const handleMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const id = highlightAt(e);
    if (id !== lastHover.current) {
      lastHover.current = id;
      onHighlightHover(id);
    }
  };

  const handleClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed) {
      const id = highlightAt(e);
      if (id && !(e.target as HTMLElement).closest('textarea, button, input, select')) {
        onHighlightClick(id);
        return;
      }
    }
    onClick(e);
  };

  return (
    <div
      ref={wrapperRef}
      data-page-number={pageNumber}
      className={`pdf-page relative bg-white shadow-xl border border-[var(--border-subtle)] select-text ${className}`}
      style={
        {
          width,
          height,
          '--total-scale-factor': scale,
          '--scale-round-x': '1px',
          '--scale-round-y': '1px',
        } as React.CSSProperties
      }
      onMouseUp={onMouseUp}
      onMouseMove={handleMouseMove}
      onMouseLeave={() => {
        lastHover.current = null;
        onHighlightHover(null);
      }}
      onClick={handleClick}
    >
      <canvas ref={canvasRef} className="absolute inset-0 block" aria-hidden="true" />

      <div className="pdf-highlight-layer absolute inset-0 pointer-events-none" aria-hidden="true">
        {resolved.map(({ h, rects }) => {
          const emphasized = emphasizedExcerptIds.includes(h.excerptId);
          const last = rects[rects.length - 1];
          return (
            <React.Fragment key={h.segmentId}>
              {rects.map((r, i) => (
                <div
                  key={i}
                  className={`absolute ${
                    h.style === 'underline' ? `pdf-underline pdf-underline-${h.color}` : `pdf-highlight pdf-highlight-${h.color}`
                  } ${emphasized ? 'pdf-highlight-emphasized' : ''}`}
                  style={{ left: `${r.x}%`, top: `${r.y}%`, width: `${r.width}%`, height: `${r.height}%` }}
                />
              ))}
              {h.totalSegments > 1 && last && (
                <span
                  className="absolute inline-flex items-center gap-0.5 px-1 rounded text-[9px] font-mono font-bold bg-black/70 text-white select-none"
                  style={{ left: `${last.x + last.width}%`, top: `${last.y}%`, transform: 'translate(3px, -40%)' }}
                  title={`Continuous Excerpt: "${h.title}" (Part ${h.segmentIndex} of ${h.totalSegments})`}
                >
                  <Link2 className="w-2.5 h-2.5" />
                  {h.segmentIndex}/{h.totalSegments}
                </span>
              )}
            </React.Fragment>
          );
        })}
      </div>

      <div ref={textLayerRef} className="textLayer" />

      {renderError && (
        <div className="absolute inset-0 flex items-center justify-center text-xs text-red-600 p-6 text-center">
          Could not render page {pageNumber}: {renderError}
        </div>
      )}

      {children}
    </div>
  );
};
