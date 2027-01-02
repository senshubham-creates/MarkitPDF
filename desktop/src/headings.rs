//! Sections for PDFs that have no list of their own, worked out from how
//! the text looks: larger or bold lines that stand alone, and their
//! numbers ("2.1"). Nothing leaves the computer.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::pdf::{OutlineItem, PdfDoc};

/// A line of text and how it looks (points, from the page's top left).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Line {
    pub page: usize,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub size: f32,
    pub bold: bool,
    /// The font's name, if the whole line has the same one.
    pub font: String,
}

/// Reads a PDF a little at a time.
#[derive(Default)]
pub struct Headings {
    lines: Vec<Line>,
    next_page: usize,
    pub done: bool,
    /// No page had any text: they are pictures (a scan).
    pub no_text: bool,
}

const MAX_LENGTH: usize = 140;
const MAX_LEVELS: usize = 4;

impl Headings {
    /// Reads some more pages, for about `time`. Returns the sections once,
    /// when it is done.
    pub fn step(&mut self, pdf: &mut PdfDoc, time: Duration) -> Option<Vec<OutlineItem>> {
        if self.done {
            return None;
        }
        let began = Instant::now();
        while self.next_page < pdf.page_count() {
            self.lines.extend(pdf.lines(self.next_page));
            self.next_page += 1;
            if began.elapsed() >= time {
                return None;
            }
        }
        self.done = true;
        let lines = std::mem::take(&mut self.lines);
        self.no_text = lines.is_empty();
        Some(sections(&lines, &pdf.page_sizes))
    }

    pub fn page(&self) -> usize {
        self.next_page
    }
}

/// Font sizes as whole tenths, to compare them.
fn tenths(size: f32) -> i32 {
    (size * 10.0).round() as i32
}

/// The size and weight of a heading; the more prominent, the greater.
type Look = (i32, bool);

struct Heading {
    page: usize,
    y: f32,
    bottom: f32,
    title: String,
    look: Look,
    /// Parts of its number: 2 for "2.1".
    depth: Option<usize>,
    lines: usize,
    /// Only its font sets it apart.
    font_only: bool,
}

fn sections(lines: &[Line], sizes: &[(f32, f32)]) -> Vec<OutlineItem> {
    // The text's own size is the one most characters have.
    let mut by_size: HashMap<i32, usize> = HashMap::new();
    for l in lines {
        *by_size.entry(tenths(l.size)).or_default() += l.text.len();
    }
    let Some(body) = by_size.iter().max_by_key(|(s, n)| (**n, -**s)) else {
        return Vec::new();
    };
    let body = *body.0 as f32 / 10.0;
    // A heavy font sets a line apart, unless all of the text is in it.
    let (mut heavy, mut all) = (0, 0);
    for l in lines.iter().filter(|l| tenths(l.size) == tenths(body)) {
        all += l.text.len();
        heavy += if l.bold { l.text.len() } else { 0 };
    }
    let body_bold = heavy * 2 > all;
    // So does a font hardly used for anything else, as journals do.
    let mut fonts: HashMap<&str, usize> = HashMap::new();
    for l in lines {
        *fonts.entry(&l.font).or_default() += l.text.len();
    }
    let total: usize = fonts.values().sum();
    let apart = |l: &Line| !l.font.is_empty() && fonts[l.font.as_str()] * 20 < total;
    let running = running_lines(lines, sizes);

    let mut found: Vec<Heading> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if running.contains(&i) {
            continue;
        }
        let depth = number(&l.text);
        let large = l.size >= body * 1.12;
        let bold = l.bold && (large || !body_bold) || !large && apart(l);
        let look = (tenths(l.size), bold);
        // A long heading goes on in the next line.
        if let Some(h) = found.last_mut()
            && h.page == l.page
            && h.look == look
            && depth.is_none()
            && (bold || large)
            && l.y >= h.bottom - l.h * 0.5
            && l.y - h.bottom < l.size * 0.7
        {
            if !h.title.ends_with('-') {
                h.title.push(' ');
            }
            h.title.push_str(&l.text);
            h.bottom = l.y + l.h;
            h.lines += 1;
            continue;
        }
        if !is_heading(l, depth, bold, body) {
            continue;
        }
        let font_only = bold && !l.bold && !large;
        // In a list of references those are names of books and journals.
        let in_references = found.iter().rev().find(|h| !h.font_only).is_some_and(|h| {
            let name = h.title.trim_start_matches(|c: char| !c.is_alphabetic());
            ["references", "bibliography"].contains(&name.to_lowercase().as_str())
        });
        if font_only && depth.is_none() && in_references {
            continue;
        }
        // Something else on the same line: a table's row, say.
        let same_row = |o: &Line| {
            let gap = o.x - l.x - l.w;
            o.page == l.page && (o.y - l.y).abs() < l.h * 0.4 && (0.0..60.0).contains(&gap)
        };
        if !large && lines[i + 1..].iter().take(3).any(same_row) {
            continue;
        }
        found.push(Heading {
            page: l.page,
            y: l.y,
            bottom: l.y + l.h,
            title: l.text.clone(),
            look,
            depth,
            lines: 1,
            font_only,
        });
    }
    // More than that is text in a large or bold font.
    found.retain(|h| h.lines <= 3 && h.title.chars().count() <= MAX_LENGTH);

    // A single one is more likely a label in a picture.
    let mut alone: HashMap<Look, usize> = HashMap::new();
    for h in &found {
        *alone.entry(h.look).or_default() += 1;
    }
    found.retain(|h| !h.font_only || h.depth.is_some() || alone[&h.look] > 1);
    // "A." comes under "I.", as in many journals.
    let kind = |h: &Heading, chars: &str| {
        let first = h.title.split(' ').next().unwrap_or("");
        h.depth == Some(1)
            && first
                .strip_suffix('.')
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| chars.contains(c)))
    };
    if found.iter().filter(|h| kind(h, "IVX")).count() > 1 {
        for h in &mut found {
            if kind(h, "ABCDEFGHJKLMN") {
                h.depth = Some(2);
            }
        }
    }

    // The PDF's own title isn't a section.
    if let Some(top) = found.iter().map(|h| h.look.0).max()
        && found.len() > 1
        && found.iter().filter(|h| h.look.0 == top).count() == 1
        && let Some(i) = found.iter().position(|h| h.look.0 == top)
        && found[i].page == 0
        && found[i].depth.is_none()
    {
        found.remove(i);
    }
    // Leave out the least prominent ones when there are far too many.
    let most = sizes.len() * 6 + 12;
    while found.len() > most {
        let Some(least) = found.iter().map(|h| h.look).min() else {
            break;
        };
        found.retain(|h| h.look != least);
    }
    if found.len() < 2 {
        return Vec::new();
    }
    let levels = levels(&found);
    let list: Vec<(usize, OutlineItem)> = found
        .into_iter()
        .zip(levels)
        .map(|(h, level)| {
            let item = OutlineItem {
                title: h.title,
                page: Some(h.page),
                y: Some(h.y),
                children: Vec::new(),
            };
            (level, item)
        })
        .collect();
    nest(list)
}

fn is_heading(l: &Line, depth: Option<usize>, bold: bool, body: f32) -> bool {
    let t = l.text.as_str();
    let n = t.chars().count();
    let letters = t.chars().filter(|c| c.is_alphabetic()).count();
    if n > MAX_LENGTH || letters < 3 || letters * 2 < n || t.contains("....") || t.contains(". . .")
    {
        return false;
    }
    if crate::find::is_caption(t) || t.starts_with(['•', '–', '—', '-', '“', '"', '(', '['])
    {
        return false;
    }
    let first = t.chars().find(|c| c.is_alphabetic());
    let large = l.size >= body * 1.12;
    if depth.is_none() && first.is_some_and(char::is_lowercase) && !large {
        return false;
    }
    if large {
        return !t.ends_with([',', ';']);
    }
    if l.size < body * 0.88 {
        return false;
    }
    let sentence = t.ends_with(['.', ',', ';', ':', '!']);
    let capitals = !t.chars().any(char::is_lowercase);
    if bold {
        return n <= 100 && (!sentence || depth.is_some());
    }
    // Not set apart by its look, but by its number or its name.
    let named = matches!(
        t.to_lowercase().as_str(),
        "abstract" | "introduction" | "conclusion" | "conclusions" | "references" | "bibliography"
    );
    named || (capitals && depth.is_some() && n <= 80 && !sentence)
}

/// How many parts a heading's number has: 2 for "2.1 Method", 1 for
/// "Chapter 3". `None` without one.
fn number(text: &str) -> Option<usize> {
    let (first, rest) = text.split_once(' ')?;
    let next = rest.trim_start().chars().next()?;
    if matches!(
        first.to_lowercase().as_str(),
        "chapter" | "part" | "appendix"
    ) {
        return (next.is_ascii_digit() || next.is_uppercase()).then_some(1);
    }
    if !next.is_alphabetic() {
        return None;
    }
    let ended = first.ends_with(['.', ')']);
    let bare = first.trim_end_matches(['.', ')']);
    let parts: Vec<&str> = bare.split('.').collect();
    let digits = |p: &str| (1..=2).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit());
    let letter = parts[0].len() == 1 && parts[0].starts_with(|c: char| c.is_ascii_uppercase());
    let roman = ended && bare.len() <= 5 && bare.chars().all(|c| "IVX".contains(c));
    if !bare.is_empty() && parts.len() == 1 && (roman || letter && ended) {
        return Some(1);
    }
    let ok =
        (digits(parts[0]) || letter && parts.len() > 1) && parts[1..].iter().all(|p| digits(p));
    ok.then_some(parts.len())
}

/// Lines repeated at the top or bottom of the pages, and page numbers.
fn running_lines(lines: &[Line], sizes: &[(f32, f32)]) -> HashSet<usize> {
    let mut pages: HashMap<(String, bool), Vec<usize>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        let tall = sizes.get(l.page).map_or(800.0, |s| s.1);
        let top = l.y < tall * 0.1;
        if top || l.y + l.h > tall * 0.9 {
            let same: String = l.text.chars().filter(|c| c.is_alphabetic()).collect();
            pages.entry((same, top)).or_default().push(i);
        }
    }
    let enough = if sizes.len() < 4 { 2 } else { 3 };
    pages
        .into_values()
        .filter(|at| {
            let on: HashSet<usize> = at.iter().map(|i| lines[*i].page).collect();
            on.len() >= enough
        })
        .flatten()
        .collect()
}

/// How deep each heading goes: by its number, else as the others that look
/// the same, else by how prominent it is.
fn levels(found: &[Heading]) -> Vec<usize> {
    // The usual depth of the numbered ones with each look.
    let mut depths: HashMap<Look, Vec<usize>> = HashMap::new();
    for h in found {
        if let Some(d) = h.depth {
            depths.entry(h.look).or_default().push(d - 1);
        }
    }
    let numbered: HashMap<Look, usize> = depths
        .into_iter()
        .map(|(look, mut d)| {
            d.sort_unstable();
            (look, d[d.len() / 2])
        })
        .collect();
    let mut looks: Vec<Look> = found.iter().map(|h| h.look).collect();
    looks.sort_unstable();
    looks.dedup();
    looks.reverse();
    let mut of_look: HashMap<Look, usize> = HashMap::new();
    let mut above: Option<usize> = None;
    for look in looks {
        let level = match numbered.get(&look) {
            Some(d) => *d,
            // Between two numbered looks it is as deep as the one below.
            None => above.map_or(0, |a| a + 1),
        };
        above = Some(level);
        of_look.insert(look, level.min(MAX_LEVELS - 1));
    }
    // Ones more prominent than chapter 1 (parts of a book) hold it.
    let holds = found
        .iter()
        .any(|h| h.depth.is_none() && numbered.iter().any(|(l, d)| *d == 0 && h.look.0 > l.0));
    found
        .iter()
        .map(|h| match h.depth {
            Some(d) => (d - 1 + holds as usize).min(MAX_LEVELS),
            None => {
                let same_as_numbered = numbered.contains_key(&h.look);
                of_look[&h.look] + (holds && same_as_numbered) as usize
            }
        })
        .collect()
}

/// Puts each under the last one that is less deep.
fn nest(list: Vec<(usize, OutlineItem)>) -> Vec<OutlineItem> {
    fn close(open: &mut Vec<(usize, OutlineItem)>, top: &mut Vec<OutlineItem>, level: usize) {
        while open.last().is_some_and(|o| o.0 >= level) {
            if let Some((_, item)) = open.pop() {
                match open.last_mut() {
                    Some((_, parent)) => parent.children.push(item),
                    None => top.push(item),
                }
            }
        }
    }
    let mut top = Vec::new();
    let mut open: Vec<(usize, OutlineItem)> = Vec::new();
    for (level, item) in list {
        close(&mut open, &mut top, level);
        open.push((level, item));
    }
    close(&mut open, &mut top, 0);
    top
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(page: usize, y: f32, size: f32, bold: bool, text: &str) -> Line {
        Line {
            page,
            text: text.into(),
            x: 72.0,
            y,
            w: text.len() as f32 * size * 0.5,
            h: size * 1.2,
            size,
            bold,
            font: String::new(),
        }
    }

    fn body(page: usize, y: f32) -> Line {
        let text =
            "Words that fill a whole line of the page and go on to the next one, as text does,";
        line(page, y, 10.0, false, text)
    }

    fn names(o: &[OutlineItem]) -> Vec<String> {
        let mut out = Vec::new();
        for i in o {
            out.push(i.title.clone());
            out.extend(names(&i.children).into_iter().map(|n| format!("> {n}")));
        }
        out
    }

    #[test]
    fn finds_numbered_sections_and_leaves_out_the_rest() {
        let mut lines = vec![
            line(0, 80.0, 20.0, true, "How margin notes help"),
            line(0, 104.0, 20.0, true, "students remember"),
            line(0, 150.0, 10.0, false, "Abstract"),
            body(0, 170.0),
            line(0, 200.0, 12.0, true, "1. Introduction"),
            body(0, 220.0),
            line(0, 240.0, 10.0, true, "Important."),
            line(0, 300.0, 10.0, true, "Figure 1. A long bold caption"),
        ];
        for p in 0..4 {
            lines.push(line(p, 20.0, 12.0, true, "Journal of Reading"));
            lines.push(body(p, 400.0));
            lines.push(body(p, 420.0));
            lines.push(line(p, 780.0, 12.0, true, &format!("Page {p}")));
        }
        lines.push(line(1, 100.0, 12.0, true, "2. Method"));
        lines.push(line(
            1,
            130.0,
            10.0,
            true,
            "2.1 A heading that is so long that it goes on",
        ));
        lines.push(line(1, 142.5, 10.0, true, "in the next line"));
        lines.push(line(2, 100.0, 12.0, true, "References"));
        let o = sections(&lines, &[(600.0, 800.0); 4]);
        assert_eq!(
            names(&o),
            [
                "Abstract",
                "1. Introduction",
                "2. Method",
                "> 2.1 A heading that is so long that it goes on in the next line",
                "References",
            ]
        );
        assert_eq!((o[2].page, o[2].y), (Some(1), Some(100.0)));
    }

    #[test]
    fn finds_sections_by_size_alone() {
        let mut lines = Vec::new();
        for p in 0..3 {
            lines.push(line(p, 100.0, 18.0, false, ["Birds", "Fish", "Trees"][p]));
            lines.push(body(p, 130.0));
            lines.push(line(p, 200.0, 13.0, false, ["Wings", "Fins", "Leaves"][p]));
            lines.push(body(p, 220.0));
            lines.push(body(p, 240.0));
        }
        let o = sections(&lines, &[(600.0, 800.0); 3]);
        assert_eq!(
            names(&o),
            ["Birds", "> Wings", "Fish", "> Fins", "Trees", "> Leaves"]
        );
    }

    #[test]
    fn letters_go_under_roman_numbers() {
        let mut lines = Vec::new();
        for (i, t) in ["I. Methods", "A. People", "B. Tasks", "II. Results"]
            .iter()
            .enumerate()
        {
            lines.push(line(0, 100.0 * i as f32 + 90.0, 9.0, true, t));
            lines.push(body(0, 100.0 * i as f32 + 110.0));
        }
        let o = sections(&lines, &[(600.0, 800.0)]);
        assert_eq!(
            names(&o),
            ["I. Methods", "> A. People", "> B. Tasks", "II. Results"]
        );
    }

    #[test]
    fn plain_text_has_none() {
        let lines: Vec<Line> = (0..30).map(|i| body(0, 20.0 * i as f32)).collect();
        assert!(sections(&lines, &[(600.0, 800.0)]).is_empty());
        assert!(sections(&[], &[(600.0, 800.0)]).is_empty());
    }

    #[test]
    fn reads_numbers() {
        assert_eq!(number("2.1 Method"), Some(2));
        assert_eq!(number("3. Results"), Some(1));
        assert_eq!(number("IV. Results"), Some(1));
        assert_eq!(number("A.2 More"), Some(2));
        assert_eq!(number("Chapter 7"), Some(1));
        for t in [
            "A study of birds",
            "2019 was a year",
            "3.5 % of them",
            "I saw them",
        ] {
            assert_eq!(number(t), None, "{t}");
        }
    }
}
