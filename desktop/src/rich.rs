//! Formatting in notes, kept as plain text with light Markdown-style marks
//! so notes stay readable anywhere (and export as Markdown):
//!
//! - `# `, `## `, `### ` start headings 1–3, `#### ` a subheading.
//! - `• ` starts a bullet, `1. ` a numbered item (Enter continues the list).
//! - `**bold**`, `*italic*`, `++underline++`, `==highlight==`.
//!
//! The note box draws the text styled (the marks themselves are shown small
//! and faint), and the toolbar above it adds or removes the marks.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    text::{LayoutJob, TextFormat},
};
use serde::{Deserialize, Serialize};

/// Font for notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteFont {
    #[default]
    Sans,
    Serif,
    Mono,
}

impl NoteFont {
    pub const ALL: [NoteFont; 3] = [NoteFont::Sans, NoteFont::Serif, NoteFont::Mono];

    pub fn label(self) -> &'static str {
        match self {
            NoteFont::Sans => "Sans",
            NoteFont::Serif => "Serif",
            NoteFont::Mono => "Mono",
        }
    }

    pub fn family(self, bold: bool) -> FontFamily {
        match (self, bold) {
            (NoteFont::Sans, false) => FontFamily::Name("sans".into()),
            (NoteFont::Sans, true) => FontFamily::Name("sans-bold".into()),
            (NoteFont::Serif, false) => FontFamily::Name("serif".into()),
            (NoteFont::Serif, true) => FontFamily::Name("serif-bold".into()),
            (NoteFont::Mono, _) => FontFamily::Monospace,
        }
    }
}

/// Text sizes for notes.
pub const SIZES: [(&str, f32); 4] = [
    ("Small", 12.5),
    ("Medium", 14.0),
    ("Large", 16.5),
    ("Huge", 19.0),
];

/// Adds the note fonts (Noto Sans and Noto Serif, regular and bold) to the
/// app, with egui's own fonts behind them for anything they lack.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (name, bytes) in [
        (
            "sans",
            &include_bytes!("../assets/fonts/NotoSans-Regular.ttf")[..],
        ),
        (
            "sans-bold",
            &include_bytes!("../assets/fonts/NotoSans-Bold.ttf")[..],
        ),
        (
            "serif",
            &include_bytes!("../assets/fonts/NotoSerif-Regular.ttf")[..],
        ),
        (
            "serif-bold",
            &include_bytes!("../assets/fonts/NotoSerif-Bold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(bytes).into());
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), list);
    }
    ctx.set_fonts(fonts);
}

/// Paragraph styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Normal,
    H1,
    H2,
    H3,
    Sub,
}

impl Block {
    pub const ALL: [Block; 5] = [Block::Normal, Block::H1, Block::H2, Block::H3, Block::Sub];

    pub fn label(self) -> &'static str {
        match self {
            Block::Normal => "Normal text",
            Block::H1 => "Heading 1",
            Block::H2 => "Heading 2",
            Block::H3 => "Heading 3",
            Block::Sub => "Subheading",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Block::Normal => "",
            Block::H1 => "# ",
            Block::H2 => "## ",
            Block::H3 => "### ",
            Block::Sub => "#### ",
        }
    }

    fn scale(self) -> f32 {
        match self {
            Block::Normal | Block::Sub => 1.0,
            Block::H1 => 1.55,
            Block::H2 => 1.3,
            Block::H3 => 1.12,
        }
    }

    /// The style of a line and the length (in chars) of its prefix.
    pub fn of_line(line: &str) -> (Block, usize) {
        for b in [Block::Sub, Block::H3, Block::H2, Block::H1] {
            if line.starts_with(b.prefix()) {
                return (b, b.prefix().chars().count());
            }
        }
        (Block::Normal, 0)
    }
}

/// Inline marks, in the order they are looked for.
const MARKS: [&str; 4] = ["**", "++", "==", "*"];

/// The colours a note is drawn with.
pub struct Look {
    pub font: NoteFont,
    pub size: f32,
    pub text: Color32,
    /// Headings.
    pub strong: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub highlight: Color32,
}

/// Lays out a note's text with its formatting. Every character of `text`
/// is kept (the text box edits the same string).
pub fn layout(text: &str, look: &Look) -> LayoutJob {
    let mut job = LayoutJob::default();
    let lines: Vec<&str> = text.split('\n').collect();
    for (n, line) in lines.iter().enumerate() {
        let (block, plen) = Block::of_line(line);
        let size = look.size * block.scale();
        let heading = block != Block::Normal;
        let line_colour = if block == Block::Sub {
            look.faint
        } else {
            look.text
        };
        let faint = |sz: f32| TextFormat {
            font_id: FontId::new(sz, look.font.family(false)),
            color: look.faint,
            ..Default::default()
        };
        let chars: Vec<char> = line.chars().collect();
        // Heading marks.
        if plen > 0 {
            let s: String = chars[..plen].iter().collect();
            job.append(&s, 0.0, faint(size * 0.7));
        }
        let mut i = plen;
        // List marks.
        let rest: String = chars[i..].iter().collect();
        if rest.starts_with("• ") {
            job.append(
                "• ",
                0.0,
                TextFormat {
                    font_id: FontId::new(size, look.font.family(true)),
                    color: look.accent,
                    ..Default::default()
                },
            );
            i += 2;
        } else if let Some(k) = numbered(&rest) {
            let s: String = chars[i..i + k].iter().collect();
            job.append(
                &s,
                0.0,
                TextFormat {
                    font_id: FontId::new(size, look.font.family(true)),
                    color: look.accent,
                    ..Default::default()
                },
            );
            i += k;
        }
        // Inline marks.
        let (mut bold, mut italic, mut under, mut hl) = (false, false, false, false);
        let mut run = String::new();
        let flush = |run: &mut String, job: &mut LayoutJob, b: bool, it: bool, u: bool, h: bool| {
            if run.is_empty() {
                return;
            }
            job.append(
                run,
                0.0,
                TextFormat {
                    font_id: FontId::new(size, look.font.family(b || heading)),
                    color: line_colour,
                    italics: it || block == Block::Sub,
                    underline: if u {
                        Stroke::new(1.2, line_colour)
                    } else {
                        Stroke::NONE
                    },
                    background: if h {
                        look.highlight
                    } else {
                        Color32::TRANSPARENT
                    },
                    ..Default::default()
                },
            );
            run.clear();
        };
        while i < chars.len() {
            let here: String = chars[i..].iter().take(2).collect();
            let mark = MARKS
                .iter()
                .find(|m| here.starts_with(**m))
                .copied()
                // A single * only counts when it isn't a "* " list mark.
                .filter(|m| {
                    *m != "*" || chars.get(i + 1).is_some_and(|c| !c.is_whitespace()) || italic
                });
            if let Some(m) = mark {
                flush(&mut run, &mut job, bold, italic, under, hl);
                job.append(m, 0.0, faint(size * 0.75));
                match m {
                    "**" => bold = !bold,
                    "++" => under = !under,
                    "==" => hl = !hl,
                    _ => italic = !italic,
                }
                i += m.chars().count();
            } else {
                run.push(chars[i]);
                i += 1;
            }
        }
        flush(&mut run, &mut job, bold, italic, under, hl);
        if n + 1 < lines.len() {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: FontId::new(size, look.font.family(false)),
                    color: look.text,
                    ..Default::default()
                },
            );
        }
    }
    job
}

/// Length in chars of a "12. " mark at the start, if there is one.
fn numbered(s: &str) -> Option<usize> {
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    (digits > 0 && s.chars().skip(digits).take(2).collect::<String>() == ". ").then_some(digits + 2)
}

// ----- editing --------------------------------------------------------------

fn byte_at(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

/// Start (char index) of the line holding char index `ci`.
pub fn line_start(text: &str, ci: usize) -> usize {
    let b = byte_at(text, ci);
    text[..b]
        .rfind('\n')
        .map_or(0, |p| text[..=p].chars().count())
}

/// Wraps the selection `a..b` (char indices) in `mark`, or unwraps it if it
/// is already wrapped. Returns the new selection.
pub fn toggle_mark(text: &mut String, a: usize, b: usize, mark: &str) -> (usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let m = mark.chars().count();
    let chars: Vec<char> = text.chars().collect();
    let around = a >= m
        && b + m <= chars.len()
        && chars[a - m..a].iter().collect::<String>() == mark
        && chars[b..b + m].iter().collect::<String>() == mark;
    if around {
        let (ba, bb) = (byte_at(text, a - m), byte_at(text, b));
        text.replace_range(bb..byte_at(text, b + m), "");
        text.replace_range(ba..byte_at(text, a), "");
        (a - m, b - m)
    } else {
        let bb = byte_at(text, b);
        text.insert_str(bb, mark);
        text.insert_str(byte_at(text, a), mark);
        (a + m, b + m)
    }
}

/// Gives the line(s) of `a..b` the paragraph style `block`. Returns how far
/// the cursor moves.
pub fn set_block(text: &mut String, a: usize, b: usize, block: Block) -> isize {
    let mut shift = 0isize;
    for start in line_starts(text, a, b).into_iter().rev() {
        let bs = byte_at(text, start);
        let line = text[bs..].split('\n').next().unwrap_or("");
        let (_, plen) = Block::of_line(line);
        text.replace_range(bs..byte_at(text, start + plen), block.prefix());
        shift += block.prefix().chars().count() as isize - plen as isize;
    }
    shift
}

/// Turns the line(s) of `a..b` into a bulleted (or numbered) list, or back
/// to plain lines if they already are. Returns how far the cursor moves.
pub fn toggle_list(text: &mut String, a: usize, b: usize, numbered_list: bool) -> isize {
    let starts = line_starts(text, a, b);
    let is_list = |t: &str, s: usize| {
        let rest = &t[byte_at(t, s)..];
        let rest = rest.split('\n').next().unwrap_or("");
        let (_, plen) = Block::of_line(rest);
        let rest: String = rest.chars().skip(plen).collect();
        if numbered_list {
            numbered(&rest)
        } else {
            rest.starts_with("• ").then_some(2)
        }
        .map(|k| (plen, k))
    };
    let all = starts.iter().all(|s| is_list(text, *s).is_some());
    let mut shift = 0isize;
    for (n, start) in starts.iter().enumerate().rev() {
        if all {
            if let Some((plen, k)) = is_list(text, *start) {
                let at = start + plen;
                text.replace_range(byte_at(text, at)..byte_at(text, at + k), "");
                shift -= k as isize;
            }
        } else if is_list(text, *start).is_none() {
            let line = &text[byte_at(text, *start)..];
            let (_, plen) = Block::of_line(line.split('\n').next().unwrap_or(""));
            let mark = if numbered_list {
                format!("{}. ", n + 1)
            } else {
                "• ".to_string()
            };
            text.insert_str(byte_at(text, start + plen), &mark);
            shift += mark.chars().count() as isize;
        }
    }
    shift
}

fn line_starts(text: &str, a: usize, b: usize) -> Vec<usize> {
    let (a, b) = (a.min(b), a.max(b));
    let mut out = vec![line_start(text, a)];
    for (ci, c) in text.chars().enumerate().skip(a) {
        if ci >= b {
            break;
        }
        if c == '\n' {
            out.push(ci + 1);
        }
    }
    out.dedup();
    out
}

/// After Enter at char index `at` (just after the new line break): carries
/// a list on to the new line, or ends it when the item left behind is
/// empty. Returns the new cursor.
pub fn continue_list(text: &mut String, at: usize) -> usize {
    if at == 0 || text.chars().nth(at - 1) != Some('\n') {
        return at;
    }
    let prev = line_start(text, at - 1);
    let prev_line: String = text.chars().skip(prev).take(at - 1 - prev).collect();
    let next = if prev_line.starts_with("• ") {
        Some(("• ".to_string(), prev_line == "• "))
    } else if let Some(k) = numbered(&prev_line) {
        let n: usize = prev_line[..k - 2].parse().unwrap_or(0);
        Some((format!("{}. ", n + 1), prev_line.chars().count() == k))
    } else {
        None
    };
    match next {
        // An empty item: Enter ends the list (the mark is taken away).
        Some((_, true)) => {
            text.replace_range(byte_at(text, prev)..byte_at(text, at), "\n");
            prev + 1
        }
        Some((mark, false)) => {
            text.insert_str(byte_at(text, at), &mark);
            at + mark.chars().count()
        }
        None => at,
    }
}

/// The note as Markdown: bullets become "- ", the rest is already Markdown
/// (underline and highlight marks are left as they are).
pub fn to_markdown(note: &str) -> String {
    note.lines()
        .map(|l| match l.strip_prefix("• ") {
            Some(rest) => format!("- {rest}"),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_wrap_and_unwrap() {
        let mut t = "make this bold".to_string();
        let (a, b) = toggle_mark(&mut t, 5, 9, "**");
        assert_eq!(t, "make **this** bold");
        assert_eq!((a, b), (7, 11));
        let back = toggle_mark(&mut t, a, b, "**");
        assert_eq!(t, "make this bold");
        assert_eq!(back, (5, 9));
        // Nothing selected: an empty pair with the cursor inside.
        let mut e = "x".to_string();
        assert_eq!(toggle_mark(&mut e, 1, 1, "=="), (3, 3));
        assert_eq!(e, "x====");
    }

    #[test]
    fn headings_replace_each_other() {
        let mut t = "one\ntwo".to_string();
        assert_eq!(set_block(&mut t, 5, 5, Block::H1), 2);
        assert_eq!(t, "one\n# two");
        set_block(&mut t, 5, 5, Block::H3);
        assert_eq!(t, "one\n### two");
        set_block(&mut t, 5, 5, Block::Normal);
        assert_eq!(t, "one\ntwo");
    }

    #[test]
    fn lists_toggle_over_lines() {
        let mut t = "a\nb\nc".to_string();
        toggle_list(&mut t, 0, 3, false);
        assert_eq!(t, "• a\n• b\nc");
        toggle_list(&mut t, 0, 5, false);
        assert_eq!(t, "a\nb\nc");
        toggle_list(&mut t, 0, 5, true);
        assert_eq!(t, "1. a\n2. b\n3. c");
    }

    #[test]
    fn enter_continues_and_ends_lists() {
        let mut t = "• milk\n".to_string();
        let c = continue_list(&mut t, 7);
        assert_eq!((t.as_str(), c), ("• milk\n• ", 9));
        t.push('\n');
        let c = continue_list(&mut t, 10);
        assert_eq!((t.as_str(), c), ("• milk\n\n", 8));
        let mut n = "1. a\n".to_string();
        continue_list(&mut n, 5);
        assert_eq!(n, "1. a\n2. ");
        let mut plain = "x\n".to_string();
        assert_eq!(continue_list(&mut plain, 2), 2);
    }

    #[test]
    fn layout_keeps_every_character() {
        let look = Look {
            font: NoteFont::Sans,
            size: 14.0,
            text: Color32::WHITE,
            strong: Color32::WHITE,
            faint: Color32::GRAY,
            accent: Color32::RED,
            highlight: Color32::YELLOW,
        };
        let t = "# Title\n• **bold** and *it* ++u++ ==h==\n2. x * y";
        let job = layout(t, &look);
        assert_eq!(job.text, t);
    }

    #[test]
    fn markdown_bullets() {
        assert_eq!(to_markdown("• a\n# H"), "- a\n# H");
    }
}
