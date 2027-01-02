//! Formatting in notes, kept as plain text with light Markdown-style marks
//! so notes stay readable anywhere (and export as Markdown):
//!
//! - `# `, `## `, `### ` start headings 1–3, `#### ` a subheading.
//! - `• ` or `- ` starts a bullet, `1. ` a numbered item (Enter continues the list).
//! - `**bold**`, `*italic*`, `++underline++`, `==highlight==`.
//!
//! The note box draws the text styled. The marks themselves stay in the text
//! (so notes are still Markdown) but are drawn invisible and almost no width,
//! so you only see the formatting; the toolbar above adds or removes them.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    text::{LayoutJob, TextFormat},
};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Font for notes, by name. Bundled fonts work everywhere; a few fonts
/// that come with macOS or Windows (American Typewriter, Futura, Georgia…)
/// are offered when this computer has them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NoteFont(pub String);

impl Default for NoteFont {
    fn default() -> Self {
        NoteFont("Sans".into())
    }
}

/// One font in the notes' font menu.
#[derive(Clone, Debug)]
pub struct FontChoice {
    pub key: &'static str,
    pub label: &'static str,
    /// Bundled with the app (false: found on this computer).
    pub bundled: bool,
}

static CHOICES: OnceLock<Vec<FontChoice>> = OnceLock::new();

/// The fonts the notes can use, bundled ones first.
pub fn choices() -> &'static [FontChoice] {
    CHOICES.get().map_or(&[], |v| v.as_slice())
}

impl NoteFont {
    pub fn label(&self) -> &str {
        choices()
            .iter()
            .find(|c| c.key == self.0)
            .map_or(self.0.as_str(), |c| c.label)
    }

    pub fn family(&self, bold: bool) -> FontFamily {
        // A font that isn't on this computer (settings from another one)
        // falls back to Sans.
        let known = CHOICES
            .get()
            .is_none_or(|v| v.iter().any(|c| c.key == self.0));
        let key = if known { self.0.as_str() } else { "Sans" };
        if key == "Mono" {
            return FontFamily::Monospace;
        }
        FontFamily::Name(family_name(key, bold).into())
    }
}

/// Bangers, the comic lettering used for headings in the Shōnen Burst theme.
pub fn comic_family() -> FontFamily {
    FontFamily::Name(family_name("Bangers", false).into())
}

fn family_name(key: &str, bold: bool) -> String {
    format!("note:{key}{}", if bold { ":bold" } else { "" })
}

/// Text sizes for notes.
pub const SIZES: [(&str, f32); 4] = [
    ("Small", 12.5),
    ("Medium", 15.0),
    ("Large", 16.5),
    ("Huge", 19.0),
];

/// How a bundled font's bold is made.
enum Bold {
    /// A separate bold file.
    File(&'static [u8]),
    /// A variable font: the same file at weight 700.
    Weight,
    /// No bold: the regular face is used.
    None,
}

macro_rules! font {
    ($f:literal) => {
        include_bytes!(concat!("../assets/fonts/", $f)) as &[u8]
    };
}

/// Newsreader, the ink start screen's serif, and Inter for its UI text.
pub const NEWSREADER: &[u8] = font!("Newsreader-Variable.ttf");
pub const INTER: &[u8] = font!("Inter-Variable.ttf");

const BUNDLED: [(&str, &str, &[u8], Bold); 14] = [
    (
        "Sans",
        "Sans",
        font!("NotoSans-Regular.ttf"),
        Bold::File(font!("NotoSans-Bold.ttf")),
    ),
    (
        "Serif",
        "Serif",
        font!("NotoSerif-Regular.ttf"),
        Bold::File(font!("NotoSerif-Bold.ttf")),
    ),
    ("Mono", "Mono", &[], Bold::None),
    (
        "Fredericka",
        "Fredericka the Great",
        font!("FrederickatheGreat-Regular.ttf"),
        Bold::None,
    ),
    (
        "Typewriter",
        "Typewriter",
        font!("SpecialElite-Regular.ttf"),
        Bold::None,
    ),
    (
        "Courier Prime",
        "Courier Prime",
        font!("CourierPrime-Regular.ttf"),
        Bold::File(font!("CourierPrime-Bold.ttf")),
    ),
    (
        "Playfair",
        "Playfair Display",
        font!("PlayfairDisplay-Variable.ttf"),
        Bold::Weight,
    ),
    ("Lora", "Lora", font!("Lora-Variable.ttf"), Bold::Weight),
    (
        "Montserrat",
        "Montserrat",
        font!("Montserrat-Variable.ttf"),
        Bold::Weight,
    ),
    (
        "Caveat",
        "Caveat (handwriting)",
        font!("Caveat-Variable.ttf"),
        Bold::Weight,
    ),
    (
        "Dancing Script",
        "Dancing Script",
        font!("DancingScript-Variable.ttf"),
        Bold::Weight,
    ),
    (
        "Patrick Hand",
        "Patrick Hand",
        font!("PatrickHand-Regular.ttf"),
        Bold::None,
    ),
    (
        "Bangers",
        "Bangers (comic)",
        font!("Bangers-Regular.ttf"),
        Bold::None,
    ),
    (
        "Comic Neue",
        "Comic Neue",
        font!("ComicNeue-Regular.ttf"),
        Bold::File(font!("ComicNeue-Bold.ttf")),
    ),
];

/// Fonts that come with macOS or Windows: name, then the files to try.
/// A collection (.ttc) holds the bold too; a single .ttf names its bold
/// file after a `|`.
const SYSTEM: [(&str, &[&str]); 21] = [
    (
        "American Typewriter",
        &[
            "/System/Library/Fonts/Supplemental/AmericanTypewriter.ttc",
            "/Library/Fonts/AmericanTypewriter.ttc",
        ],
    ),
    ("Avenir Next", &["/System/Library/Fonts/Avenir Next.ttc"]),
    (
        "Baskerville",
        &["/System/Library/Fonts/Supplemental/Baskerville.ttc"],
    ),
    (
        "Chalkboard SE",
        &[
            "/System/Library/Fonts/Supplemental/ChalkboardSE.ttc",
            "/System/Library/Fonts/ChalkboardSE.ttc",
        ],
    ),
    ("Didot", &["/System/Library/Fonts/Supplemental/Didot.ttc"]),
    ("Futura", &["/System/Library/Fonts/Supplemental/Futura.ttc"]),
    (
        "Gill Sans",
        &["/System/Library/Fonts/Supplemental/GillSans.ttc"],
    ),
    (
        "Helvetica Neue",
        &["/System/Library/Fonts/HelveticaNeue.ttc"],
    ),
    ("Marker Felt", &["/System/Library/Fonts/MarkerFelt.ttc"]),
    ("Noteworthy", &["/System/Library/Fonts/Noteworthy.ttc"]),
    ("Optima", &["/System/Library/Fonts/Optima.ttc"]),
    ("Palatino", &["/System/Library/Fonts/Palatino.ttc"]),
    (
        "Snell Roundhand",
        &["/System/Library/Fonts/Supplemental/SnellRoundhand.ttc"],
    ),
    (
        "Georgia",
        &[
            "/System/Library/Fonts/Supplemental/Georgia.ttf|/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
            "C:\\Windows\\Fonts\\georgia.ttf|C:\\Windows\\Fonts\\georgiab.ttf",
        ],
    ),
    (
        "Times New Roman",
        &[
            "/System/Library/Fonts/Supplemental/Times New Roman.ttf|/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
            "C:\\Windows\\Fonts\\times.ttf|C:\\Windows\\Fonts\\timesbd.ttf",
        ],
    ),
    (
        "Comic Sans MS",
        &[
            "/System/Library/Fonts/Supplemental/Comic Sans MS.ttf|/System/Library/Fonts/Supplemental/Comic Sans MS Bold.ttf",
            "C:\\Windows\\Fonts\\comic.ttf|C:\\Windows\\Fonts\\comicbd.ttf",
        ],
    ),
    (
        "Segoe UI",
        &["C:\\Windows\\Fonts\\segoeui.ttf|C:\\Windows\\Fonts\\segoeuib.ttf"],
    ),
    (
        "Calibri",
        &["C:\\Windows\\Fonts\\calibri.ttf|C:\\Windows\\Fonts\\calibrib.ttf"],
    ),
    (
        "Cambria",
        &["C:\\Windows\\Fonts\\cambria.ttc|C:\\Windows\\Fonts\\cambriab.ttf"],
    ),
    (
        "Garamond",
        &["C:\\Windows\\Fonts\\GARA.TTF|C:\\Windows\\Fonts\\GARABD.TTF"],
    ),
    (
        "Bookman Old Style",
        &["C:\\Windows\\Fonts\\BOOKOS.TTF|C:\\Windows\\Fonts\\BOOKOSB.TTF"],
    ),
];

/// The family for the app's own headings.
pub const SEMIBOLD: &str = "ui-semibold";

/// The app's own text: San Francisco on a Mac, Segoe UI on Windows, the
/// bundled Inter elsewhere.
const UI_FONTS: [&str; 2] = [
    "/System/Library/Fonts/SFNS.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
];

fn read_static(path: &str) -> Option<&'static [u8]> {
    let bytes = std::fs::read(path).ok()?;
    // Kept for the life of the app (fonts are loaded once).
    Some(Box::leak(bytes.into_boxed_slice()))
}

/// Picks the regular and bold faces in a font file (a .ttc holds several).
fn faces(bytes: &[u8]) -> (u32, Option<u32>) {
    use skrifa::MetadataProvider;
    let Ok(file) = skrifa::raw::FileRef::new(bytes) else {
        return (0, None);
    };
    let names: Vec<String> = file
        .fonts()
        .map(|f| {
            f.ok()
                .and_then(|f| {
                    f.localized_strings(skrifa::string::StringId::SUBFAMILY_NAME)
                        .english_or_first()
                        .map(|s| s.to_string().to_lowercase())
                })
                .unwrap_or_default()
        })
        .collect();
    let find = |want: &[&str]| {
        want.iter()
            .find_map(|w| names.iter().position(|n| n == w))
            .map(|i| i as u32)
    };
    let regular = find(&["regular", "roman", "book", "medium"]).unwrap_or(0);
    let bold = find(&["bold", "demibold", "semibold"]);
    (regular, bold)
}

/// Adds the note fonts and the app's text font, with egui's own fonts
/// behind them for anything they lack.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let add = |fonts: &mut FontDefinitions, family: String, data: FontData| {
        fonts.font_data.insert(family.clone(), data.into());
        let mut list = vec![family.clone()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    };
    let weight = |w: f32| egui::FontTweak {
        coords: egui::epaint::text::VariationCoords::new([(b"wght", w)]),
        ..Default::default()
    };
    let mut choices = Vec::new();
    for (key, label, regular, bold) in BUNDLED {
        choices.push(FontChoice {
            key,
            label,
            bundled: true,
        });
        if regular.is_empty() {
            continue;
        }
        let (r, b) = match bold {
            Bold::File(b) => (FontData::from_static(regular), FontData::from_static(b)),
            Bold::Weight => (
                FontData::from_static(regular).tweak(weight(400.0)),
                FontData::from_static(regular).tweak(weight(700.0)),
            ),
            Bold::None => (
                FontData::from_static(regular),
                FontData::from_static(regular),
            ),
        };
        add(&mut fonts, family_name(key, false), r);
        add(&mut fonts, family_name(key, true), b);
    }
    for (name, paths) in SYSTEM {
        let found = paths.iter().find_map(|p| {
            let (reg, bold) = p.split_once('|').map_or((*p, None), |(a, b)| (a, Some(b)));
            Some((read_static(reg)?, bold.and_then(read_static)))
        });
        let Some((bytes, bold_file)) = found else {
            continue;
        };
        let (ri, bi) = faces(bytes);
        let mut r = FontData::from_static(bytes);
        r.index = ri;
        let b = match (bold_file, bi) {
            (Some(file), _) => FontData::from_static(file),
            (None, Some(i)) => {
                let mut b = FontData::from_static(bytes);
                b.index = i;
                b
            }
            (None, None) => r.clone(),
        };
        add(&mut fonts, family_name(name, false), r);
        add(&mut fonts, family_name(name, true), b);
        choices.push(FontChoice {
            key: name,
            label: name,
            bundled: false,
        });
    }
    // The ink start screen's own type.
    for (family, bytes, w) in [
        ("ink-serif", NEWSREADER, 400.0),
        ("ink-serif-medium", NEWSREADER, 500.0),
        ("ink-sans", INTER, 400.0),
        ("ink-sans-semibold", INTER, 600.0),
    ] {
        add(
            &mut fonts,
            family.to_string(),
            FontData::from_static(bytes).tweak(weight(w)),
        );
    }
    // The app's own headings: San Francisco at a heavier weight on a Mac,
    // Segoe UI Semibold on Windows, else Inter.
    let heavy = if let Some(b) = read_static(UI_FONTS[0]) {
        FontData::from_static(b).tweak(weight(600.0))
    } else if let Some(b) = read_static("C:\\Windows\\Fonts\\seguisb.ttf") {
        FontData::from_static(b)
    } else {
        FontData::from_static(INTER).tweak(weight(600.0))
    };
    add(&mut fonts, SEMIBOLD.to_string(), heavy);
    // The app's own text.
    let ui = UI_FONTS
        .iter()
        .find_map(|p| read_static(p))
        .map(FontData::from_static)
        .unwrap_or_else(|| FontData::from_static(font!("Inter-Variable.ttf")));
    fonts.font_data.insert("ui".into(), ui.into());
    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, "ui".into());
    }
    let _ = CHOICES.set(choices);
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

/// Text size of the invisible marks while editing.
const HIDDEN_SIZE: f32 = 1.0;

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
    /// Leave out the marks (`#`, `**`…) and show only the styled text, for
    /// text that isn't being edited.
    pub hide_marks: bool,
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
        // Roomy lines; headings get extra air above and below.
        let lh = size * if heading { 2.1 } else { 1.7 };
        let line_colour = if block == Block::Sub {
            look.faint
        } else {
            look.text
        };
        // Marks being edited: kept in the text (the cursor steps over
        // them) but invisible and next to no width.
        let hidden = TextFormat {
            font_id: FontId::new(HIDDEN_SIZE, look.font.family(false)),
            color: Color32::TRANSPARENT,
            line_height: Some(lh),
            ..Default::default()
        };
        let chars: Vec<char> = line.chars().collect();
        // Heading marks.
        if plen > 0 && !look.hide_marks {
            let s: String = chars[..plen].iter().collect();
            job.append(&s, 0.0, hidden.clone());
        }
        let mut i = plen;
        // List marks.
        let rest: String = chars[i..].iter().collect();
        if let Some(m) = ["• ", "- "].into_iter().find(|m| rest.starts_with(*m)) {
            job.append(
                m,
                0.0,
                TextFormat {
                    font_id: FontId::new(size, look.font.family(true)),
                    color: look.accent,
                    line_height: Some(lh),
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
                    line_height: Some(lh),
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
                    line_height: Some(lh),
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
                if !look.hide_marks {
                    job.append(m, 0.0, hidden.clone());
                }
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
                    line_height: Some(lh),
                    ..Default::default()
                },
            );
        }
    }
    job
}

/// A run of text with one formatting, for exporting a line elsewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub highlight: bool,
}

/// One line of a note, taken apart: its paragraph style, its list kind
/// (with the number of a numbered item) and its formatted runs, without marks.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub block: Block,
    pub list: Option<(List, u32)>,
    pub spans: Vec<Span>,
}

/// Splits a note into lines with their formatting (the same reading of the
/// marks as the note box uses).
pub fn parse(text: &str) -> Vec<Line> {
    text.split('\n')
        .map(|line| {
            let (block, plen) = Block::of_line(line);
            let chars: Vec<char> = line.chars().collect();
            let mut i = plen;
            let rest: String = chars[i..].iter().collect();
            let mut list = None;
            if rest.starts_with("• ") {
                list = Some((List::Dot, 0));
                i += 2;
            } else if rest.starts_with("- ") {
                list = Some((List::Dash, 0));
                i += 2;
            } else if let Some(k) = numbered(&rest) {
                let n = rest[..rest.find('.').unwrap_or(0)].parse().unwrap_or(1);
                list = Some((List::Number, n));
                i += k;
            }
            let mut spans: Vec<Span> = Vec::new();
            let mut cur = Span::default();
            while i < chars.len() {
                let here: String = chars[i..].iter().take(2).collect();
                let mark = MARKS
                    .iter()
                    .find(|m| here.starts_with(**m))
                    .copied()
                    .filter(|m| {
                        *m != "*"
                            || chars.get(i + 1).is_some_and(|c| !c.is_whitespace())
                            || cur.italic
                    });
                if let Some(m) = mark {
                    let mut next = Span {
                        text: String::new(),
                        ..cur.clone()
                    };
                    match m {
                        "**" => next.bold = !next.bold,
                        "++" => next.underline = !next.underline,
                        "==" => next.highlight = !next.highlight,
                        _ => next.italic = !next.italic,
                    }
                    if !cur.text.is_empty() {
                        spans.push(cur);
                    }
                    cur = next;
                    i += m.chars().count();
                } else {
                    cur.text.push(chars[i]);
                    i += 1;
                }
            }
            if !cur.text.is_empty() {
                spans.push(cur);
            }
            Line { block, list, spans }
        })
        .collect()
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

/// Kinds of list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Dot,
    Dash,
    Number,
}

impl List {
    pub const ALL: [List; 3] = [List::Dot, List::Dash, List::Number];

    pub fn label(self) -> &'static str {
        match self {
            List::Dot => "• Bullets",
            List::Dash => "– Dashes",
            List::Number => "1. Numbers",
        }
    }

    /// The list a line belongs to (after any heading mark).
    pub fn of_line(line: &str) -> Option<List> {
        let (_, plen) = Block::of_line(line);
        let rest: String = line.chars().skip(plen).collect();
        if rest.starts_with("• ") {
            Some(List::Dot)
        } else if rest.starts_with("- ") {
            Some(List::Dash)
        } else {
            numbered(&rest).map(|_| List::Number)
        }
    }

    fn mark(self) -> &'static str {
        match self {
            List::Dot => "• ",
            List::Dash => "- ",
            List::Number => "1. ",
        }
    }
}

/// Turns the line(s) of `a..b` into a list of `kind`, or back to plain
/// lines if they already are. Returns how far the cursor moves.
pub fn toggle_list(text: &mut String, a: usize, b: usize, kind: List) -> isize {
    let numbered_list = kind == List::Number;
    let starts = line_starts(text, a, b);
    let is_list = |t: &str, s: usize| {
        let rest = &t[byte_at(t, s)..];
        let rest = rest.split('\n').next().unwrap_or("");
        let (_, plen) = Block::of_line(rest);
        let rest: String = rest.chars().skip(plen).collect();
        if numbered_list {
            numbered(&rest)
        } else {
            rest.starts_with(kind.mark()).then_some(2)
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
                kind.mark().to_string()
            };
            text.insert_str(byte_at(text, start + plen), &mark);
            shift += mark.chars().count() as isize;
        }
    }
    shift
}

/// Makes the line(s) of `a..b` a list of `kind`, or plain lines for
/// `None`, whatever they were before. Returns how far the cursor moves.
pub fn set_list(text: &mut String, a: usize, b: usize, kind: Option<List>) -> isize {
    let mut shift = 0isize;
    let starts = line_starts(text, a, b);
    for (n, start) in starts.iter().enumerate().rev() {
        let line = text[byte_at(text, *start)..]
            .split('\n')
            .next()
            .unwrap_or("")
            .to_string();
        let (_, plen) = Block::of_line(&line);
        let at = start + plen;
        let rest: String = line.chars().skip(plen).collect();
        let old = match List::of_line(&line) {
            Some(List::Number) => numbered(&rest).unwrap_or(0),
            Some(_) => 2,
            None => 0,
        };
        let new = match kind {
            Some(List::Number) => format!("{}. ", n + 1),
            Some(k) => k.mark().to_string(),
            None => String::new(),
        };
        text.replace_range(byte_at(text, at)..byte_at(text, at + old), &new);
        shift += new.chars().count() as isize - old as isize;
    }
    shift
}

/// The text without its marks (headings, bold…), for places that can't
/// show formatting. Bullets are kept.
pub fn plain(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            let (_, plen) = Block::of_line(line);
            let mut s: String = line.chars().skip(plen).collect();
            for m in MARKS {
                if m == "*" {
                    // Lone stars that wrap words.
                    s = s
                        .split(' ')
                        .map(|w| {
                            let w = w.strip_prefix('*').unwrap_or(w);
                            w.strip_suffix('*').unwrap_or(w).to_string()
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                } else {
                    s = s.replace(m, "");
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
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
    let bullet = ["• ", "- "].into_iter().find(|m| prev_line.starts_with(*m));
    let next = if let Some(m) = bullet {
        Some((m.to_string(), prev_line == m))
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
        toggle_list(&mut t, 0, 3, List::Dot);
        assert_eq!(t, "• a\n• b\nc");
        toggle_list(&mut t, 0, 5, List::Dot);
        assert_eq!(t, "a\nb\nc");
        toggle_list(&mut t, 0, 3, List::Dash);
        assert_eq!(t, "- a\n- b\nc");
        let mut d = "- x\n".to_string();
        continue_list(&mut d, 4);
        assert_eq!(d, "- x\n- ");
        toggle_list(&mut t, 0, 5, List::Dash);
        toggle_list(&mut t, 0, 5, List::Number);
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
            font: NoteFont::default(),
            size: 14.0,
            text: Color32::WHITE,
            strong: Color32::WHITE,
            faint: Color32::GRAY,
            accent: Color32::RED,
            highlight: Color32::YELLOW,
            hide_marks: false,
        };
        let t = "# Title\n• **bold** and *it* ++u++ ==h==\n2. x * y";
        let job = layout(t, &look);
        assert_eq!(job.text, t);
    }

    #[test]
    fn bundled_fonts_load() {
        for (_, _, bytes, bold) in BUNDLED {
            if bytes.is_empty() {
                continue;
            }
            assert_eq!(faces(bytes).0, 0);
            if matches!(bold, Bold::Weight) {
                let axes = FontData::from_static(bytes).variation_axes();
                assert!(axes.iter().any(|a| a.tag.to_be_bytes() == *b"wght"));
            }
        }
    }

    #[test]
    fn lists_switch_kind_and_plain_text() {
        let mut t = "• a\n- b\nc".to_string();
        set_list(&mut t, 0, 8, Some(List::Number));
        assert_eq!(t, "1. a\n2. b\n3. c");
        set_list(&mut t, 0, 3, Some(List::Dash));
        assert_eq!(t, "- a\n2. b\n3. c");
        set_list(&mut t, 0, 20, None);
        assert_eq!(t, "a\nb\nc");
        assert_eq!(List::of_line("## - x"), Some(List::Dash));
        assert_eq!(
            plain("# Hi **there** *you* ==x==\n• y"),
            "Hi there you x\n• y"
        );
    }

    #[test]
    fn markdown_bullets() {
        assert_eq!(to_markdown("• a\n# H"), "- a\n# H");
    }
}
