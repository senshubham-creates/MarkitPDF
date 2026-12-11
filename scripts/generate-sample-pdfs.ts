// Builds the sample PDFs in public/samples/ from scripts/sample-content.ts.
// Run: npx tsx scripts/generate-sample-pdfs.ts
import { writeFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { buildTextPdf, TextBlock } from '../src/utils/textToPdf';
import { SAMPLE_SOURCES } from './sample-content';

const outDir = path.resolve(import.meta.dirname, '../public/samples');
mkdirSync(outDir, { recursive: true });

for (const doc of SAMPLE_SOURCES) {
  const blocks: TextBlock[] = doc.pages.flatMap(page =>
    page.sections.map((s, i) => ({ type: s.type, content: s.content, pageBreakBefore: i === 0 }))
  );
  const bytes = buildTextPdf({ title: doc.meta.title, author: doc.meta.author, blocks });
  const file = path.join(outDir, `${doc.meta.id}.pdf`);
  writeFileSync(file, Buffer.from(bytes));
  console.log(`wrote ${path.relative(process.cwd(), file)} (${bytes.byteLength} bytes)`);
}
