//! Stickers for the page: OpenMoji emoji and symbols (CC BY-SA 4.0, see
//! `assets/stickers/LICENSE-openmoji.txt`) and MarkitPDF's own study
//! stamps. Each one is drawn from SVG at the size it is shown, and saved
//! into a PDF as a picture.
//!
//! A sticker is named by its "art" id: `om:1F525` for an OpenMoji, or
//! `stamp:P1:IMPORTANT!` for a stamp (its colour, then its word).

use crate::model::Priority;
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, TextureHandle};
use resvg::usvg;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// One OpenMoji.
pub struct Sticker {
    /// Unicode code points, as in OpenMoji's file names (`1F525`).
    pub code: &'static str,
    pub name: &'static str,
    /// One of [`GROUPS`].
    pub group: &'static str,
    svg: &'static str,
}

impl Sticker {
    pub fn art(&self) -> String {
        format!("om:{}", self.code)
    }
}

/// The sticker library's groups, in the order the tray shows them.
pub const GROUPS: [&str; 9] = [
    "Smileys",
    "Hands",
    "Nature",
    "Food",
    "Travel",
    "Activities",
    "Objects",
    "Symbols",
    "Extras",
];

const TSV: &str = include_str!("../assets/stickers/openmoji.tsv");

/// All the stickers (about 1,700), read once.
pub fn library() -> &'static [Sticker] {
    static LIB: OnceLock<Vec<Sticker>> = OnceLock::new();
    LIB.get_or_init(|| {
        TSV.lines()
            .filter_map(|l| {
                let mut f = l.splitn(4, '\t');
                Some(Sticker {
                    code: f.next()?,
                    name: f.next()?,
                    group: f.next()?,
                    svg: f.next()?,
                })
            })
            .collect()
    })
}

fn by_code(code: &str) -> Option<&'static Sticker> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        library()
            .iter()
            .enumerate()
            .map(|(i, s)| (s.code, i))
            .collect()
    });
    index.get(code).map(|&i| &library()[i])
}

/// The study stamps that come with the app: word and colour.
pub const STAMPS: [(&str, Priority); 16] = [
    ("IMPORTANT!", Priority::P1),
    ("EXAM!", Priority::P2),
    ("REVIEW", Priority::P3),
    ("DONE!", Priority::P4),
    ("ASK?", Priority::P1),
    ("KEY IDEA", Priority::P2),
    ("LEARN THIS", Priority::P3),
    ("WOW", Priority::P1),
    ("REMEMBER", Priority::P1),
    ("DEFINITION", Priority::P2),
    ("FORMULA", Priority::P2),
    ("EXAMPLE", Priority::P3),
    ("TO DO", Priority::P3),
    ("CHECK", Priority::P4),
    ("SKIP", Priority::P4),
    ("NICE!", Priority::P2),
];

pub fn stamp_art(word: &str, p: Priority) -> String {
    format!("stamp:{}:{}", p.short(), word.trim().to_uppercase())
}

/// Every built-in stamp's art id.
pub fn builtin_stamps() -> Vec<String> {
    STAMPS.iter().map(|(w, p)| stamp_art(w, *p)).collect()
}

/// Stickers on the wheel until you choose your own favourites.
pub fn default_favourite_stickers() -> Vec<String> {
    [
        "1F525", "2705", "1F4A1", "2753", "1F4CC", "26A0", "1F9E0", "1F4AF", "1F440", "1F4DA",
        "2B50", "1F44D", "2728", "1F680", "2764", "270F",
    ]
    .iter()
    .map(|c| format!("om:{c}"))
    .collect()
}

pub fn default_favourite_stamps() -> Vec<String> {
    builtin_stamps().into_iter().take(8).collect()
}

/// A stamp's word and colour, from its art id.
pub fn parse_stamp(art: &str) -> Option<(Priority, &str)> {
    let rest = art.strip_prefix("stamp:")?;
    let (p, word) = rest.split_once(':')?;
    let p = Priority::ALL.into_iter().find(|x| x.short() == p)?;
    Some((p, word))
}

/// What to call a sticker (for tooltips).
pub fn label(art: &str) -> String {
    if let Some((p, w)) = parse_stamp(art) {
        format!("{w} stamp ({})", p.short())
    } else if let Some(s) = art.strip_prefix("om:").and_then(by_code) {
        let mut n = s.name.to_string();
        if let Some(c) = n.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        n
    } else {
        "Sticker".into()
    }
}

const STAMP_H: f32 = 56.0;

const BANGERS: &[u8] = include_bytes!("../assets/fonts/Bangers-Regular.ttf");
const STAMP_FONT: f32 = 28.0;
const STAMP_SPACING: f32 = 1.0;

/// Width of a stamp's word in Bangers at the stamp's text size.
fn text_width(word: &str) -> f32 {
    use skrifa::MetadataProvider;
    let fallback = word.chars().count() as f32 * STAMP_FONT * 0.45;
    let Ok(font) = skrifa::FontRef::new(BANGERS) else {
        return fallback;
    };
    let size = skrifa::instance::Size::new(STAMP_FONT);
    let metrics = font.glyph_metrics(size, skrifa::instance::LocationRef::default());
    let charmap = font.charmap();
    word.chars()
        .map(|c| {
            charmap
                .map(c)
                .and_then(|g| metrics.advance_width(g))
                .unwrap_or(STAMP_FONT * 0.45)
                + STAMP_SPACING
        })
        .sum()
}

fn stamp_width(word: &str) -> f32 {
    (text_width(word) + 40.0).max(70.0).round()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A stamp: its word in Bangers inside a double rounded border, tilted a
/// little, like a rubber stamp.
fn stamp_svg(p: Priority, word: &str) -> String {
    let [r, g, b] = p.accent_rgb();
    let col = format!("#{r:02x}{g:02x}{b:02x}");
    let w = stamp_width(word);
    let h = STAMP_H;
    // The same word always leans the same way.
    let tilt = (word.bytes().map(u32::from).sum::<u32>() % 5) as f32 - 2.0;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><g transform="rotate({tilt} {cx} {cy})"><rect x="5" y="6" width="{w1}" height="44" rx="9" fill="#ffffff" fill-opacity="0.9" stroke="{col}" stroke-width="3.5"/><rect x="10.5" y="11.5" width="{w2}" height="33" rx="5" fill="none" stroke="{col}" stroke-width="1.6"/><text x="{cx}" y="39" text-anchor="middle" font-family="Bangers" font-size="{STAMP_FONT}" letter-spacing="{STAMP_SPACING}" fill="{col}">{word}</text></g></svg>"##,
        cx = w / 2.0,
        cy = h / 2.0,
        w1 = w - 10.0,
        w2 = w - 21.0,
        word = xml_escape(word),
    )
}

/// The SVG for a sticker.
pub fn svg(art: &str) -> Option<String> {
    if let Some((p, w)) = parse_stamp(art) {
        return Some(stamp_svg(p, w));
    }
    art.strip_prefix("om:")
        .and_then(by_code)
        .map(|s| s.svg.to_string())
}

/// Width over height.
pub fn aspect(art: &str) -> f32 {
    match parse_stamp(art) {
        Some((_, w)) => stamp_width(w) / STAMP_H,
        None => 1.0,
    }
}

/// Size a sticker gets when placed, in PDF points.
pub fn default_size(art: &str) -> (f32, f32) {
    if parse_stamp(art).is_some() {
        let h = 30.0;
        (h * aspect(art), h)
    } else {
        (44.0, 44.0)
    }
}

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(BANGERS.to_vec());
        Arc::new(db)
    })
    .clone()
}

/// Draws the sticker `width` pixels across (height from its shape).
fn render(art: &str, width: u32) -> Option<resvg::tiny_skia::Pixmap> {
    let svg = svg(art)?;
    let opt = usvg::Options {
        fontdb: fonts(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&svg, &opt).ok()?;
    let size = tree.size();
    let k = width as f32 / size.width();
    let height = (size.height() * k).round().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width.max(1), height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    Some(pixmap)
}

/// The sticker as a picture `width` pixels across, for saving in a PDF.
pub fn rgba(art: &str, width: u32) -> Option<image::RgbaImage> {
    let pm = render(art, width)?;
    let mut out = image::RgbaImage::new(pm.width(), pm.height());
    for (px, p) in out.pixels_mut().zip(pm.pixels()) {
        let c = p.demultiply();
        *px = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Some(out)
}

type Key = (String, u32);

fn cache() -> &'static Mutex<HashMap<Key, Option<TextureHandle>>> {
    static C: OnceLock<Mutex<HashMap<Key, Option<TextureHandle>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// Paints the sticker to fill `rect` (keeping its shape, centred), at
/// `opacity`. Returns false if it couldn't be drawn.
pub fn paint(p: &Painter, art: &str, rect: Rect, opacity: f32) -> bool {
    let ppp = p.ctx().pixels_per_point();
    let a = aspect(art);
    let (w, h) = if rect.width() / rect.height() > a {
        (rect.height() * a, rect.height())
    } else {
        (rect.width(), rect.width() / a)
    };
    let shown = Rect::from_center_size(rect.center(), egui::vec2(w, h));
    // Widths are rounded up to steps of 16 pixels, so zooming reuses a few
    // pictures rather than drawing a new one every frame.
    let px = (((w * ppp) / 16.0).ceil() * 16.0).clamp(16.0, 1024.0) as u32;
    let key = (art.to_string(), px);
    let tex = {
        let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
        c.entry(key)
            .or_insert_with(|| {
                let pm = render(art, px)?;
                let pixels = pm
                    .pixels()
                    .iter()
                    .map(|q| {
                        Color32::from_rgba_premultiplied(q.red(), q.green(), q.blue(), q.alpha())
                    })
                    .collect();
                let img = ColorImage::new([pm.width() as usize, pm.height() as usize], pixels);
                Some(p.ctx().load_texture(
                    format!("sticker:{art}:{px}"),
                    img,
                    egui::TextureOptions::LINEAR,
                ))
            })
            .clone()
    };
    let Some(tex) = tex else {
        return false;
    };
    p.image(
        tex.id(),
        shown,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE.gamma_multiply(opacity),
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_loads_with_groups() {
        let lib = library();
        assert!(lib.len() > 1500, "{}", lib.len());
        assert!(lib.iter().all(|s| GROUPS.contains(&s.group)));
        assert!(by_code("1F525").is_some());
    }

    #[test]
    fn favourites_are_real_stickers() {
        for a in default_favourite_stickers() {
            assert!(svg(&a).is_some(), "{a}");
        }
    }

    #[test]
    fn stickers_and_stamps_render() {
        let fire = rgba("om:1F525", 64).unwrap();
        assert_eq!(fire.width(), 64);
        assert!(fire.pixels().any(|p| p[3] > 200));
        let art = stamp_art("exam!", Priority::P2);
        assert_eq!(art, "stamp:P2:EXAM!");
        assert_eq!(parse_stamp(&art), Some((Priority::P2, "EXAM!")));
        let s = rgba(&art, 200).unwrap();
        assert!(s.width() > s.height());
        // The word is drawn: some pixels are the stamp's blue.
        assert!(s.pixels().any(|p| p[2] > 150 && p[0] < 80 && p[3] > 200));
        assert_eq!(label("om:1F525"), "Fire");
    }
}
