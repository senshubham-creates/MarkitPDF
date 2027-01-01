//! Flashcards from highlights: the card is the highlighted text with its
//! key words hidden, and the note is on the answer side.

use crate::model::{Excerpt, Style};
use crate::rich;

/// Words too common to be worth hiding.
const COMMON: &str = " about above after again against almost also although always among another \
    around because been before being below between both cannot could does doing down during each \
    either enough even ever every from further have having here however into itself just less \
    many might more most much must neither never often only other others over perhaps quite \
    rather same shall should since some still such than that their them then there these they \
    this those through thus together toward under until upon used using very well were what when \
    where whether which while will with within without would your ";

pub fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// The words hidden unless others are chosen: the longest and any numbers,
/// about one in eight.
pub fn key_words(text: &str) -> Vec<usize> {
    let words = words(text);
    let mut ranked: Vec<(usize, usize)> = words
        .iter()
        .enumerate()
        .filter_map(|(i, w)| {
            let w = w
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            let n = w.chars().count();
            if w.chars().any(|c| c.is_ascii_digit()) {
                return Some((i, 9));
            }
            (n > 3 && !COMMON.contains(&format!(" {w} "))).then_some((i, n))
        })
        .collect();
    ranked.sort_by_key(|(i, n)| (std::cmp::Reverse(*n), *i));
    ranked.truncate((words.len() / 8).clamp(1, 4));
    let mut out: Vec<usize> = ranked.into_iter().map(|(i, _)| i).collect();
    out.sort();
    if out.is_empty() && !words.is_empty() {
        out.push(words.len() - 1);
    }
    out
}

/// Whether a highlight can be a card.
pub fn usable(e: &Excerpt) -> bool {
    e.style != Style::Area && !e.merged_text().trim().is_empty()
}

pub fn hidden(e: &Excerpt) -> Vec<usize> {
    let text = e.merged_text();
    let n = words(&text).len();
    match &e.hide {
        Some(h) => h.iter().copied().filter(|i| *i < n).collect(),
        None => key_words(&text),
    }
}

fn html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace(['\t', '\r'], " ")
        .replace('\n', "<br>")
}

/// A text file that Anki imports as cloze cards (File > Import).
pub fn anki<'a>(title: &str, notes: impl Iterator<Item = &'a Excerpt>) -> (String, usize) {
    let mut out = String::from("#separator:tab\n#html:true\n#notetype:Cloze\n");
    let deck = title.replace(['\n', '\t', ':'], " ");
    out.push_str(&format!(
        "#deck:MarkitPDF::{}\n#tags column:3\n",
        deck.trim()
    ));
    let mut n = 0;
    for e in notes.filter(|e| usable(e)) {
        let hide = hidden(e);
        if hide.is_empty() {
            continue; // Anki refuses a card with nothing hidden.
        }
        let text = e.merged_text();
        let front: Vec<String> = words(&text)
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let w = html(w);
                if hide.contains(&i) {
                    format!("{{{{c1::{w}}}}}")
                } else {
                    w
                }
            })
            .collect();
        let mut back = html(rich::plain(&e.note).trim());
        if !back.is_empty() {
            back.push_str("<br>");
        }
        back.push_str(&format!("{}, page {}", html(title), e.first_page() + 1));
        out.push_str(&format!("{}\t{back}\tmarkitpdf\n", front.join(" ")));
        n += 1;
    }
    (out, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DocState, PageRect, Priority, Segment};

    fn note(text: &str, note: &str) -> Excerpt {
        let mut s = DocState::default();
        let seg = Segment {
            id: "s".into(),
            page: 1,
            text: text.into(),
            char_start: 0,
            char_end: 1,
            rects: vec![PageRect {
                x: 0.0,
                y: 0.0,
                w: 9.0,
                h: 9.0,
            }],
            created_at: String::new(),
        };
        s.add_highlight(seg, Priority::P1, Style::Highlight, None, "now");
        s.excerpts[0].note = note.into();
        s.excerpts.remove(0)
    }

    #[test]
    fn hides_the_telling_words() {
        let t = "The choosing appears to matter more than the pen.";
        assert_eq!(key_words(t), [1]);
        assert_eq!(key_words("It was 42 of the"), [2]);
        assert_eq!(key_words("it is so"), [2]);
        assert!(key_words("").is_empty());
    }

    #[test]
    fn exports_for_anki() {
        let mut a = note("Recall <rose> by 30%", "**Main** point\nsecond");
        a.hide = Some(vec![3, 99]);
        let (text, n) = anki("My: PDF", [&a].into_iter());
        assert_eq!(n, 1);
        assert!(text.contains("#deck:MarkitPDF::My  PDF\n"));
        assert!(text.contains(
            "Recall &lt;rose&gt; by {{c1::30%}}\tMain point<br>second<br>My: PDF, page 2\tmarkitpdf"
        ));
    }
}
