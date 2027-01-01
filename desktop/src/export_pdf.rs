//! "Save PDF": writes a copy of the PDF with every mark built in, so it looks
//! the same in Preview, Acrobat, Chrome or any other PDF app.
//!
//! - Highlights, underlines and wavy underlines become standard PDF markup
//!   annotations (Highlight, Underline, Squiggly) with the note as their
//!   comment, so other apps can show, edit or delete them.
//! - Pen strokes become Ink annotations with their drawn appearance.
//! - Sticky notes become standard sticky-note (Text) annotations.
//! - Stickers and stamps become pictures on the page.
//! - Text boxes become real text on the page (Helvetica), so they print and
//!   can be searched and copied.

use anyhow::{Result, anyhow};
use pdfium_render::prelude::*;

use crate::model::{DocState, MarkKind, PageRect, Style};

fn colour(c: [u8; 3]) -> PdfColor {
    PdfColor::new(c[0], c[1], c[2], 255)
}

/// A rectangle measured from the bottom-left corner of a page `page_h` tall.
fn from_below(r: &PageRect, page_h: f32) -> PdfRect {
    PdfRect::new_from_values(page_h - (r.y + r.h), r.x, page_h - r.y, r.x + r.w)
}

fn union(rects: &[PageRect]) -> Option<PageRect> {
    let first = rects.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x + first.w, first.y + first.h);
    for r in rects {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.w);
        y1 = y1.max(r.y + r.h);
    }
    Some(PageRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

fn e(err: PdfiumError) -> anyhow::Error {
    anyhow!("{err}")
}

/// Returns the bytes of `original` with all of `state`'s marks added.
pub fn with_marks(original: &[u8], state: &DocState) -> Result<Vec<u8>> {
    if crate::apart::is_on() {
        crate::apart::with_marks(original, state)
    } else {
        with_marks_here(original, state)
    }
}

/// The same, in this program.
pub(crate) fn with_marks_here(original: &[u8], state: &DocState) -> Result<Vec<u8>> {
    let pdfium = crate::pdf::pdfium()?;
    let mut doc = pdfium.load_pdf_from_byte_slice(original, None).map_err(e)?;
    let font = doc.fonts_mut().helvetica();
    let page_count = doc.pages().len();

    for index in 0..page_count {
        let i = index as usize;
        let has_marks = state
            .excerpts
            .iter()
            .any(|x| x.segments.iter().any(|s| s.page == i))
            || state.marks.iter().any(|m| m.page == i);
        if !has_marks {
            continue;
        }
        let mut page = doc.pages().get(index).map_err(e)?;
        let page_h = page.height().value;
        let map = crate::pdf::PageMap::of(&page);

        // Highlights, underlines and wavy underlines.
        for ex in &state.excerpts {
            let ink = ex.ink();
            let note = ex.note_and_links();
            for (n, seg) in ex.segments.iter().enumerate().filter(|(_, s)| s.page == i) {
                let Some(bounds) = union(&seg.rects) else {
                    continue;
                };
                let annots = page.annotations_mut();
                if ex.style == Style::Area {
                    // A screenshot box: a rectangle annotation with the note.
                    let mut sq = annots.create_square_annotation().map_err(e)?;
                    sq.set_bounds(map.inside_rect(&bounds)).map_err(e)?;
                    sq.set_stroke_color(colour(ink.accent_rgb())).map_err(e)?;
                    sq.set_creator("MarkitPDF").map_err(e)?;
                    if n == 0 && !note.is_empty() {
                        sq.set_contents(&note).map_err(e)?;
                    }
                    continue;
                }
                let (mut annot, c) = match ex.style {
                    Style::Highlight => (
                        PdfPageAnnotation::Highlight(
                            annots.create_highlight_annotation().map_err(e)?,
                        ),
                        ink.fill_rgb(),
                    ),
                    Style::Underline => (
                        PdfPageAnnotation::Underline(
                            annots.create_underline_annotation().map_err(e)?,
                        ),
                        ink.accent_rgb(),
                    ),
                    Style::Wavy | Style::Area => (
                        PdfPageAnnotation::Squiggly(
                            annots.create_squiggly_annotation().map_err(e)?,
                        ),
                        ink.accent_rgb(),
                    ),
                };
                let points = match &mut annot {
                    PdfPageAnnotation::Highlight(a) => a.attachment_points_mut(),
                    PdfPageAnnotation::Underline(a) => a.attachment_points_mut(),
                    PdfPageAnnotation::Squiggly(a) => a.attachment_points_mut(),
                    _ => unreachable!("created above"),
                };
                for r in &seg.rects {
                    // PDF order: top-left, top-right, bottom-left, bottom-right.
                    let at = |x: f32, y: f32| map.inside([x, y]);
                    let (tl, tr) = (at(r.x, r.y), at(r.x + r.w, r.y));
                    let (bl, br) = (at(r.x, r.y + r.h), at(r.x + r.w, r.y + r.h));
                    points
                        .create_attachment_point_at_end(PdfQuadPoints::new_from_values(
                            tl[0], tl[1], tr[0], tr[1], bl[0], bl[1], br[0], br[1],
                        ))
                        .map_err(e)?;
                }
                annot.set_bounds(map.inside_rect(&bounds)).map_err(e)?;
                annot.set_stroke_color(colour(c)).map_err(e)?;
                annot.set_creator("MarkitPDF").map_err(e)?;
                // The note goes with the first part of the highlight.
                if n == 0 && !note.is_empty() {
                    annot.set_contents(&note).map_err(e)?;
                }
            }
        }

        for mark in state.marks.iter().filter(|m| m.page == i) {
            match &mark.kind {
                MarkKind::Ink { points, width } => {
                    if points.is_empty() {
                        continue;
                    }
                    let to_pdf = |p: [f32; 2]| {
                        let [x, y] = map.inside(p);
                        (PdfPoints::new(x), PdfPoints::new(y))
                    };
                    let (x0, y0) = to_pdf(points[0]);
                    let mut path = PdfPagePathObject::new(
                        &doc,
                        x0,
                        y0,
                        Some(colour(mark.colour)),
                        Some(PdfPoints::new(*width)),
                        None,
                    )
                    .map_err(e)?;
                    if points.len() == 1 {
                        // A dot: a tiny line so it still shows.
                        path.line_to(x0 + PdfPoints::new(0.01), y0).map_err(e)?;
                    }
                    for p in crate::model::smooth_points(points).into_iter().skip(1) {
                        let (x, y) = to_pdf(p);
                        path.line_to(x, y).map_err(e)?;
                    }
                    path.set_line_cap(PdfPageObjectLineCap::Round).map_err(e)?;
                    path.set_line_join(PdfPageObjectLineJoin::Round)
                        .map_err(e)?;
                    let xs = points.iter().map(|p| p[0]);
                    let ys = points.iter().map(|p| p[1]);
                    let pad = width / 2.0 + 1.0;
                    let bounds = PageRect {
                        x: xs.clone().fold(f32::INFINITY, f32::min) - pad,
                        y: ys.clone().fold(f32::INFINITY, f32::min) - pad,
                        w: xs.clone().fold(f32::NEG_INFINITY, f32::max)
                            - xs.fold(f32::INFINITY, f32::min)
                            + 2.0 * pad,
                        h: ys.clone().fold(f32::NEG_INFINITY, f32::max)
                            - ys.fold(f32::INFINITY, f32::min)
                            + 2.0 * pad,
                    };
                    let mut annot = page.annotations_mut().create_ink_annotation().map_err(e)?;
                    annot.set_bounds(map.inside_rect(&bounds)).map_err(e)?;
                    annot.set_stroke_color(colour(mark.colour)).map_err(e)?;
                    annot.set_creator("MarkitPDF").map_err(e)?;
                    annot.objects_mut().add_path_object(path).map_err(e)?;
                }
                MarkKind::Sticky { x, y, text, .. } => {
                    let mut annot = page
                        .annotations_mut()
                        .create_text_annotation(&crate::rich::plain(text))
                        .map_err(e)?;
                    let r = PageRect {
                        x: *x,
                        y: *y,
                        w: crate::model::STICKY_SIZE,
                        h: crate::model::STICKY_SIZE,
                    };
                    annot.set_bounds(map.inside_rect(&r)).map_err(e)?;
                    annot.set_stroke_color(colour(mark.colour)).map_err(e)?;
                    annot.set_creator("MarkitPDF").map_err(e)?;
                }
                MarkKind::TextBox {
                    rect,
                    text,
                    font_size,
                    border,
                    fill,
                    ..
                } => {
                    if *border || fill.is_some() {
                        let bx = PageRect {
                            x: rect.x - 3.0,
                            y: rect.y - 3.0,
                            w: rect.w + 6.0,
                            h: rect.h + 6.0,
                        };
                        let mut obj = PdfPagePathObject::new_rect(
                            &doc,
                            from_below(&bx, page_h),
                            border.then(|| colour(mark.colour)),
                            border.then(|| PdfPoints::new(1.0)),
                            fill.map(|[r, g, b, a]| PdfColor::new(r, g, b, a)),
                        )
                        .map_err(e)?;
                        obj.apply_matrix(map.upright()).map_err(e)?;
                        page.objects_mut().add_path_object(obj).map_err(e)?;
                    }
                    // PDF text can't carry the formatting; the words go in plain.
                    let text = &crate::rich::plain(text);
                    let size = PdfPoints::new(*font_size);
                    let lines = wrap(text, rect.w, |s| {
                        PdfPageTextObject::new(&doc, s, font, size)
                            .and_then(|o| o.bounds())
                            .map(|b| b.width().value)
                            .unwrap_or(s.chars().count() as f32 * font_size * 0.55)
                    });
                    let line_h = font_size * 1.25;
                    for (k, line) in lines.iter().enumerate() {
                        if line.trim().is_empty() {
                            continue;
                        }
                        // Baseline about 80% down each line.
                        let baseline = rect.y + line_h * k as f32 + font_size * 1.0;
                        let mut obj = PdfPageTextObject::new(&doc, line, font, size).map_err(e)?;
                        obj.set_fill_color(colour(mark.colour)).map_err(e)?;
                        obj.translate(PdfPoints::new(rect.x), PdfPoints::new(page_h - baseline))
                            .map_err(e)?;
                        obj.apply_matrix(map.upright()).map_err(e)?;
                        page.objects_mut().add_text_object(obj).map_err(e)?;
                    }
                }
                MarkKind::Sticker { rect, art } => {
                    // A picture at about 300 dpi (stickers are a few
                    // centimetres across).
                    let px = (rect.w * 4.2).clamp(64.0, 1200.0) as u32;
                    if let Some(img) = crate::stickers::rgba(art, px) {
                        let mut obj = PdfPageImageObject::new_with_size(
                            &doc,
                            &image::DynamicImage::ImageRgba8(img),
                            PdfPoints::new(rect.w),
                            PdfPoints::new(rect.h),
                        )
                        .map_err(e)?;
                        obj.translate(
                            PdfPoints::new(rect.x),
                            PdfPoints::new(page_h - (rect.y + rect.h)),
                        )
                        .map_err(e)?;
                        obj.apply_matrix(map.upright()).map_err(e)?;
                        page.objects_mut().add_image_object(obj).map_err(e)?;
                    }
                }
            }
        }
    }
    doc.save_to_bytes().map_err(e)
}

/// Splits text into lines no wider than `max_w`, breaking at spaces (and
/// inside words only when a single word is too long). Keeps blank lines.
pub fn wrap(text: &str, max_w: f32, width_of: impl Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width_of(&candidate) <= max_w || line.is_empty() && word.is_empty() {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // A word longer than the line: break it by characters.
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if width_of(&piece) > max_w && piece.chars().count() > 1 {
                    piece.pop();
                    out.push(std::mem::take(&mut piece));
                    piece.push(ch);
                }
            }
            line = piece;
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ink, Mark, Priority, Segment};

    #[test]
    fn wrap_breaks_at_spaces_and_keeps_paragraphs() {
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("one two three", 7.0, w), vec!["one two", "three"]);
        assert_eq!(wrap("a\n\nb", 10.0, w), vec!["a", "", "b"]);
        assert_eq!(wrap("abcdefghij", 4.0, w), vec!["abcd", "efgh", "ij"]);
    }

    /// Writes every kind of mark into the sample PDF and reads it back with
    /// PDFium. Skipped without PDFium unless MARKITPDF_REQUIRE_PDFIUM=1.
    #[test]
    fn saved_pdf_contains_all_marks() {
        if let Err(err) = crate::pdf::pdfium() {
            assert!(
                std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(),
                "{err:#}"
            );
            return;
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sample.pdf");
        let original = std::fs::read(path).unwrap();
        let mut state = DocState::new();
        let rect = PageRect {
            x: 72.0,
            y: 600.0,
            w: 200.0,
            h: 14.0,
        };
        for (k, style) in [Style::Highlight, Style::Underline, Style::Wavy]
            .into_iter()
            .enumerate()
        {
            let seg = Segment {
                id: format!("s{k}"),
                page: 0,
                text: "x".into(),
                char_start: k * 10,
                char_end: k * 10 + 5,
                rects: vec![PageRect {
                    y: rect.y + k as f32 * 30.0,
                    ..rect
                }],
                created_at: "t".into(),
            };
            let id = state.add_highlight(seg, Ink::Priority(Priority::P1), style, None, "t");
            state.find_mut(&id).unwrap().note = "My note".into();
        }
        let mark = |kind| Mark {
            id: crate::model::new_id(),
            page: 0,
            colour: [0x1d, 0x5b, 0xd8],
            kind,
            created_at: "t".into(),
        };
        state.marks.push(mark(MarkKind::Ink {
            points: vec![[100.0, 400.0], [150.0, 380.0], [200.0, 420.0]],
            width: 2.0,
        }));
        state.marks.push(mark(MarkKind::Sticky {
            x: 400.0,
            y: 300.0,
            text: "Sticky text".into(),
            font: Default::default(),
            font_size: 14.0,
        }));
        state.marks.push(mark(MarkKind::TextBox {
            rect: PageRect {
                x: 72.0,
                y: 500.0,
                w: 150.0,
                h: 40.0,
            },
            text: "Typed here and **wrapped** onto lines".into(),
            font_size: 12.0,
            font: Default::default(),
            border: true,
            fill: Some([255, 240, 160, 255]),
        }));
        state.marks.push(mark(MarkKind::Sticker {
            rect: PageRect {
                x: 300.0,
                y: 600.0,
                w: 60.0,
                h: 60.0,
            },
            art: "om:1F525".into(),
        }));

        let bytes = with_marks(&original, &state).unwrap();
        let pdfium = crate::pdf::pdfium().unwrap();
        let doc = pdfium.load_pdf_from_byte_vec(bytes, None).unwrap();
        let page = doc.pages().get(0).unwrap();
        let mut kinds: Vec<PdfPageAnnotationType> = page
            .annotations()
            .iter()
            .map(|a| a.annotation_type())
            .collect();
        kinds.sort_by_key(|k| *k as u32);
        for want in [
            PdfPageAnnotationType::Highlight,
            PdfPageAnnotationType::Underline,
            PdfPageAnnotationType::Squiggly,
            PdfPageAnnotationType::Ink,
            PdfPageAnnotationType::Text,
        ] {
            assert!(kinds.contains(&want), "missing {want:?} in {kinds:?}");
        }
        let notes: Vec<String> = page
            .annotations()
            .iter()
            .filter_map(|a| a.contents())
            .collect();
        assert!(notes.iter().any(|n| n == "My note"), "{notes:?}");
        assert!(notes.iter().any(|n| n == "Sticky text"), "{notes:?}");
        let text = page.text().unwrap().all();
        assert!(text.contains("Typed here"), "{text}");
        // The sticker is a picture on the page.
        assert!(
            page.objects()
                .iter()
                .any(|o| o.object_type() == PdfPageObjectType::Image)
        );
        // The text box wrapped onto more than one line.
        assert!(text.contains("lines"), "{text}");

        // The highlight shows when the page is drawn: reddish pixels where
        // it is, on an otherwise white area.
        let cfg = PdfRenderConfig::new()
            .set_target_width(595)
            .render_annotations(true);
        let img = page.render_with_config(&cfg).unwrap().as_rgba_bytes();
        let px = |x: usize, y: usize| {
            let o = (y * 595 + x) * 4;
            [img[o], img[o + 1], img[o + 2]]
        };
        // Inside the first rect (x 72..272, y 600..614 at 1px per point),
        // where the page is otherwise blank.
        let p = px(250, 607);
        assert!(p[0] > 200 && p[1] < 200, "highlight not drawn: {p:?}");
    }
}
