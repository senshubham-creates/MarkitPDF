import React from 'react';
import {
  Highlighter,
  Link2,
  StickyNote,
  Scan,
  ZoomIn,
  ZoomOut,
  Maximize,
  ChevronLeft,
  ChevronRight,
  Search,
  Download,
  Copy,
  RotateCw,
  Columns,
  BookOpen,
  FileCheck,
  PlusCircle,
  FileDown,
  Type,
  Printer,
  Underline
} from 'lucide-react';
import { ActiveTool, HighlightColor, ThemeMode } from '../types/pdf';

export type RibbonTab = 'home' | 'view' | 'notion';

interface CommandRibbonProps {
  activeTab: RibbonTab;
  onTabChange: (tab: RibbonTab) => void;
  activeTool: ActiveTool;
  onToolChange: (tool: ActiveTool) => void;
  activeColor: HighlightColor;
  onColorChange: (color: HighlightColor) => void;
  theme: ThemeMode;
  onThemeChange: (theme: ThemeMode) => void;
  isContinuousMode: boolean;
  onToggleContinuousMode: () => void;
  onNewContinuousExcerpt: () => void;
  activeExcerptTitle?: string;
  currentPage: number;
  totalPages: number;
  onPageChange: (page: number) => void;
  zoom: number;
  onZoomChange: (zoom: number) => void;
  viewMode: 'single' | 'continuous' | 'two-page';
  onViewModeChange: (mode: 'single' | 'continuous' | 'two-page') => void;
  onOpenSearch: () => void;
  onOpenNotionModal: () => void;
  onQuickCopyNotion: () => void;
  onDownloadMarkdown: () => void;
  onDownloadCSV: () => void;
  onDownloadJSON: () => void;
  onRotatePage: () => void;
  onToggleInvertDocument: () => void;
  isInvertedDocument: boolean;
  onSaveAsPdf: () => void;
}

// One colour per priority level, matching the P1-P4 filters in the notes panel.
const COLOR_MAP: { id: HighlightColor; short: string; label: string; bg: string; border: string }[] = [
  { id: 'red', short: 'P1', label: 'P1 Critical', bg: '#fecaca', border: '#ef4444' },
  { id: 'orange', short: 'P2', label: 'P2 Important', bg: '#fed7aa', border: '#f97316' },
  { id: 'yellow', short: 'P3', label: 'P3 Standard', bg: '#fef08a', border: '#ca8a04' },
  { id: 'green', short: 'P4', label: 'P4 Review', bg: '#bbf7d0', border: '#16a34a' },
];

const TOOLS: { id: ActiveTool; label: string; title: string; Icon: React.ComponentType<{ className?: string }> }[] = [
  { id: 'highlight', label: 'Highlight', title: 'Highlight text in the selected priority colour', Icon: Highlighter },
  { id: 'underline', label: 'Underline', title: 'Underline text in the selected priority colour', Icon: Underline },
  { id: 'text-box', label: 'Text', title: 'Add a text or comment box on the page', Icon: Type },
  { id: 'margin-note', label: 'Note', title: 'Add a margin note', Icon: StickyNote },
  { id: 'area', label: 'Box', title: 'Draw a box around an area of the page', Icon: Scan },
];

export const CommandRibbon: React.FC<CommandRibbonProps> = ({
  activeTab,
  onTabChange,
  activeTool,
  onToolChange,
  activeColor,
  onColorChange,
  theme,
  onThemeChange,
  isContinuousMode,
  onToggleContinuousMode,
  onNewContinuousExcerpt,
  activeExcerptTitle,
  currentPage,
  totalPages,
  onPageChange,
  zoom,
  onZoomChange,
  viewMode,
  onViewModeChange,
  onOpenSearch,
  onOpenNotionModal,
  onQuickCopyNotion,
  onDownloadMarkdown,
  onDownloadCSV,
  onDownloadJSON,
  onRotatePage,
  onToggleInvertDocument,
  isInvertedDocument,
  onSaveAsPdf,
}) => {
  return (
    <nav
      className={`border-b border-[var(--border-subtle)] text-[var(--text-primary)] transition-colors select-none ${
        theme === 'macos-glass'
          ? 'bg-white/40 backdrop-blur-2xl border-white/50 shadow-xs'
          : 'bg-[var(--bg-ribbon)]'
      }`}
      aria-label="Ribbon Navigation"
    >
      {/* Top Ribbon Tabs - Styled as Liquid Glass Pill in macOS theme */}
      <div className={`flex items-center gap-1 text-xs ${
        theme === 'macos-glass'
          ? 'px-3 pt-1.5'
          : 'px-3 pt-1 border-b border-[var(--border-subtle)]'
      }`}>
        <div className={`flex items-center gap-1 ${
          theme === 'macos-glass'
            ? 'liquid-glass-pill p-0.5 border border-white/70 shadow-xs'
            : ''
        }`}>
          <button
            onClick={() => onTabChange('home')}
            className={`px-3 py-1 font-medium transition-all rounded-full ${
              theme === 'macos-glass'
                ? activeTab === 'home'
                  ? 'liquid-glass-tab-active bg-white text-zinc-900 font-semibold shadow-xs'
                  : 'text-zinc-600 hover:text-black'
                : activeTab === 'home'
                  ? 'border-b-2 border-[var(--accent)] text-[var(--accent)] font-semibold rounded-none'
                  : 'border-b-2 border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)] rounded-none'
            }`}
          >
            Home
          </button>
          <button
            onClick={() => onTabChange('view')}
            className={`px-3 py-1 font-medium transition-all rounded-full ${
              theme === 'macos-glass'
                ? activeTab === 'view'
                  ? 'liquid-glass-tab-active bg-white text-zinc-900 font-semibold shadow-xs'
                  : 'text-zinc-600 hover:text-black'
                : activeTab === 'view'
                  ? 'border-b-2 border-[var(--accent)] text-[var(--accent)] font-semibold rounded-none'
                  : 'border-b-2 border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)] rounded-none'
            }`}
          >
            View & Layout
          </button>
          <button
            onClick={() => onTabChange('notion')}
            className={`px-3 py-1 font-medium transition-all rounded-full flex items-center gap-1.5 ${
              theme === 'macos-glass'
                ? activeTab === 'notion'
                  ? 'liquid-glass-tab-active bg-white text-zinc-900 font-semibold shadow-xs'
                  : 'text-zinc-600 hover:text-black'
                : activeTab === 'notion'
                  ? 'border-b-2 border-[var(--accent)] text-[var(--accent)] font-semibold rounded-none'
                  : 'border-b-2 border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)] rounded-none'
            }`}
          >
            <span className="w-2 h-2 rounded-full bg-emerald-500" />
            <span>Notion Export</span>
          </button>
        </div>
      </div>

      {/* Ribbon Command Strip */}
      <div className="px-3 py-1.5 flex items-center justify-between gap-3 overflow-x-auto min-h-[52px]">
        {/* TAB: HOME */}
        {activeTab === 'home' && (
          <div className="flex items-center gap-3">
            {/* Annotation tools */}
            <div className="flex items-center gap-0.5" role="toolbar" aria-label="Annotation tools">
              {TOOLS.map(({ id, label, title, Icon }) => {
                const isActive = activeTool === id || (id === 'highlight' && activeTool === 'continuous');
                return (
                  <button
                    key={id}
                    onClick={() => onToolChange(id)}
                    className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded text-xs whitespace-nowrap transition-colors ${
                      isActive
                        ? 'bg-[var(--accent-light)] text-[var(--accent)] font-semibold'
                        : 'hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-primary)]'
                    }`}
                    aria-pressed={isActive}
                    title={title}
                  >
                    <Icon className="w-4 h-4" />
                    <span>{label}</span>
                  </button>
                );
              })}
            </div>

            {/* Continuous highlighting: a quiet switch, not a headline button */}
            <div className="flex items-center gap-1">
              <button
                onClick={onToggleContinuousMode}
                role="switch"
                aria-checked={isContinuousMode}
                className="flex items-center gap-2 px-2 py-1.5 rounded text-xs whitespace-nowrap text-[var(--text-primary)] hover:bg-black/5 dark:hover:bg-white/5"
                title="Join highlights into one excerpt. Highlights with gaps between them are joined with [...]"
              >
                <span
                  className={`relative inline-block w-7 h-4 rounded-full transition-colors ${
                    isContinuousMode ? 'bg-[var(--accent)]' : 'bg-black/20 dark:bg-white/25'
                  }`}
                  aria-hidden="true"
                >
                  <span
                    className={`absolute top-0.5 left-0.5 w-3 h-3 rounded-full bg-white shadow-xs transition-transform ${
                      isContinuousMode ? 'translate-x-3' : ''
                    }`}
                  />
                </span>
                <span>Join highlights</span>
              </button>
              {isContinuousMode && (
                <button
                  onClick={onNewContinuousExcerpt}
                  className="flex items-center gap-1 px-2 py-1.5 rounded text-xs whitespace-nowrap text-[var(--accent)] hover:bg-black/5 dark:hover:bg-white/5"
                  title="Start a new excerpt, so the next highlight doesn't join the current one"
                >
                  <PlusCircle className="w-3.5 h-3.5" />
                  <span>New excerpt</span>
                </button>
              )}
            </div>

            <div className="h-6 w-px bg-[var(--border-subtle)]" />

            {/* Priority colours, labelled so colour isn't the only cue */}
            <div className="flex items-center gap-1" role="radiogroup" aria-label="Priority">
              {COLOR_MAP.map(c => {
                const isActive = activeColor === c.id;
                return (
                  <button
                    key={c.id}
                    onClick={() => onColorChange(c.id)}
                    role="radio"
                    aria-checked={isActive}
                    style={{ backgroundColor: c.bg, borderColor: isActive ? c.border : 'transparent' }}
                    className={`h-7 min-w-[2rem] px-1.5 rounded-md border-2 text-[12px] font-semibold text-zinc-900 transition-all ${
                      isActive ? 'shadow-xs' : 'opacity-70 hover:opacity-100'
                    }`}
                    title={c.label}
                    aria-label={c.label}
                  >
                    {c.short}
                  </button>
                );
              })}
              <span className="ml-1 text-xs text-[var(--text-secondary)] whitespace-nowrap">
                {COLOR_MAP.find(c => c.id === activeColor)?.label.replace(/^P\d /, '') ?? ''}
              </span>
            </div>

            <div className="h-6 w-px bg-[var(--border-subtle)]" />

            <button
              onClick={onOpenSearch}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded text-xs whitespace-nowrap hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-primary)]"
              title="Search in PDF (Ctrl+F)"
            >
              <Search className="w-4 h-4 text-[var(--text-secondary)]" />
              <span>Search</span>
            </button>

            {/* The one primary action */}
            <button
              onClick={onSaveAsPdf}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-semibold whitespace-nowrap bg-[var(--accent)] text-white hover:opacity-90 shadow-xs transition-all shrink-0"
              title="Save a PDF with your highlights and notes in it"
            >
              <Printer className="w-3.5 h-3.5" />
              <span>Save As PDF</span>
            </button>
          </div>
        )}

        {/* TAB: VIEW */}
        {activeTab === 'view' && (
          <div className="flex items-center gap-3">
            {/* View Mode */}
            <div className="flex items-center gap-1 p-0.5 rounded bg-black/5 dark:bg-white/5">
              <button
                onClick={() => onViewModeChange('single')}
                className={`px-2.5 py-1 rounded text-xs flex items-center gap-1 ${
                  viewMode === 'single' ? 'bg-white dark:bg-black/40 text-[var(--accent)] font-semibold shadow-xs' : 'text-[var(--text-secondary)]'
                }`}
              >
                <BookOpen className="w-3.5 h-3.5" />
                <span>Single Page</span>
              </button>
              <button
                onClick={() => onViewModeChange('continuous')}
                className={`px-2.5 py-1 rounded text-xs flex items-center gap-1 ${
                  viewMode === 'continuous' ? 'bg-white dark:bg-black/40 text-[var(--accent)] font-semibold shadow-xs' : 'text-[var(--text-secondary)]'
                }`}
              >
                <FileCheck className="w-3.5 h-3.5" />
                <span>Continuous Scroll</span>
              </button>
              <button
                onClick={() => onViewModeChange('two-page')}
                className={`px-2.5 py-1 rounded text-xs flex items-center gap-1 ${
                  viewMode === 'two-page' ? 'bg-white dark:bg-black/40 text-[var(--accent)] font-semibold shadow-xs' : 'text-[var(--text-secondary)]'
                }`}
              >
                <Columns className="w-3.5 h-3.5" />
                <span>2-Page Spread</span>
              </button>
            </div>

            <div className="h-6 w-px bg-[var(--border-subtle)]" />

            {/* Zoom presets */}
            <div className="flex items-center gap-1">
              <button
                onClick={() => onZoomChange(Math.max(0.5, zoom - 0.15))}
                className="p-1 rounded hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-secondary)]"
                title="Zoom Out"
              >
                <ZoomOut className="w-4 h-4" />
              </button>

              <span className="text-xs font-mono w-12 text-center text-[var(--text-primary)]">
                {Math.round(zoom * 100)}%
              </span>

              <button
                onClick={() => onZoomChange(Math.min(2.5, zoom + 0.15))}
                className="p-1 rounded hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-secondary)]"
                title="Zoom In"
              >
                <ZoomIn className="w-4 h-4" />
              </button>

              <button
                onClick={() => onZoomChange(1.0)}
                className="px-2 py-0.5 rounded text-xs hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-secondary)]"
              >
                100%
              </button>
              <button
                onClick={() => onZoomChange(1.35)}
                className="px-2 py-0.5 rounded text-xs hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-secondary)]"
              >
                Fit Width
              </button>
            </div>

            <div className="h-6 w-px bg-[var(--border-subtle)]" />

            {/* Rotate & Document Filter */}
            <div className="flex items-center gap-2">
              <button
                onClick={onRotatePage}
                className="flex items-center gap-1 px-2 py-1 rounded text-xs hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-secondary)]"
                title="Rotate 90°"
              >
                <RotateCw className="w-3.5 h-3.5" />
                <span>Rotate</span>
              </button>

              <button
                onClick={onToggleInvertDocument}
                className={`flex items-center gap-1 px-2 py-1 rounded text-xs border ${
                  isInvertedDocument
                    ? 'border-[var(--accent)] text-[var(--accent)] font-semibold'
                    : 'border-[var(--border-subtle)] text-[var(--text-secondary)]'
                }`}
                title="Inverts page canvas for night reading"
              >
                <span>Night Page Filter: {isInvertedDocument ? 'ON' : 'OFF'}</span>
              </button>
            </div>

            <div className="h-6 w-px bg-[var(--border-subtle)]" />

            {/* Quick One-Click Theme Switcher */}
            <div className="flex items-center gap-1 p-0.5 rounded bg-black/5 dark:bg-white/5">
              <span className="text-[11px] text-[var(--text-secondary)] px-1 font-medium">Theme:</span>
              <button
                onClick={() => onThemeChange('win11-light')}
                className={`px-2 py-0.5 rounded text-xs flex items-center gap-1 transition-all ${
                  theme === 'win11-light' ? 'bg-white text-slate-900 font-semibold shadow-xs ring-1 ring-black/10' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
                title="Standard Light Theme"
              >
                <span>🪟 Light</span>
              </button>
              <button
                onClick={() => onThemeChange('win11-dark')}
                className={`px-2 py-0.5 rounded text-xs flex items-center gap-1 transition-all ${
                  theme === 'win11-dark' ? 'bg-zinc-800 text-white font-semibold shadow-xs ring-1 ring-white/20' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
                title="Dark Theme for Low-Light Viewing"
              >
                <span>🌙 Dark</span>
              </button>
              <button
                onClick={() => onThemeChange('sepia')}
                className={`px-2 py-0.5 rounded text-xs flex items-center gap-1 transition-all ${
                  theme === 'sepia' ? 'bg-[#fbf5e6] text-[#382e25] font-semibold shadow-xs ring-1 ring-amber-900/20' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
                title="Warm Sepia for Traditional Reading"
              >
                <span>📜 Sepia</span>
              </button>
              <button
                onClick={() => onThemeChange('nord')}
                className={`px-2 py-0.5 rounded text-xs flex items-center gap-1 transition-all ${
                  theme === 'nord' ? 'bg-[#2e3440] text-[#88c0d0] font-semibold shadow-xs ring-1 ring-cyan-500/30' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
                title="Nord Theme"
              >
                <span>❄️ Nord</span>
              </button>
              <button
                onClick={() => onThemeChange('macos-glass')}
                className={`px-2 py-0.5 rounded text-xs flex items-center gap-1 transition-all ${
                  theme === 'macos-glass' ? 'bg-white/90 text-[#0071e3] font-semibold shadow-xs ring-1 ring-blue-500/30' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
                title="macOS Liquid Glass Theme"
              >
                <span>💎 Glass</span>
              </button>
            </div>
          </div>
        )}

        {/* TAB: NOTION EXPORT */}
        {activeTab === 'notion' && (
          <div className="flex items-center gap-3">
            <button
              onClick={onQuickCopyNotion}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-semibold bg-emerald-600 text-white hover:bg-emerald-700 shadow-xs transition-colors"
              title="Copies formatted Notion Callouts, Quotes, and Excerpts to clipboard. Ready to paste directly into Notion!"
            >
              <Copy className="w-3.5 h-3.5" />
              <span>Copy for Notion (Paste Ready)</span>
            </button>

            <button
              onClick={onDownloadMarkdown}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium bg-[var(--card-bg)] border border-[var(--border-subtle)] hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-primary)] transition-colors"
              title="Download .md file formatted for Notion's native importer"
            >
              <FileDown className="w-3.5 h-3.5 text-[var(--accent)]" />
              <span>Download Notion .md</span>
            </button>

            <button
              onClick={onDownloadCSV}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium bg-[var(--card-bg)] border border-[var(--border-subtle)] hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-primary)] transition-colors"
              title="Download CSV formatted for Notion Databases"
            >
              <Download className="w-3.5 h-3.5 text-blue-500" />
              <span>Download Notion DB (.csv)</span>
            </button>

            <button
              onClick={onDownloadJSON}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-md text-xs font-medium bg-[var(--card-bg)] border border-[var(--border-subtle)] hover:bg-black/5 dark:hover:bg-white/5 text-[var(--text-secondary)] transition-colors"
              title="Official Notion Block Objects JSON format"
            >
              <span>Notion API (.json)</span>
            </button>

            <div className="h-6 w-px bg-[var(--border-subtle)]" />

            <button
              onClick={onOpenNotionModal}
              className="flex items-center gap-1 px-2.5 py-1.5 rounded text-xs text-[var(--accent)] hover:underline font-medium"
            >
              <Maximize className="w-3.5 h-3.5" />
              <span>Open Notion Export Center</span>
            </button>
          </div>
        )}

        {/* Global Page Navigator (Right side of ribbon) */}
        <div className="flex items-center gap-1 text-xs shrink-0 pl-2 border-l border-[var(--border-subtle)]">
          <button
            onClick={() => onPageChange(Math.max(1, currentPage - 1))}
            disabled={currentPage <= 1}
            className="p-1 rounded hover:bg-black/5 dark:hover:bg-white/5 disabled:opacity-30 disabled:hover:bg-transparent"
            title="Previous Page"
            aria-label="Previous Page"
          >
            <ChevronLeft className="w-4 h-4" />
          </button>

          <div className="flex items-center gap-1 font-mono text-[11px] px-1">
            <span className="font-semibold text-[var(--text-primary)]">{currentPage}</span>
            <span className="text-[var(--text-secondary)]">/</span>
            <span className="text-[var(--text-secondary)]">{totalPages}</span>
          </div>

          <button
            onClick={() => onPageChange(Math.min(totalPages, currentPage + 1))}
            disabled={currentPage >= totalPages}
            className="p-1 rounded hover:bg-black/5 dark:hover:bg-white/5 disabled:opacity-30 disabled:hover:bg-transparent"
            title="Next Page"
            aria-label="Next Page"
          >
            <ChevronRight className="w-4 h-4" />
          </button>
        </div>
      </div>
    </nav>
  );
};
