//! Text selection geometry: which character is under the pointer, and which
//! rectangles a selected range of characters covers.
//!
//! Works on page coordinates in PDF points with a top-left origin, so it has
//! no dependency on PDFium or the UI and can be unit-tested.

use crate::model::PageRect;

/// One character of a page's text layer.
#[derive(Debug, Clone, PartialEq)]
pub struct CharBox {
    pub ch: char,
    /// None for characters PDFium generates without a position (some spaces
    /// and line breaks).
    pub rect: Option<PageRect>,
}

/// A page's characters as bytes: each its code and its box (not numbers if it
/// has none).
pub fn pack(chars: &[CharBox]) -> Vec<u8> {
    let mut out = Vec::with_capacity(chars.len() * 20);
    for c in chars {
        out.extend((c.ch as u32).to_le_bytes());
        let r = c.rect.map_or([f32::NAN; 4], |r| [r.x, r.y, r.w, r.h]);
        out.extend(r.iter().flat_map(|v| v.to_le_bytes()));
    }
    out
}

/// What [`pack`] made. `None` if it isn't that.
pub fn unpack(bytes: &[u8]) -> Option<Vec<CharBox>> {
    let (all, rest) = bytes.as_chunks::<20>();
    let one = |b: &[u8; 20]| {
        let word = |i: usize| [b[i], b[i + 1], b[i + 2], b[i + 3]];
        let [x, y, w, h] = [4, 8, 12, 16].map(|i| f32::from_le_bytes(word(i)));
        Some(CharBox {
            ch: char::from_u32(u32::from_le_bytes(word(0)))?,
            rect: [x, y, w, h]
                .iter()
                .all(|v| v.is_finite())
                .then_some(PageRect { x, y, w, h }),
        })
    };
    rest.is_empty().then(|| all.iter().map(one).collect())?
}

/// Index of the character under (x, y), or the closest one if the point is
/// between characters. Returns None when the page has no positioned text, or
/// when the point is far from any text (`max_dist` points).
pub fn hit_char(chars: &[CharBox], x: f32, y: f32, max_dist: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, c) in chars.iter().enumerate() {
        let Some(r) = c.rect else { continue };
        if r.contains(x, y) {
            return Some(i);
        }
        let dx = if x < r.x {
            r.x - x
        } else if x > r.x + r.w {
            x - (r.x + r.w)
        } else {
            0.0
        };
        let dy = if y < r.y {
            r.y - y
        } else if y > r.y + r.h {
            y - (r.y + r.h)
        } else {
            0.0
        };
        // Being on the right line matters more than being near horizontally.
        let d = dx + dy * 4.0;
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.filter(|&(_, d)| d <= max_dist).map(|(i, _)| i)
}

/// Normalises a drag from `a` to `b` (either order) into a half-open range.
pub fn range(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b) + 1)
}

/// `start..end` widened so that no word is cut at either end.
pub fn whole_words(chars: &[CharBox], start: usize, end: usize) -> (usize, usize) {
    let in_word = |i: usize| {
        chars
            .get(i)
            .is_some_and(|c| c.ch.is_alphanumeric() || matches!(c.ch, '\'' | '’' | '-' | '_'))
    };
    let (mut s, mut e) = (start, end.min(chars.len()));
    while s > 0 && in_word(s) && in_word(s - 1) {
        s -= 1;
    }
    while e > 0 && in_word(e - 1) && in_word(e) {
        e += 1;
    }
    (s, e)
}

/// Text of the characters in `start..end`.
pub fn text_for_range(chars: &[CharBox], start: usize, end: usize) -> String {
    let end = end.min(chars.len());
    let raw: String = chars[start.min(end)..end].iter().map(|c| c.ch).collect();
    // PDFium uses \r\n between lines; normalise to single spaces between lines.
    raw.replace("\r\n", "\n")
        .replace(['\r', '\u{2}'], "")
        .trim()
        .to_string()
}

/// One rectangle per line of text covered by `start..end`. Characters are
/// joined into a line while they overlap vertically and keep moving right.
pub fn rects_for_range(chars: &[CharBox], start: usize, end: usize) -> Vec<PageRect> {
    let end = end.min(chars.len());
    let mut lines: Vec<PageRect> = Vec::new();
    for c in &chars[start.min(end)..end] {
        let Some(r) = c.rect else { continue };
        if r.w <= 0.0 || r.h <= 0.0 {
            continue;
        }
        if let Some(cur) = lines.last_mut() {
            let overlap = (cur.y + cur.h).min(r.y + r.h) - cur.y.max(r.y);
            let same_line = overlap > 0.5 * r.h.min(cur.h) && r.x + 0.5 >= cur.x;
            if same_line {
                let x0 = cur.x.min(r.x);
                let y0 = cur.y.min(r.y);
                let x1 = (cur.x + cur.w).max(r.x + r.w);
                let y1 = (cur.y + cur.h).max(r.y + r.h);
                *cur = PageRect {
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                };
                continue;
            }
        }
        lines.push(r);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_come_back_as_they_were() {
        let rect = Some(PageRect {
            x: 1.5,
            y: 2.0,
            w: 3.0,
            h: 4.25,
        });
        let all = ['a', '\n', '😀'].map(|ch| CharBox {
            ch,
            rect: rect.filter(|_| ch != '\n'),
        });
        let bytes = pack(&all);
        assert_eq!(unpack(&bytes).unwrap(), all);
        assert_eq!(unpack(&bytes[1..]), None);
        assert_eq!(unpack(&[0xff; 20]), None);
    }

    /// Two lines of text: "ab" on y=10 and "cd" on y=30, each char 10pt wide.
    fn sample() -> Vec<CharBox> {
        let mk = |ch, x, y| CharBox {
            ch,
            rect: Some(PageRect {
                x,
                y,
                w: 10.0,
                h: 12.0,
            }),
        };
        vec![
            mk('a', 0.0, 10.0),
            mk('b', 10.0, 10.0),
            CharBox {
                ch: '\r',
                rect: None,
            },
            CharBox {
                ch: '\n',
                rect: None,
            },
            mk('c', 0.0, 30.0),
            mk('d', 10.0, 30.0),
        ]
    }

    #[test]
    fn widens_to_whole_words() {
        let c: Vec<CharBox> = "The cell's cycle, twice"
            .chars()
            .map(|ch| CharBox { ch, rect: None })
            .collect();
        // From inside "cell's" to inside "cycle".
        assert_eq!(whole_words(&c, 6, 13), (4, 16));
        // Ending on the comma or starting at a space adds nothing.
        assert_eq!(whole_words(&c, 4, 17), (4, 17));
        assert_eq!(whole_words(&c, 3, 10), (3, 10));
        assert_eq!(whole_words(&c, 19, 99), (18, 23));
    }

    #[test]
    fn hit_inside_and_near() {
        let c = sample();
        assert_eq!(hit_char(&c, 15.0, 15.0, 20.0), Some(1));
        assert_eq!(hit_char(&c, 25.0, 35.0, 20.0), Some(5)); // right of "d"
        assert_eq!(hit_char(&c, 500.0, 500.0, 20.0), None);
    }

    #[test]
    fn range_any_direction() {
        assert_eq!(range(5, 1), (1, 6));
        assert_eq!(range(1, 5), (1, 6));
    }

    #[test]
    fn text_joins_lines_with_newline() {
        let c = sample();
        let (s, e) = range(0, 5);
        assert_eq!(text_for_range(&c, s, e), "ab\ncd");
    }

    #[test]
    fn one_rect_per_line() {
        let c = sample();
        let rects = rects_for_range(&c, 0, 6);
        assert_eq!(
            rects,
            vec![
                PageRect {
                    x: 0.0,
                    y: 10.0,
                    w: 20.0,
                    h: 12.0
                },
                PageRect {
                    x: 0.0,
                    y: 30.0,
                    w: 20.0,
                    h: 12.0
                },
            ]
        );
    }

    #[test]
    fn out_of_bounds_range_is_clamped() {
        let c = sample();
        assert_eq!(rects_for_range(&c, 4, 99).len(), 1);
        assert_eq!(text_for_range(&c, 4, 99), "cd");
    }
}
