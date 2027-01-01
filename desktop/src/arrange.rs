//! Making a new PDF from the pages of others: in another order, turned,
//! with some left out. The notes move along with their pages.

use anyhow::{Result, anyhow, ensure};
use pdfium_render::prelude::*;

use crate::model::{Bookmark, DocState, MarkKind, PageRect};
use crate::outline::{Key, Tree};
use crate::pdf::OutlineItem;

/// A PDF that pages are taken from.
pub struct Source<'a> {
    pub bytes: &'a [u8],
    pub state: &'a DocState,
    pub outline: &'a [OutlineItem],
    pub page_sizes: &'a [(f32, f32)],
}

/// A page of the new PDF: which source and page it is, and how many
/// quarter turns clockwise it is turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub src: usize,
    pub page: usize,
    pub turn: u8,
}

/// Whether the first source's pages all keep their order. Then the PDF
/// itself is changed, which keeps its own bookmarks and links.
fn in_order(places: &[Place]) -> bool {
    let mut last = None;
    places.iter().filter(|p| p.src == 0).all(|p| {
        let after = last.is_none_or(|l| p.page > l);
        last = Some(p.page);
        after
    }) && last.is_some()
}

/// The new PDF, and the notes that go with it.
pub fn build(sources: &[Source<'_>], places: &[Place]) -> Result<(Vec<u8>, DocState)> {
    ensure!(!places.is_empty(), "there are no pages to save");
    let pdfs: Vec<&[u8]> = sources.iter().map(|s| s.bytes).collect();
    let made = if crate::apart::is_on() {
        crate::apart::pages(&pdfs, places)?
    } else {
        pages_here(&pdfs, places)?
    };
    Ok((made, notes(sources, places)))
}

/// The new PDF, made in this program.
pub(crate) fn pages_here(sources: &[&[u8]], places: &[Place]) -> Result<Vec<u8>> {
    let e = |err: PdfiumError| anyhow!("{err}");
    let pdfium = crate::pdf::pdfium()?;
    ensure!(places.iter().all(|p| p.src < sources.len()), "no such PDF");
    let open = |s: &[u8]| pdfium.load_pdf_from_byte_vec(s.to_vec(), None);
    let keep = in_order(places);
    let mut doc = if keep {
        let doc = open(sources[0]).map_err(e)?;
        for page in (0..doc.pages().len() as usize).rev() {
            if !places.iter().any(|p| p.src == 0 && p.page == page) {
                doc.pages()
                    .get(page as PdfPageIndex)
                    .and_then(|p| p.delete())
                    .map_err(e)?;
            }
        }
        doc
    } else {
        pdfium.create_new_pdf().map_err(e)?
    };
    // Pages that follow each other from one PDF go in together, so that they
    // share its fonts and pictures.
    let mut others: Vec<Option<PdfDocument<'_>>> = sources.iter().map(|_| None).collect();
    let mut at = 0;
    while at < places.len() {
        let src = places[at].src;
        let run = places[at..].iter().take_while(|p| p.src == src).count();
        if src != 0 || !keep {
            if others[src].is_none() {
                others[src] = Some(open(sources[src]).map_err(e)?);
            }
            let list: Vec<String> = places[at..at + run]
                .iter()
                .map(|p| (p.page + 1).to_string())
                .collect();
            if let Some(from) = &others[src] {
                doc.pages_mut()
                    .copy_pages_from_document(from, &list.join(","), at as PdfPageIndex)
                    .map_err(e)?;
            }
        }
        at += run;
    }
    ensure!(
        doc.pages().len() as usize == places.len(),
        "some pages could not be copied"
    );
    for (i, p) in places.iter().enumerate().filter(|(_, p)| p.turn % 4 != 0) {
        let mut page = doc.pages().get(i as PdfPageIndex).map_err(e)?;
        let now = crate::pdf::quarter_turns(&page);
        page.set_rotation(match (now + p.turn) % 4 {
            0 => PdfPageRenderRotation::None,
            1 => PdfPageRenderRotation::Degrees90,
            2 => PdfPageRenderRotation::Degrees180,
            _ => PdfPageRenderRotation::Degrees270,
        });
    }
    doc.save_to_bytes().map_err(e)
}

/// A point on a page of size `w` by `h` once the page is turned.
fn turned([x, y]: [f32; 2], turn: u8, (w, h): (f32, f32)) -> [f32; 2] {
    match turn % 4 {
        0 => [x, y],
        1 => [h - y, x],
        2 => [w - x, h - y],
        _ => [y, w - x],
    }
}

fn turned_rect(r: &PageRect, turn: u8, size: (f32, f32)) -> PageRect {
    let a = turned([r.x, r.y], turn, size);
    let b = turned([r.x + r.w, r.y + r.h], turn, size);
    PageRect {
        x: a[0].min(b[0]),
        y: a[1].min(b[1]),
        w: (a[0] - b[0]).abs(),
        h: (a[1] - b[1]).abs(),
    }
}

/// The same box, still upright, round its turned middle.
fn moved_rect(r: &PageRect, turn: u8, size: (f32, f32)) -> PageRect {
    let c = turned([r.x + r.w / 2.0, r.y + r.h / 2.0], turn, size);
    PageRect {
        x: c[0] - r.w / 2.0,
        y: c[1] - r.h / 2.0,
        ..*r
    }
}

fn notes(sources: &[Source<'_>], places: &[Place]) -> DocState {
    let mut out = DocState::new();
    let keep = in_order(places);
    for (n, src) in sources.iter().enumerate() {
        // Where a page of this PDF is now, and its turn and old size.
        let find = |page: usize| {
            let i = places.iter().position(|p| p.src == n && p.page == page)?;
            let size = src.page_sizes.get(page).copied().unwrap_or((1.0, 1.0));
            Some((i, places[i].turn, size))
        };
        for ex in &src.state.excerpts {
            let mut ex = ex.clone();
            let before = ex.segments.len();
            ex.segments.retain_mut(|s| {
                let Some((page, turn, size)) = find(s.page) else {
                    return false;
                };
                s.page = page;
                for r in &mut s.rects {
                    *r = turned_rect(r, turn, size);
                }
                true
            });
            if ex.segments.is_empty() {
                continue;
            }
            if ex.segments.len() != before {
                // (Counted in the text that was there.)
                ex.hide = None;
            }
            out.excerpts.push(ex);
        }
        for m in &src.state.marks {
            let Some((page, turn, size)) = find(m.page) else {
                continue;
            };
            let mut m = m.clone();
            m.page = page;
            match &mut m.kind {
                MarkKind::Ink { points, .. } => {
                    for p in points {
                        *p = turned(*p, turn, size);
                    }
                }
                MarkKind::TextBox { rect, .. } | MarkKind::Sticker { rect, .. } => {
                    *rect = moved_rect(rect, turn, size);
                }
                MarkKind::Sticky { x, y, .. } => {
                    let s = crate::model::STICKY_SIZE;
                    let r = PageRect {
                        x: *x,
                        y: *y,
                        w: s,
                        h: s,
                    };
                    let r = moved_rect(&r, turn, size);
                    (*x, *y) = (r.x, r.y);
                }
            }
            out.marks.push(m);
        }
        // Bookmarks: where the PDF keeps its own, only yours move. Otherwise
        // the PDF's become yours, so that none is lost.
        let own = n == 0 && keep;
        if own {
            out.outline_edits = src.state.outline_edits.clone();
        }
        for row in Tree::new(src.outline, src.state).rows(&|_| false, "") {
            let id = match &row.key {
                Key::Own(id) => id.clone(),
                Key::Pdf(_) if own => continue,
                Key::Pdf(_) => crate::model::new_id(),
            };
            let Some((page, ..)) = row.page.and_then(find) else {
                continue;
            };
            let old = src.state.bookmarks.iter().find(|b| b.id == id);
            out.bookmarks.push(Bookmark {
                created_at: old.map_or_else(crate::model::now_string, |b| b.created_at.clone()),
                id,
                name: row.name,
                page,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ink, Priority, Segment, Style};
    use crate::pdf::PdfDoc;

    fn place(src: usize, page: usize, turn: u8) -> Place {
        Place { src, page, turn }
    }

    #[test]
    fn four_turns_bring_a_spot_back() {
        let size = (600.0, 800.0);
        let r = PageRect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 12.0,
        };
        let one = turned_rect(&r, 1, size);
        // The top left corner is now at the top right.
        assert_eq!((one.x, one.y, one.w, one.h), (768.0, 10.0, 12.0, 100.0));
        assert_eq!(turned_rect(&one, 3, (800.0, 600.0)), r);
        assert_eq!(turned_rect(&turned_rect(&r, 2, size), 2, size), r);
    }

    /// Needs PDFium; skipped without it unless MARKITPDF_REQUIRE_PDFIUM=1.
    #[test]
    fn pages_and_notes_move_together() {
        if let Err(err) = crate::pdf::pdfium() {
            assert!(
                std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(),
                "{err:#}"
            );
            return;
        }
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        let read = |f: &str| std::fs::read(format!("{dir}{f}")).unwrap();
        let (a, b) = (read("sample.pdf"), read("outline.pdf"));
        let mut pa = PdfDoc::open(a.clone()).unwrap();
        let pb = PdfDoc::open(b.clone()).unwrap();
        let needle = "Highlights should sit exactly on this line of text.";
        let find = |pdf: &mut PdfDoc, page: usize| {
            let chars = pdf.chars(page).to_vec();
            let all: String = chars.iter().map(|c| c.ch).collect();
            let s = all[..all.find(needle)?].chars().count();
            let e = s + needle.chars().count();
            Some((s, e, crate::selection::rects_for_range(&chars, s, e)))
        };
        let (s, e, rects) = find(&mut pa, 0).unwrap();
        let mut state = DocState::new();
        let seg = Segment {
            id: "s".into(),
            page: 0,
            text: needle.into(),
            char_start: s,
            char_end: e,
            rects,
            created_at: "t".into(),
        };
        state.add_highlight(
            seg,
            Ink::Priority(Priority::P1),
            Style::Highlight,
            None,
            "t",
        );
        let none = DocState::new();
        let (oa, ob) = (pa.outline(), pb.outline());
        let sources = [
            Source {
                bytes: &a,
                state: &state,
                outline: &oa,
                page_sizes: &pa.page_sizes,
            },
            Source {
                bytes: &b,
                state: &none,
                outline: &ob,
                page_sizes: &pb.page_sizes,
            },
        ];
        // Another PDF's page first, then ours the other way round, the first
        // one turned: the highlight is still on its words.
        for turn in 0..4 {
            let places = [place(1, 2, 0), place(0, 1, 0), place(0, 0, turn)];
            let (bytes, notes) = build(&sources, &places).unwrap();
            let mut pdf = PdfDoc::open(bytes).unwrap();
            assert_eq!(pdf.page_count(), 3);
            let seg = &notes.excerpts[0].segments[0];
            assert_eq!(seg.page, 2);
            // (Turned words make one box for each letter's column or row.)
            let chars = pdf.chars(2).to_vec();
            let (s, e, _) = find(&mut pdf, 2).unwrap();
            for c in chars[s..e].iter().filter_map(|c| c.rect) {
                let (x, y) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
                assert!(seg.rects.iter().any(|r| r.contains(x, y)), "{turn}: {c:?}");
            }
            // The other PDF's bookmark for that page came along.
            assert!(notes.bookmarks.iter().any(|b| b.page == 0));
        }
        // Kept in order: the PDF's own bookmarks stay in it.
        let first = [Source { ..sources[1] }];
        let (bytes, notes) = build(&first, &[place(0, 0, 0), place(0, 2, 1)]).unwrap();
        let pdf = PdfDoc::open(bytes).unwrap();
        assert_eq!(pdf.page_count(), 2);
        assert!(notes.bookmarks.is_empty());
        let o = pdf.outline();
        assert_eq!(o[0].title, "1. Introduction");
        assert_eq!(o[1].children[0].page, Some(1));
        let (w, h) = pb.page_sizes[2];
        assert_eq!(pdf.page_sizes[1], (h, w));
    }
}
