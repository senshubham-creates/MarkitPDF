//! PDF access through PDFium (the PDF engine used by Chrome).
//!
//! PDFium ships as a separate library file next to the app: `pdfium.dll` on
//! Windows, `libpdfium.dylib` on macOS (`libpdfium.so` on Linux).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{Context, Result, anyhow};
use pdfium_render::prelude::*;

use crate::headings::Line;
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

/// One of the PDF's own bookmarks (its "outline").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutlineItem {
    pub title: String,
    pub page: Option<usize>,
    /// How far down the page it points, in points.
    pub y: Option<f32>,
    pub children: Vec<OutlineItem>,
}

/// Limits for reading bookmarks, so a broken file can't hang the app.
const MAX_OUTLINE_ITEMS: usize = 5000;
const MAX_OUTLINE_DEPTH: usize = 12;

/// An open PDF.
pub struct PdfDoc {
    doc: PdfDocument<'static>,
    /// Page sizes in points (width, height).
    pub page_sizes: Vec<(f32, f32)>,
    text: HashMap<usize, Vec<CharBox>>,
    links: HashMap<usize, Vec<(PageRect, LinkTo)>>,
}

/// How many quarter turns clockwise a page is shown turned.
pub fn quarter_turns(page: &PdfPage<'_>) -> u8 {
    match page.rotation() {
        Ok(PdfPageRenderRotation::Degrees90) => 1,
        Ok(PdfPageRenderRotation::Degrees180) => 2,
        Ok(PdfPageRenderRotation::Degrees270) => 3,
        _ => 0,
    }
}

/// Between a page as it is shown (points from its top left corner) and the
/// PDF's own coordinates, which start at the bottom left, leave out the
/// page's turn, and count from the corner of a larger sheet if it is cropped.
#[derive(Clone, Copy, Debug)]
pub struct PageMap {
    turn: u8,
    left: f32,
    bottom: f32,
    /// Size before turning.
    w: f32,
    h: f32,
}

impl PageMap {
    pub fn of(page: &PdfPage<'_>) -> PageMap {
        let turn = quarter_turns(page);
        let (w, h) = (page.width().value, page.height().value);
        let (w, h) = if turn % 2 == 1 { (h, w) } else { (w, h) };
        let corner = page
            .boundaries()
            .bounding()
            .map(|b| (b.bounds.left().value, b.bounds.bottom().value));
        let (left, bottom) = corner.unwrap_or((0.0, 0.0));
        PageMap {
            turn,
            left,
            bottom,
            w,
            h,
        }
    }

    /// From the PDF's coordinates to the page as shown.
    pub fn shown(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (u, v) = (x - self.left, y - self.bottom);
        match self.turn {
            0 => [u, self.h - v],
            1 => [v, u],
            2 => [self.w - u, v],
            _ => [self.h - v, self.w - u],
        }
    }

    /// From the page as shown to the PDF's coordinates.
    pub fn inside(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (u, v) = match self.turn {
            0 => (x, self.h - y),
            1 => (y, x),
            2 => (self.w - x, y),
            _ => (self.w - y, self.h - x),
        };
        [u + self.left, v + self.bottom]
    }

    pub fn shown_rect(&self, r: &PdfRect) -> PageRect {
        let a = self.shown([r.left().value, r.top().value]);
        let b = self.shown([r.right().value, r.bottom().value]);
        PageRect {
            x: a[0].min(b[0]),
            y: a[1].min(b[1]),
            w: (a[0] - b[0]).abs(),
            h: (a[1] - b[1]).abs(),
        }
    }

    pub fn inside_rect(&self, r: &PageRect) -> PdfRect {
        let a = self.inside([r.x, r.y]);
        let b = self.inside([r.x + r.w, r.y + r.h]);
        PdfRect::new_from_values(
            a[1].min(b[1]),
            a[0].min(b[0]),
            a[1].max(b[1]),
            a[0].max(b[0]),
        )
    }

    /// Turns something made upright, from the page's bottom left corner as
    /// shown, into its place in the PDF.
    pub fn upright(&self) -> PdfMatrix {
        let tall = if self.turn % 2 == 1 { self.w } else { self.h };
        let o = self.inside([0.0, tall]);
        let x = self.inside([1.0, tall]);
        let y = self.inside([0.0, tall - 1.0]);
        PdfMatrix::new(
            x[0] - o[0],
            x[1] - o[1],
            y[0] - o[0],
            y[1] - o[1],
            o[0],
            o[1],
        )
    }
}

/// Where a link in a PDF goes.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkTo {
    Page(usize, Option<f32>),
    Web(String),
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
            links: HashMap::new(),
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

    /// The PDF's own bookmarks, in order.
    pub fn outline(&self) -> Vec<OutlineItem> {
        let mut left = MAX_OUTLINE_ITEMS;
        self.outline_level(self.doc.bookmarks().root(), 0, &mut left)
    }

    fn outline_level(
        &self,
        first: Option<PdfBookmark<'_>>,
        depth: usize,
        left: &mut usize,
    ) -> Vec<OutlineItem> {
        let mut out = Vec::new();
        let mut next = first;
        while let Some(b) = next {
            if *left == 0 {
                break;
            }
            *left -= 1;
            let (page, y) = self.bookmark_target(&b);
            let title = b.title().unwrap_or_default();
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            let children = if depth < MAX_OUTLINE_DEPTH {
                self.outline_level(b.first_child(), depth + 1, left)
            } else {
                Vec::new()
            };
            if !title.is_empty() || !children.is_empty() {
                out.push(OutlineItem {
                    title,
                    page,
                    y,
                    children,
                });
            }
            next = b.next_sibling();
        }
        out
    }

    /// The page and height of a place in this PDF.
    fn spot(&self, d: &PdfDestination<'_>) -> Option<(usize, Option<f32>)> {
        let page = d.page_index().ok().map(|p| p as usize)?;
        let (_, page_h) = *self.page_sizes.get(page)?;
        use PdfDestinationViewSettings as V;
        let top = match d.view_settings() {
            Ok(V::SpecificCoordinatesAndZoom(_, y, _)) => y,
            Ok(V::FitPageHorizontallyToWindow(y)) => y,
            Ok(V::FitBoundsHorizontallyToWindow(y)) => y,
            Ok(V::FitPageToRectangle(r)) => Some(r.top()),
            _ => None,
        };
        Some((page, top.map(|t| (page_h - t.value).clamp(0.0, page_h))))
    }

    /// Page and height a bookmark points to, if it is in this PDF.
    fn bookmark_target(&self, b: &PdfBookmark<'_>) -> (Option<usize>, Option<f32>) {
        let found = b.destination().and_then(|d| self.spot(&d)).or_else(|| {
            let action = b.action()?;
            let d = action.as_local_destination_action()?.destination().ok()?;
            self.spot(&d)
        });
        match found {
            Some((page, y)) => (Some(page), y),
            None => (None, None),
        }
    }

    /// The links on a page, with where each goes.
    pub fn links(&mut self, page: usize) -> &[(PageRect, LinkTo)] {
        if !self.links.contains_key(&page) {
            let links = self.load_links(page).unwrap_or_default();
            self.links.insert(page, links);
        }
        &self.links[&page]
    }

    fn load_links(&self, page: usize) -> Result<Vec<(PageRect, LinkTo)>> {
        let p = self
            .doc
            .pages()
            .get(page as PdfPageIndex)
            .map_err(|e| anyhow!("{e}"))?;
        let map = PageMap::of(&p);
        let mut out = Vec::new();
        for l in p.links().iter().take(2000) {
            let Ok(r) = l.rect() else { continue };
            let rect = map.shown_rect(&r);
            let action = l.action();
            let uri = action
                .as_ref()
                .and_then(|a| a.as_uri_action())
                .and_then(|a| a.uri().ok())
                .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
            let to = match uri {
                Some(u) => Some(LinkTo::Web(u)),
                None => l
                    .destination()
                    .and_then(|d| self.spot(&d))
                    .or_else(|| {
                        let d = action
                            .as_ref()?
                            .as_local_destination_action()?
                            .destination()
                            .ok()?;
                        self.spot(&d)
                    })
                    .map(|(page, y)| LinkTo::Page(page, y)),
            };
            if let Some(to) = to {
                out.push((rect, to));
            }
        }
        Ok(out)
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

    /// The page's lines of text and how they look.
    pub fn lines(&mut self, page: usize) -> Vec<Line> {
        self.chars(page);
        let Ok(p) = self.doc.pages().get(page as PdfPageIndex) else {
            return Vec::new();
        };
        let Ok(text) = p.text() else {
            return Vec::new();
        };
        let (boxes, all) = (&self.text[&page], text.chars());
        let mut out = Vec::new();
        let mut start = 0;
        for i in 0..=boxes.len() {
            if i < boxes.len() && !matches!(boxes[i].ch, '\n' | '\r') {
                continue;
            }
            let line = &boxes[start..i];
            let seen: Vec<(usize, PageRect)> = line
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.ch.is_whitespace())
                .filter_map(|(k, c)| Some((start + k, c.rect?)))
                .collect();
            let words: String = line.iter().map(|c| c.ch).collect();
            start = i + 1;
            let (Some(first), Some(last)) = (seen.first(), seen.last()) else {
                continue;
            };
            // A few characters tell the look of the line.
            let looks: Vec<(f32, bool, String)> = (0..4)
                .filter_map(|k| all.get(seen[(seen.len() - 1) * k / 3].0).ok())
                .map(|c| (c.scaled_font_size().value, is_bold(&c), c.font_name()))
                .collect();
            let Some(size) = looks.iter().map(|l| l.0).min_by(f32::total_cmp) else {
                continue;
            };
            let y = seen.iter().map(|s| s.1.y).fold(f32::MAX, f32::min);
            let bottom = seen.iter().map(|s| s.1.y + s.1.h).fold(0.0, f32::max);
            out.push(Line {
                page,
                text: words.split_whitespace().collect::<Vec<_>>().join(" "),
                x: first.1.x,
                y,
                w: last.1.x + last.1.w - first.1.x,
                h: bottom - y,
                // (Some files give every font the size 1.)
                size: if size > 2.0 { size } else { first.1.h / 1.2 },
                bold: looks.iter().all(|l| l.1),
                font: match looks.iter().all(|l| l.2 == looks[0].2) {
                    true => looks[0].2.clone(),
                    false => String::new(),
                },
            });
        }
        out
    }

    fn load_chars(&self, page: usize) -> Result<Vec<CharBox>> {
        let p = self
            .doc
            .pages()
            .get(page as PdfPageIndex)
            .map_err(|e| anyhow!("{e}"))?;
        let map = PageMap::of(&p);
        let text = p.text().map_err(|e| anyhow!("{e}"))?;
        let out = text
            .chars()
            .iter()
            .map(|c| {
                let ch = c.unicode_char().unwrap_or('\u{fffd}');
                let rect = c.loose_bounds().ok().and_then(|r| {
                    (r.width().value > 0.0 && r.height().value > 0.0).then(|| map.shown_rect(&r))
                });
                CharBox { ch, rect }
            })
            .collect();
        Ok(out)
    }
}

fn is_bold(c: &PdfPageTextChar<'_>) -> bool {
    let heavy = match c.font_weight() {
        Some(PdfFontWeight::Weight600 | PdfFontWeight::Weight700Bold) => true,
        Some(PdfFontWeight::Weight800 | PdfFontWeight::Weight900) => true,
        Some(PdfFontWeight::Custom(w)) => w >= 600,
        _ => false,
    };
    let name = c.font_name().to_lowercase();
    heavy
        || ["bold", "black", "heavy", "demi", "cmbx", "-bd"]
            .iter()
            .any(|n| name.contains(n))
        || name.ends_with("medi")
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

    #[test]
    fn reads_the_pdfs_own_bookmarks() {
        if let Err(e) = pdfium() {
            assert!(std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(), "{e:#}");
            return;
        }
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        let open = |f: &str| PdfDoc::open(std::fs::read(format!("{dir}{f}")).unwrap()).unwrap();
        let o = open("outline.pdf").outline();
        let names: Vec<&str> = o.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(names, ["1. Introduction", "2. Method", "Somewhere else"]);
        assert_eq!((o[0].page, o[0].y), (Some(0), Some(100.0)));
        // Under the second one, through an action instead of a place.
        assert_eq!(o[1].children[0].title, "2.1. Who took part");
        assert_eq!(
            (o[1].children[0].page, o[1].children[0].y),
            (Some(2), Some(300.0))
        );
        // Points nowhere in this PDF.
        assert_eq!(o[2].page, None);
        assert!(open("sample.pdf").outline().is_empty());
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
