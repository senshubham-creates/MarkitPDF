//! Searching the text of a PDF, a few pages at a time so the window stays
//! smooth in long ones.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::model::PageRect;
use crate::pdf::PdfDoc;
use crate::selection::{self, CharBox};

/// Shortest text that is searched for.
pub const MIN_QUERY: usize = 2;
/// Searching stops after this many matches.
pub const MAX_HITS: usize = 500;

/// One match.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub page: usize,
    pub rects: Vec<PageRect>,
    /// The text before the match, the match, and the text after.
    pub around: [String; 3],
}

/// Text made ready for searching: lower case, single spaces, no hyphens at
/// line ends, and plain quotes and ligatures. Each letter knows which
/// character it came from.
#[derive(Default)]
struct Folded {
    text: Vec<char>,
    from: Vec<u32>,
}

fn fold(chars: impl Iterator<Item = char>) -> Folded {
    let mut out = Folded::default();
    // A word cut by a hyphen at the end of a line goes on after the break.
    let mut joining = false;
    for (i, c) in chars.enumerate() {
        let mut push = |c: char| {
            out.text.push(c);
            out.from.push(i as u32);
        };
        match c {
            '\u{2}' | '\u{ad}' => joining = true,
            c if c.is_whitespace() => {
                if !joining && out.text.last().is_some_and(|l| *l != ' ') {
                    out.text.push(' ');
                    out.from.push(i as u32);
                }
            }
            c => {
                joining = false;
                match c {
                    '\u{2018}' | '\u{2019}' => push('\''),
                    '\u{201c}' | '\u{201d}' => push('"'),
                    '\u{2010}' | '\u{2011}' => push('-'),
                    '\u{fb00}' => "ff".chars().for_each(push),
                    '\u{fb01}' => "fi".chars().for_each(push),
                    '\u{fb02}' => "fl".chars().for_each(push),
                    '\u{fb03}' => "ffi".chars().for_each(push),
                    '\u{fb04}' => "ffl".chars().for_each(push),
                    c => c.to_lowercase().for_each(push),
                }
            }
        }
    }
    out
}

/// Where `needle` is in `hay`, without overlaps.
fn positions(hay: &[char], needle: &[char]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0;
    while !needle.is_empty() && i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()] == *needle {
            out.push(i);
            i += needle.len();
        } else {
            i += 1;
        }
    }
    out
}

fn needle(query: &str) -> Vec<char> {
    fold(query.trim().chars()).text
}

/// Whether `text` has `query` in it, and where: the text before, the match,
/// and the text after, cut to about a line or two.
pub fn in_text(text: &str, query: &str) -> Option<[String; 3]> {
    let chars: Vec<char> = text.chars().collect();
    let f = fold(chars.iter().copied());
    let n = needle(query);
    let at = *positions(&f.text, &n).first()?;
    let (s, e) = (f.from[at] as usize, f.from[at + n.len() - 1] as usize + 1);
    Some(around(&chars, s, e))
}

const BEFORE: usize = 34;
const AFTER: usize = 60;

fn around(chars: &[char], s: usize, e: usize) -> [String; 3] {
    let clean = |c: &[char]| {
        let t: String = c
            .iter()
            .map(|c| if c.is_whitespace() { ' ' } else { *c })
            .filter(|c| !matches!(c, '\u{fffd}' | '\u{ad}'))
            .collect();
        let mut out = String::new();
        let mut joining = false;
        for c in t.chars() {
            // A hyphen at a line end: the word goes on after the break.
            if c == '\u{2}' || (joining && c == ' ') {
                joining = true;
                continue;
            }
            joining = false;
            if c.is_control() {
                continue;
            }
            if c != ' ' || !out.ends_with(' ') {
                out.push(c);
            }
        }
        out
    };
    let mut a = s.saturating_sub(BEFORE);
    // Start at a whole word.
    if a > 0 {
        a = (a..s)
            .find(|i| chars[*i].is_whitespace())
            .map_or(s, |i| i + 1);
    }
    let b = (e + AFTER).min(chars.len());
    let b = if b < chars.len() {
        (e..b)
            .rev()
            .find(|i| chars[*i].is_whitespace())
            .unwrap_or(b)
    } else {
        b
    };
    let mut before = clean(&chars[a..s]);
    if a > 0 {
        before.insert(0, '…');
    }
    let mut after = clean(&chars[e..b]);
    if b < chars.len() {
        after.push('…');
    }
    [before, clean(&chars[s..e]), after]
}

/// Searching one PDF.
#[derive(Default)]
pub struct Finder {
    query: Vec<char>,
    pub hits: Vec<Hit>,
    /// The match chosen in the list.
    pub current: Option<usize>,
    next_page: usize,
    pages: HashMap<usize, Folded>,
}

impl Finder {
    /// Starts looking for `query` from the first page (if it is new).
    pub fn set_query(&mut self, query: &str) {
        let n = needle(query);
        let n = if n.len() < MIN_QUERY { Vec::new() } else { n };
        if n != self.query {
            self.query = n;
            self.hits.clear();
            self.current = None;
            self.next_page = 0;
        }
    }

    pub fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// Searches some more pages, for about `time`. Returns the page it has
    /// got to, or `None` when it is done.
    pub fn step(&mut self, pdf: &mut PdfDoc, time: Duration) -> Option<usize> {
        let began = Instant::now();
        while self.is_searching() && self.next_page < pdf.page_count() && self.hits.len() < MAX_HITS
        {
            if began.elapsed() >= time {
                return Some(self.next_page);
            }
            let page = self.next_page;
            self.next_page += 1;
            let chars = pdf.chars(page);
            let f = self
                .pages
                .entry(page)
                .or_insert_with(|| fold(chars.iter().map(|c| c.ch)));
            self.hits.extend(hits_on(page, chars, f, &self.query));
        }
        None
    }

    /// Moves to the next match (or the one before), round the ends. The
    /// first time, to the first one from `page` on.
    pub fn go(&mut self, forward: bool, page: usize) -> Option<&Hit> {
        let n = self.hits.len();
        if n == 0 {
            return None;
        }
        let k = match (self.current, forward) {
            (Some(k), true) => (k + 1) % n,
            (Some(k), false) => (k + n - 1) % n,
            (None, _) => self.hits.iter().position(|h| h.page >= page).unwrap_or(0),
        };
        self.current = Some(k);
        self.hits.get(k)
    }
}

fn hits_on(page: usize, chars: &[CharBox], f: &Folded, query: &[char]) -> Vec<Hit> {
    let found = positions(&f.text, query);
    if found.is_empty() {
        return Vec::new();
    }
    let plain: Vec<char> = chars.iter().map(|c| c.ch).collect();
    found
        .into_iter()
        .map(|at| {
            let s = f.from[at] as usize;
            let e = f.from[at + query.len() - 1] as usize + 1;
            Hit {
                page,
                rects: selection::rects_for_range(chars, s, e),
                around: around(&plain, s, e),
            }
        })
        .collect()
}

/// A figure or table, found by its caption.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub page: usize,
    pub caption: String,
    /// The part of the page to show: the caption and what is above it (for
    /// a figure) or below it (for a table).
    pub area: PageRect,
}

/// The figures and tables of a PDF, looked up a few pages at a time.
#[derive(Default)]
pub struct Figures {
    pub found: Vec<Figure>,
    next_page: usize,
}

impl Figures {
    /// Looks through some more pages, for about `time`. Returns the page it
    /// has got to, or `None` when it is done.
    pub fn step(&mut self, pdf: &mut PdfDoc, time: Duration) -> Option<usize> {
        let began = Instant::now();
        while self.next_page < pdf.page_count() {
            if began.elapsed() >= time {
                return Some(self.next_page);
            }
            let page = self.next_page;
            self.next_page += 1;
            let size = pdf.page_sizes[page];
            self.found.extend(captions(page, size, pdf.chars(page)));
        }
        None
    }
}

/// Whether a line starts a caption ("Figure 2. …", "Fig. 3: …", "Table 1 …").
/// Says if it is a table. Sentences such as "Figure 2 shows" are not.
fn caption_kind(line: &str) -> Option<bool> {
    let mut words = line.split_whitespace();
    let table = match words.next()?.to_lowercase().trim_end_matches('.') {
        "figure" | "fig" => false,
        "table" => true,
        _ => return None,
    };
    let n = words.next()?;
    let bare = n.trim_end_matches(['.', ':', '|']);
    let number = bare.starts_with(|c: char| c.is_ascii_digit() || "IVXAS".contains(c))
        && bare.len() <= 6
        && bare
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    let ended = bare.len() < n.len();
    let next = words.next().unwrap_or("");
    let titled = next.starts_with(|c: char| c.is_uppercase() || matches!(c, '|' | '—' | '–' | '('));
    (number && (ended || titled)).then_some(table)
}

/// Whether this line is the caption of a figure or table.
pub fn is_caption(line: &str) -> bool {
    caption_kind(line).is_some()
}

fn captions(page: usize, (page_w, page_h): (f32, f32), chars: &[CharBox]) -> Vec<Figure> {
    // The page's lines: text and box.
    let mut lines: Vec<(String, PageRect)> = Vec::new();
    let mut start = 0;
    for i in 0..=chars.len() {
        if i < chars.len() && !matches!(chars[i].ch, '\n' | '\r') {
            continue;
        }
        let rects = selection::rects_for_range(chars, start, i);
        if let Some(first) = rects.first() {
            let text = selection::text_for_range(chars, start, i);
            lines.push((text, *first));
        }
        start = i + 1;
    }
    let mut out = Vec::new();
    for (k, (text, r)) in lines.iter().enumerate() {
        let Some(table) = caption_kind(text) else {
            continue;
        };
        let tall = (page_h * 0.3).min(260.0);
        let (top, bottom) = if table {
            (r.y - 6.0, r.y + r.h + tall)
        } else {
            (r.y - tall, r.y + r.h + 6.0)
        };
        let (top, bottom) = (top.max(0.0), bottom.min(page_h));
        // Keep to the caption's column when the page has two.
        let half = page_w / 2.0;
        let (x, w) = if r.x + r.w < half * 1.02 && r.w > half * 0.5 {
            (0.0, half)
        } else if r.x > half * 0.98 {
            (half, half)
        } else {
            (page_w * 0.06, page_w * 0.88)
        };
        // A caption that goes on to a second line.
        let mut caption = text.clone();
        if let Some((next, n)) = lines.get(k + 1)
            && !caption.ends_with('.')
            && n.y > r.y
            && n.y - r.y < r.h * 1.8
        {
            caption = format!("{caption} {next}");
        }
        if caption.chars().count() > 140 {
            caption = caption.chars().take(139).collect::<String>() + "…";
        }
        out.push(Figure {
            page,
            caption: caption.split_whitespace().collect::<Vec<_>>().join(" "),
            area: PageRect {
                x,
                y: top,
                w,
                h: bottom - top,
            },
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_words_across_lines_and_odd_letters() {
        let hit = |t: &str, q: &str| in_text(t, q).map(|a| a[1].clone());
        assert_eq!(
            hit("Margin  Notes", "margin notes").unwrap(),
            "Margin Notes"
        );
        assert_eq!(hit("the mar\u{2}\r\ngin is", "margin").unwrap(), "margin");
        assert_eq!(hit("line one\r\nline two", "one line").unwrap(), "one line");
        assert_eq!(
            hit("the e\u{fb03}cient", "efficient").unwrap(),
            "e\u{fb03}cient"
        );
        assert_eq!(hit("don\u{2019}t", "don't").unwrap(), "don\u{2019}t");
        assert_eq!(hit("nothing", "x"), None);
        assert_eq!(hit("nothing", "  "), None);
    }

    #[test]
    fn captions_are_told_from_sentences() {
        for (line, kind) in [
            ("Figure 1. How the study ran", Some(false)),
            ("Fig. 2: Results", Some(false)),
            ("Fig. 3a Mean scores", Some(false)),
            ("Table 1 | Groups", Some(true)),
            ("TABLE II. Groups", Some(true)),
            ("Figure 2 shows the results", None),
            ("Table of contents", None),
            ("Figures are useful", None),
            ("The figure 2.", None),
        ] {
            assert_eq!(caption_kind(line), kind, "{line}");
        }
    }

    #[test]
    fn shows_whole_words_around_a_match() {
        let t = "It is a small habit, writing a short note in the margin of a page, and \
                 asks whether it changes what a reader keeps after some weeks have passed.";
        let [a, m, b] = in_text(t, "margin").unwrap();
        assert!(a.starts_with("…") && a.ends_with("in the "), "{a}");
        assert_eq!(m, "margin");
        assert!(b.starts_with(" of a page") && b.ends_with('…'), "{b}");
    }

    #[test]
    fn steps_through_matches_in_a_pdf() {
        if let Err(e) = crate::pdf::pdfium() {
            assert!(std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(), "{e:#}");
            return;
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/outline.pdf");
        let mut pdf = PdfDoc::open(std::fs::read(path).unwrap()).unwrap();
        let mut f = Finder::default();
        f.set_query("2");
        assert!(!f.is_searching(), "one letter is too short");
        f.set_query("2.");
        // No time: it stops before the first page.
        assert_eq!(f.step(&mut pdf, Duration::ZERO), Some(0));
        while f.step(&mut pdf, Duration::from_secs(5)).is_some() {}
        let pages: Vec<usize> = f.hits.iter().map(|h| h.page).collect();
        assert_eq!(pages, [1, 2]);
        assert!((f.hits[0].rects[0].x - 72.0).abs() < 2.0);
        // Starts from the page you are on, and goes round.
        assert_eq!(f.go(true, 2).unwrap().page, 2);
        assert_eq!(f.go(true, 2).unwrap().page, 1);
        assert_eq!(f.go(false, 2).unwrap().page, 2);
        // The same words again keep the place; new ones start over.
        f.set_query("2. ");
        assert_eq!(f.current, Some(1));
        f.set_query("zzz");
        assert!(f.step(&mut pdf, Duration::from_secs(5)).is_none() && f.hits.is_empty());
    }
}
