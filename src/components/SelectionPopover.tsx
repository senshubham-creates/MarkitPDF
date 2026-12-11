import React from 'react';
import {
  Link2,
  Plus,
  Highlighter,
  Underline,
  Type,
  StickyNote,
  Copy,
  X
} from 'lucide-react';
import { ContinuousExcerpt, HighlightColor } from '../types/pdf';

interface SelectionPopoverProps {
  position: { x: number; y: number };
  selectedText: string;
  activeExcerpt?: ContinuousExcerpt;
  activeColor: HighlightColor;
  onColorChange: (color: HighlightColor) => void;
  onAppendToActiveExcerpt: () => void;
  onStartNewContinuousExcerpt: () => void;
  onStandaloneHighlight: () => void;
  onUnderline?: () => void;
  onAddTextBox?: () => void;
  onAddMarginNote: () => void;
  onClose: () => void;
}

const COLORS: { id: HighlightColor; short: string; label: string }[] = [
  { id: 'red', short: 'P1', label: 'P1 Critical' },
  { id: 'orange', short: 'P2', label: 'P2 Important' },
  { id: 'yellow', short: 'P3', label: 'P3 Standard' },
  { id: 'green', short: 'P4', label: 'P4 Review' },
];

export const SelectionPopover: React.FC<SelectionPopoverProps> = ({
  position,
  selectedText,
  activeExcerpt,
  activeColor,
  onColorChange,
  onAppendToActiveExcerpt,
  onStartNewContinuousExcerpt,
  onStandaloneHighlight,
  onUnderline,
  onAddTextBox,
  onAddMarginNote,
  onClose,
}) => {
  const handleCopy = () => {
    navigator.clipboard.writeText(selectedText);
    onClose();
  };

  return (
    <div
      className="fixed z-50 transform -translate-x-1/2 -translate-y-full -mt-2 bg-[var(--card-bg)] text-[var(--text-primary)] border border-[var(--border-subtle)] shadow-xl rounded-lg p-1.5 flex flex-col gap-1.5 min-w-[280px] max-w-[340px] animate-in fade-in zoom-in-95 duration-150 backdrop-blur-md"
      style={{
        left: `${position.x}px`,
        top: `${position.y}px`,
      }}
      role="dialog"
      aria-label="Text Selection Actions"
    >
      {/* Top Header: Truncated quote preview & close */}
      <div className="flex items-center justify-between text-[11px] text-[var(--text-secondary)] px-1 border-b border-[var(--border-subtle)] pb-1">
        <span className="truncate italic max-w-[240px]">"{selectedText.trim()}"</span>
        <button
          onClick={onClose}
          className="hover:text-[var(--text-primary)] p-0.5 rounded"
          aria-label="Close Popover"
        >
          <X className="w-3 h-3" />
        </button>
      </div>

      {/* Main actions: Highlight first, and focused so Enter highlights */}
      <div className="flex flex-col gap-0.5 text-xs">
        <button
          onClick={onStandaloneHighlight}
          autoFocus
          className="flex items-center gap-2 px-2 py-1.5 rounded-md bg-[var(--accent-light)] text-[var(--accent)] font-semibold hover:brightness-95 text-left transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)]"
        >
          <Highlighter className="w-3.5 h-3.5" />
          <span>Highlight</span>
        </button>

        {onUnderline && (
          <button
            onClick={onUnderline}
            className="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-black/5 dark:hover:bg-white/10 text-left transition-colors text-[var(--text-primary)]"
          >
            <Underline className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
            <span>Underline</span>
          </button>
        )}

        <button
          onClick={onAddMarginNote}
          className="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-black/5 dark:hover:bg-white/10 text-left transition-colors text-[var(--text-primary)]"
        >
          <StickyNote className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
          <span>Highlight and add a note</span>
        </button>

        {onAddTextBox && (
          <button
            onClick={onAddTextBox}
            className="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-black/5 dark:hover:bg-white/10 text-left transition-colors text-[var(--text-primary)]"
          >
            <Type className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
            <span>Add a comment box on the page</span>
          </button>
        )}
      </div>

      {/* Excerpt actions, kept apart so they're never the accidental default */}
      <div className="flex flex-col gap-0.5 text-xs pt-1 border-t border-[var(--border-subtle)]">
        {activeExcerpt ? (
          <button
            onClick={onAppendToActiveExcerpt}
            className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-md hover:bg-black/5 dark:hover:bg-white/10 text-left transition-colors text-[var(--text-primary)]"
            title={`Add this to "${activeExcerpt.title}"`}
          >
            <span className="flex items-center gap-2 min-w-0">
              <Link2 className="w-3.5 h-3.5 shrink-0 text-[var(--text-secondary)]" />
              <span className="truncate">
                Add to excerpt <span className="italic text-[var(--text-secondary)]">"{activeExcerpt.title}"</span>
              </span>
            </span>
            <span className="text-[11px] text-[var(--text-secondary)] shrink-0">part {activeExcerpt.segments.length + 1}</span>
          </button>
        ) : null}

        <button
          onClick={onStartNewContinuousExcerpt}
          className="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-black/5 dark:hover:bg-white/10 text-left transition-colors text-[var(--text-primary)]"
        >
          <Plus className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
          <span>Start a new excerpt</span>
        </button>
      </div>

      {/* Bottom Color Bar & Quick Copy */}
      <div className="flex items-center justify-between pt-1 border-t border-[var(--border-subtle)] px-1">
        <div className="flex items-center gap-1">
          {COLORS.map(c => (
            <button
              key={c.id}
              onClick={() => onColorChange(c.id)}
              className={`h-6 min-w-[1.75rem] px-1 rounded text-[11px] font-semibold text-zinc-900 transition-all highlight-${c.id} ${
                activeColor === c.id ? 'ring-2 ring-[var(--accent)]' : 'opacity-70 hover:opacity-100'
              }`}
              title={c.label}
              aria-label={c.label}
              aria-pressed={activeColor === c.id}
            >
              {c.short}
            </button>
          ))}
        </div>

        <button
          onClick={handleCopy}
          className="flex items-center gap-1 text-[11px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] px-1.5 py-0.5 rounded hover:bg-black/5 dark:hover:bg-white/10"
        >
          <Copy className="w-3 h-3" />
          <span>Copy</span>
        </button>
      </div>
    </div>
  );
};
