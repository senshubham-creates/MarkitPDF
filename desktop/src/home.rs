//! The start screen, shown when no PDF is open: a big "pick up where you
//! left off" card for the PDF you read last (its page, your latest
//! highlight and a Continue button), then your other recent PDFs and your
//! latest notes from all of them.

use std::path::PathBuf;

use crate::model::{DocState, Ink, Priority};
use crate::pdf::PdfDoc;
use crate::store::{RecentDoc, Store};

/// What the start screen asked for.
pub enum HomeAction {
    /// Open this PDF, at this page (zero-based) if given, else where you left off.
    Open(PathBuf, Option<usize>),
    /// Show the file chooser.
    Pick,
    /// Switch the start screen's look.
    Look(crate::store::StartScreen),
    /// Switch between light and dark.
    Dark(bool),
}

/// A recent PDF with what you've marked in it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocSummary {
    pub recent: RecentDoc,
    /// Highlights of each priority, P1 to P4.
    pub counts: [usize; 4],
    /// Highlights, lines, text boxes and stickers.
    pub marks: usize,
    /// Your latest highlight: its colour and words.
    pub latest: Option<(Ink, String)>,
}

/// One of your latest notes, from any recent PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteRow {
    pub doc: usize,
    pub page: usize,
    pub ink: Ink,
    pub text: String,
    pub updated_at: String,
}

/// What the start screen shows, worked out once when it appears.
pub struct Home {
    pub docs: Vec<DocSummary>,
    pub notes: Vec<NoteRow>,
    /// The hero PDF's file is not where it was.
    pub(crate) missing: bool,
    /// The ink start screen's motion.
    pub(crate) ink: crate::inkhome::Motion,
}

const MAX_NOTES: usize = 4;

/// Sums up the recent PDFs and finds your latest notes. `states[i]` holds
/// the notes of `recent[i]`.
pub fn summarize(recent: &[RecentDoc], states: &[DocState]) -> (Vec<DocSummary>, Vec<NoteRow>) {
    let mut docs = Vec::new();
    let mut notes = Vec::new();
    for (i, (r, st)) in recent.iter().zip(states).enumerate() {
        let mut counts = [0; 4];
        for e in &st.excerpts {
            if let Some(p) = e.priority {
                counts[Priority::ALL.iter().position(|q| *q == p).unwrap_or(0)] += 1;
            }
        }
        let latest = st
            .excerpts
            .iter()
            .filter(|e| !e.merged_text().trim().is_empty())
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
            .map(|e| (e.ink(), e.merged_text()));
        docs.push(DocSummary {
            recent: r.clone(),
            counts,
            marks: st.excerpts.len() + st.marks.len(),
            latest,
        });
        for e in &st.excerpts {
            // The note you wrote, else the words you marked.
            let note = crate::rich::plain(&e.note);
            let text = if note.trim().is_empty() {
                e.merged_text()
            } else {
                note
            };
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                continue;
            }
            notes.push(NoteRow {
                doc: i,
                page: e.first_page(),
                ink: e.ink(),
                text,
                updated_at: e.updated_at.clone(),
            });
        }
    }
    notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    notes.truncate(MAX_NOTES);
    (docs, notes)
}

/// "40 min ago", "Yesterday", "16 Dec": when `then` (RFC 3339) was, from `now`.
pub fn ago(then: &str, now: time::OffsetDateTime) -> String {
    use time::format_description::well_known::Rfc3339;
    let Ok(t) = time::OffsetDateTime::parse(then, &Rfc3339) else {
        return String::new();
    };
    let secs = (now - t).whole_seconds().max(0);
    let days = (now.date() - t.date()).whole_days();
    if secs < 60 {
        "Just now".into()
    } else if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if days == 0 {
        let h = secs / 3600;
        format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
    } else if days == 1 {
        "Yesterday".into()
    } else if days < 7 {
        format!("{days} days ago")
    } else {
        let m = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][usize::from(u8::from(t.month())) - 1];
        if t.year() == now.year() {
            format!("{} {m}", t.day())
        } else {
            format!("{} {m} {}", t.day(), t.year())
        }
    }
}

impl Home {
    pub fn build(store: Option<&Store>, recent: &[RecentDoc]) -> Home {
        let states: Vec<DocState> = recent
            .iter()
            .map(|r| store.map(|s| s.load_doc(&r.doc_id)).unwrap_or_default())
            .collect();
        let (mut docs, notes) = summarize(recent, &states);
        let mut missing = false;
        if let Some(first) = docs.first_mut() {
            match std::fs::read(&first.recent.path) {
                Ok(bytes) => {
                    if let Ok(pdf) = PdfDoc::open(bytes) {
                        first.recent.page_count = pdf.page_count();
                    }
                }
                Err(_) => missing = true,
            }
        }
        Home {
            docs,
            notes,
            missing,
            ink: Default::default(),
        }
    }
}

/// Cuts `s` to about `max` characters at a word break, adding "…".
pub fn truncate_words(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > max / 2 => &cut[..i],
        _ => &cut[..],
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Excerpt, Segment};

    fn recent(id: &str) -> RecentDoc {
        RecentDoc {
            doc_id: id.into(),
            title: id.into(),
            path: PathBuf::from(format!("/{id}.pdf")),
            opened_at: "2026-12-18T20:00:00Z".into(),
            last_page: 0,
            page_count: 0,
        }
    }

    fn excerpt(p: Option<Priority>, text: &str, note: &str, page: usize, at: &str) -> Excerpt {
        Excerpt {
            id: at.into(),
            priority: p,
            colour: if p.is_none() { Some([1, 2, 3]) } else { None },
            style: Default::default(),
            segments: vec![Segment {
                id: at.into(),
                page,
                text: text.into(),
                char_start: 0,
                char_end: 0,
                rects: vec![],
                created_at: at.into(),
            }],
            note: note.into(),
            images: vec![],
            diagram: None,
            links: Vec::new(),
            hide: None,
            created_at: at.into(),
            updated_at: at.into(),
        }
    }

    #[test]
    fn counts_priorities_and_finds_latest_notes() {
        let mut a = DocState::new();
        a.excerpts
            .push(excerpt(Some(Priority::P1), "one", "", 3, "2026-12-01"));
        a.excerpts.push(excerpt(
            Some(Priority::P1),
            "two",
            "my note",
            4,
            "2026-12-03",
        ));
        a.excerpts.push(excerpt(None, "pal", "", 5, "2026-12-02"));
        let mut b = DocState::new();
        b.excerpts
            .push(excerpt(Some(Priority::P3), "three", "", 9, "2026-12-04"));
        let (docs, notes) = summarize(&[recent("a"), recent("b")], &[a, b]);
        assert_eq!(docs[0].counts, [2, 0, 0, 0]);
        assert_eq!(docs[0].marks, 3);
        assert_eq!(
            docs[0].latest,
            Some((Ink::Priority(Priority::P1), "two".into()))
        );
        assert_eq!(docs[1].counts, [0, 0, 1, 0]);
        // Newest first, from both PDFs; the written note beats the marked words.
        let got: Vec<_> = notes
            .iter()
            .map(|n| (n.doc, n.page, n.text.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (1, 9, "three"),
                (0, 4, "my note"),
                (0, 5, "pal"),
                (0, 3, "one")
            ]
        );
    }

    #[test]
    fn says_when_in_words() {
        use time::macros::datetime;
        let now = datetime!(2026-12-18 20:00 UTC);
        assert_eq!(ago("2026-12-18T19:59:30Z", now), "Just now");
        assert_eq!(ago("2026-12-18T19:20:00Z", now), "40 min ago");
        assert_eq!(ago("2026-12-18T17:00:00Z", now), "3 hours ago");
        assert_eq!(ago("2026-12-17T23:00:00Z", now), "Yesterday");
        assert_eq!(ago("2026-12-14T10:00:00Z", now), "4 days ago");
        assert_eq!(ago("2026-12-02T10:00:00Z", now), "2 Dec");
        assert_eq!(ago("2025-12-02T10:00:00Z", now), "2 Dec 2025");
        assert_eq!(ago("t", now), "");
    }

    #[test]
    fn cuts_long_quotes_at_a_word() {
        assert_eq!(truncate_words("short", 10), "short");
        assert_eq!(
            truncate_words("a delusion is a false belief", 16),
            "a delusion is a…"
        );
    }
}
