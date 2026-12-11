import { DocumentMeta } from '../types/pdf';

/**
 * Sample PDFs bundled with the app (public/samples/). They are real PDF files,
 * rendered through pdf.js like any upload. Their text lives in
 * scripts/sample-content.ts; regenerate with `npx tsx scripts/generate-sample-pdfs.ts`.
 */
export interface SamplePdf {
  meta: DocumentMeta;
  url: string;
}

export const SAMPLE_PDFS: SamplePdf[] = [
  {
    meta: {
      id: 'doc-cognitive-ai',
      title: 'Architectures of Machine Cognition & Attention Systems',
      author: 'Dr. Katherine Vance & Dr. Julian Thorne (MIT CSAIL)',
      year: '2026',
      totalPages: 4,
      source: 'builtin',
      filename: 'doc-cognitive-ai.pdf',
    },
    url: '/samples/doc-cognitive-ai.pdf',
  },
  {
    meta: {
      id: 'doc-clean-architecture',
      title: 'The Pragmatic Architect: Systems That Endure',
      author: 'Elena Rostova, Principal Systems Engineer',
      year: '2025',
      totalPages: 3,
      source: 'builtin',
      filename: 'doc-clean-architecture.pdf',
    },
    url: '/samples/doc-clean-architecture.pdf',
  },
];

export const INITIAL_EXCERPTS = [
  {
    id: 'exc-demo-1',
    title: 'Sparse Cross-Attention & Memory Bandwidth',
    pageNumber: 1,
    color: 'yellow' as const,
    marginNote: 'Key architectural insight: quadratic scaling resolved through structured routing.',
    tags: ['Architecture', 'Performance', 'Deep Learning'],
    createdAt: new Date(Date.now() - 3600000).toISOString(),
    updatedAt: new Date(Date.now() - 1800000).toISOString(),
    spanSummary: 'Page 1 · 2 segments',
    segments: [
      {
        id: 'seg-demo-1a',
        pageNumber: 1,
        text: 'In classical transformer implementations, compute scales quadratically with sequence length, severely constraining memory bandwidth across long-context reasoning loops.',
        color: 'yellow' as const,
        createdAt: new Date(Date.now() - 3600000).toISOString(),
        startOffset: 0,
        endOffset: 169,
        sectionId: 'p1-s3',
      },
      {
        id: 'seg-demo-1b',
        pageNumber: 1,
        text: 'By pruning dormant activation pathways before matrix multiplication, execution latency drops by an order of magnitude without compromising token recall fidelity.',
        color: 'yellow' as const,
        createdAt: new Date(Date.now() - 1800000).toISOString(),
        startOffset: 65,
        endOffset: 228,
        sectionId: 'p1-s4',
      },
    ],
  },
  {
    id: 'exc-demo-2',
    title: 'Continuous Excerpt Literature Synthesis',
    pageNumber: 2,
    color: 'green' as const,
    marginNote: 'Supports why we built continuous excerpts! Disjoint highlights unified into one thought.',
    tags: ['Productivity', 'UX Research', 'Knowledge Graph'],
    createdAt: new Date(Date.now() - 900000).toISOString(),
    updatedAt: new Date(Date.now() - 300000).toISOString(),
    spanSummary: 'Page 2 · 2 segments',
    segments: [
      {
        id: 'seg-demo-2a',
        pageNumber: 2,
        text: 'Dual-tier memory networks mitigate this vulnerability by splitting state persistence into fast synaptic caches and slow declarative vector databases.',
        color: 'green' as const,
        createdAt: new Date(Date.now() - 900000).toISOString(),
        startOffset: 0,
        endOffset: 151,
        sectionId: 'p2-s3',
      },
      {
        id: 'seg-demo-2b',
        pageNumber: 2,
        text: 'Furthermore, human annotators working with continuous excerpt workflows report a 3.4x improvement in literature synthesis efficiency when disjoint textual highlights can be unified under a single semantic entity.',
        color: 'green' as const,
        createdAt: new Date(Date.now() - 300000).toISOString(),
        startOffset: 0,
        endOffset: 219,
        sectionId: 'p2-s6',
      },
    ],
  },
];

export const INITIAL_COMMENTS = [
  {
    id: 'com-1',
    excerptId: 'exc-demo-1',
    pageNumber: 1,
    yPosition: 28,
    author: 'Principal Architect',
    content: 'Verify benchmark results against FlashAttention-3 on H100 clusters.',
    createdAt: new Date(Date.now() - 3500000).toISOString(),
    type: 'todo' as const,
  },
  {
    id: 'com-2',
    pageNumber: 2,
    yPosition: 42,
    author: 'Research Team',
    content: 'Consider implementing semantic distillation as an asynchronous worker queue.',
    createdAt: new Date(Date.now() - 1200000).toISOString(),
    type: 'idea' as const,
  },
];
