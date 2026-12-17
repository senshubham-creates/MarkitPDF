//! Annotation data model: excerpts (highlights) with priorities and notes.
//!
//! Everything here is plain data with no UI or PDF dependency, so it is easy
//! to unit-test and to save as JSON.

use serde::{Deserialize, Serialize};

/// The four labelled highlight colours carried over from the web app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Priority {
    P1,
    P2,
    #[default]
    P3,
    P4,
}

impl Priority {
    pub const ALL: [Priority; 4] = [Priority::P1, Priority::P2, Priority::P3, Priority::P4];

    pub fn short(self) -> &'static str {
        match self {
            Priority::P1 => "P1",
            Priority::P2 => "P2",
            Priority::P3 => "P3",
            Priority::P4 => "P4",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Priority::P1 => "P1 Critical",
            Priority::P2 => "P2 Important",
            Priority::P3 => "P3 Standard",
            Priority::P4 => "P4 Review",
        }
    }

    /// Fill colour of the highlight (RGB). Red, blue, yellow and purple
    /// differ in hue *and* lightness, so they stay apart for common kinds of
    /// colour blindness too; the P number is also always shown with them.
    pub fn fill_rgb(self) -> [u8; 3] {
        match self {
            Priority::P1 => [0xff, 0x8a, 0x8a],
            Priority::P2 => [0x9c, 0xc4, 0xff],
            Priority::P3 => [0xff, 0xe8, 0x4d],
            Priority::P4 => [0xd6, 0xb0, 0xff],
        }
    }

    /// Stronger accent colour, used for labels and the note card strip.
    pub fn accent_rgb(self) -> [u8; 3] {
        match self {
            Priority::P1 => [0xe1, 0x1d, 0x2e],
            Priority::P2 => [0x1d, 0x5b, 0xd8],
            Priority::P3 => [0xc2, 0x8a, 0x00],
            Priority::P4 => [0x7e, 0x22, 0xce],
        }
    }
}

/// A rectangle in PDF points, measured from the page's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PageRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// One highlighted run of text on one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub id: String,
    /// Zero-based page index.
    pub page: usize,
    pub text: String,
    /// Character range in PDFium's text order for the page (inclusive start, exclusive end).
    pub char_start: usize,
    pub char_end: usize,
    pub rects: Vec<PageRect>,
    pub created_at: String,
}

/// A highlight with its note. With "Merge highlights" on, several segments
/// (possibly on different pages) belong to one excerpt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Excerpt {
    pub id: String,
    pub priority: Priority,
    pub segments: Vec<Segment>,
    pub note: String,
    pub created_at: String,
    pub updated_at: String,
}

impl Excerpt {
    /// First page the excerpt touches (zero-based).
    pub fn first_page(&self) -> usize {
        self.segments.iter().map(|s| s.page).min().unwrap_or(0)
    }

    /// Text of all segments, with " [...] " marking the gaps between them.
    pub fn merged_text(&self) -> String {
        self.segments
            .iter()
            .map(|s| s.text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" [...] ")
    }

    /// "Page 3" or "Pages 3 & 5", one-based for people.
    pub fn page_summary(&self) -> String {
        let mut pages: Vec<usize> = self.segments.iter().map(|s| s.page + 1).collect();
        pages.sort_unstable();
        pages.dedup();
        match pages.as_slice() {
            [] => "No page".to_string(),
            [one] => format!("Page {one}"),
            many => format!(
                "Pages {}",
                many.iter()
                    .map(|p| p.to_string())
                    .collect::<Vec<_>>()
                    .join(" & ")
            ),
        }
    }
}

/// Everything saved for one PDF.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DocState {
    /// Format version of this file, for future migrations.
    #[serde(default = "DocState::current_version")]
    pub version: u32,
    pub excerpts: Vec<Excerpt>,
}

impl DocState {
    fn current_version() -> u32 {
        1
    }

    pub fn new() -> Self {
        DocState {
            version: Self::current_version(),
            excerpts: Vec::new(),
        }
    }

    pub fn find(&self, id: &str) -> Option<&Excerpt> {
        self.excerpts.iter().find(|e| e.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Excerpt> {
        self.excerpts.iter_mut().find(|e| e.id == id)
    }

    /// Adds a highlighted segment.
    ///
    /// When `join_into` names an existing excerpt with the same priority, the
    /// segment is appended to it ("Merge highlights" on). Otherwise a new
    /// excerpt is created. Returns the id of the excerpt that holds the segment.
    pub fn add_highlight(
        &mut self,
        segment: Segment,
        priority: Priority,
        join_into: Option<&str>,
        now: &str,
    ) -> String {
        // Highlighting exactly the same text again in the same colour changes nothing.
        if let Some(existing) = self.excerpts.iter().find(|e| {
            e.priority == priority
                && e.segments.iter().any(|s| {
                    s.page == segment.page
                        && s.char_start == segment.char_start
                        && s.char_end == segment.char_end
                })
        }) {
            return existing.id.clone();
        }
        if let Some(target) = join_into
            && let Some(ex) = self.find_mut(target)
            && ex.priority == priority
        {
            ex.segments.push(segment);
            ex.segments.sort_by_key(|s| (s.page, s.char_start));
            ex.updated_at = now.to_string();
            return ex.id.clone();
        }
        let id = new_id();
        self.excerpts.push(Excerpt {
            id: id.clone(),
            priority,
            segments: vec![segment],
            note: String::new(),
            created_at: now.to_string(),
            updated_at: now.to_string(),
        });
        id
    }

    pub fn remove(&mut self, id: &str) {
        self.excerpts.retain(|e| e.id != id);
    }

    /// Excerpts in reading order (page, then position on the page).
    pub fn sorted_ids(&self) -> Vec<String> {
        let mut v: Vec<&Excerpt> = self.excerpts.iter().collect();
        v.sort_by_key(|e| {
            let s = e.segments.iter().min_by_key(|s| (s.page, s.char_start));
            s.map(|s| (s.page, s.char_start)).unwrap_or((usize::MAX, 0))
        });
        v.into_iter().map(|e| e.id.clone()).collect()
    }

    /// Excerpt whose highlight covers the point (page coordinates), if any.
    pub fn hit_test(&self, page: usize, x: f32, y: f32) -> Option<&Excerpt> {
        self.excerpts.iter().rev().find(|e| {
            e.segments
                .iter()
                .any(|s| s.page == page && s.rects.iter().any(|r| r.contains(x, y)))
        })
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub fn now_string() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// Markdown export of all notes, grouped by priority, in reading order.
pub fn export_markdown(title: &str, state: &DocState) -> String {
    let mut out = format!("# {title}\n\n");
    let order = state.sorted_ids();
    let mut any = false;
    for p in Priority::ALL {
        let items: Vec<&Excerpt> = order
            .iter()
            .filter_map(|id| state.find(id))
            .filter(|e| e.priority == p)
            .collect();
        if items.is_empty() {
            continue;
        }
        any = true;
        out.push_str(&format!("## {}\n\n", p.label()));
        for e in items {
            out.push_str(&format!("> {}\n", e.merged_text().replace('\n', " ")));
            out.push_str(&format!(">\n> *{}*\n\n", e.page_summary()));
            let note = e.note.trim();
            if !note.is_empty() {
                out.push_str(note);
                out.push_str("\n\n");
            }
        }
    }
    if !any {
        out.push_str("_No highlights yet._\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(page: usize, start: usize, text: &str) -> Segment {
        Segment {
            id: new_id(),
            page,
            text: text.into(),
            char_start: start,
            char_end: start + text.len(),
            rects: vec![PageRect {
                x: 10.0,
                y: 20.0 + start as f32,
                w: 100.0,
                h: 12.0,
            }],
            created_at: "t".into(),
        }
    }

    #[test]
    fn join_off_creates_separate_excerpts() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 0, "one"), Priority::P1, None, "t");
        let b = s.add_highlight(seg(0, 10, "two"), Priority::P1, None, "t");
        assert_ne!(a, b);
        assert_eq!(s.excerpts.len(), 2);
    }

    #[test]
    fn join_on_appends_and_keeps_reading_order() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(1, 50, "later"), Priority::P2, None, "t");
        let b = s.add_highlight(seg(0, 5, "earlier"), Priority::P2, Some(&a), "t2");
        assert_eq!(a, b);
        let e = s.find(&a).unwrap();
        assert_eq!(e.merged_text(), "earlier [...] later");
        assert_eq!(e.page_summary(), "Pages 1 & 2");
        assert_eq!(e.updated_at, "t2");
    }

    #[test]
    fn join_with_different_priority_starts_new_excerpt() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 0, "one"), Priority::P1, None, "t");
        let b = s.add_highlight(seg(0, 10, "two"), Priority::P4, Some(&a), "t");
        assert_ne!(a, b);
    }

    #[test]
    fn same_text_same_colour_is_not_duplicated() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 5, "dup"), Priority::P2, None, "t");
        let b = s.add_highlight(seg(0, 5, "dup"), Priority::P2, None, "t");
        assert_eq!(a, b);
        assert_eq!(s.excerpts.len(), 1);
        // A different colour on the same text is a separate highlight.
        s.add_highlight(seg(0, 5, "dup"), Priority::P1, None, "t");
        assert_eq!(s.excerpts.len(), 2);
    }

    #[test]
    fn hit_test_finds_highlight_under_point() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(2, 0, "x"), Priority::P3, None, "t");
        assert_eq!(s.hit_test(2, 15.0, 25.0).map(|e| e.id.clone()), Some(a));
        assert!(s.hit_test(1, 15.0, 25.0).is_none());
        assert!(s.hit_test(2, 500.0, 25.0).is_none());
    }

    #[test]
    fn sorted_ids_follow_reading_order() {
        let mut s = DocState::new();
        let late = s.add_highlight(seg(3, 0, "c"), Priority::P1, None, "t");
        let early = s.add_highlight(seg(0, 9, "a"), Priority::P1, None, "t");
        let mid = s.add_highlight(seg(0, 40, "b"), Priority::P1, None, "t");
        assert_eq!(s.sorted_ids(), vec![early, mid, late]);
    }

    #[test]
    fn markdown_groups_by_priority() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 0, "Key idea"), Priority::P1, None, "t");
        s.find_mut(&a).unwrap().note = "Remember this".into();
        s.add_highlight(seg(4, 0, "Check later"), Priority::P4, None, "t");
        let md = export_markdown("Paper", &s);
        assert!(md.starts_with("# Paper\n"));
        let p1 = md.find("## P1 Critical").unwrap();
        let p4 = md.find("## P4 Review").unwrap();
        assert!(p1 < p4);
        assert!(md.contains("> Key idea\n>\n> *Page 1*\n\nRemember this"));
        assert!(!md.contains("P2 Important"));
    }

    #[test]
    fn empty_markdown_says_so() {
        assert!(export_markdown("x", &DocState::new()).contains("No highlights yet"));
    }

    #[test]
    fn json_round_trip() {
        let mut s = DocState::new();
        s.add_highlight(seg(0, 0, "hello"), Priority::P2, None, "t");
        let json = serde_json::to_string(&s).unwrap();
        let back: DocState = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }
}
