//! PDF access through PDFium (the PDF engine used by Chrome).
//!
//! PDFium ships as a separate library file next to the app: `pdfium.dll` on
//! Windows, `libpdfium.dylib` on macOS (`libpdfium.so` on Linux).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{Context, Result, anyhow};
use pdfium_render::prelude::*;

use crate::model::PageRect;
use crate::selection::CharBox;

static PDFIUM: OnceLock<std::result::Result<Pdfium, String>> = OnceLock::new();

/// Places to look for the PDFium library, most specific first.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(p) = std::env::var("MARKITPDF_PDFIUM_DIR") {
        dirs.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.to_path_buf());
        // Inside a macOS .app bundle: Contents/MacOS/<exe> -> Contents/Frameworks.
        dirs.push(dir.join("../Frameworks"));
        dirs.push(dir.join("../Resources"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        // Where scripts/fetch-pdfium puts it during development.
        dirs.push(cwd.join("pdfium/bin"));
        dirs.push(cwd.join("pdfium/lib"));
        dirs.push(cwd);
    }
    dirs
}

/// The shared PDFium instance, loaded on first use.
pub fn pdfium() -> Result<&'static Pdfium> {
    PDFIUM
        .get_or_init(|| {
            let mut tried = Vec::new();
            for dir in candidate_dirs() {
                let path = Pdfium::pdfium_platform_library_name_at_path(&dir);
                if path.exists() {
                    match Pdfium::bind_to_library(&path) {
                        Ok(b) => return Ok(Pdfium::new(b)),
                        Err(e) => tried.push(format!("{}: {e}", path.display())),
                    }
                } else {
                    tried.push(format!("{}: not found", path.display()));
                }
            }
            match Pdfium::bind_to_system_library() {
                Ok(b) => Ok(Pdfium::new(b)),
                Err(e) => {
                    tried.push(format!("system library: {e}"));
                    Err(format!(
                        "Could not load the PDFium library. Looked in:\n{}",
                        tried.join("\n")
                    ))
                }
            }
        })
        .as_ref()
        .map_err(|e| anyhow!(e.clone()))
}

/// An open PDF.
pub struct PdfDoc {
    doc: PdfDocument<'static>,
    /// Page sizes in points (width, height).
    pub page_sizes: Vec<(f32, f32)>,
    text: HashMap<usize, Vec<CharBox>>,
}

impl PdfDoc {
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let pdfium = pdfium()?;
        let doc = pdfium
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(|e| anyhow!("{e}"))
            .context("This file could not be opened as a PDF")?;
        let page_sizes = doc
            .pages()
            .page_sizes()
            .map_err(|e| anyhow!("{e}"))?
            .iter()
            .map(|r| (r.width().value, r.height().value))
            .collect();
        Ok(PdfDoc {
            doc,
            page_sizes,
            text: HashMap::new(),
        })
    }

    pub fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    /// Title from the PDF's metadata, if it has a meaningful one.
    pub fn title(&self) -> Option<String> {
        self.doc
            .metadata()
            .get(PdfDocumentMetadataTagType::Title)
            .and_then(|t| clean_title(t.value()))
    }

    /// Renders a page to RGBA pixels at the given width.
    pub fn render(&self, page: usize, width_px: u32) -> Result<(u32, u32, Vec<u8>)> {
        let p = self
            .doc
            .pages()
            .get(page as PdfPageIndex)
            .map_err(|e| anyhow!("{e}"))?;
        let cfg = PdfRenderConfig::new()
            .set_target_width(width_px.max(1) as Pixels)
            .render_form_data(true)
            .render_annotations(true);
        let bitmap = p.render_with_config(&cfg).map_err(|e| anyhow!("{e}"))?;
        let w = bitmap.width() as u32;
        let h = bitmap.height() as u32;
        Ok((w, h, bitmap.as_rgba_bytes()))
    }

    /// The page's characters with their boxes (points, top-left origin).
    /// Cached after the first call.
    pub fn chars(&mut self, page: usize) -> &[CharBox] {
        if !self.text.contains_key(&page) {
            let chars = self.load_chars(page).unwrap_or_default();
            self.text.insert(page, chars);
        }
        &self.text[&page]
    }

    fn load_chars(&self, page: usize) -> Result<Vec<CharBox>> {
        let p = self
            .doc
            .pages()
            .get(page as PdfPageIndex)
            .map_err(|e| anyhow!("{e}"))?;
        let page_h = p.height().value;
        let text = p.text().map_err(|e| anyhow!("{e}"))?;
        let out = text
            .chars()
            .iter()
            .map(|c| {
                let ch = c.unicode_char().unwrap_or('\u{fffd}');
                let rect = c.loose_bounds().ok().and_then(|r| {
                    let w = r.width().value;
                    let h = r.height().value;
                    (w > 0.0 && h > 0.0).then(|| PageRect {
                        x: r.left().value,
                        y: page_h - r.top().value,
                        w,
                        h,
                    })
                });
                CharBox { ch, rect }
            })
            .collect();
        Ok(out)
    }
}

/// Drops placeholder titles that tools write into PDFs ("untitled",
/// "Microsoft Word - report.docx"), so the file name is used instead.
fn clean_title(raw: &str) -> Option<String> {
    let t = raw.trim();
    let lower = t.to_lowercase();
    let placeholder = t.is_empty()
        || lower.starts_with("untitled")
        || lower.starts_with("microsoft word - ")
        || lower.starts_with("microsoft powerpoint - ")
        || [".doc", ".docx", ".ppt", ".pptx", ".tex", ".dvi", ".pdf"]
            .iter()
            .any(|e| lower.ends_with(e));
    (!placeholder).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_titles_are_ignored() {
        assert_eq!(
            clean_title("  Attention Systems "),
            Some("Attention Systems".into())
        );
        assert_eq!(clean_title("untitled"), None);
        assert_eq!(clean_title("Microsoft Word - notes.docx"), None);
        assert_eq!(clean_title("paper.tex"), None);
        assert_eq!(clean_title(""), None);
    }

    /// Opens the test PDF with the real PDFium library. Skipped when PDFium
    /// isn't installed, unless MARKITPDF_REQUIRE_PDFIUM=1 (CI sets it).
    #[test]
    fn opens_renders_and_reads_text() {
        if let Err(e) = pdfium() {
            assert!(std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(), "{e:#}");
            eprintln!("skipped: {e:#}");
            return;
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sample.pdf");
        let mut doc = PdfDoc::open(std::fs::read(path).unwrap()).unwrap();
        assert_eq!(doc.page_count(), 2);
        assert_eq!(doc.title().as_deref(), Some("MarkitPDF test document"));

        let (w, h, px) = doc.render(0, 600).unwrap();
        assert_eq!(w, 600);
        assert_eq!(px.len(), (w * h * 4) as usize);
        assert!(
            px.chunks(4).any(|p| p[0] < 100),
            "page should have dark text"
        );

        // The line "Highlights should sit…" is drawn at x=72pt with its
        // baseline 732pt from the bottom of an 842pt page, in 12pt type.
        let chars = doc.chars(0).to_vec();
        let all: String = chars.iter().map(|c| c.ch).collect();
        let needle = "Highlights should sit exactly on this line of text.";
        let byte = all.find(needle).expect("line text found");
        let start = all[..byte].chars().count();
        let end = start + needle.chars().count();
        assert_eq!(crate::selection::text_for_range(&chars, start, end), needle);
        let rects = crate::selection::rects_for_range(&chars, start, end);
        assert_eq!(rects.len(), 1, "{rects:?}");
        let r = rects[0];
        assert!((r.x - 72.0).abs() < 2.0, "{r:?}");
        let baseline_from_top = 842.0 - 732.0;
        assert!(
            r.y < baseline_from_top && r.y + r.h > baseline_from_top - 2.0,
            "{r:?}"
        );
        assert!(r.h > 8.0 && r.h < 20.0, "{r:?}");
    }
}
