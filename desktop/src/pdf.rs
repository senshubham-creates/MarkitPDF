//! PDF access through PDFium (the PDF engine used by Chrome).
//!
//! PDFium ships as a separate library file next to the app: `pdfium.dll` on
//! Windows, `libpdfium.dylib` on macOS (`libpdfium.so` on Linux).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, anyhow, ensure};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

use crate::apart::{self, Ask, Reader};

use crate::headings::Line;
use crate::model::PageRect;
use crate::selection::CharBox;

static PDFIUM: OnceLock<std::result::Result<Pdfium, String>> = OnceLock::new();

/// Places to look for the PDFium library, most specific first.
pub(crate) fn candidate_dirs() -> Vec<PathBuf> {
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
        // On an iPad: MarkitPDF.app/Frameworks/pdfium.framework.
        dirs.push(dir.join("Frameworks/pdfium.framework"));
    }
    // Where scripts/fetch-pdfium puts it during development. (Never the folder
    // the app is started in: a library lying there could be anyone's.)
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium");
    dirs.push(here.join("bin"));
    dirs.push(here.join("lib"));
    dirs
}

/// The shared PDFium instance, loaded on first use.
pub fn pdfium() -> Result<&'static Pdfium> {
    PDFIUM
        .get_or_init(|| {
            let mut tried = Vec::new();
            for dir in candidate_dirs() {
                let path = if cfg!(target_os = "ios") {
                    dir.join("pdfium")
                } else {
                    Pdfium::pdfium_platform_library_name_at_path(&dir)
                };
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
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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

/// Largest side of a page's picture, in pixels.
pub const MAX_SIDE: u32 = 16384;
/// Most pages a PDF is opened with.
const MAX_PAGES: usize = 200_000;

/// What is known of a PDF once it is open.
#[derive(Serialize, Deserialize)]
pub(crate) struct Opened {
    page_sizes: Vec<(f32, f32)>,
    title: Option<String>,
}

/// An open PDF. It is read by a program of its own (see [`crate::apart`]);
/// in tests by PDFium right here.
pub struct PdfDoc {
    engine: Engine,
    /// Page sizes in points (width, height).
    pub page_sizes: Vec<(f32, f32)>,
    title: Option<String>,
    text: HashMap<usize, Vec<CharBox>>,
    links: HashMap<usize, Vec<(PageRect, LinkTo)>>,
}

enum Engine {
    Here(Box<Local>),
    Apart(Box<Mutex<Reader>>),
}

/// Whether PDFs can be read, and if so whether that is shut off from the
/// rest of the computer.
pub fn ready() -> Result<bool> {
    if apart::is_on() {
        apart::check()
    } else {
        pdfium().map(|_| true)
    }
}

/// A PDF open in PDFium, in this program.
pub(crate) struct Local {
    doc: PdfDocument<'static>,
    page_sizes: Vec<(f32, f32)>,
}

/// The width to draw a page of this size at, so that no side is longer than
/// `max` pixels. `None` if it is too thin for that.
pub fn width_within((w, h): (f32, f32), width: u32, max: u32) -> Option<u32> {
    let most = f64::from(max) * (f64::from(w) / f64::from(h)).min(1.0);
    let width = f64::from(width.max(1)).min(most).floor();
    (width >= 1.0).then_some(width as u32)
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LinkTo {
    Page(usize, Option<f32>),
    Web(String),
}

impl PdfDoc {
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let (engine, opened) = if apart::is_on() {
            let mut reader = Reader::take()?;
            let (opened, _) = reader.ask::<Opened>(&Ask::Open, &bytes)?;
            (Engine::Apart(Box::new(Mutex::new(reader))), opened)
        } else {
            let (local, opened) = Local::open(bytes)?;
            (Engine::Here(Box::new(local)), opened)
        };
        let sizes = &opened.page_sizes;
        ensure!(
            sizes.len() <= MAX_PAGES && sizes.iter().all(|s| s.0 > 0.0 && s.1 > 0.0),
            "This PDF's pages have no proper size"
        );
        Ok(PdfDoc {
            engine,
            page_sizes: opened.page_sizes,
            title: opened.title,
            text: HashMap::new(),
            links: HashMap::new(),
        })
    }

    /// Asks the program that has the PDF.
    fn ask<T: for<'a> Deserialize<'a>>(reader: &Mutex<Reader>, ask: &Ask) -> Result<(T, Vec<u8>)> {
        let mut reader = reader.lock().map_err(|_| anyhow!("the PDF was closed"))?;
        reader.ask(ask, &[])
    }

    pub fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    /// Title from the PDF's metadata, if it has a meaningful one.
    pub fn title(&self) -> Option<String> {
        self.title.clone()
    }

    /// The PDF's own bookmarks, in order.
    pub fn outline(&self) -> Vec<OutlineItem> {
        match &self.engine {
            Engine::Here(l) => l.outline(),
            Engine::Apart(r) => Self::ask(r, &Ask::Outline).map_or_else(|_| Vec::new(), |a| a.0),
        }
    }

    /// The links on a page, with where each goes.
    pub fn links(&mut self, page: usize) -> &[(PageRect, LinkTo)] {
        if !self.links.contains_key(&page) {
            let links = match &self.engine {
                Engine::Here(l) => l.links(page),
                Engine::Apart(r) => Self::ask(r, &Ask::Links(page)).map(|a| a.0),
            };
            let mut links: Vec<(PageRect, LinkTo)> = links.unwrap_or_default();
            links.retain(|(_, to)| match to {
                LinkTo::Web(u) => crate::web::is_web(u),
                LinkTo::Page(p, _) => *p < self.page_sizes.len(),
            });
            self.links.insert(page, links);
        }
        &self.links[&page]
    }

    /// Renders a page to RGBA pixels at the given width (or less, if it would
    /// be too tall).
    pub fn render(&self, page: usize, width_px: u32) -> Result<(u32, u32, Vec<u8>)> {
        let size = *self.page_sizes.get(page).context("no such page")?;
        let width = width_within(size, width_px, MAX_SIDE).context("the page is too thin")?;
        let (w, h, rgba) = match &self.engine {
            Engine::Here(l) => l.render(page, width)?,
            Engine::Apart(r) => {
                let ((w, h), rgba) = Self::ask(r, &Ask::Render(page, width))?;
                (w, h, rgba)
            }
        };
        ensure!(
            (1..=MAX_SIDE).contains(&w)
                && (1..=MAX_SIDE).contains(&h)
                && rgba.len() == w as usize * h as usize * 4,
            "the page could not be drawn"
        );
        Ok((w, h, rgba))
    }

    /// The page's characters with their boxes (points, top-left origin).
    /// Cached after the first call.
    pub fn chars(&mut self, page: usize) -> &[CharBox] {
        if !self.text.contains_key(&page) {
            let chars = match &self.engine {
                Engine::Here(l) => l.chars(page),
                Engine::Apart(r) => Self::ask::<()>(r, &Ask::Chars(page))
                    .and_then(|a| crate::selection::unpack(&a.1).context("not a page's text")),
            };
            self.text.insert(page, chars.unwrap_or_default());
        }
        &self.text[&page]
    }

    /// The page's lines of text and how they look.
    pub fn lines(&mut self, page: usize) -> Vec<Line> {
        match &self.engine {
            Engine::Here(l) => l.lines(page),
            Engine::Apart(r) => {
                Self::ask(r, &Ask::Lines(page)).map_or_else(|_| Vec::new(), |a| a.0)
            }
        }
    }
}

impl Local {
    pub fn open(bytes: Vec<u8>) -> Result<(Self, Opened)> {
        let pdfium = pdfium()?;
        let doc = pdfium
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(|e| anyhow!("{e}"))
            .context("This file could not be opened as a PDF")?;
        let page_sizes: Vec<(f32, f32)> = doc
            .pages()
            .page_sizes()
            .map_err(|e| anyhow!("{e}"))?
            .iter()
            .map(|r| (r.width().value, r.height().value))
            .collect();
        let title = doc
            .metadata()
            .get(PdfDocumentMetadataTagType::Title)
            .and_then(|t| clean_title(t.value()));
        let opened = Opened {
            page_sizes: page_sizes.clone(),
            title,
        };
        Ok((Local { doc, page_sizes }, opened))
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
    pub fn links(&self, page: usize) -> Result<Vec<(PageRect, LinkTo)>> {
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
                .filter(|u| crate::web::is_web(u));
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

    /// The page's lines of text and how they look.
    pub fn lines(&self, page: usize) -> Vec<Line> {
        let boxes = self.chars(page).unwrap_or_default();
        let Ok(p) = self.doc.pages().get(page as PdfPageIndex) else {
            return Vec::new();
        };
        let Ok(text) = p.text() else {
            return Vec::new();
        };
        let all = text.chars();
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

    /// The page's characters with their boxes (points, top-left origin).
    pub fn chars(&self, page: usize) -> Result<Vec<CharBox>> {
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
    fn long_thin_pages_are_drawn_smaller() {
        assert_eq!(width_within((600.0, 800.0), 360, 4096), Some(360));
        assert_eq!(width_within((10.0, 14400.0), 360, 4096), Some(2));
        assert_eq!(width_within((3.0, 14400.0), 360, 4096), None);
        assert_eq!(width_within((800.0, 600.0), 9000, 4096), Some(4096));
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
