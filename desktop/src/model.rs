//! Annotation data model: excerpts (highlights) with priorities and notes.
//!
//! Everything here is plain data with no UI or PDF dependency, so it is easy
//! to unit-test and to save as JSON.

use std::collections::BTreeMap;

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

    /// Fill colour of the highlight (RGB). Red, blue, yellow and grey
    /// differ in hue *and* lightness, so they stay apart for common kinds of
    /// colour blindness too; the P number is also always shown with them.
    pub fn fill_rgb(self) -> [u8; 3] {
        match self {
            Priority::P1 => [0xff, 0x8a, 0x8a],
            Priority::P2 => [0x9c, 0xc4, 0xff],
            Priority::P3 => [0xff, 0xe8, 0x4d],
            Priority::P4 => [0xc4, 0xc7, 0xcc],
        }
    }

    /// Stronger accent colour, used for labels and the note card strip.
    pub fn accent_rgb(self) -> [u8; 3] {
        match self {
            Priority::P1 => [0xe1, 0x1d, 0x2e],
            Priority::P2 => [0x1d, 0x5b, 0xd8],
            Priority::P3 => [0xc2, 0x8a, 0x00],
            Priority::P4 => [0x52, 0x57, 0x5f],
        }
    }
}

/// The colour chosen on the wheel: one of the four priorities, or any other
/// colour from the palette (those carry no priority).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Ink {
    Priority(Priority),
    Custom([u8; 3]),
}

impl Default for Ink {
    fn default() -> Self {
        Ink::Priority(Priority::default())
    }
}

impl Ink {
    pub fn priority(self) -> Option<Priority> {
        match self {
            Ink::Priority(p) => Some(p),
            Ink::Custom(_) => None,
        }
    }

    /// Highlighter colour.
    pub fn fill_rgb(self) -> [u8; 3] {
        match self {
            Ink::Priority(p) => p.fill_rgb(),
            Ink::Custom(c) => c,
        }
    }

    /// Stronger colour for lines, pen strokes, labels and strips.
    pub fn accent_rgb(self) -> [u8; 3] {
        match self {
            Ink::Priority(p) => p.accent_rgb(),
            Ink::Custom(c) => darken(c),
        }
    }

    pub fn short(self) -> String {
        match self {
            Ink::Priority(p) => p.short().into(),
            Ink::Custom(_) => "•".into(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Ink::Priority(p) => p.label().into(),
            Ink::Custom(c) => format!("No priority #{:02X}{:02X}{:02X}", c[0], c[1], c[2]),
        }
    }
}

impl From<Priority> for Ink {
    fn from(p: Priority) -> Ink {
        Ink::Priority(p)
    }
}

/// A darker version of a light colour, for lines drawn in it. Dark colours
/// are kept as they are.
pub fn darken(c: [u8; 3]) -> [u8; 3] {
    let lum = (c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114) / 1000;
    if lum <= 170 {
        return c;
    }
    c.map(|v| (v as u32 * 60 / 100) as u8)
}

/// How a text mark looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Style {
    #[default]
    Highlight,
    Underline,
    /// A wavy line under the text.
    Wavy,
    /// A box around part of a page, made by a screenshot.
    Area,
}

impl Style {
    pub fn label(self) -> &'static str {
        match self {
            Style::Highlight => "Highlight",
            Style::Underline => "Underline",
            Style::Wavy => "Wavy underline",
            Style::Area => "Screenshot",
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
    /// `None` for a palette colour, which has no priority.
    pub priority: Option<Priority>,
    /// The palette colour when there is no priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
    #[serde(default)]
    pub style: Style,
    pub segments: Vec<Segment>,
    pub note: String,
    /// Pictures in the note: PNG file names in the document's image folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// A draw.io diagram drawn for this note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<Diagram>,
    /// Web links kept with the note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// The words its flashcard hides, by position; `None`: the app picks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide: Option<Vec<usize>>,
    pub created_at: String,
    pub updated_at: String,
}

/// A diagram in a note, made with draw.io.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Diagram {
    /// The diagram as draw.io saves it (mxfile XML).
    pub xml: String,
    /// Its picture, a PNG file name in the document's image folder. `None`
    /// until the editor first closes, or while the diagram is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// A web link in a note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub url: String,
    /// Shown instead of the address (empty: the site's name is shown).
    #[serde(default)]
    pub name: String,
}

impl Link {
    /// Reads an address as typed or pasted: `https://` is added when it is
    /// missing. `None` if it isn't a web address.
    pub fn new(address: &str, name: &str) -> Option<Link> {
        let a = address.trim();
        if a.is_empty() || a.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let url = match a.split_once("://") {
            Some((s, rest))
                if s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http") =>
            {
                format!("{}://{rest}", s.to_lowercase())
            }
            Some(_) => return None,
            None => format!("https://{a}"),
        };
        let link = Link {
            url,
            name: name.trim().to_string(),
        };
        let host = link.host();
        let parts: Vec<&str> = host.split('.').collect();
        let named = parts.len() > 1
            && parts.iter().all(|p| {
                !p.is_empty()
                    && p.chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            });
        (named || host == "localhost").then_some(link)
    }

    /// The site, without "www." and the port.
    pub fn host(&self) -> &str {
        let rest = self.url.split_once("://").map_or("", |x| x.1);
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let host = &rest[..end];
        let host = host.rsplit_once('@').map_or(host, |x| x.1);
        let host = host.split(':').next().unwrap_or(host);
        host.strip_prefix("www.").unwrap_or(host)
    }

    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            self.host()
        } else {
            &self.name
        }
    }
}

/// A bookmark you added (the PDF's own ones are read from the PDF).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: String,
    pub name: String,
    pub page: usize,
    pub created_at: String,
}

impl Excerpt {
    /// File names of every picture in the note, diagrams included.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        let drawn = self.diagram.as_ref().and_then(|d| d.preview.as_ref());
        self.images.iter().chain(drawn).map(String::as_str)
    }

    /// The note and its links as plain text, for the PDF's own comments.
    pub fn note_and_links(&self) -> String {
        let mut out = self.note.trim().to_string();
        for l in &self.links {
            if !out.is_empty() {
                out.push('\n');
            }
            if !l.name.is_empty() {
                out.push_str(&format!("{}: ", l.name));
            }
            out.push_str(&l.url);
        }
        out
    }

    pub fn ink(&self) -> Ink {
        match (self.priority, self.colour) {
            (Some(p), _) => Ink::Priority(p),
            (None, Some(c)) => Ink::Custom(c),
            (None, None) => Ink::default(),
        }
    }

    pub fn set_ink(&mut self, ink: Ink) {
        match ink {
            Ink::Priority(p) => {
                self.priority = Some(p);
                self.colour = None;
            }
            Ink::Custom(c) => {
                self.priority = None;
                self.colour = Some(c);
            }
        }
    }

    /// First page the excerpt touches (zero-based).
    pub fn first_page(&self) -> usize {
        self.segments.iter().map(|s| s.page).min().unwrap_or(0)
    }

    /// Text of all segments, each merged piece as its own paragraph
    /// (separated by a blank line).
    pub fn merged_text(&self) -> String {
        self.segments
            .iter()
            .map(|s| s.text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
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

/// A mark that isn't tied to text: a pen stroke, a text box or a sticky note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub id: String,
    /// Zero-based page index.
    pub page: usize,
    pub colour: [u8; 3],
    pub kind: MarkKind,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MarkKind {
    /// A freehand line through these points (PDF points, top-left origin).
    Ink { points: Vec<[f32; 2]>, width: f32 },
    /// Text typed onto the page. The box grows downwards with the text.
    TextBox {
        rect: PageRect,
        /// Formatted like notes (`# `, `**bold**`, lists…).
        text: String,
        font_size: f32,
        #[serde(default)]
        font: crate::rich::NoteFont,
        /// A thin line round the box, in the text colour.
        #[serde(default)]
        border: bool,
        /// Background colour (RGBA); none is see-through.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<[u8; 4]>,
    },
    /// A small note icon at (x, y), top-left corner, that opens to show text.
    Sticky {
        x: f32,
        y: f32,
        text: String,
        /// Font and text size inside the open note (formatted like notes).
        #[serde(default)]
        font: crate::rich::NoteFont,
        #[serde(default = "sticky_text_size")]
        font_size: f32,
    },
    /// A sticker or stamp (see `stickers`), drawn to fill `rect`.
    Sticker { rect: PageRect, art: String },
}

fn sticky_text_size() -> f32 {
    14.0
}

/// Size of a sticky note's icon, in PDF points.
pub const STICKY_SIZE: f32 = 20.0;

impl Mark {
    /// Whether the point is on this mark, within `slop` points.
    pub fn hit(&self, page: usize, x: f32, y: f32, slop: f32) -> bool {
        if page != self.page {
            return false;
        }
        match &self.kind {
            MarkKind::Ink { points, width } => {
                let reach = slop + width / 2.0;
                points
                    .windows(2)
                    .any(|w| dist_to_segment([x, y], w[0], w[1]) <= reach)
                    || (points.len() == 1 && dist_to_segment([x, y], points[0], points[0]) <= reach)
            }
            MarkKind::TextBox { rect, .. } | MarkKind::Sticker { rect, .. } => PageRect {
                x: rect.x - slop,
                y: rect.y - slop,
                w: rect.w + 2.0 * slop,
                h: rect.h + 2.0 * slop,
            }
            .contains(x, y),
            MarkKind::Sticky { x: sx, y: sy, .. } => {
                x >= sx - slop
                    && x <= sx + STICKY_SIZE + slop
                    && y >= sy - slop
                    && y <= sy + STICKY_SIZE + slop
            }
        }
    }

    /// Text of a text box or sticky note.
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            MarkKind::TextBox { text, .. } | MarkKind::Sticky { text, .. } => Some(text),
            MarkKind::Ink { .. } | MarkKind::Sticker { .. } => None,
        }
    }
}

fn dist_to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt()
}

/// Drops points closer than `min_gap` to the previous kept point, so a slow
/// pen stroke doesn't store thousands of points. The last point is kept.
pub fn thin_points(points: &[[f32; 2]], min_gap: f32) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        let far = out
            .last()
            .is_none_or(|q| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() >= min_gap);
        if far || i + 1 == points.len() {
            out.push(*p);
        }
    }
    out
}

/// A smooth curve through the points (Catmull-Rom, 4 steps between each
/// pair), so pen strokes look like curves rather than corners.
pub fn smooth_points(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(n * 4);
    out.push(points[0]);
    for i in 0..n - 1 {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points[(i + 2).min(n - 1)];
        for k in 1..=4 {
            let t = k as f32 / 4.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])]);
        }
    }
    out
}

/// Everything saved for one PDF.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DocState {
    /// Format version of this file, for future migrations.
    #[serde(default = "DocState::current_version")]
    pub version: u32,
    pub excerpts: Vec<Excerpt>,
    /// Pen strokes, text boxes and sticky notes.
    #[serde(default)]
    pub marks: Vec<Mark>,
    /// Your own bookmarks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<Bookmark>,
    /// Changes to the PDF's own bookmarks, by their place in it ("2.0" is
    /// the first one under the third): a new name, or `None` if removed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub outline_edits: BTreeMap<String, Option<String>>,
}

impl DocState {
    fn current_version() -> u32 {
        1
    }

    pub fn new() -> Self {
        DocState {
            version: Self::current_version(),
            excerpts: Vec::new(),
            marks: Vec::new(),
            bookmarks: Vec::new(),
            outline_edits: BTreeMap::new(),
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
    /// When `join_into` names an existing excerpt with the same colour and
    /// style, the segment is appended to it ("Merge highlights" on).
    /// Otherwise a new excerpt is created. Returns the id of the excerpt that
    /// holds the segment.
    pub fn add_highlight(
        &mut self,
        segment: Segment,
        ink: impl Into<Ink>,
        style: Style,
        join_into: Option<&str>,
        now: &str,
    ) -> String {
        let ink = ink.into();
        // Marking exactly the same text again the same way changes nothing.
        if let Some(existing) = self.excerpts.iter().find(|e| {
            e.ink() == ink
                && e.style == style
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
            && ex.ink() == ink
            && ex.style == style
        {
            ex.segments.push(segment);
            ex.segments.sort_by_key(|s| (s.page, s.char_start));
            ex.updated_at = now.to_string();
            return ex.id.clone();
        }
        let id = new_id();
        let mut ex = Excerpt {
            id: id.clone(),
            priority: None,
            colour: None,
            style,
            segments: vec![segment],
            note: String::new(),
            images: Vec::new(),
            diagram: None,
            links: Vec::new(),
            hide: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        };
        ex.set_ink(ink);
        self.excerpts.push(ex);
        id
    }

    /// Adds a screenshot of a box on a page as its own note, with the
    /// picture in it. Returns its id.
    pub fn add_area(
        &mut self,
        page: usize,
        rect: PageRect,
        ink: impl Into<Ink>,
        image: String,
        now: &str,
    ) -> String {
        let id = new_id();
        let mut ex = Excerpt {
            id: id.clone(),
            priority: None,
            colour: None,
            style: Style::Area,
            segments: vec![Segment {
                id: new_id(),
                page,
                text: String::new(),
                char_start: 0,
                char_end: 0,
                rects: vec![rect],
                created_at: now.to_string(),
            }],
            note: String::new(),
            images: vec![image],
            diagram: None,
            links: Vec::new(),
            hide: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        };
        ex.set_ink(ink.into());
        self.excerpts.push(ex);
        id
    }

    pub fn remove(&mut self, id: &str) {
        self.excerpts.retain(|e| e.id != id);
        self.marks.retain(|m| m.id != id);
    }

    pub fn find_mark_mut(&mut self, id: &str) -> Option<&mut Mark> {
        self.marks.iter_mut().find(|m| m.id == id)
    }

    /// Topmost pen stroke, text box or sticky note at the point, if any.
    pub fn hit_mark(&self, page: usize, x: f32, y: f32, slop: f32) -> Option<&Mark> {
        self.marks.iter().rev().find(|m| m.hit(page, x, y, slop))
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
    let groups = Priority::ALL
        .into_iter()
        .map(|p| (Some(p), p.label()))
        .chain([(None, "Other colours")]);
    for (p, heading) in groups {
        let items: Vec<&Excerpt> = order
            .iter()
            .filter_map(|id| state.find(id))
            .filter(|e| e.priority == p)
            .collect();
        if items.is_empty() {
            continue;
        }
        any = true;
        out.push_str(&format!("## {heading}\n\n"));
        for e in items {
            let text = e.merged_text();
            if text.is_empty() {
                out.push_str(&format!(
                    "> *{}, {}*\n\n",
                    e.style.label(),
                    e.page_summary()
                ));
            } else {
                let quoted: Vec<String> = text
                    .split("\n\n")
                    .map(|para| format!("> {para}\n"))
                    .collect();
                out.push_str(&quoted.join(">\n"));
                out.push_str(&format!(">\n> *{}*\n\n", e.page_summary()));
            }
            for img in &e.images {
                out.push_str(&format!("![Screenshot](images/{img})\n\n"));
            }
            if let Some(pic) = e.diagram.as_ref().and_then(|d| d.preview.as_ref()) {
                out.push_str(&format!("![Diagram](images/{pic})\n\n"));
            }
            let note = crate::rich::to_markdown(e.note.trim());
            if !note.is_empty() {
                out.push_str(&note);
                out.push_str("\n\n");
            }
            for l in &e.links {
                let name = l.label().replace(['[', ']'], "");
                out.push_str(&format!("- [{name}](<{}>)\n", l.url));
            }
            if !e.links.is_empty() {
                out.push('\n');
            }
        }
    }
    let mut texts: Vec<&Mark> = state
        .marks
        .iter()
        .filter(|m| m.text().is_some_and(|t| !t.trim().is_empty()))
        .collect();
    texts.sort_by_key(|m| m.page);
    if !texts.is_empty() {
        any = true;
        out.push_str("## Text boxes and sticky notes\n\n");
        for m in texts {
            let kind = match m.kind {
                MarkKind::Sticky { .. } => "Sticky note",
                _ => "Text box",
            };
            out.push_str(&format!(
                "- *{kind}, page {}:* {}\n",
                m.page + 1,
                m.text().unwrap_or("").trim().replace('\n', " ")
            ));
        }
        out.push('\n');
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
    fn links_are_read_as_typed() {
        let l = |a: &str| Link::new(a, "");
        assert_eq!(l("google.com").unwrap().url, "https://google.com");
        assert_eq!(
            l(" HTTP://www.a.org:80/x?y#z ").unwrap().url,
            "http://www.a.org:80/x?y#z"
        );
        assert_eq!(l("https://www.nature.com/a").unwrap().label(), "nature.com");
        assert_eq!(Link::new("a.org", " Paper ").unwrap().label(), "Paper");
        for bad in [
            "",
            "hello",
            "two words.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "a..b",
        ] {
            assert_eq!(l(bad), None, "{bad}");
        }
    }

    #[test]
    fn links_and_bookmarks_are_saved_and_old_files_still_load() {
        let old = r#"{"version":1,"excerpts":[],"marks":[]}"#;
        let mut s: DocState = serde_json::from_str(old).unwrap();
        assert_eq!(s, DocState::new());
        // Nothing new is written until it is used.
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("bookmarks") && !json.contains("outline_edits"));
        let a = s.add_highlight(seg(0, 0, "x"), Priority::P1, Style::Highlight, None, "t");
        let e = s.find_mut(&a).unwrap();
        e.links.push(Link::new("a.org/p", "Paper").unwrap());
        assert_eq!(e.note_and_links(), "Paper: https://a.org/p");
        s.bookmarks.push(Bookmark {
            id: "b".into(),
            name: "Start here".into(),
            page: 3,
            created_at: "t".into(),
        });
        s.outline_edits.insert("0.1".into(), None);
        let back: DocState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert!(export_markdown("x", &s).contains("- [Paper](<https://a.org/p>)"));
    }

    #[test]
    fn join_off_creates_separate_excerpts() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 0, "one"), Priority::P1, Style::Highlight, None, "t");
        let b = s.add_highlight(seg(0, 10, "two"), Priority::P1, Style::Highlight, None, "t");
        assert_ne!(a, b);
        assert_eq!(s.excerpts.len(), 2);
    }

    #[test]
    fn join_on_appends_and_keeps_reading_order() {
        let mut s = DocState::new();
        let a = s.add_highlight(
            seg(1, 50, "later"),
            Priority::P2,
            Style::Highlight,
            None,
            "t",
        );
        let b = s.add_highlight(
            seg(0, 5, "earlier"),
            Priority::P2,
            Style::Highlight,
            Some(&a),
            "t2",
        );
        assert_eq!(a, b);
        let e = s.find(&a).unwrap();
        assert_eq!(e.merged_text(), "earlier\n\nlater");
        assert_eq!(e.page_summary(), "Pages 1 & 2");
        assert_eq!(e.updated_at, "t2");
    }

    #[test]
    fn merged_pieces_export_as_separate_paragraphs() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 0, "one"), Priority::P1, Style::Highlight, None, "t");
        s.add_highlight(
            seg(0, 40, "two"),
            Priority::P1,
            Style::Highlight,
            Some(&a),
            "t",
        );
        let md = export_markdown("Doc", &s);
        assert!(md.contains("> one\n>\n> two\n"), "{md}");
        assert!(!md.contains("[...]"));
    }

    #[test]
    fn join_with_different_priority_starts_new_excerpt() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 0, "one"), Priority::P1, Style::Highlight, None, "t");
        let b = s.add_highlight(
            seg(0, 10, "two"),
            Priority::P4,
            Style::Highlight,
            Some(&a),
            "t",
        );
        assert_ne!(a, b);
    }

    #[test]
    fn same_text_same_colour_is_not_duplicated() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(0, 5, "dup"), Priority::P2, Style::Highlight, None, "t");
        let b = s.add_highlight(seg(0, 5, "dup"), Priority::P2, Style::Highlight, None, "t");
        assert_eq!(a, b);
        assert_eq!(s.excerpts.len(), 1);
        // A different colour on the same text is a separate highlight.
        s.add_highlight(seg(0, 5, "dup"), Priority::P1, Style::Highlight, None, "t");
        assert_eq!(s.excerpts.len(), 2);
    }

    #[test]
    fn hit_test_finds_highlight_under_point() {
        let mut s = DocState::new();
        let a = s.add_highlight(seg(2, 0, "x"), Priority::P3, Style::Highlight, None, "t");
        assert_eq!(s.hit_test(2, 15.0, 25.0).map(|e| e.id.clone()), Some(a));
        assert!(s.hit_test(1, 15.0, 25.0).is_none());
        assert!(s.hit_test(2, 500.0, 25.0).is_none());
    }

    #[test]
    fn sorted_ids_follow_reading_order() {
        let mut s = DocState::new();
        let late = s.add_highlight(seg(3, 0, "c"), Priority::P1, Style::Highlight, None, "t");
        let early = s.add_highlight(seg(0, 9, "a"), Priority::P1, Style::Highlight, None, "t");
        let mid = s.add_highlight(seg(0, 40, "b"), Priority::P1, Style::Highlight, None, "t");
        assert_eq!(s.sorted_ids(), vec![early, mid, late]);
    }

    #[test]
    fn markdown_groups_by_priority() {
        let mut s = DocState::new();
        let a = s.add_highlight(
            seg(0, 0, "Key idea"),
            Priority::P1,
            Style::Highlight,
            None,
            "t",
        );
        s.find_mut(&a).unwrap().note = "Remember this".into();
        s.add_highlight(
            seg(4, 0, "Check later"),
            Priority::P4,
            Style::Highlight,
            None,
            "t",
        );
        let md = export_markdown("Paper", &s);
        assert!(md.starts_with("# Paper\n"));
        let p1 = md.find("## P1 Critical").unwrap();
        let p4 = md.find("## P4 Review").unwrap();
        assert!(p1 < p4);
        assert!(md.contains("> Key idea\n>\n> *Page 1*\n\nRemember this"));
        assert!(!md.contains("P2 Important"));
    }

    #[test]
    fn palette_colours_have_no_priority_and_group_last() {
        let mut s = DocState::new();
        let c = [0x80, 0xe0, 0xd0];
        let a = s.add_highlight(
            seg(0, 0, "teal"),
            Ink::Custom(c),
            Style::Highlight,
            None,
            "t",
        );
        s.add_highlight(seg(0, 9, "red"), Priority::P1, Style::Highlight, None, "t");
        let e = s.find(&a).unwrap();
        assert_eq!(e.priority, None);
        assert_eq!(e.ink(), Ink::Custom(c));
        let md = export_markdown("x", &s);
        assert!(md.find("## P1 Critical").unwrap() < md.find("## Other colours").unwrap());
        // Merging only joins the same colour and style.
        let b = s.add_highlight(
            seg(1, 0, "more"),
            Ink::Custom(c),
            Style::Underline,
            Some(&a),
            "t",
        );
        assert_ne!(a, b);
        let d = s.add_highlight(
            seg(1, 9, "more"),
            Ink::Custom(c),
            Style::Highlight,
            Some(&a),
            "t",
        );
        assert_eq!(a, d);
    }

    #[test]
    fn files_from_before_marks_still_load() {
        let old = r#"{"version":1,"excerpts":[{"id":"a","priority":"P2","segments":[],
            "note":"n","created_at":"t","updated_at":"t"}]}"#;
        let s: DocState = serde_json::from_str(old).unwrap();
        assert_eq!(s.excerpts[0].priority, Some(Priority::P2));
        assert_eq!(s.excerpts[0].style, Style::Highlight);
        assert!(s.marks.is_empty());
    }

    #[test]
    fn marks_are_hit_and_exported() {
        let mut s = DocState::new();
        let ink = |pts: Vec<[f32; 2]>| MarkKind::Ink {
            points: pts,
            width: 2.0,
        };
        s.marks.push(Mark {
            id: "pen".into(),
            page: 0,
            colour: [0, 0, 0],
            kind: ink(vec![[10.0, 10.0], [110.0, 10.0]]),
            created_at: "t".into(),
        });
        s.marks.push(Mark {
            id: "box".into(),
            page: 1,
            colour: [0, 0, 0],
            kind: MarkKind::TextBox {
                rect: PageRect {
                    x: 50.0,
                    y: 50.0,
                    w: 100.0,
                    h: 20.0,
                },
                text: "Typed here".into(),
                font_size: 12.0,
                font: Default::default(),
                border: false,
                fill: None,
            },
            created_at: "t".into(),
        });
        s.marks.push(Mark {
            id: "stick".into(),
            page: 1,
            colour: [255, 220, 0],
            kind: MarkKind::Sticky {
                x: 300.0,
                y: 40.0,
                text: "Ask about this".into(),
                font: Default::default(),
                font_size: 14.0,
            },
            created_at: "t".into(),
        });
        assert_eq!(
            s.hit_mark(0, 60.0, 12.0, 2.0).map(|m| m.id.as_str()),
            Some("pen")
        );
        assert!(s.hit_mark(0, 60.0, 30.0, 2.0).is_none());
        assert_eq!(
            s.hit_mark(1, 60.0, 60.0, 0.0).map(|m| m.id.as_str()),
            Some("box")
        );
        assert_eq!(
            s.hit_mark(1, 305.0, 45.0, 0.0).map(|m| m.id.as_str()),
            Some("stick")
        );
        let md = export_markdown("x", &s);
        assert!(md.contains("- *Text box, page 2:* Typed here"));
        assert!(md.contains("- *Sticky note, page 2:* Ask about this"));
        let back: DocState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s, back);
        s.remove("box");
        assert_eq!(s.marks.len(), 2);
    }

    #[test]
    fn slow_pen_strokes_are_thinned() {
        let pts: Vec<[f32; 2]> = (0..100).map(|i| [i as f32 * 0.1, 0.0]).collect();
        let thin = thin_points(&pts, 1.0);
        assert!(thin.len() <= 12, "{}", thin.len());
        assert_eq!(thin.first(), pts.first());
        assert_eq!(thin.last(), pts.last());
    }

    #[test]
    fn smoothing_keeps_the_ends_and_passes_through_points() {
        let pts = [[0.0, 0.0], [10.0, 10.0], [20.0, 0.0]];
        let s = smooth_points(&pts);
        assert_eq!(s.first(), Some(&pts[0]));
        assert_eq!(s.last(), Some(&pts[2]));
        assert!(s.contains(&pts[1]));
        assert!(s.len() > pts.len());
    }

    #[test]
    fn empty_markdown_says_so() {
        assert!(export_markdown("x", &DocState::new()).contains("No highlights yet"));
    }

    #[test]
    fn json_round_trip() {
        let mut s = DocState::new();
        s.add_highlight(
            seg(0, 0, "hello"),
            Priority::P2,
            Style::Highlight,
            None,
            "t",
        );
        let json = serde_json::to_string(&s).unwrap();
        let back: DocState = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn screenshot_areas_are_notes_with_pictures() {
        let mut s = DocState::new();
        let r = PageRect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 50.0,
        };
        let a = s.add_area(1, r, Priority::P2, "a.png".into(), "t");
        let b = s.add_area(1, r, Priority::P2, "b.png".into(), "t");
        // Two screenshots of the same place are two notes.
        assert_ne!(a, b);
        let ex = s.find(&a).unwrap();
        assert_eq!(ex.style, Style::Area);
        assert_eq!(ex.images, vec!["a.png".to_string()]);
        assert_eq!(ex.first_page(), 1);
        let md = export_markdown("Doc", &s);
        assert!(md.contains("![Screenshot](images/a.png)"), "{md}");
        assert!(md.contains("*Screenshot, Page 2*"), "{md}");
        // Saved and loaded again.
        let back: DocState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.find(&b).unwrap().images, vec!["b.png".to_string()]);
    }

    #[test]
    fn notes_keep_their_diagram() {
        let mut s = DocState::new();
        let id = s.add_highlight(
            seg(0, 0, "hello"),
            Priority::P1,
            Style::Highlight,
            None,
            "t",
        );
        // Older files have no diagram field.
        let old = serde_json::to_string(&s).unwrap();
        assert!(!old.contains("diagram"));
        s.find_mut(&id).unwrap().diagram = Some(Diagram {
            xml: "<mxfile><diagram/></mxfile>".into(),
            preview: Some("d.png".into()),
        });
        let back: DocState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        let md = export_markdown("Doc", &s);
        assert!(md.contains("![Diagram](images/d.png)"), "{md}");
    }
}
