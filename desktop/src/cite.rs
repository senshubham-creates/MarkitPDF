//! Citations: what a mark such as "[2]" or "(Smith et al., 2019)" in the
//! text refers to, and where that is in the list of references.

use crate::pdf::PdfDoc;
use crate::selection::{self, CharBox};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cited {
    Number(u32),
    Name { surname: String, year: String },
}

/// One entry of the list of references.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub page: usize,
    pub y: f32,
    pub number: Option<u32>,
    pub text: String,
}

/// The references are looked for in this many pages from the end.
const LOOK_BACK: usize = 80;

fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// A year such as "2019" or "2019a" in `s`.
fn year_in(s: &str) -> Option<String> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .find(|w| {
            w.len() >= 4
                && w.len() <= 5
                && (w.starts_with("19") || w.starts_with("20") || w.starts_with("18"))
                && digits(&w[..4])
                && w[4..].chars().all(|c| c.is_ascii_lowercase())
        })
        .map(str::to_string)
}

fn first_name(s: &str) -> Option<String> {
    s.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
        .find(|w| w.chars().count() > 1 && w.starts_with(char::is_uppercase) && *w != "See")
        .map(str::to_string)
}

/// The citation at character `at` of a page, if it is in one.
pub fn cited(chars: &[CharBox], at: usize) -> Option<Cited> {
    // The brackets round it.
    let from = at.saturating_sub(160);
    let to = (at + 160).min(chars.len());
    let mut open = None;
    for i in (from..=at.min(chars.len().checked_sub(1)?)).rev() {
        match chars[i].ch {
            '[' | '(' => {
                open = Some(i);
                break;
            }
            ']' | ')' if i != at => break,
            _ => {}
        }
    }
    let Some(open) = open else {
        // On the name before "(2019)".
        return name_before_year(chars, at);
    };
    let close = (open + 1..to).find(|&i| matches!(chars[i].ch, ']' | ')'))?;
    let inner: String = chars[open + 1..close].iter().map(|c| c.ch).collect();
    if chars[open].ch == '[' {
        let numbers = inner.chars().any(|c| c.is_ascii_digit())
            && inner
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_whitespace() || ",;-–—".contains(c));
        if !numbers {
            return None;
        }
        // The number under the pointer, or the nearest one.
        let mut best: Option<(usize, u32)> = None;
        let mut i = open + 1;
        while i < close {
            if !chars[i].ch.is_ascii_digit() {
                i += 1;
                continue;
            }
            let s = i;
            while i < close && chars[i].ch.is_ascii_digit() {
                i += 1;
            }
            let n: String = chars[s..i].iter().map(|c| c.ch).collect();
            let far = if at < s {
                s - at
            } else {
                at.saturating_sub(i - 1)
            };
            if let Ok(n) = n.parse()
                && best.is_none_or(|(d, _)| far < d)
            {
                best = Some((far, n));
            }
        }
        return best.map(|(_, n)| Cited::Number(n));
    }
    // (Smith, 2019; Jones and Lee, 2020)
    let mut s = open + 1;
    let mut piece = String::new();
    for part in inner.split(';') {
        let n = part.chars().count();
        piece = part.to_string();
        if at <= s + n {
            break;
        }
        s += n + 1;
    }
    let year = year_in(&piece)?;
    match first_name(&piece) {
        Some(surname) => Some(Cited::Name { surname, year }),
        // Smith et al. (2019)
        None => {
            let before: String = chars[open.saturating_sub(60)..open]
                .iter()
                .map(|c| c.ch)
                .collect();
            Some(Cited::Name {
                surname: author_at_end(&before)?,
                year,
            })
        }
    }
}

/// "Smith", from "… as shown by Smith and Jones", "… Smith et al.".
fn author_at_end(before: &str) -> Option<String> {
    let mut words: Vec<&str> = before.split_whitespace().collect();
    let strip = |w: &str| w.trim_matches(|c: char| !c.is_alphabetic()).to_string();
    while matches!(words.last().map(|w| strip(w)).as_deref(), Some("al" | "et")) {
        words.pop();
    }
    let name = |w: &str| strip(w).chars().next().is_some_and(char::is_uppercase);
    let last = words.pop().filter(|w| name(w))?;
    let joined = matches!(words.last().copied(), Some("and" | "&"));
    if joined
        && words.len() > 1
        && let Some(w) = words.get(words.len() - 2).filter(|w| name(w))
    {
        return Some(strip(w));
    }
    Some(strip(last))
}

fn name_before_year(chars: &[CharBox], at: usize) -> Option<Cited> {
    let end = (at + 40).min(chars.len());
    let open = (at..end).find(|&i| chars[i].ch == '(')?;
    let close = (open..(open + 8).min(chars.len())).find(|&i| chars[i].ch == ')')?;
    let inner: String = chars[open + 1..close].iter().map(|c| c.ch).collect();
    let year = year_in(&inner).filter(|y| *y == inner.trim())?;
    // Only on the names themselves: capitals, "and", "et al.".
    let between: String = chars[at..open].iter().map(|c| c.ch).collect();
    let words = between.split_whitespace().skip(1).all(|w| {
        w.starts_with(char::is_uppercase) || matches!(w, "and" | "&" | "et" | "al." | "al")
    });
    let (s, e) = selection::whole_words(chars, at, at + 1);
    let word: String = chars[s..e].iter().map(|c| c.ch).collect();
    let on_name =
        word.starts_with(char::is_uppercase) || matches!(word.as_str(), "and" | "et" | "al");
    if !words || !on_name {
        return None;
    }
    let before: String = chars[open.saturating_sub(60)..open]
        .iter()
        .map(|c| c.ch)
        .collect();
    Some(Cited::Name {
        surname: author_at_end(&before)?,
        year,
    })
}

struct Line {
    page: usize,
    text: String,
    x: f32,
    y: f32,
    w: f32,
}

fn is_heading(line: &str) -> bool {
    let t = line
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c.is_whitespace())
        .trim_end_matches([':', '.', ' '])
        .to_lowercase();
    matches!(
        t.as_str(),
        "references"
            | "bibliography"
            | "works cited"
            | "literature cited"
            | "reference list"
            | "references and notes"
            | "r e f e r e n c e s"
    )
}

fn lines_of(pdf: &mut PdfDoc, page: usize) -> Vec<Line> {
    let chars = pdf.chars(page);
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..=chars.len() {
        if i < chars.len() && !matches!(chars[i].ch, '\n' | '\r') {
            continue;
        }
        if let Some(r) = selection::rects_for_range(chars, start, i).first() {
            let text = selection::text_for_range(chars, start, i);
            if !text.is_empty() {
                out.push(Line {
                    page,
                    text,
                    x: r.x,
                    y: r.y,
                    w: r.w,
                });
            }
        }
        start = i + 1;
    }
    out
}

/// "[12]" or "12." at the start of a line.
fn leading_number(line: &str) -> Option<u32> {
    let t = line.trim_start();
    if let Some(r) = t.strip_prefix('[') {
        let n = r.split(']').next()?;
        return digits(n.trim()).then(|| n.trim().parse().ok())?;
    }
    let n: String = t.chars().take_while(char::is_ascii_digit).collect();
    let after = t[n.len()..].chars().next()?;
    (digits(&n) && n.len() <= 3 && matches!(after, '.' | ')' | ' '))
        .then(|| n.parse().ok())
        .flatten()
}

/// The list of references, or nothing if the PDF has none that can be told.
pub fn references(pdf: &mut PdfDoc) -> Vec<Reference> {
    let n = pdf.page_count();
    let mut lines: Vec<Line> = Vec::new();
    for page in (n.saturating_sub(LOOK_BACK)..n).rev() {
        let mut here = lines_of(pdf, page);
        let head = here.iter().rposition(|l| is_heading(&l.text));
        if let Some(h) = head {
            here.drain(..=h);
        }
        here.append(&mut lines);
        lines = here;
        if head.is_some() {
            return entries(lines);
        }
    }
    Vec::new()
}

fn entries(lines: Vec<Line>) -> Vec<Reference> {
    let numbered = lines
        .iter()
        .take(3)
        .any(|l| leading_number(&l.text) == Some(1));
    let mut out: Vec<Reference> = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        // A page number on its own line.
        if digits(l.text.trim()) && l.w < 40.0 {
            continue;
        }
        let number = leading_number(&l.text);
        let starts = if numbered {
            let next = out.iter().filter_map(|r| r.number).max().unwrap_or(0) + 1;
            number == Some(next)
        } else {
            // A hanging indent: an entry's other lines are further in. Or
            // none: the line before ended the entry, and this one has a
            // name and a year.
            let near = |m: &&Line| m.page == l.page && (m.x - l.x).abs() < 40.0;
            let left = lines
                .iter()
                .filter(near)
                .map(|m| m.x)
                .fold(f32::INFINITY, f32::min);
            let hanging = lines.iter().filter(near).any(|m| m.x > left + 6.0);
            let capital = l.text.starts_with(char::is_uppercase);
            if hanging {
                capital && l.x < left + 3.0
            } else {
                capital
                    && (k == 0 || lines[k - 1].text.trim_end().ends_with(['.', ')']))
                    && l.text.chars().take(60).any(|c| c == ',')
            }
        };
        if starts || out.is_empty() {
            out.push(Reference {
                page: l.page,
                y: l.y,
                number: number.filter(|_| numbered),
                text: l.text.trim().to_string(),
            });
        } else if let Some(r) = out.last_mut()
            && r.text.len() < 900
        {
            let t = l.text.trim();
            if r.text.ends_with('-') && t.starts_with(char::is_lowercase) {
                r.text.pop();
            } else {
                r.text.push(' ');
            }
            r.text.push_str(t);
        }
    }
    out
}

/// The entry a citation refers to.
pub fn find<'a>(list: &'a [Reference], c: &Cited) -> Option<&'a Reference> {
    match c {
        Cited::Number(n) => list.iter().find(|r| r.number == Some(*n)),
        Cited::Name { surname, year } => {
            let named = |r: &&Reference| {
                let start: String = r.text.chars().take(80).collect();
                start
                    .split(|c: char| !c.is_alphabetic() && c != '-' && c != '\'' && c != '’')
                    .any(|w| w == surname)
            };
            let year4 = &year[..4];
            list.iter()
                .find(|r| named(r) && r.text.starts_with(surname.as_str()) && r.text.contains(year))
                .or_else(|| list.iter().find(|r| named(r) && r.text.contains(year)))
                .or_else(|| list.iter().find(|r| named(r) && r.text.contains(year4)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<CharBox> {
        s.chars().map(|ch| CharBox { ch, rect: None }).collect()
    }
    fn at(s: &str, mark: &str) -> Option<Cited> {
        let i = s[..s.find(mark).unwrap()].chars().count();
        cited(&chars(s), i + mark.chars().count() / 2)
    }
    fn name(s: &str, y: &str) -> Option<Cited> {
        Some(Cited::Name {
            surname: s.into(),
            year: y.into(),
        })
    }

    #[test]
    fn numbers_in_square_brackets() {
        assert_eq!(at("as shown [12].", "12"), Some(Cited::Number(12)));
        assert_eq!(at("as shown [3, 14, 7].", "14"), Some(Cited::Number(14)));
        assert_eq!(at("as shown [3–7].", "7"), Some(Cited::Number(7)));
        assert_eq!(at("an aside [sic].", "sic"), None);
        assert_eq!(at("plain words here", "words"), None);
    }

    #[test]
    fn names_and_years() {
        let s = "seen before (Smith et al., 2019; Lee and Park, 2020b) and by \
                 Jones and Day (2018), and in 2017 (see above).";
        assert_eq!(at(s, "Smith"), name("Smith", "2019"));
        assert_eq!(at(s, "2020b"), name("Lee", "2020b"));
        assert_eq!(at(s, "2018"), name("Jones", "2018"));
        assert_eq!(at(s, "Jones"), name("Jones", "2018"));
        assert_eq!(at(s, "above"), None);
        assert_eq!(at(s, "before"), None);
    }

    fn lines(l: &[(&str, f32)]) -> Vec<Line> {
        l.iter()
            .enumerate()
            .map(|(k, (t, x))| Line {
                page: 4,
                text: t.to_string(),
                x: *x,
                y: k as f32 * 14.0,
                w: 300.0,
            })
            .collect()
    }

    #[test]
    fn a_numbered_list() {
        let r = entries(lines(&[
            ("[1] Ann Smith. Notes on", 50.0),
            ("2019 and after. 2020.", 50.0),
            ("[2] B. Lee. Mar-", 50.0),
            ("gins. 2018.", 50.0),
        ]));
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].text, "[2] B. Lee. Margins. 2018.");
        assert_eq!(find(&r, &Cited::Number(2)).unwrap().y, 28.0);
        assert!(find(&r, &Cited::Number(9)).is_none());
    }

    #[test]
    fn a_list_by_name_with_a_hanging_indent() {
        let r = entries(lines(&[
            ("Lee, B. and Smith, A. (2018). Marks and", 50.0),
            ("Margins. Journal of Notes.", 68.0),
            ("Smith, A. (2019). Reading. London:", 50.0),
            ("Press.", 68.0),
        ]));
        assert_eq!(r.len(), 2);
        let c = name("Smith", "2019").unwrap();
        assert!(find(&r, &c).unwrap().text.starts_with("Smith, A."));
    }

    #[test]
    fn headings() {
        assert!(is_heading("References"));
        assert!(is_heading("7. BIBLIOGRAPHY"));
        assert!(!is_heading("References to other work"));
    }
}
