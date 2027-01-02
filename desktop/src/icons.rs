//! Icons for the wheel: Phosphor Icons, duotone weight (MIT licence, see
//! `assets/icons/LICENSE-phosphor.txt`). Each icon is an SVG drawn at the
//! exact pixel size it is shown at, so it stays sharp on any screen, in
//! its own colour (the light second tone is the same colour, faint).

use crate::wheel::{Button, Tool};
use eframe::egui::{self, Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, Vec2};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

macro_rules! icon {
    ($f:literal) => {
        include_str!(concat!("../assets/icons/", $f, "-duotone.svg"))
    };
}

macro_rules! bold {
    ($f:literal) => {
        include_str!(concat!("../assets/icons/", $f, "-bold.svg"))
    };
}

/// The bar on top of the side panel.
pub const CONTENTS: &str = icon!("list-bullets");
pub const BOOKMARKS: &str = bold!("books");
pub const NOTE: &str = icon!("note");
pub const SEARCH: &str = icon!("magnifying-glass");
/// A note's links.
pub const LINKS: &str = icon!("paperclip");
pub const PLUS: &str = bold!("plus");
pub const MINUS: &str = bold!("minus");
pub const CLOSE: &str = bold!("x");
pub const UP: &str = bold!("caret-up");
pub const DOWN: &str = bold!("caret-down");
pub const EDIT: &str = bold!("pencil-simple-line");
pub const RENAME: &str = icon!("pencil-simple");
pub const SUN: &str = icon!("sun");
pub const MOON: &str = icon!("moon");
pub const SPEAKER: &str = icon!("speaker-high");
pub const COLUMNS: &str = icon!("columns");
pub const CLOUD: &str = icon!("cloud");
pub const CARDS: &str = icon!("cards");
pub const PLAY: &str = icon!("play");
pub const PAUSE: &str = icon!("pause");
pub const PREVIOUS: &str = icon!("skip-back");
pub const NEXT: &str = icon!("skip-forward");
pub const BACK: &str = icon!("arrow-u-up-left");
pub const ARRANGE: &str = icon!("squares-four");
pub const TURN: &str = icon!("arrow-clockwise");
pub const LEFT: &str = icon!("arrow-left");
pub const RIGHT: &str = icon!("arrow-right");
pub const SPLIT: &str = icon!("scissors");
/// Bookmark ribbons, MarkitPDF's own drawings: plain, your own (filled),
/// with bookmarks under it (closed, open), open or close all, and add.
pub const MARK: &str = include_str!("../assets/icons/mark.svg");
pub const MARK_OWN: &str = include_str!("../assets/icons/mark-own.svg");
pub const MARK_CLOSED: &str = include_str!("../assets/icons/mark-closed.svg");
pub const MARK_OPEN: &str = include_str!("../assets/icons/mark-open.svg");
pub const MARK_ALL: &str = include_str!("../assets/icons/mark-all.svg");
pub const MARK_ADD: &str = include_str!("../assets/icons/mark-add.svg");

/// The folded wheel: an original reactor-style disc (MarkitPDF's own
/// drawing); `currentColor` is the colour in use.
pub const REACTOR: &str = include_str!("../assets/icons/reactor.svg");
/// The open wheel's middle: the reactor's glowing triangle.
pub const REACTOR_CORE: &str = include_str!("../assets/icons/reactor-core.svg");

/// The note card's "add a screenshot" button.
pub const CAMERA: &str = icon!("camera");
/// The note card's "draw a diagram" button.
pub const DIAGRAM: &str = icon!("tree-structure");
/// The sticker tray and rings.
/// Delete (a bin).
pub const TRASH: &str = icon!("trash");
pub const STICKER: &str = icon!("smiley-sticker");
/// The start screen.
pub const BOOK_OPEN: &str = icon!("book-open");
pub const FILE_PLUS: &str = icon!("file-plus");
pub const FILE_PDF: &str = icon!("file-pdf");
pub const RECENT: &str = icon!("clock-counter-clockwise");
pub const NOTES: &str = icon!("note-pencil");
pub const DROP: &str = icon!("tray-arrow-down");
/// The Claude button: a small pixel bot, MarkitPDF's own drawing.
pub const CLAUDE_BOT: &str = include_str!("../assets/icons/claude-bot.svg");

pub fn tool_svg(tool: Tool) -> &'static str {
    match tool {
        Tool::Cursor => icon!("cursor"),
        Tool::Highlight => icon!("highlighter"),
        Tool::Underline => icon!("text-underline"),
        Tool::Wavy => icon!("wave-sine"),
        Tool::Pen => icon!("pen-nib"),
        Tool::TextBox => icon!("text-t"),
        Tool::Sticky => icon!("note"),
        Tool::Eraser => icon!("eraser"),
    }
}

pub fn button_svg(b: Button) -> &'static str {
    match b {
        Button::Undo => icon!("arrow-counter-clockwise"),
        Button::Redo => icon!("arrow-clockwise"),
        Button::Copy => icon!("copy"),
        Button::Paste => icon!("clipboard-text"),
        Button::Screenshot => icon!("selection-plus"),
        Button::Merge => icon!("git-merge"),
        Button::Stickers => icon!("smiley-sticker"),
        Button::Menu => icon!("list"),
        Button::Google => icon!("google-logo"),
        Button::Claude => CLAUDE_BOT,
    }
}

/// The icon colours: rose, blue and amber in turn round the wheel, a
/// little lighter on dark glass.
pub fn colour(n: usize, dark: bool) -> Color32 {
    let light = [
        Color32::from_rgb(0xe0, 0x24, 0x5e),
        Color32::from_rgb(0x1d, 0x6f, 0xf2),
        Color32::from_rgb(0xd9, 0x96, 0x00),
    ];
    let dark_set = [
        Color32::from_rgb(0xff, 0x5c, 0x8a),
        Color32::from_rgb(0x5a, 0x9b, 0xff),
        Color32::from_rgb(0xff, 0xc2, 0x33),
    ];
    let set = if dark { dark_set } else { light };
    set[n % 3]
}

pub fn tool_colour(tool: Tool, dark: bool) -> Color32 {
    let n = Tool::ALL.iter().position(|t| *t == tool).unwrap_or(0);
    colour(n, dark)
}

pub fn button_colour(b: Button, dark: bool) -> Color32 {
    // Google's blue and Claude's clay, so the two are easy to tell apart.
    match (b, dark) {
        (Button::Google, false) => return Color32::from_rgb(0x1a, 0x73, 0xe8),
        (Button::Google, true) => return Color32::from_rgb(0x8a, 0xb4, 0xf8),
        (Button::Claude, false) => return Color32::from_rgb(0xc9, 0x64, 0x42),
        (Button::Claude, true) => return Color32::from_rgb(0xe8, 0x8f, 0x6c),
        _ => {}
    }
    let n = Button::ALL.iter().position(|x| *x == b).unwrap_or(0);
    colour(n + 1, dark)
}

/// Draws an SVG as `colour` into an RGBA image `px` pixels square.
pub fn rasterize(svg: &str, colour: Color32, px: u32) -> Option<ColorImage> {
    let hex = format!("#{:02x}{:02x}{:02x}", colour.r(), colour.g(), colour.b());
    let svg = svg.replace("currentColor", &hex);
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let size = tree.size();
    let k = px as f32 / size.width().max(size.height());
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    // tiny-skia gives premultiplied RGBA, as egui wants.
    let pixels = pixmap
        .pixels()
        .iter()
        .map(|p| Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha()))
        .collect();
    Some(ColorImage::new([px as usize, px as usize], pixels))
}

type Key = (usize, [u8; 4], u32);

fn cache() -> &'static Mutex<HashMap<Key, Option<TextureHandle>>> {
    static C: OnceLock<Mutex<HashMap<Key, Option<TextureHandle>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// Paints the icon `svg` centred at `c`, `s` points across. Returns false
/// if it couldn't be drawn (the caller then draws its own).
pub fn paint(p: &Painter, svg: &'static str, c: Pos2, s: f32, colour: Color32) -> bool {
    paint_turned(p, svg, c, s, colour, 0.0)
}

/// Like [`paint`], turned by `angle` (radians, clockwise) about its middle.
pub fn paint_turned(
    p: &Painter,
    svg: &'static str,
    c: Pos2,
    s: f32,
    colour: Color32,
    angle: f32,
) -> bool {
    let ppp = p.ctx().pixels_per_point();
    // Sizes are rounded up to steps of 8 pixels, so an icon that grows in
    // an animation reuses a few pictures (scaled a little) rather than
    // drawing a new one every frame.
    let px = (((s * ppp) / 8.0).ceil() * 8.0).clamp(8.0, 512.0) as u32;
    let key = (svg.as_ptr() as usize, colour.to_array(), px);
    let tex = {
        let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(key)
            .or_insert_with(|| {
                rasterize(svg, colour, px).map(|img| {
                    p.ctx()
                        .load_texture("wheel-icon", img, egui::TextureOptions::LINEAR)
                })
            })
            .clone()
    };
    let Some(tex) = tex else {
        return false;
    };
    let pose = pose_for(p.ctx(), svg, c, s);
    let mv = move_for(svg);
    if let Some(t) = pose.t {
        extras_behind(p, t, c, s, colour);
    }
    let mut mesh = posed_mesh(tex.id(), c, s, &pose, mv.origin, Color32::WHITE);
    if angle != 0.0 {
        mesh.rotate(egui::emath::Rot2::from_angle(angle), c);
    }
    if let (Some(t), Fx::Ghost) = (pose.t, mv.fx) {
        let u = (std::f32::consts::PI * t).sin();
        let mut ghost = posed_mesh(
            tex.id(),
            c,
            s,
            &Pose::REST,
            mv.origin,
            Color32::from_white_alpha((110.0 * u) as u8),
        );
        ghost.translate(Vec2::splat(0.1 * s * u));
        p.add(egui::Shape::mesh(ghost));
    }
    p.add(egui::Shape::mesh(mesh));
    if let Some(t) = pose.t {
        extras(p, mv.fx, t, c, s, colour);
    }
    true
}

// ----- Icon moves ---------------------------------------------------------
//
// Every icon plays one short move when the pointer reaches it: the
// highlighter swipes, the eraser rubs, undo turns back… Each theme plays
// it its own way (Glass glides, Classic is small and quick, Shōnen Burst
// punches with speed lines). Moves never loop.

/// One keyframe: when (0–1), offset (in icon sizes), turn (degrees),
/// scale, extra vertical scale and how much of the icon shows from the left.
#[derive(Clone, Copy)]
struct K {
    t: f32,
    x: f32,
    y: f32,
    r: f32,
    s: f32,
    sy: f32,
    clip: f32,
}

const K0: K = K {
    t: 0.0,
    x: 0.0,
    y: 0.0,
    r: 0.0,
    s: 1.0,
    sy: 1.0,
    clip: 1.0,
};
const K1: K = K { t: 1.0, ..K0 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fx {
    None,
    Ripple,
    Swipe,
    Scribble,
    Caret,
    Crumbs,
    Ghost,
    Flash,
}

pub struct Move {
    secs: f32,
    keys: &'static [K],
    /// The point it turns about, in the icon's box (0–1).
    pub origin: (f32, f32),
    pub fx: Fx,
}

macro_rules! mv {
    ($secs:expr, [$($k:expr),* $(,)?]) => { mv!($secs, [$($k),*], (0.5, 0.5), Fx::None) };
    ($secs:expr, [$($k:expr),* $(,)?], $fx:expr) => { mv!($secs, [$($k),*], (0.5, 0.5), $fx) };
    ($secs:expr, [$($k:expr),* $(,)?], $o:expr, $fx:expr) => {
        Move { secs: $secs, keys: &[$($k),*], origin: $o, fx: $fx }
    };
}

/// The move for each icon, by its file name.
fn move_named(name: &str) -> Move {
    match name {
        "cursor" => mv!(
            0.65,
            [
                K0,
                K {
                    t: 0.3,
                    x: 0.05,
                    y: 0.06,
                    s: 0.84,
                    ..K0
                },
                K {
                    t: 0.55,
                    s: 1.05,
                    ..K0
                },
                K1
            ],
            Fx::Ripple
        ),
        "highlighter" => mv!(
            0.95,
            [
                K0,
                K {
                    t: 0.22,
                    r: -16.0,
                    x: -0.05,
                    ..K0
                },
                K {
                    t: 0.7,
                    r: -16.0,
                    x: 0.07,
                    ..K0
                },
                K1
            ],
            Fx::Swipe
        ),
        "text-underline" => mv!(
            0.85,
            [
                K { clip: 0.0, ..K0 },
                K {
                    t: 0.55,
                    y: -0.03,
                    ..K0
                },
                K {
                    t: 0.75,
                    y: 0.02,
                    ..K0
                },
                K1
            ]
        ),
        "wave-sine" => mv!(
            0.95,
            [
                K0,
                K {
                    t: 0.25,
                    sy: 0.45,
                    x: -0.05,
                    s: 1.08,
                    ..K0
                },
                K {
                    t: 0.5,
                    sy: 1.15,
                    ..K0
                },
                K {
                    t: 0.75,
                    sy: 0.45,
                    x: 0.05,
                    s: 1.08,
                    ..K0
                },
                K1
            ]
        ),
        "pen-nib" | "note-pencil" => mv!(
            0.95,
            [
                K0,
                K {
                    t: 0.15,
                    r: -10.0,
                    ..K0
                },
                K {
                    t: 0.35,
                    r: 6.0,
                    x: 0.03,
                    ..K0
                },
                K {
                    t: 0.55,
                    r: -6.0,
                    x: 0.06,
                    ..K0
                },
                K {
                    t: 0.75,
                    r: 4.0,
                    x: 0.08,
                    ..K0
                },
                K1
            ],
            Fx::Scribble
        ),
        "text-t" => mv!(
            0.95,
            [
                K0,
                K {
                    t: 0.18,
                    s: 1.16,
                    ..K0
                },
                K { t: 0.36, ..K0 },
                K1
            ],
            Fx::Caret
        ),
        "note" => mv!(
            0.9,
            [
                K0,
                K {
                    t: 0.3,
                    r: -11.0,
                    y: -0.04,
                    ..K0
                },
                K {
                    t: 0.6,
                    r: 4.0,
                    ..K0
                },
                K {
                    t: 0.8,
                    r: -1.0,
                    ..K0
                },
                K1
            ],
            (0.15, 0.85),
            Fx::None
        ),
        "eraser" => mv!(
            0.95,
            [
                K0,
                K {
                    t: 0.15,
                    x: -0.07,
                    ..K0
                },
                K {
                    t: 0.3,
                    x: 0.07,
                    ..K0
                },
                K {
                    t: 0.45,
                    x: -0.07,
                    ..K0
                },
                K {
                    t: 0.6,
                    x: 0.07,
                    ..K0
                },
                K { t: 0.8, ..K0 },
                K1
            ],
            Fx::Crumbs
        ),
        "arrow-counter-clockwise" => mv!(
            0.8,
            [
                K0,
                K {
                    t: 0.35,
                    r: -70.0,
                    ..K0
                },
                K {
                    t: 0.7,
                    r: 8.0,
                    ..K0
                },
                K1
            ]
        ),
        "arrow-clockwise" => mv!(
            0.8,
            [
                K0,
                K {
                    t: 0.35,
                    r: 70.0,
                    ..K0
                },
                K {
                    t: 0.7,
                    r: -8.0,
                    ..K0
                },
                K1
            ]
        ),
        "copy" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.3,
                    s: 0.92,
                    ..K0
                },
                K1
            ],
            Fx::Ghost
        ),
        "clipboard-text" => mv!(
            0.8,
            [
                K0,
                K {
                    t: 0.2,
                    y: -0.12,
                    ..K0
                },
                K {
                    t: 0.5,
                    y: 0.03,
                    sy: 0.9,
                    ..K0
                },
                K {
                    t: 0.7,
                    sy: 1.03,
                    ..K0
                },
                K1
            ]
        ),
        "selection-plus" | "camera" => mv!(
            0.8,
            [
                K0,
                K {
                    t: 0.3,
                    s: 0.86,
                    ..K0
                },
                K {
                    t: 0.55,
                    s: 1.07,
                    ..K0
                },
                K1
            ],
            Fx::Flash
        ),
        "git-merge" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.3,
                    sy: 0.8,
                    s: 1.06,
                    ..K0
                },
                K {
                    t: 0.6,
                    sy: 1.08,
                    ..K0
                },
                K1
            ]
        ),
        "export" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.3,
                    y: -0.1,
                    s: 1.05,
                    ..K0
                },
                K {
                    t: 0.55,
                    y: 0.02,
                    ..K0
                },
                K1
            ]
        ),
        "smiley-sticker" => mv!(
            0.9,
            [
                K0,
                K {
                    t: 0.2,
                    r: -14.0,
                    s: 1.1,
                    ..K0
                },
                K {
                    t: 0.45,
                    r: 12.0,
                    ..K0
                },
                K {
                    t: 0.7,
                    r: -5.0,
                    ..K0
                },
                K1
            ]
        ),
        "list" => mv!(
            0.75,
            [
                K0,
                K {
                    t: 0.3,
                    sy: 0.7,
                    ..K0
                },
                K {
                    t: 0.6,
                    sy: 1.1,
                    ..K0
                },
                K1
            ]
        ),
        "tree-structure" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.25,
                    x: -0.04,
                    s: 1.05,
                    ..K0
                },
                K {
                    t: 0.5,
                    x: 0.04,
                    ..K0
                },
                K { t: 0.75, ..K0 },
                K1
            ]
        ),
        "trash" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.2,
                    r: 10.0,
                    ..K0
                },
                K {
                    t: 0.4,
                    r: -8.0,
                    ..K0
                },
                K {
                    t: 0.6,
                    r: 6.0,
                    ..K0
                },
                K {
                    t: 0.8,
                    r: -2.0,
                    ..K0
                },
                K1
            ],
            (0.5, 0.9),
            Fx::None
        ),
        "book-open" => mv!(
            0.9,
            [
                K0,
                K {
                    t: 0.3,
                    sy: 1.12,
                    y: -0.05,
                    ..K0
                },
                K {
                    t: 0.6,
                    sy: 0.95,
                    ..K0
                },
                K1
            ]
        ),
        "file-plus" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.3,
                    y: -0.08,
                    s: 1.06,
                    ..K0
                },
                K {
                    t: 0.55,
                    y: 0.02,
                    ..K0
                },
                K1
            ],
            Fx::Flash
        ),
        "file-pdf" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.3,
                    r: -10.0,
                    y: -0.04,
                    ..K0
                },
                K {
                    t: 0.65,
                    r: 3.0,
                    ..K0
                },
                K1
            ],
            (0.3, 0.9),
            Fx::None
        ),
        "clock-counter-clockwise" => mv!(
            1.0,
            [
                K0,
                K {
                    t: 0.75,
                    r: -360.0,
                    ..K0
                },
                K {
                    t: 1.0,
                    r: -360.0,
                    ..K0
                }
            ]
        ),
        "tray-arrow-down" => mv!(
            0.85,
            [
                K0,
                K {
                    t: 0.3,
                    y: 0.07,
                    sy: 0.9,
                    ..K0
                },
                K {
                    t: 0.55,
                    y: -0.02,
                    sy: 1.04,
                    ..K0
                },
                K1
            ]
        ),
        // Google: the G turns once round, like a search going out.
        "google-logo" => mv!(
            0.9,
            [
                K0,
                K {
                    t: 0.7,
                    r: 360.0,
                    s: 1.08,
                    ..K0
                },
                K {
                    t: 1.0,
                    r: 360.0,
                    ..K0
                }
            ]
        ),
        // Claude: the little bot hops and settles, as if about to answer.
        "claude-bot" => mv!(
            0.9,
            [
                K0,
                K {
                    t: 0.2,
                    y: -0.1,
                    sy: 1.08,
                    ..K0
                },
                K {
                    t: 0.42,
                    y: 0.02,
                    sy: 0.9,
                    ..K0
                },
                K {
                    t: 0.6,
                    y: -0.04,
                    ..K0
                },
                K { t: 0.8, ..K0 },
                K1
            ],
            (0.5, 0.9),
            Fx::None
        ),
        _ => mv!(
            0.6,
            [
                K0,
                K {
                    t: 0.35,
                    s: 1.1,
                    ..K0
                },
                K1
            ]
        ),
    }
}

/// Every icon this app draws, by file name.
const NAMED: &[(&str, &str)] = &[
    ("cursor", icon!("cursor")),
    ("highlighter", icon!("highlighter")),
    ("text-underline", icon!("text-underline")),
    ("wave-sine", icon!("wave-sine")),
    ("pen-nib", icon!("pen-nib")),
    ("text-t", icon!("text-t")),
    ("note", icon!("note")),
    ("eraser", icon!("eraser")),
    ("arrow-counter-clockwise", icon!("arrow-counter-clockwise")),
    ("arrow-clockwise", icon!("arrow-clockwise")),
    ("copy", icon!("copy")),
    ("clipboard-text", icon!("clipboard-text")),
    ("selection-plus", icon!("selection-plus")),
    ("git-merge", icon!("git-merge")),
    ("export", icon!("export")),
    ("smiley-sticker", icon!("smiley-sticker")),
    ("list", icon!("list")),
    ("google-logo", icon!("google-logo")),
    ("claude-bot", CLAUDE_BOT),
    ("camera", icon!("camera")),
    ("tree-structure", icon!("tree-structure")),
    ("trash", icon!("trash")),
    ("book-open", icon!("book-open")),
    ("file-plus", icon!("file-plus")),
    ("file-pdf", icon!("file-pdf")),
    ("clock-counter-clockwise", icon!("clock-counter-clockwise")),
    ("note-pencil", icon!("note-pencil")),
    ("tray-arrow-down", icon!("tray-arrow-down")),
    ("list-bullets", CONTENTS),
    ("books", BOOKMARKS),
    ("magnifying-glass", SEARCH),
    ("paperclip", LINKS),
    ("pencil-simple", RENAME),
    ("pencil-simple-line", EDIT),
    ("plus", PLUS),
    ("minus", MINUS),
    ("x", CLOSE),
    ("caret-up", UP),
    ("caret-down", DOWN),
    ("mark", MARK),
    ("mark-own", MARK_OWN),
    ("mark-closed", MARK_CLOSED),
    ("mark-open", MARK_OPEN),
    ("mark-all", MARK_ALL),
    ("mark-add", MARK_ADD),
];

/// The move for an icon's SVG (a small pulse for ones without their own).
pub fn move_for(svg: &str) -> &'static Move {
    static M: OnceLock<Mutex<HashMap<usize, &'static Move>>> = OnceLock::new();
    let mut map = M
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.entry(svg.as_ptr() as usize).or_insert_with(|| {
        let name = NAMED
            .iter()
            .find(|(_, s)| *s == svg)
            .map_or("", |(n, _)| *n);
        Box::leak(Box::new(move_named(name)))
    })
}

/// Where an icon is in its move: `t` is how far through (None at rest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub t: Option<f32>,
    pub x: f32,
    pub y: f32,
    /// Turn, radians.
    pub r: f32,
    pub s: f32,
    pub sy: f32,
    pub clip: f32,
}

impl Pose {
    pub const REST: Pose = Pose {
        t: None,
        x: 0.0,
        y: 0.0,
        r: 0.0,
        s: 1.0,
        sy: 1.0,
        clip: 1.0,
    };

    /// Where a point of the icon's box (0–1) goes, as an offset from the
    /// icon's middle in icon sizes.
    pub fn apply(&self, (u, v): (f32, f32), origin: (f32, f32)) -> Vec2 {
        let qx = (u - origin.0) * self.s;
        let qy = (v - origin.1) * self.s * self.sy;
        let (sn, cs) = self.r.sin_cos();
        Vec2::new(
            qx * cs - qy * sn + origin.0 - 0.5 + self.x,
            qx * sn + qy * cs + origin.1 - 0.5 + self.y,
        )
    }
}

/// How each theme plays the moves: size, speed, and a springy overshoot.
fn flavour() -> (f32, f32, bool) {
    use crate::glass::ThemeName;
    match crate::glass::current().0 {
        ThemeName::Glass => (1.0, 1.0, false),
        ThemeName::Frosted => (0.85, 0.8, false),
        ThemeName::Classic => (0.6, 1.35, false),
        ThemeName::Shonen => (1.35, 1.1, true),
        ThemeName::Ink | ThemeName::Matte => (1.0, 1.0, false),
    }
}

/// The pose of `mv` at `t` (0–1).
pub fn pose_at(mv: &Move, t: f32) -> Pose {
    let (amp, _, punch) = flavour();
    pose_at_with(mv, t, amp, punch)
}

fn pose_at_with(mv: &Move, t: f32, amp: f32, punch: bool) -> Pose {
    let keys = mv.keys;
    let (mut a, mut b) = (keys[0], keys[keys.len() - 1]);
    for w in keys.windows(2) {
        if t >= w[0].t && t <= w[1].t {
            (a, b) = (w[0], w[1]);
            break;
        }
    }
    let u0 = if b.t > a.t {
        ((t - a.t) / (b.t - a.t)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let u = if punch {
        1.0 + 2.4 * (u0 - 1.0).powi(3) + 1.4 * (u0 - 1.0).powi(2)
    } else {
        u0 * u0 * (3.0 - 2.0 * u0)
    };
    let lerp = |x: f32, y: f32, rest: f32| rest + ((x + (y - x) * u) - rest) * amp;
    Pose {
        t: Some(t),
        x: lerp(a.x, b.x, 0.0),
        y: lerp(a.y, b.y, 0.0),
        r: lerp(a.r, b.r, 0.0).to_radians(),
        s: lerp(a.s, b.s, 1.0),
        sy: lerp(a.sy, b.sy, 1.0),
        clip: a.clip + (b.clip - a.clip) * u0,
    }
}

type PlayKey = (usize, i32, i32);
/// (started, pointer inside, last drawn), per icon and place.
type PlayState = (f64, bool, f64);

fn plays() -> &'static Mutex<HashMap<PlayKey, PlayState>> {
    static P: OnceLock<Mutex<HashMap<PlayKey, PlayState>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// Starts an icon's move now, as if the pointer had just reached it.
pub fn play(ctx: &egui::Context, svg: &str, c: Pos2) {
    let now = ctx.input(|i| i.time);
    let key = (
        svg.as_ptr() as usize,
        (c.x / 32.0).floor() as i32,
        (c.y / 32.0).floor() as i32,
    );
    let mut map = plays().lock().unwrap_or_else(|e| e.into_inner());
    let e = map.entry(key).or_insert((f64::NEG_INFINITY, true, now));
    e.0 = now;
    ctx.request_repaint();
}

/// The pose of the icon `svg` drawn at `c`, `s` across: it starts its move
/// when the pointer comes onto it.
pub fn pose_for(ctx: &egui::Context, svg: &str, c: Pos2, s: f32) -> Pose {
    let now = ctx.input(|i| i.time);
    let inside = ctx
        .pointer_hover_pos()
        .is_some_and(|p| (p - c).length() <= s * 0.85);
    let key = (
        svg.as_ptr() as usize,
        (c.x / 32.0).floor() as i32,
        (c.y / 32.0).floor() as i32,
    );
    let mv = move_for(svg);
    let (_, speed, _) = flavour();
    let start = {
        let mut map = plays().lock().unwrap_or_else(|e| e.into_inner());
        // Forget icons not drawn for a while.
        if map.len() > 400 {
            map.retain(|_, v| now - v.2 < 5.0);
        }
        // An icon seen for the first time with the pointer already on it
        // (it just moved under the pointer) doesn't play.
        let e = map.entry(key).or_insert((f64::NEG_INFINITY, inside, now));
        if inside && !e.1 {
            e.0 = now;
        }
        e.1 = inside;
        e.2 = now;
        e.0
    };
    let t = ((now - start) as f32) * speed / mv.secs;
    if !(0.0..1.0).contains(&t) {
        return Pose::REST;
    }
    ctx.request_repaint();
    pose_at(mv, t)
}

/// The icon's picture as a mesh, moved by `pose`.
fn posed_mesh(
    tex: egui::TextureId,
    c: Pos2,
    s: f32,
    pose: &Pose,
    origin: (f32, f32),
    tint: Color32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::with_texture(tex);
    let w = pose.clip.clamp(0.0, 1.0);
    for (u, v) in [(0.0, 0.0), (w, 0.0), (w, 1.0), (0.0, 1.0)] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: c + pose.apply((u, v), origin) * s,
            uv: Pos2::new(u, v),
            color: tint,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

/// Shōnen Burst: speed lines burst out behind the icon.
fn extras_behind(p: &Painter, t: f32, c: Pos2, s: f32, colour: Color32) {
    if !flavour().2 {
        return;
    }
    let u = (std::f32::consts::PI * (t * 1.6).min(1.0)).sin().max(0.0);
    let ink = Color32::from_rgb(0x11, 0x11, 0x11).gamma_multiply(u);
    let _ = colour;
    for j in 0..14 {
        let a = j as f32 / 14.0 * std::f32::consts::TAU + 0.2;
        let d = Vec2::angled(a);
        p.line_segment(
            [c + d * s * 0.62, c + d * s * (0.62 + 0.18 * u)],
            egui::Stroke::new(1.5, ink),
        );
    }
}

/// The little extras round an icon while it moves.
fn extras(p: &Painter, fx: Fx, t: f32, c: Pos2, s: f32, colour: Color32) {
    use std::f32::consts::{PI, TAU};
    let at = |u: f32, v: f32| c + Vec2::new(u - 0.5, v - 0.5) * s;
    let fade = |from: f32| {
        if t > from {
            (1.0 - t) / (1.0 - from)
        } else {
            1.0
        }
    };
    let stroke = |w: f32, a: f32| egui::Stroke::new(w, colour.gamma_multiply(a.clamp(0.0, 1.0)));
    match fx {
        Fx::None | Fx::Ghost => {}
        Fx::Ripple if t > 0.28 => {
            let u = (t - 0.28) / 0.72;
            p.circle_stroke(at(0.2, 0.18), s * (0.04 + u * 0.22), stroke(1.5, 1.0 - u));
        }
        Fx::Swipe if t > 0.2 => {
            let u = ((t - 0.2) / 0.5).min(1.0);
            p.rect_filled(
                Rect::from_min_size(at(0.06, 0.92), Vec2::new(0.8 * u * s, 0.07 * s)),
                1.0,
                colour.gamma_multiply(0.5 * fade(0.85)),
            );
        }
        Fx::Scribble if t > 0.12 => {
            let u = ((t - 0.12) / 0.65).min(1.0);
            let n = (40.0 * u) as usize;
            let pts: Vec<Pos2> = (0..=n)
                .map(|i| {
                    at(
                        0.08 + i as f32 / 40.0 * 0.5,
                        0.98 + (i as f32 * 0.9).sin() * 0.025,
                    )
                })
                .collect();
            if pts.len() > 1 {
                p.add(egui::Shape::line(pts, stroke(1.2, fade(0.85))));
            }
        }
        Fx::Caret if t > 0.2 && (t * 9.0) as i32 % 2 == 0 => {
            p.rect_filled(
                Rect::from_min_size(at(0.88, 0.2), Vec2::new((0.035 * s).max(1.5), 0.62 * s)),
                0.0,
                colour,
            );
        }
        Fx::Crumbs if t > 0.1 => {
            for i in 0..6 {
                let u = t - 0.1 - i as f32 * 0.07;
                if u > 0.0 {
                    p.circle_filled(
                        at(0.3 + i as f32 * 0.08, 0.92 + u * 0.25),
                        (0.025 * s).max(1.0),
                        colour.gamma_multiply((1.0 - u * 1.6).max(0.0)),
                    );
                }
            }
        }
        Fx::Flash if t > 0.25 => {
            let u = (t - 0.25) / 0.75;
            for j in 0..8 {
                let d = Vec2::angled(j as f32 / 8.0 * TAU + PI / 8.0);
                p.line_segment(
                    [c + d * s * (0.55 + u * 0.1), c + d * s * (0.64 + u * 0.14)],
                    stroke(1.5, 1.0 - u),
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_its_own_move() {
        for (name, _) in NAMED {
            let mv = move_named(name);
            assert!(mv.keys.len() >= 2, "{name}");
            // Ends where it started, apart from whole turns.
            let end = pose_at_with(&mv, 1.0, 1.0, false);
            assert!((end.x.abs() + end.y.abs()) < 1e-4, "{name}");
            assert!(
                (end.s - 1.0).abs() < 1e-4 && (end.sy - 1.0).abs() < 1e-4,
                "{name}"
            );
            assert!((end.r.to_degrees() / 360.0).fract().abs() < 1e-3, "{name}");
            assert!((end.clip - 1.0).abs() < 1e-4, "{name}");
        }
        // The named moves are found from the SVG itself.
        assert_eq!(move_for(tool_svg(Tool::Eraser)).fx, Fx::Crumbs);
        assert_eq!(move_for(button_svg(Button::Copy)).fx, Fx::Ghost);
    }

    #[test]
    fn a_pose_at_rest_leaves_the_icon_alone() {
        let o = Pose::REST.apply((0.25, 0.75), (0.5, 0.5));
        assert!((o - Vec2::new(-0.25, 0.25)).length() < 1e-6);
    }

    #[test]
    fn every_icon_draws() {
        let svgs = Tool::ALL
            .iter()
            .map(|t| tool_svg(*t))
            .chain(Button::ALL.iter().map(|b| button_svg(*b)));
        let home = [
            BOOK_OPEN,
            FILE_PLUS,
            FILE_PDF,
            RECENT,
            NOTES,
            DROP,
            CAMERA,
            DIAGRAM,
            TRASH,
            CONTENTS,
            BOOKMARKS,
            NOTE,
            SEARCH,
            LINKS,
            PLUS,
            MINUS,
            CLOSE,
            UP,
            DOWN,
            EDIT,
            RENAME,
            MARK,
            MARK_OWN,
            MARK_CLOSED,
            MARK_OPEN,
            MARK_ALL,
            MARK_ADD,
        ];
        for svg in svgs.chain([REACTOR, REACTOR_CORE]).chain(home) {
            let img = rasterize(svg, Color32::RED, 48).expect("icon draws");
            assert_eq!(img.resolution(), [48, 48]);
            // Something was drawn, in red.
            assert!(img.pixels().iter().any(|p| p.a() > 200 && p.r() > 200));
        }
    }
}
