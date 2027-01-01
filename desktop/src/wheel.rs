//! The round tool wheel that floats over the pages, in the style of a
//! drawing app's brush wheel. It has two layers:
//!
//! - **Inner layer** (the wheel itself): the zoom disc (− 100% +), a ring of
//!   marking tools (highlight, underline, wavy underline, pen, text box,
//!   sticky note, eraser) with the chosen one dark, small round buttons on
//!   the left (undo, redo, copy, paste, screenshot, menu) and a strip of
//!   quick colours below it (P1–P4 and the last palette colour).
//! - **Outer layer** (tap the rainbow chip): a large disc opens around
//!   the wheel with a band of priority colours and greys, and around it
//!   columns of colour tiles that fly out into place. Drag the tiles (or
//!   scroll) to turn the ring; tap one to choose it. It closes when you pick
//!   a colour or anything else on the wheel, tap away, or press Esc.
//!
//! Tap the middle to fold the wheel to a dot and open it again; drag it to
//! move it.
//! Geometry and hit testing are plain functions so they can be unit-tested
//! without a window.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, LayerId, Order, Painter, Pos2,
    Rect, Sense, Shape, Stroke, Vec2, epaint::Shadow,
};

use crate::model::{Ink, Priority};

// Radii, in points, of the open wheel.
/// The coloured middle (tap for the colour layer).
pub const HUB_R: f32 = 24.0;
/// The grey disc with zoom controls.
pub const INNER_R: f32 = 66.0;
/// The white ring of tools.
pub const RING_R: f32 = 114.0;
/// The small buttons sit on this circle.
pub const BUTTON_ORBIT: f32 = 186.0;
pub const BUTTON_R: f32 = 16.0;
/// Radius of the closed wheel (a dot).
pub const CLOSED_R: f32 = 34.0;

// The quick colour strip under the wheel.
const CHIPS: usize = 5;
const CHIP_W: f32 = 30.0;
const CHIP_H: f32 = 20.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_Y: f32 = RING_R + 26.0;

// The colour layer.
/// The light disc behind the wheel.
pub const DISC_R: f32 = 232.0;
/// The dark band of priority colours and greys.
pub const BAND_IN: f32 = 236.0;
pub const BAND_OUT: f32 = 268.0;
/// Colour tiles start here and stack outwards.
pub const TILE_IN: f32 = 273.0;
pub const TILE_H: f32 = 23.0;
const TILE_STEP: f32 = 25.0;
pub const MAX_TILES: usize = 8;
pub const LAYER_OUT: f32 = TILE_IN + TILE_STEP * MAX_TILES as f32;
/// Tile columns around the ring (one every 5°).
pub const COLUMNS: usize = 72;
/// Priority segments in the band, then this many greys.
const GREYS: usize = 24;

/// Keep this far from the window's edges.
const EDGE: f32 = 6.0;
/// How long the wheel takes to open or close.
const OPEN_SECS: f32 = 0.34;
/// Ink and paper: the dots take longer to spiral out of the drop.
const INK_OPEN_SECS: f32 = 0.95;
/// How long the colour layer takes to open or close.
const LAYER_SECS: f32 = 0.6;
const STICKER_SECS: f32 = 0.45;

// The two sticker rings, with clear space between them and the wheel.
pub const STAMP_IN: f32 = 162.0;
pub const STAMP_OUT: f32 = 208.0;
pub const STICK_IN: f32 = 216.0;
pub const STICK_OUT: f32 = 270.0;
/// Most favourites each ring shows.
pub const MAX_STAMPS: usize = 10;
pub const MAX_STICKERS: usize = 26;
/// Resting the pointer this long on a tool or colour picks it (a quick
/// sweep across the wheel picks nothing on the way).
const HOVER_PICK_SECS: f64 = 0.14;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
pub enum Tool {
    /// Select and copy text without marking it.
    Cursor,
    #[default]
    Highlight,
    Underline,
    Wavy,
    Pen,
    TextBox,
    Sticky,
    Eraser,
}

impl Tool {
    /// Clockwise from the top.
    pub const ALL: [Tool; 8] = [
        Tool::Cursor,
        Tool::Highlight,
        Tool::Underline,
        Tool::Wavy,
        Tool::Pen,
        Tool::TextBox,
        Tool::Sticky,
        Tool::Eraser,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Cursor => "Cursor",
            Tool::Highlight => "Highlight",
            Tool::Underline => "Underline",
            Tool::Wavy => "Wavy",
            Tool::Pen => "Pen",
            Tool::TextBox => "Text",
            Tool::Sticky => "Sticky",
            Tool::Eraser => "Eraser",
        }
    }

    /// Keyboard shortcut (no modifiers).
    pub fn key(self) -> egui::Key {
        match self {
            Tool::Cursor => egui::Key::V,
            Tool::Highlight => egui::Key::H,
            Tool::Underline => egui::Key::U,
            Tool::Wavy => egui::Key::W,
            Tool::Pen => egui::Key::P,
            Tool::TextBox => egui::Key::T,
            Tool::Sticky => egui::Key::N,
            Tool::Eraser => egui::Key::E,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tool::Cursor => {
                "Cursor: select text to copy it, without marking it (V). \
                 Pick a highlight tool after to mark what you selected."
            }
            Tool::Highlight => "Highlight: drag across text (H)",
            Tool::Underline => "Underline: drag across text (U)",
            Tool::Wavy => "Wavy underline: drag across text (W)",
            Tool::Pen => "Pen: draw freehand lines and curves (P)",
            Tool::TextBox => "Text box: click the page and type (T)",
            Tool::Sticky => "Sticky note: click the page to add one (N)",
            Tool::Eraser => "Eraser: click or drag over any mark to remove it (E)",
        }
    }
}

/// The small round buttons beside the wheel, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Undo,
    Redo,
    Copy,
    Paste,
    /// Look up the selected text on Google, in a panel beside the notes.
    Google,
    /// Ask Claude about the selected text (opens in the browser).
    Claude,
    Screenshot,
    /// Merge highlights on or off.
    Merge,
    /// Opens the two sticker rings (favourite stamps and stickers).
    Stickers,
    Menu,
}

impl Button {
    pub const ALL: [Button; 10] = [
        Button::Undo,
        Button::Redo,
        Button::Copy,
        Button::Paste,
        Button::Google,
        Button::Claude,
        Button::Screenshot,
        Button::Merge,
        Button::Stickers,
        Button::Menu,
    ];
}

/// A part of the wheel under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Hub,
    ZoomOut,
    ZoomIn,
    ZoomReset,
    Tool(Tool),
    /// A quick colour chip under the wheel.
    Colour(Priority),
    /// The last chip: opens the colour layer.
    More,
    /// A cell of the colour layer, as an index into [`cells`].
    Swatch(usize),
    Button(Button),
    /// On the wheel, but not on anything you can press (only drags it).
    Body,
    /// On the open colour layer between colours (drag to turn it).
    Layer,
    /// A favourite stamp on the inner sticker ring.
    Stamp(usize),
    /// A favourite sticker on the outer sticker ring.
    FavSticker(usize),
    /// The outer ring's first tile: opens the sticker tray.
    Library,
    /// On a sticker ring between tiles.
    StickerRing,
}

/// What the wheel asks the app to do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ZoomOut,
    ZoomIn,
    ZoomReset,
    Tool(Tool),
    Ink(Ink),
    Button(Button),
    /// A favourite was picked: place it on the page. `index` is into the
    /// view's favourite stamps (`stamp`) or stickers.
    Sticker {
        stamp: bool,
        index: usize,
    },
    /// Open or close the sticker tray.
    StickerLibrary,
}

/// Angle of `v` in radians, 0 pointing right, growing clockwise on screen
/// (egui's y axis points down), in `[0, TAU)`.
fn angle(v: Vec2) -> f32 {
    v.y.atan2(v.x).rem_euclid(TAU)
}

/// Difference of two angles, in `(-PI, PI]`.
fn angle_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

/// Middle angle of a tool's slice. Tool 0 is at the top.
pub fn tool_angle(i: usize) -> f32 {
    -PI / 2.0 + i as f32 * TAU / Tool::ALL.len() as f32
}

/// Centre of a small button, relative to the wheel's centre. They sit in an
/// arc on the right of the wheel, or on its left near the window's right
/// edge.
pub fn button_offset(i: usize) -> Vec2 {
    let step = 11.0_f32.to_radians();
    let a = ((Button::ALL.len() as f32 - 1.0) / 2.0 - i as f32) * step;
    let v = Vec2::angled(a) * BUTTON_ORBIT;
    if BUTTONS_LEFT.load(Ordering::Relaxed) {
        Vec2::new(-v.x, v.y)
    } else {
        v
    }
}

/// The side buttons are on the left this frame.
static BUTTONS_LEFT: AtomicBool = AtomicBool::new(false);

/// How far the open wheel reaches up and down, and to the side without the
/// buttons.
const TALL: f32 = 162.0;
const PLAIN_SIDE: f32 = RING_R + 4.0;

/// Where to put the wheel so that it opens about a centimetre from `at`,
/// below it and to the right. `page` is the space over the pages: near its
/// right edge the wheel slides left, still below the pointer, so that its
/// buttons stay on the right; near the bottom it goes above instead.
pub fn beside(at: Pos2, page: Rect, grid: bool) -> Pos2 {
    // (The grid has the zoom strip on top, so it goes a little lower.)
    let (dx, dy) = if grid { (115.0, 165.0) } else { (90.0, 142.0) };
    let wide = reach(true, false) + EDGE;
    let x = (at.x + dx)
        .min(page.right() - wide)
        .max(page.left() + PLAIN_SIDE);
    // (Slid left, the top button must not land on the pointer.)
    let dy = if x < at.x { 170.0 } else { dy };
    let y = if at.y + dy + TALL - 12.0 <= page.bottom() {
        at.y + dy
    } else {
        at.y - TALL - 6.0
    };
    Pos2::new(x, y)
}

/// Keeps the open wheel inside `bounds`. Returns its centre and whether its
/// buttons go on the left.
fn keep_open_in(c: Pos2, bounds: Rect) -> (Pos2, bool) {
    let wide = reach(true, false) + EDGE;
    let left = c.x + wide > bounds.right() && bounds.width() > wide + PLAIN_SIDE;
    let (l, r) = if left {
        (wide, PLAIN_SIDE)
    } else {
        (PLAIN_SIDE, wide)
    };
    let within = |v: f32, lo: f32, hi: f32| {
        if lo > hi {
            (lo + hi) / 2.0
        } else {
            v.clamp(lo, hi)
        }
    };
    let c = Pos2::new(
        within(c.x, bounds.left() + l, bounds.right() - r),
        within(c.y, bounds.top() + TALL, bounds.bottom() - TALL),
    );
    (c, left)
}

/// A quick colour chip, relative to the wheel's centre: P1–P4, then the
/// one that opens the colour layer.
pub fn chip_rect(i: usize) -> Rect {
    let x = (i as f32 - (CHIPS as f32 - 1.0) / 2.0) * (CHIP_W + CHIP_GAP);
    Rect::from_center_size(Pos2::new(x, CHIP_Y), Vec2::new(CHIP_W, CHIP_H))
}

/// HSL (degrees, 0–1, 0–1) to RGB.
pub fn hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// A small, steady pseudo-random number in `[0, 1)` for `n`, so the tiles
/// look hand-placed but are the same every run.
fn jitter(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x % 10_000) as f32 / 10_000.0
}

/// One colour on the colour layer: a slice of a ring at angle `a` (before
/// the layer is turned), between radii `r0` and `r1`.
#[derive(Clone, Debug)]
pub struct Cell {
    pub ink: Ink,
    pub label: String,
    pub a: f32,
    pub half: f32,
    pub r0: f32,
    pub r1: f32,
    /// When it starts flying in, as a fraction of the opening.
    pub delay: f32,
    /// Part of the dark band (rather than a tile).
    pub band: bool,
}

/// Families of tile columns, clockwise from the top: name, hue, and how
/// colourful the six columns of the family are.
const FAMILIES: [(&str, f32, [f32; 6]); 12] = [
    ("R", 356.0, [0.92, 0.82, 0.7, 0.55, 0.42, 0.3]),
    ("YR", 22.0, [0.95, 0.85, 0.72, 0.58, 0.45, 0.32]),
    ("Y", 48.0, [0.95, 0.88, 0.78, 0.62, 0.48, 0.34]),
    ("YG", 78.0, [0.75, 0.66, 0.56, 0.46, 0.36, 0.26]),
    ("G", 128.0, [0.7, 0.6, 0.5, 0.42, 0.34, 0.25]),
    ("BG", 172.0, [0.75, 0.65, 0.55, 0.45, 0.35, 0.25]),
    ("B", 202.0, [0.9, 0.8, 0.68, 0.55, 0.42, 0.3]),
    ("BV", 228.0, [0.75, 0.65, 0.55, 0.45, 0.35, 0.25]),
    ("V", 268.0, [0.7, 0.6, 0.5, 0.42, 0.34, 0.25]),
    ("RV", 312.0, [0.8, 0.7, 0.6, 0.5, 0.4, 0.3]),
    ("RP", 338.0, [0.85, 0.75, 0.62, 0.5, 0.4, 0.3]),
    ("E", 26.0, [0.5, 0.42, 0.36, 0.3, 0.24, 0.18]),
];

/// Every colour on the colour layer: first the band (P1–P4, then greys
/// from white to black), then the tiles, column by column.
pub fn cells() -> &'static [Cell] {
    static CELLS: OnceLock<Vec<Cell>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let mut out = Vec::new();
        // The band: four priority blocks of 30°, centred on the top, then
        // greys going clockwise round the rest.
        let p_w = 30.0_f32.to_radians();
        let start = -PI / 2.0 - 2.0 * p_w;
        for (i, p) in Priority::ALL.into_iter().enumerate() {
            out.push(Cell {
                ink: Ink::Priority(p),
                label: p.short().into(),
                a: start + (i as f32 + 0.5) * p_w,
                half: p_w / 2.0,
                r0: BAND_IN,
                r1: BAND_OUT,
                delay: 0.1 + 0.02 * i as f32,
                band: true,
            });
        }
        let g_w = (TAU - 4.0 * p_w) / GREYS as f32;
        for i in 0..GREYS {
            let v = (255.0 * (1.0 - i as f32 / (GREYS - 1) as f32)).round() as u8;
            let label = match i {
                0 => "White".to_string(),
                n if n == GREYS - 1 => "Black".to_string(),
                n => format!("N{n}"),
            };
            out.push(Cell {
                ink: Ink::Custom([v, v, v]),
                label,
                a: start + 4.0 * p_w + (i as f32 + 0.5) * g_w,
                half: g_w / 2.0,
                r0: BAND_IN,
                r1: BAND_OUT,
                delay: 0.18 + 0.12 * i as f32 / GREYS as f32,
                band: true,
            });
        }
        // The tiles: columns of one hue, strong next to the band and paler
        // further out, with ragged ends.
        let col_w = TAU / COLUMNS as f32;
        for col in 0..COLUMNS {
            let (name, hue, sats) = FAMILIES[col / 6];
            let k = col % 6;
            let n = 4 + (jitter(col as u32 * 7 + 3) * 5.0) as usize;
            let h = hue + k as f32 * 2.0;
            let earth = name == "E";
            for j in 0..n.min(MAX_TILES) {
                let f = j as f32 / (MAX_TILES - 1) as f32;
                let l = if earth {
                    0.3 + 0.55 * f
                } else {
                    0.42 + 0.48 * f
                };
                let r0 = TILE_IN + j as f32 * TILE_STEP;
                out.push(Cell {
                    ink: Ink::Custom(hsl(h, sats[k], l)),
                    label: format!("{name}{k}{j}"),
                    a: -PI / 2.0 + (col as f32 + 0.5) * col_w,
                    half: col_w / 2.0,
                    r0,
                    r1: r0 + TILE_H,
                    delay: 0.16 + 0.24 * jitter(col as u32 * 13 + 1) + 0.025 * j as f32,
                    band: false,
                });
            }
        }
        out
    })
}

/// How far out the tiles of the column at angle `a` (layer turned by
/// `turn`) reach.
fn column_out(a: f32, turn: f32) -> f32 {
    let col_w = TAU / COLUMNS as f32;
    let col = ((a - turn + PI / 2.0).rem_euclid(TAU) / col_w) as usize % COLUMNS;
    let n = 4 + (jitter(col as u32 * 7 + 3) * 5.0) as usize;
    TILE_IN + TILE_STEP * n.min(MAX_TILES) as f32
}

/// Which part of the wheel is at offset `v` from its centre. `layer` is
/// whether the colour layer is open, `turn` how far it is turned.
pub fn hit(v: Vec2, open: bool, layer: bool, turn: f32) -> Option<Part> {
    let r = v.length();
    if !open {
        return (r <= CLOSED_R).then_some(Part::Hub);
    }
    if r <= HUB_R {
        return Some(Part::Hub);
    }
    let a = angle(v);
    let deg = a.to_degrees();
    if r <= INNER_R {
        return Some(match deg {
            d if (225.0..315.0).contains(&d) => Part::ZoomReset,
            d if !(45.0..315.0).contains(&d) => Part::ZoomIn,
            d if (135.0..225.0).contains(&d) => Part::ZoomOut,
            _ => Part::Body,
        });
    }
    if r <= RING_R {
        let n = Tool::ALL.len() as f32;
        let i = ((a + PI / 2.0 + PI / n).rem_euclid(TAU) / (TAU / n)) as usize;
        return Some(Part::Tool(Tool::ALL[i.min(Tool::ALL.len() - 1)]));
    }
    if layer {
        if r >= BAND_IN
            && let Some(i) = cells().iter().position(|c| {
                (c.r0..=c.r1).contains(&r) && angle_diff(a, c.a + turn).abs() <= c.half
            })
        {
            return Some(Part::Swatch(i));
        }
        if r <= BAND_OUT || r <= column_out(a, turn) {
            return Some(Part::Layer);
        }
        return None;
    }
    if let Some((_, b)) = Button::ALL
        .iter()
        .enumerate()
        .find(|(i, _)| (v - button_offset(*i)).length() <= BUTTON_R + 1.0)
    {
        return Some(Part::Button(*b));
    }
    let p = Pos2::ZERO + v;
    (0..CHIPS)
        .find(|i| chip_rect(*i).expand(2.0).contains(p))
        .map(|i| match i {
            0..=3 => Part::Colour(Priority::ALL[i]),
            _ => Part::More,
        })
}

// ----- The cube's grid: tool tiles round the cube ---

/// Size of a tool tile, and the distance between tile centres.
pub const GRID_TILE: f32 = 58.0;
pub const GRID_STEP: f32 = 68.0;
/// Where each tool sits, clockwise from the top left; the cube is in the
/// middle.
const GRID_SPOTS: [(f32, f32); 8] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (1.0, 0.0),
    (1.0, 1.0),
    (0.0, 1.0),
    (-1.0, 1.0),
    (-1.0, 0.0),
];

/// Centre of tool `i`'s tile, relative to the wheel's centre.
pub fn grid_spot(i: usize) -> Vec2 {
    let (x, y) = GRID_SPOTS[i % GRID_SPOTS.len()];
    Vec2::new(x, y) * GRID_STEP
}

/// The zoom strip above the grid: zoom out, zoom level, zoom in.
pub fn zoom_rect(i: usize) -> Rect {
    let w = [30.0, 52.0, 30.0];
    let gap = CHIP_GAP;
    let total: f32 = w.iter().sum::<f32>() + gap * 2.0;
    let x0 = -total / 2.0 + w[..i].iter().sum::<f32>() + gap * i as f32;
    Rect::from_min_size(
        Pos2::new(x0, -CHIP_Y - CHIP_H / 2.0),
        Vec2::new(w[i], CHIP_H),
    )
}

const ZOOM_PARTS: [Part; 3] = [Part::ZoomOut, Part::ZoomReset, Part::ZoomIn];

/// Like [`hit`], with the grid of tiles in place of the round wheel when
/// `grid` is on.
pub fn hit_styled(v: Vec2, open: bool, layer: bool, turn: f32, grid: bool) -> Option<Part> {
    if !grid || !open {
        return hit(v, open, layer, turn);
    }
    let half = GRID_STEP + GRID_TILE / 2.0;
    if v.x.abs() <= half && v.y.abs() <= half {
        if v.x.abs() <= GRID_TILE / 2.0 && v.y.abs() <= GRID_TILE / 2.0 {
            return Some(Part::Hub);
        }
        let p = Pos2::ZERO + v;
        return Some(
            (0..Tool::ALL.len())
                .find(|i| {
                    Rect::from_center_size(Pos2::ZERO + grid_spot(*i), Vec2::splat(GRID_TILE))
                        .contains(p)
                })
                .map_or(Part::Body, |i| Part::Tool(Tool::ALL[i])),
        );
    }
    if !layer {
        let p = Pos2::ZERO + v;
        if let Some(i) = (0..3).find(|i| zoom_rect(*i).expand(2.0).contains(p)) {
            return Some(ZOOM_PARTS[i]);
        }
    }
    if v.length() <= RING_R {
        return if layer { Some(Part::Layer) } else { None };
    }
    hit(v, open, layer, turn)
}

/// Angle of slot `k` of `n` round a sticker ring, the first at the top.
pub fn slot_angle(k: usize, n: usize) -> f32 {
    -PI / 2.0 + k as f32 * TAU / n.max(1) as f32
}

/// Which slot of `n` round a ring is nearest the angle `a`.
fn nearest_slot(a: f32, n: usize) -> usize {
    let step = TAU / n.max(1) as f32;
    (((a + PI / 2.0).rem_euclid(TAU) / step).round() as usize) % n.max(1)
}

/// Like [`hit`], with the sticker rings open (`stamps` and `stickers`
/// favourites shown): the wheel itself, then the rings around it.
pub fn hit_stickers(v: Vec2, stamps: usize, stickers: usize, turn: f32) -> Option<Part> {
    let r = v.length();
    if r <= RING_R {
        return hit(v, true, false, turn);
    }
    let a = angle(v);
    if (STAMP_IN..=STAMP_OUT).contains(&r) {
        let n = stamps.min(MAX_STAMPS);
        return Some(if n == 0 {
            Part::StickerRing
        } else {
            Part::Stamp(nearest_slot(a, n))
        });
    }
    if (STICK_IN..=STICK_OUT).contains(&r) {
        let n = stickers.min(MAX_STICKERS) + 1;
        return Some(match nearest_slot(a, n) {
            0 => Part::Library,
            k => Part::FavSticker(k - 1),
        });
    }
    None
}

/// How far the wheel reaches from its centre (with the colour layer, how
/// far that reaches).
pub fn reach(open: bool, layer: bool) -> f32 {
    match (open, layer) {
        (false, _) => CLOSED_R,
        (true, true) => LAYER_OUT + 2.0,
        (true, false) => BUTTON_ORBIT + BUTTON_R + 2.0,
    }
}

/// Moves `center` so a wheel of `radius` stays inside `bounds`.
pub fn clamp_center(center: Pos2, radius: f32, bounds: Rect) -> Pos2 {
    let m = radius + EDGE;
    let clamp = |v: f32, lo: f32, hi: f32| {
        if lo > hi {
            (lo + hi) / 2.0
        } else {
            v.clamp(lo, hi)
        }
    };
    Pos2::new(
        clamp(center.x, bounds.min.x + m, bounds.max.x - m),
        clamp(center.y, bounds.min.y + m, bounds.max.y - m),
    )
}

/// Where the wheel is and whether it is open. Saved between runs.
#[derive(Clone, Copy, Debug)]
pub struct WheelState {
    /// Centre of the wheel. `None` until first shown, then placed top-left.
    pub center: Option<Pos2>,
    pub open: bool,
    /// The sticker rings are open.
    pub stickers_open: bool,
    /// The colour layer is open.
    pub palette_open: bool,
    /// How far the colour layer is turned, in radians.
    pub turn: f32,
}

impl WheelState {
    /// Right-click: open the wheel beside the pointer, clear of what it
    /// points at, or close it if it is open.
    pub fn summon_or_close(&mut self, at: Pos2, bounds: Rect, grid: bool) {
        self.palette_open = false;
        self.stickers_open = false;
        if self.open {
            self.open = false;
        } else {
            self.center = Some(beside(at, bounds, grid));
            self.open = true;
        }
    }
}

/// What the wheel shows; read from the app each frame.
pub struct WheelView {
    pub has_doc: bool,
    pub zoom: f32,
    pub ink: Ink,
    pub tool: Tool,
    pub can_copy: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Merge highlights is on.
    pub merge: bool,
    /// Favourite stamps and stickers (art ids), as shown on the rings.
    pub fav_stamps: Vec<String>,
    pub fav_stickers: Vec<String>,
    /// How the folded wheel looks.
    pub style: crate::store::WheelStyle,
}

impl WheelView {
    /// The cube opens into a grid of tool tiles (every theme but Ink and
    /// paper, which keeps its round drop of dots).
    pub fn grid(&self) -> bool {
        self.style == crate::store::WheelStyle::Cube && !crate::glass::ink()
    }

    /// The round wheel of dot icons (Ink and paper, or the Dot circle
    /// style in any theme).
    pub fn dotty(&self) -> bool {
        crate::glass::ink() || self.style == crate::store::WheelStyle::DotCircle
    }

    fn part_enabled(&self, p: Part) -> bool {
        match p {
            Part::Button(Button::Undo) => self.can_undo,
            Part::Button(Button::Redo) => self.can_redo,
            Part::Button(Button::Copy) => self.can_copy,
            Part::Button(Button::Paste | Button::Screenshot | Button::Google | Button::Claude) => {
                self.has_doc
            }
            Part::ZoomIn | Part::ZoomOut | Part::ZoomReset => self.has_doc,
            _ => true,
        }
    }

    fn hover_text(&self, p: Part) -> String {
        match p {
            Part::Hub => "Tap to close or open the wheel. Drag to move.".into(),
            Part::ZoomOut => "Zoom out (Ctrl/Cmd −)".into(),
            Part::ZoomIn => "Zoom in (Ctrl/Cmd +)".into(),
            Part::ZoomReset => "Reset zoom to 100% (Ctrl/Cmd 0)".into(),
            Part::Tool(t) => t.hint().into(),
            Part::Colour(p) => format!(
                "{}. With text selected, marks it in this colour.",
                p.label()
            ),
            Part::More => "All colours (tap again to close)".into(),
            Part::Swatch(i) => match cells().get(i).map(|c| c.ink) {
                Some(Ink::Priority(p)) => p.label().into(),
                Some(Ink::Custom(c)) => format!(
                    "{} · #{:02X}{:02X}{:02X} (no priority)",
                    cells()[i].label,
                    c[0],
                    c[1],
                    c[2]
                ),
                None => String::new(),
            },
            Part::Button(b) => match b {
                Button::Undo => "Undo (Ctrl/Cmd Z)",
                Button::Redo => "Redo (Ctrl/Cmd Shift Z)",
                Button::Copy => "Copy the selected text (Ctrl/Cmd C)",
                Button::Paste => "Paste copied text as a text box",
                Button::Google => "Search Google for the selected text (opens beside your notes)",
                Button::Claude => "Ask Claude about the selected text (opens in your browser)",
                Button::Screenshot => "Screenshot: drag a box over the page",
                Button::Merge if self.merge => {
                    "Merge highlights is ON: new marks join the selected note"
                }
                Button::Merge => "Merge highlights is off (tap to turn on)",
                Button::Stickers => "Stickers and stamps",
                Button::Menu => "Open, recent PDFs, save PDF with marks",
            }
            .into(),
            Part::Body => "Drag to move".into(),
            Part::Layer => "Drag to turn the colours".into(),
            Part::Stamp(i) => self
                .fav_stamps
                .get(i)
                .map(|a| format!("{}: click, then click the page", crate::stickers::label(a)))
                .unwrap_or_default(),
            Part::FavSticker(i) => self
                .fav_stickers
                .get(i)
                .map(|a| format!("{}: click, then click the page", crate::stickers::label(a)))
                .unwrap_or_default(),
            Part::Library => "All stickers and stamps (star them to put them here)".into(),
            Part::StickerRing => "Star stamps in the sticker tray to put them here".into(),
        }
    }
}

/// What happened to the wheel this frame.
pub struct WheelOutput {
    pub action: Option<Action>,
    /// The wheel was moved, opened or closed: worth saving.
    pub changed: bool,
    /// Screen position of the menu button, to place the menu next to it.
    pub menu_anchor: Pos2,
    pub center: Pos2,
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Draws the wheel and handles its pointer input. Call after the panels, so
/// the wheel sits on top of the pages and notes. With `hidden` (while a
/// screenshot is taken) nothing is drawn.
pub fn show(
    ui: &mut egui::Ui,
    state: &mut WheelState,
    view: &WheelView,
    hidden: bool,
) -> WheelOutput {
    let ctx = ui.ctx().clone();
    let bounds = ctx.content_rect();
    let id = Id::unique("tool-wheel");

    let t = ctx.animate_bool_with_time(id.with("open"), state.open, OPEN_SECS);
    let ti = ctx.animate_bool_with_time(id.with("ink-open"), state.open, INK_OPEN_SECS);
    let grid = view.grid();
    let t = if view.dotty() || grid { ti } else { t };
    let tp = ctx.animate_bool_with_time(
        id.with("palette"),
        state.open && state.palette_open,
        LAYER_SECS,
    );
    let ts = ctx.animate_bool_with_time(
        id.with("stickers"),
        state.open && state.stickers_open,
        STICKER_SECS,
    );
    // The wheel itself stays inside the window; the colour layer and the
    // sticker rings may run off the edge.
    let wheel_r = CLOSED_R + (reach(true, false) - CLOSED_R) * t;
    let radius = if tp > 0.0 {
        reach(true, true)
    } else if ts > 0.0 {
        STICK_OUT + 4.0
    } else {
        wheel_r
    };
    let start = state
        .center
        .unwrap_or(bounds.min + Vec2::splat(reach(true, false) + 24.0));
    let open = state.open;
    let keep_in = |at: Pos2| {
        if open && !crate::phone::is_phone() {
            let (c, left) = keep_open_in(at, bounds);
            BUTTONS_LEFT.store(left, Ordering::Relaxed);
            return c;
        }
        let mut c = clamp_center(at, wheel_r, bounds);
        // On a phone the open wheel is wider than the screen. Its buttons are
        // all on the right, so it is the left side that may stick out.
        if crate::phone::is_phone() {
            BUTTONS_LEFT.store(false, Ordering::Relaxed);
            let right = bounds.max.x - wheel_r;
            c.x = c.x.min(right.max(bounds.min.x + RING_R));
        }
        c
    };
    let mut center = keep_in(start);
    let mut changed = state.center != Some(center) && state.center.is_some();

    // Only claim the pointer while it is over the wheel, so the square
    // corners around it still reach the page underneath.
    let dragging = ctx.dragged_id() == Some(id);
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let layer_live = state.palette_open && tp > 0.5;
    let rings_live = state.stickers_open && ts > 0.5 && !layer_live;
    let over = if hidden {
        None
    } else if rings_live {
        pointer.and_then(|p| {
            hit_stickers(
                p - center,
                view.fav_stamps.len(),
                view.fav_stickers.len(),
                state.turn,
            )
        })
    } else {
        pointer.and_then(|p| hit_styled(p - center, t > 0.5, layer_live, state.turn, grid))
    };
    // Likewise for the sticker rings.
    if state.stickers_open
        && ((over.is_none() && !dragging && ctx.input(|i| i.pointer.any_pressed()))
            || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
    {
        state.stickers_open = false;
    }
    // A press away from the open colour ring, or Esc, closes it.
    if state.palette_open
        && ((over.is_none() && !dragging && ctx.input(|i| i.pointer.any_pressed()))
            || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
    {
        state.palette_open = false;
    }
    let mut action = None;
    let mut hovered_part = None;
    if over.is_some() || dragging {
        let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        // A drag that starts on the colour layer turns it; anywhere else it
        // moves the wheel.
        let turning_id = id.with("turning");
        if resp.drag_started() {
            let origin = ctx.input(|i| i.pointer.press_origin());
            let on_layer = layer_live
                && origin.is_some_and(|o| {
                    matches!(
                        hit(o - center, true, true, state.turn),
                        Some(Part::Layer | Part::Swatch(_))
                    )
                });
            ctx.data_mut(|d| d.insert_temp(turning_id, on_layer));
        }
        let turning = ctx
            .data(|d| d.get_temp::<bool>(turning_id))
            .unwrap_or(false);
        if resp.dragged() {
            if turning {
                if let Some(p) = pointer {
                    let prev = p - resp.drag_delta();
                    state.turn = (state.turn + angle_diff(angle(p - center), angle(prev - center)))
                        .rem_euclid(TAU);
                }
                ctx.set_cursor_icon(CursorIcon::Grabbing);
            } else {
                center = keep_in(center + resp.drag_delta());
                changed = true;
                ctx.set_cursor_icon(CursorIcon::Grabbing);
            }
        } else if let Some(part) = over {
            hovered_part = Some(part);
            let enabled = view.part_enabled(part);
            ctx.set_cursor_icon(match part {
                Part::Body | Part::Layer | Part::StickerRing => CursorIcon::Grab,
                _ if enabled => CursorIcon::PointingHand,
                _ => CursorIcon::Default,
            });
            if !resp.is_pointer_button_down_on() {
                resp.clone().on_hover_text_at_pointer(view.hover_text(part));
            }
            // Scrolling over the colour layer turns it.
            if matches!(part, Part::Layer | Part::Swatch(_)) {
                let s = ctx.input(|i| i.smooth_scroll_delta);
                let d = if s.y.abs() > s.x.abs() { s.y } else { -s.x };
                if d != 0.0 {
                    state.turn = (state.turn - d * 0.004).rem_euclid(TAU);
                    ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                }
            }
            if resp.clicked() && enabled {
                // Choosing anything on the wheel closes the colour ring.
                let ring_was_open = state.palette_open || state.stickers_open;
                if !matches!(part, Part::More | Part::Layer) {
                    state.palette_open = false;
                }
                if !matches!(
                    part,
                    Part::Library | Part::StickerRing | Part::Button(Button::Stickers)
                ) {
                    state.stickers_open = false;
                }
                match part {
                    Part::Hub => {
                        // With the colour ring open, the middle just closes
                        // it; otherwise it folds or opens the wheel.
                        if !ring_was_open {
                            state.open = !state.open;
                        }
                        changed = true;
                    }
                    Part::ZoomOut => action = Some(Action::ZoomOut),
                    Part::ZoomIn => action = Some(Action::ZoomIn),
                    Part::ZoomReset => action = Some(Action::ZoomReset),
                    Part::Tool(tool) => action = Some(Action::Tool(tool)),
                    Part::Colour(p) => action = Some(Action::Ink(Ink::Priority(p))),
                    Part::More => {
                        state.palette_open = !state.palette_open;
                        state.stickers_open = false;
                    }
                    Part::Button(Button::Stickers) => {
                        state.stickers_open = !state.stickers_open;
                        state.palette_open = false;
                    }
                    Part::Stamp(index) => action = Some(Action::Sticker { stamp: true, index }),
                    Part::FavSticker(index) => {
                        action = Some(Action::Sticker {
                            stamp: false,
                            index,
                        })
                    }
                    Part::Library => action = Some(Action::StickerLibrary),
                    Part::StickerRing => {}
                    Part::Swatch(i) => {
                        state.palette_open = false;
                        if let Some(c) = cells().get(i) {
                            action = Some(Action::Ink(c.ink));
                        }
                    }
                    Part::Button(b) => action = Some(Action::Button(b)),
                    Part::Body | Part::Layer => {}
                }
            }
        }
    }
    // Tactile hover: moving onto another part gives a trackpad tap and a
    // little pop (drawn below); resting on a tool or colour picks it, no
    // click needed. Buttons (undo, export…) still need a click.
    let hover_id = id.with("hover");
    let now = ctx.input(|i| i.time);
    let live = if dragging || hidden || resp_pressed(&ctx) {
        None
    } else {
        over.filter(|p| {
            !matches!(p, Part::Body | Part::Layer | Part::StickerRing) && view.part_enabled(*p)
        })
    };
    let (prev, since, picked) = ctx
        .data(|d| d.get_temp::<(Option<Part>, f64, bool)>(hover_id))
        .unwrap_or((None, now, false));
    let (since, mut picked) = if live != prev {
        if live.is_some() {
            crate::haptics::tick();
        }
        (now, false)
    } else {
        (since, picked)
    };
    if let Some(part) = live
        && !picked
        && action.is_none()
        && let Some(a) = hover_pick(part, view)
    {
        let wait = HOVER_PICK_SECS - (now - since);
        if wait <= 0.0 {
            action = Some(a);
            picked = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    }
    ctx.data_mut(|d| d.insert_temp(hover_id, (live, since, picked)));
    state.center = Some(center);

    if !hidden {
        // Paint above the pages and notes, below popups and menus.
        let painter = ctx.layer_painter(LayerId::new(Order::Middle, id));
        // Tactile: the folded wheel gives a little under a press and springs
        // back; it lifts while dragged; and it trails the pointer, settling
        // with a small wobble when let go.
        let pressed = over == Some(Part::Hub) && ctx.input(|i| i.pointer.primary_down());
        let lift = if dragging && !state.open { 1.08 } else { 1.0 };
        let target = if pressed && !dragging { 0.9 } else { lift };
        let press_scale = spring(&ctx, id.with("press"), target, 520.0, 18.0);
        let first = !ctx.data(|d| d.get_temp::<bool>(id.with("seen")).unwrap_or(false));
        ctx.data_mut(|d| d.insert_temp(id.with("seen"), true));
        let shown = trailing(&ctx, id.with("trail"), center, first);
        paint(
            &painter,
            shown,
            (t, tp, ts, press_scale),
            state.turn,
            view,
            hovered_part,
        );
    }

    let menu_i = Button::ALL
        .iter()
        .position(|b| *b == Button::Menu)
        .unwrap_or(0);
    WheelOutput {
        action,
        changed,
        menu_anchor: center + button_offset(menu_i),
        center,
    }
}

/// A mouse button is held (a click or drag in progress): no hover picks.
fn resp_pressed(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.any_down())
}

/// What resting the pointer on `part` picks, if it isn't already chosen.
fn hover_pick(part: Part, view: &WheelView) -> Option<Action> {
    match part {
        Part::Tool(t) if t != view.tool => Some(Action::Tool(t)),
        Part::Colour(p) if view.ink != Ink::Priority(p) => Some(Action::Ink(Ink::Priority(p))),
        Part::Swatch(i) => cells()
            .get(i)
            .map(|c| c.ink)
            .filter(|ink| *ink != view.ink)
            .map(Action::Ink),
        _ => None,
    }
}

/// How far `part` pops out, 0 to about 1: springs up (with a small
/// overshoot) when the pointer moves onto it and settles back after.
fn pop(painter: &Painter, part: Part, hovered: Option<Part>) -> f32 {
    let target = if hovered == Some(part) { 1.0 } else { 0.0 };
    spring(
        painter.ctx(),
        Id::unique("tool-wheel").with(("pop", part)),
        target,
        900.0,
        22.0,
    )
}

// ----- painting ---

/// The two sticker rings: favourite stamps inside, favourite stickers
/// outside (the first tile opens the tray). They spring out from the wheel
/// with clear space between.
fn paint_sticker_rings(p: &Painter, c: Pos2, ts: f32, view: &WheelView, hovered: Option<Part>) {
    let e = soft_back_out(phase(ts, 0.0, 1.0));
    let k = 0.82 + 0.18 * e;
    let mut p = p.clone();
    p.multiply_opacity(phase(ts, 0.0, 0.5));
    let w = wc();
    for (r0, r1) in [(STAMP_IN, STAMP_OUT), (STICK_IN, STICK_OUT)] {
        let (r0, r1) = (r0 * k, r1 * k);
        let mid = (r0 + r1) / 2.0;
        if w.hard_shadow {
            p.circle_stroke(
                c + Vec2::new(5.0, 6.0),
                mid,
                Stroke::new(r1 - r0, crate::glass::INK),
            );
        } else {
            // A soft shadow just outside the ring.
            for j in 0..6 {
                p.circle_stroke(
                    c + Vec2::new(0.0, 3.0),
                    r1 + 0.5 + j as f32 * 1.4,
                    Stroke::new(
                        1.5,
                        Color32::from_black_alpha(
                            (w.shadow as f32 * 0.5 * (1.0 - j as f32 / 6.0)) as u8,
                        ),
                    ),
                );
            }
        }
        // A little more solid than the colour layer, so stickers read
        // clearly over the page.
        let [lr, lg, lb, la] = w.layer.to_srgba_unmultiplied();
        let fill = Color32::from_rgba_unmultiplied(lr, lg, lb, la.max(195));
        p.circle_stroke(c, mid, Stroke::new(r1 - r0, fill));
        p.circle_stroke(c, r0, Stroke::new(w.outline, w.rim));
        p.circle_stroke(c, r1, Stroke::new(w.outline, w.rim));
        p.circle_stroke(c, r1, Stroke::new(1.0, w.line));
    }
    let tile = |i: usize, n: usize| {
        phase(
            ts,
            0.15 + 0.5 * i as f32 / n.max(1) as f32,
            0.55 + 0.45 * i as f32 / n.max(1) as f32,
        )
    };

    // Stamps.
    let n = view.fav_stamps.len().min(MAX_STAMPS);
    let mid = (STAMP_IN + STAMP_OUT) / 2.0 * k;
    if n == 0 {
        p.text(
            c + Vec2::new(0.0, -mid),
            Align2::CENTER_CENTER,
            "Star stamps in the tray",
            FontId::proportional(11.0),
            w.muted,
        );
    }
    for (i, art) in view.fav_stamps.iter().take(n).enumerate() {
        let ti = tile(i, n);
        if ti <= 0.0 {
            continue;
        }
        let pp = pop(&p, Part::Stamp(i), hovered);
        let at = c + Vec2::angled(slot_angle(i, n)) * mid;
        let h = 30.0 * (0.6 + 0.4 * soft_back_out(ti)) * (1.0 + 0.25 * pp);
        let wdt = (h * crate::stickers::aspect(art)).min(96.0 * (1.0 + 0.25 * pp));
        let rect = Rect::from_center_size(at, Vec2::new(wdt, h));
        let mut tp = p.clone();
        tp.multiply_opacity(ti);
        if hovered == Some(Part::Stamp(i)) {
            tp.rect_filled(rect.expand(4.0), CornerRadius::same(8), w.hover);
        }
        crate::stickers::paint(&tp, art, rect, 1.0);
    }

    // Stickers, after the tray tile at the top.
    let n = view.fav_stickers.len().min(MAX_STICKERS) + 1;
    let mid = (STICK_IN + STICK_OUT) / 2.0 * k;
    for i in 0..n {
        let ti = tile(i, n);
        if ti <= 0.0 {
            continue;
        }
        let part = if i == 0 {
            Part::Library
        } else {
            Part::FavSticker(i - 1)
        };
        let pp = pop(&p, part, hovered);
        let at = c + Vec2::angled(slot_angle(i, n)) * mid;
        let size = 38.0 * (0.5 + 0.5 * soft_back_out(ti)) * (1.0 + 0.28 * pp);
        let mut tp = p.clone();
        tp.multiply_opacity(ti);
        if hovered == Some(part) {
            tp.circle_filled(at, size * 0.62, w.hover);
        }
        if i == 0 {
            tp.circle(at, size * 0.55, w.active_bg, Stroke::new(w.outline, w.rim));
            let (_, dark) = crate::glass::current();
            let _ = dark;
            if !crate::icons::paint(&tp, crate::icons::STICKER, at, size * 0.62, Color32::WHITE) {
                button_icon(&tp, Button::Stickers, at, size, Color32::WHITE);
            }
        } else if let Some(art) = view.fav_stickers.get(i - 1) {
            crate::stickers::paint(&tp, art, Rect::from_center_size(at, Vec2::splat(size)), 1.0);
        }
    }
}

/// Points of an annular sector (a slice of a ring), going out along the
/// outer edge and back along the inner one.
fn sector_points(c: Pos2, r0: f32, r1: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let steps = (((a1 - a0).abs() * r1 / 6.0).ceil() as usize).max(2);
    let mut pts = Vec::with_capacity(steps * 2 + 2);
    for k in 0..=steps {
        let a = a0 + (a1 - a0) * k as f32 / steps as f32;
        pts.push(c + Vec2::angled(a) * r1);
    }
    for k in (0..=steps).rev() {
        let a = a0 + (a1 - a0) * k as f32 / steps as f32;
        pts.push(c + Vec2::angled(a) * r0);
    }
    pts
}

/// A filled ring slice. Egui only fills convex paths, so the fill is a
/// triangle mesh; a thin outline in the same colour smooths its edges.
fn sector(
    painter: &Painter,
    c: Pos2,
    (r0, r1): (f32, f32),
    (a0, a1): (f32, f32),
    fill: Color32,
    stroke: Stroke,
) {
    let pts = sector_points(c, r0, r1, a0, a1);
    let half = pts.len() / 2;
    let mut mesh = egui::Mesh::default();
    for p in &pts {
        mesh.colored_vertex(*p, fill);
    }
    for k in 0..half - 1 {
        let (o0, o1) = (k as u32, k as u32 + 1);
        let (i0, i1) = ((pts.len() - 1 - k) as u32, (pts.len() - 2 - k) as u32);
        mesh.add_triangle(o0, o1, i1);
        mesh.add_triangle(o0, i1, i0);
    }
    painter.add(Shape::mesh(mesh));
    let edge = if stroke.width > 0.0 {
        stroke
    } else {
        Stroke::new(0.8, fill)
    };
    painter.add(Shape::closed_line(pts, edge));
}

fn shadow(painter: &Painter, c: Pos2, r: f32) {
    if wc().hard_shadow {
        // Comic: a solid ink shadow, down and to the right.
        painter.circle_filled(c + Vec2::new(5.0, 6.0), r, crate::glass::INK);
        return;
    }
    let alpha = wc().shadow;
    if alpha < 40 {
        // Clear glass: the shadow only falls outside the disc (a filled
        // shadow would show through the glass).
        for k in 0..10 {
            let f = 1.0 - k as f32 / 10.0;
            painter.circle_stroke(
                c + Vec2::new(0.0, 3.0),
                r + 0.5 + k as f32 * 1.4,
                Stroke::new(1.5, Color32::from_black_alpha((alpha as f32 * f * f) as u8)),
            );
        }
        return;
    }
    let s = Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.0));
    painter.add(s.as_shape(rect, CornerRadius::same(r.min(255.0) as u8)));
}

/// The wheel's colours come from the theme.
fn wc() -> crate::glass::WheelColours {
    crate::glass::wheel()
}

/// Progress of a part of the animation that runs while `t` goes from `from`
/// to `to`, smoothed at both ends.
fn phase(t: f32, from: f32, to: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Ease out with a small overshoot (about 4%), so the wheel lands softly.
fn soft_back_out(x: f32) -> f32 {
    let c1 = 0.9;
    let c3 = c1 + 1.0;
    let y = x - 1.0;
    1.0 + c3 * y * y * y + c1 * y * y
}

/// Draws a tool's icon, centred at `c`, about `s` points across.
fn tool_icon(p: &Painter, tool: Tool, c: Pos2, s: f32, ink: Color32, colour: Color32) {
    let w = (s * 0.08).max(1.2);
    let letter = |p: &Painter| {
        p.text(
            c - Vec2::new(0.0, s * 0.08),
            Align2::CENTER_CENTER,
            "A",
            FontId::proportional(s * 0.62),
            ink,
        );
    };
    let wave = |x0: f32, x1: f32, y: f32, amp: f32, waves: f32| -> Vec<Pos2> {
        (0..=24)
            .map(|k| {
                let f = k as f32 / 24.0;
                Pos2::new(x0 + f * (x1 - x0), y + (f * TAU * waves).sin() * amp)
            })
            .collect()
    };
    match tool {
        Tool::Cursor => {
            // An arrow pointer.
            let k = s * 0.4;
            let pts = [
                c + Vec2::new(-0.6, -1.0) * k,
                c + Vec2::new(0.7, 0.25) * k,
                c + Vec2::new(0.05, 0.35) * k,
                c + Vec2::new(-0.25, 1.0) * k,
            ];
            p.add(Shape::convex_polygon(pts.to_vec(), ink, Stroke::NONE));
            let _ = w;
        }
        Tool::Highlight => {
            let r = Rect::from_center_size(c, Vec2::new(s * 0.78, s * 0.5));
            p.rect_filled(r, 2.0, colour);
            letter(p);
        }
        Tool::Underline => {
            letter(p);
            let y = c.y + s * 0.32;
            p.line_segment(
                [Pos2::new(c.x - s * 0.36, y), Pos2::new(c.x + s * 0.36, y)],
                Stroke::new(w * 1.4, colour),
            );
        }
        Tool::Wavy => {
            letter(p);
            let pts = wave(c.x - s * 0.4, c.x + s * 0.4, c.y + s * 0.32, s * 0.07, 2.0);
            p.add(Shape::line(pts, Stroke::new(w * 1.3, colour)));
        }
        Tool::Pen => {
            let pts = wave(c.x - s * 0.42, c.x + s * 0.42, c.y, s * 0.25, 1.1);
            p.add(Shape::line(pts, Stroke::new(w * 1.6, colour)));
        }
        Tool::TextBox => {
            let r = Rect::from_center_size(c, Vec2::new(s * 0.8, s * 0.62));
            p.rect_stroke(r, 2.0, Stroke::new(w * 0.8, ink), egui::StrokeKind::Middle);
            p.text(
                c,
                Align2::CENTER_CENTER,
                "T",
                FontId::proportional(s * 0.5),
                ink,
            );
        }
        Tool::Sticky => {
            let r = Rect::from_center_size(c, Vec2::splat(s * 0.66));
            let fold = s * 0.2;
            let pts = vec![
                r.left_top(),
                r.right_top(),
                Pos2::new(r.right(), r.bottom() - fold),
                Pos2::new(r.right() - fold, r.bottom()),
                r.left_bottom(),
            ];
            p.add(Shape::convex_polygon(
                pts,
                colour,
                Stroke::new(w * 0.7, ink),
            ));
            for k in 0..2 {
                let y = r.top() + s * (0.2 + 0.15 * k as f32);
                p.line_segment(
                    [
                        Pos2::new(r.left() + s * 0.12, y),
                        Pos2::new(r.right() - s * 0.14, y),
                    ],
                    Stroke::new(w * 0.6, ink),
                );
            }
        }
        Tool::Eraser => {
            let rot = egui::emath::Rot2::from_angle(-0.6);
            let corner = |dx: f32, dy: f32| c + rot * Vec2::new(dx, dy) * s;
            let body = vec![
                corner(-0.38, -0.16),
                corner(0.38, -0.16),
                corner(0.38, 0.16),
                corner(-0.38, 0.16),
            ];
            p.add(Shape::convex_polygon(
                body,
                Color32::WHITE,
                Stroke::new(w * 0.8, ink),
            ));
            let tip = vec![
                corner(-0.38, -0.16),
                corner(-0.08, -0.16),
                corner(-0.08, 0.16),
                corner(-0.38, 0.16),
            ];
            p.add(Shape::convex_polygon(
                tip,
                Color32::from_rgb(0xf4, 0x9a, 0xb0),
                Stroke::new(w * 0.8, ink),
            ));
        }
    }
}

/// Draws a small button's icon, about `s` points across.
fn button_icon(p: &Painter, b: Button, c: Pos2, s: f32, ink: Color32) {
    let w = (s * 0.08).max(1.3);
    let stroke = Stroke::new(w, ink);
    match b {
        Button::Undo | Button::Redo => {
            let dir = if b == Button::Undo { -1.0 } else { 1.0 };
            // A curved arrow: an arc over the top, with an arrowhead at the
            // end it points to.
            let pts: Vec<Pos2> = (0..=16)
                .map(|k| {
                    let a = PI * (k as f32 / 16.0);
                    c + Vec2::new(-dir * a.cos() * s * 0.28, -a.sin() * s * 0.26 + s * 0.12)
                })
                .collect();
            let head = pts[16];
            p.add(Shape::line(pts, stroke));
            p.line_segment([head, head + Vec2::new(-dir * s * 0.16, -s * 0.06)], stroke);
            p.line_segment([head, head + Vec2::new(dir * s * 0.02, -s * 0.18)], stroke);
        }
        Button::Copy => {
            let a =
                Rect::from_center_size(c + Vec2::new(-s * 0.08, -s * 0.08), Vec2::splat(s * 0.42));
            let b2 = a.translate(Vec2::splat(s * 0.16));
            p.rect_stroke(a, 2.0, stroke, egui::StrokeKind::Middle);
            let [br, bg, bb, _] = wc().ring.to_srgba_unmultiplied();
            p.rect_filled(b2, 2.0, Color32::from_rgb(br, bg, bb));
            p.rect_stroke(b2, 2.0, stroke, egui::StrokeKind::Middle);
        }
        Button::Paste => {
            let board =
                Rect::from_center_size(c + Vec2::new(0.0, s * 0.04), Vec2::new(s * 0.48, s * 0.56));
            p.rect_stroke(board, 2.0, stroke, egui::StrokeKind::Middle);
            let clip =
                Rect::from_center_size(Pos2::new(c.x, board.top()), Vec2::new(s * 0.28, s * 0.14));
            p.rect_filled(clip, 1.5, ink);
            // Two lines of "text" on the board, so it reads as a clipboard.
            for k in 0..2 {
                let y = board.top() + s * (0.22 + 0.13 * k as f32);
                let x0 = board.left() + s * 0.1;
                let x1 = board.right() - s * if k == 0 { 0.1 } else { 0.18 };
                p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], stroke);
            }
        }
        Button::Screenshot => {
            let r = Rect::from_center_size(c, Vec2::splat(s * 0.56));
            let l = s * 0.16;
            for (corner, dx, dy) in [
                (r.left_top(), 1.0, 1.0),
                (r.right_top(), -1.0, 1.0),
                (r.left_bottom(), 1.0, -1.0),
                (r.right_bottom(), -1.0, -1.0),
            ] {
                p.line_segment([corner, corner + Vec2::new(dx * l, 0.0)], stroke);
                p.line_segment([corner, corner + Vec2::new(0.0, dy * l)], stroke);
            }
            p.circle_filled(c, s * 0.08, ink);
        }
        Button::Merge => {
            // Two lines joining into one arrow.
            let j = c + Vec2::new(s * 0.02, 0.0);
            p.line_segment([c + Vec2::new(-s * 0.28, -s * 0.2), j], stroke);
            p.line_segment([c + Vec2::new(-s * 0.28, s * 0.2), j], stroke);
            let tip = c + Vec2::new(s * 0.3, 0.0);
            p.line_segment([j, tip], stroke);
            p.line_segment([tip, tip + Vec2::new(-s * 0.12, -s * 0.1)], stroke);
            p.line_segment([tip, tip + Vec2::new(-s * 0.12, s * 0.1)], stroke);
        }
        Button::Stickers => {
            p.circle_stroke(c, s * 0.28, stroke);
            p.circle_filled(c + Vec2::new(-s * 0.1, -s * 0.06), w, ink);
            p.circle_filled(c + Vec2::new(s * 0.1, -s * 0.06), w, ink);
        }
        Button::Menu => {
            for k in -1..=1 {
                let y = c.y + k as f32 * s * 0.16;
                p.line_segment(
                    [Pos2::new(c.x - s * 0.24, y), Pos2::new(c.x + s * 0.24, y)],
                    stroke,
                );
            }
        }
        Button::Google => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                "G",
                FontId::proportional(s * 0.55),
                ink,
            );
        }
        Button::Claude => {
            p.circle_stroke(c, s * 0.28, stroke);
            for k in -1..=1 {
                p.circle_filled(c + Vec2::new(k as f32 * s * 0.11, 0.0), w * 0.8, ink);
            }
        }
    }
}
/// `t` is how far the wheel is open, `tp` how far the colour layer is,
/// `turn` how far the colour layer is turned.
fn paint(
    painter: &Painter,
    c: Pos2,
    (t, tp, ts, press_scale): (f32, f32, f32, f32),
    turn: f32,
    view: &WheelView,
    hovered: Option<Part>,
) {
    let ink = view.ink;
    let fill = rgb(ink.fill_rgb());
    let accent = rgb(ink.accent_rgb());
    let inky = view.dotty();

    use crate::store::WheelStyle;
    // Ink and paper with the dot circle: the folded drop is the tool dots
    // themselves, which spiral out into the icons.
    let ink_drop = inky;
    let grid = view.grid();
    if t < 1.0 && !ink_drop && !grid {
        let mut p = painter.clone();
        p.set_opacity(1.0 - phase(t, 0.0, 0.5));
        let hover = hovered == Some(Part::Hub);
        match view.style {
            // A dotted cube in the last highlight colour that builds itself
            // layer by layer while it turns; opening, it grows and fades.
            // Drawn with its grid (paint_grid).
            WheelStyle::Cube | WheelStyle::None => {}
            // The reactor disc: it opens like an iris.
            WheelStyle::IronMan => {
                paint_reactor(
                    &p,
                    c,
                    soft_back_out(phase(t, 0.0, 0.5)),
                    press_scale,
                    ink,
                    hover,
                );
            }
            // A round drop of cobalt dots with the colour at its heart.
            WheelStyle::DotCircle => {
                paint_ink_dots(&p, c, 0.0, press_scale, view, hovered, true);
            }
        }
    }
    if t <= 0.0 {
        if ink_drop {
            paint_ink_dots(painter, c, t, press_scale, view, hovered, true);
        } else if grid {
            paint_grid(painter, c, 0.0, press_scale, view, hovered);
        }
        return;
    }

    // Open: grows out from the middle with a soft overshoot, then the tools
    // and colours appear one after another, clockwise.
    let mut p = painter.clone();
    p.set_opacity(phase(t, 0.0, 0.4));
    let k = CLOSED_R / RING_R + (1.0 - CLOSED_R / RING_R) * soft_back_out(phase(t, 0.0, 0.8));
    let r = |v: f32| v * k;

    // The colour layer opens behind the wheel.
    if tp > 0.0 {
        paint_layer(&p, c, tp, turn, ink, hovered);
    }
    if !inky && !grid {
        shadow(&p, c, r(RING_R));
    }

    // The small buttons beside the wheel and the colour strip under it
    // (both hidden while the colour layer is open).
    if ts > 0.0 {
        paint_sticker_rings(&p, c, ts, view, hovered);
    }
    let side_t = phase(t, 0.45, 0.95) * (1.0 - phase(tp, 0.0, 0.3)) * (1.0 - phase(ts, 0.0, 0.3));
    let dot_buttons = inky || grid;
    if dot_buttons {
        let hide = (1.0 - phase(tp, 0.0, 0.3)) * (1.0 - phase(ts, 0.0, 0.3));
        paint_dot_buttons(&p, c, k, t, hide, view, hovered, press_scale);
    }
    if side_t > 0.0 {
        for (i, b) in Button::ALL.into_iter().enumerate() {
            if dot_buttons {
                break;
            }
            let ti = phase(side_t, i as f32 * 0.05, 0.7 + i as f32 * 0.05);
            if ti <= 0.0 {
                continue;
            }
            let mut bp = p.clone();
            bp.multiply_opacity(ti);
            let bc = c + button_offset(i) * k;
            let enabled = view.part_enabled(Part::Button(b));
            let is_hover = hovered == Some(Part::Button(b)) && enabled;
            let br =
                r(BUTTON_R) * (0.6 + 0.4 * ti) * (1.0 + 0.2 * pop(&bp, Part::Button(b), hovered));
            let on = b == Button::Merge && view.merge;
            shadow(&bp, bc, br);
            bp.circle(
                bc,
                br,
                if on {
                    wc().active_bg
                } else if is_hover {
                    wc().hover
                } else {
                    wc().ring
                },
                Stroke::new((wc().outline * 0.7).max(1.0), wc().line),
            );
            let icon_ink = if on {
                Color32::WHITE
            } else if enabled {
                wc().ink
            } else {
                wc().disabled
            };
            let (_, dark) = crate::glass::current();
            let col = if enabled {
                crate::icons::button_colour(b, dark || on)
            } else {
                wc().disabled
            };
            if !crate::icons::paint(&bp, crate::icons::button_svg(b), bc, br * 1.25, col) {
                button_icon(&bp, b, bc, br * 1.8, icon_ink);
            }
        }
        for i in 0..CHIPS {
            let ti = phase(side_t, 0.1 + i as f32 * 0.06, 0.7 + i as f32 * 0.06);
            if ti <= 0.0 {
                continue;
            }
            let mut cp = p.clone();
            cp.multiply_opacity(ti);
            let part = match i {
                0..=3 => Part::Colour(Priority::ALL[i]),
                _ => Part::More,
            };
            let chosen = match part {
                Part::Colour(pr) => ink == Ink::Priority(pr),
                _ => matches!(ink, Ink::Custom(_)),
            };
            let lift = if chosen { 3.0 } else { 0.0 } + 5.0 * pop(&cp, part, hovered);
            let base = chip_rect(i);
            let rect = Rect::from_center_size(
                c + base.center().to_vec2() * k - Vec2::new(0.0, lift),
                base.size() * (0.7 + 0.3 * ti),
            );
            let corner = CornerRadius::same(4);
            shadow_rect(&cp, rect);
            match part {
                Part::Colour(pr) => {
                    cp.rect_filled(rect, corner, rgb(pr.fill_rgb()));
                    cp.rect_filled(
                        Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 4.0), rect.max),
                        CornerRadius {
                            sw: 4,
                            se: 4,
                            ..Default::default()
                        },
                        rgb(pr.accent_rgb()),
                    );
                    cp.text(
                        rect.center() - Vec2::new(0.0, 1.5),
                        Align2::CENTER_CENTER,
                        pr.short(),
                        FontId::proportional(11.0),
                        wc().ink,
                    );
                }
                _ => {
                    if let Ink::Custom(col) = ink {
                        cp.rect_filled(rect, corner, rgb(col));
                    } else {
                        // A little rainbow: all the colours.
                        let n = 12;
                        let w = rect.width() / n as f32;
                        for j in 0..n {
                            let x = rect.left() + w * j as f32;
                            cp.rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(x, rect.top()),
                                    Vec2::new(w + 0.5, rect.height()),
                                ),
                                CornerRadius::ZERO,
                                rgb(hsl(j as f32 * 30.0, 0.8, 0.62)),
                            );
                        }
                    }
                }
            }
            let stroke = if chosen {
                Stroke::new(2.0, wc().ink)
            } else {
                Stroke::new(
                    (wc().outline * 0.6).max(1.0),
                    if wc().hard_shadow {
                        crate::glass::INK
                    } else {
                        Color32::from_black_alpha(40)
                    },
                )
            };
            cp.rect_stroke(rect, corner, stroke, egui::StrokeKind::Outside);
        }
    }

    if grid {
        paint_grid(painter, c, t, press_scale, view, hovered);
        return;
    }

    // White ring of tools.
    if !inky {
        p.circle_filled(c, r(RING_R), wc().ring);
        p.circle_stroke(c, r(RING_R) - 1.0, Stroke::new(wc().outline, wc().rim));
        p.circle_stroke(c, r(RING_R), Stroke::new(1.0, wc().line));
    }
    let n = Tool::ALL.len();
    let slice = TAU / n as f32;
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        if inky {
            // Drawn in dots below.
            break;
        }
        let a = tool_angle(i);
        let mut p = p.clone();
        p.multiply_opacity(phase(t, 0.25 + 0.05 * i as f32, 0.6 + 0.05 * i as f32));
        let is_on = tool == view.tool;
        let is_hover = hovered == Some(Part::Tool(tool));
        let pp = pop(&p, Part::Tool(tool), hovered);
        if inky {
            // The blots show which is chosen and which is under the pointer.
        } else if is_on {
            // Like the chosen brush in a drawing app: a dark slice that
            // pokes out of the ring.
            sector(
                &p,
                c,
                (r(INNER_R), r(RING_R + 4.0 + 5.0 * pp)),
                (a - slice / 2.0, a + slice / 2.0),
                wc().active_bg,
                Stroke::NONE,
            );
        } else if is_hover || pp > 0.02 {
            let mut hp = p.clone();
            hp.multiply_opacity(pp.clamp(0.0, 1.0));
            sector(
                &hp,
                c,
                (r(INNER_R), r(RING_R + 7.0 * pp)),
                (a - slice / 2.0, a + slice / 2.0),
                wc().hover,
                Stroke::NONE,
            );
        }
        let ink_col = if is_on { Color32::WHITE } else { wc().ink };
        let mid = c + Vec2::angled(a) * r((INNER_R + RING_R) / 2.0 + 3.0 * pp);
        // Marking tools show the chosen colour in their icon.
        let colour = match tool {
            Tool::Highlight | Tool::Sticky => fill,
            _ => accent,
        };
        // Phosphor duotone icons in their own colours; the hand-drawn ones
        // are kept as a fallback.
        let at = mid - Vec2::new(0.0, r(7.0));
        let (_, dark) = crate::glass::current();
        let icon_col = if inky {
            crate::glass::PAPER
        } else {
            crate::icons::tool_colour(tool, dark || is_on)
        };
        let icon_s = r(if inky { 27.0 } else { 24.0 }) * (1.0 + 0.22 * pp);
        if !crate::icons::paint(&p, crate::icons::tool_svg(tool), at, icon_s, icon_col) {
            tool_icon(&p, tool, at, r(24.0), ink_col, colour);
        }
        let label_ink = if inky {
            crate::glass::PAPER
        } else if is_on {
            Color32::from_gray(0xdd)
        } else {
            wc().muted
        };
        p.text(
            mid + Vec2::new(0.0, r(13.0)),
            Align2::CENTER_CENTER,
            tool.label(),
            FontId::proportional(r(10.0)),
            label_ink,
        );
    }
    // Thin dividers between tools.
    for i in 0..n {
        if inky {
            break;
        }
        let a = tool_angle(i) + slice / 2.0;
        p.line_segment(
            [
                c + Vec2::angled(a) * r(INNER_R + 6.0),
                c + Vec2::angled(a) * r(RING_R - 6.0),
            ],
            Stroke::new(1.0, wc().line),
        );
    }

    // Grey inner disc: zoom out, zoom level, zoom in, colour name.
    if inky {
        // A dotted pen circle round the zoom controls.
        let n = 64;
        for j in 0..n {
            let a = j as f32 / n as f32 * TAU;
            p.circle_filled(
                c + Vec2::angled(a) * r(INNER_R),
                1.0,
                crate::glass::PEN.gamma_multiply(0.4),
            );
        }
    } else {
        p.circle(
            c,
            r(INNER_R),
            wc().inner,
            Stroke::new(1.5, accent.gamma_multiply(0.7)),
        );
    }
    let zoom_ink = if view.has_doc {
        wc().ink
    } else {
        wc().disabled
    };
    for (part, a) in [
        (Part::ZoomReset, -PI / 2.0),
        (Part::ZoomIn, 0.0),
        (Part::ZoomOut, PI),
    ] {
        if hovered == Some(part) && view.has_doc {
            sector(
                &p,
                c,
                (r(HUB_R + 2.0), r(INNER_R - 2.0)),
                (a - PI / 4.0 + 0.02, a + PI / 4.0 - 0.02),
                wc().hover,
                Stroke::NONE,
            );
        }
    }
    let at = |a: f32, d: f32| c + Vec2::angled(a) * r(d);
    p.text(
        at(-PI / 2.0, 45.0),
        Align2::CENTER_CENTER,
        format!("{:.0}%", view.zoom * 100.0),
        FontId::proportional(r(14.0)),
        zoom_ink,
    );
    p.text(
        at(0.0, 45.0),
        Align2::CENTER_CENTER,
        "+",
        FontId::proportional(r(22.0)),
        zoom_ink,
    );
    p.text(
        at(PI, 45.0),
        Align2::CENTER_CENTER,
        "−",
        FontId::proportional(r(22.0)),
        zoom_ink,
    );
    let name = match ink {
        Ink::Priority(pr) => pr.label().split(' ').nth(1).unwrap_or("").to_string(),
        Ink::Custom(_) => "No priority".into(),
    };
    p.text(
        at(PI / 2.0, 44.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(r(10.0)),
        wc().muted,
    );
    // Short dividers between the four quarters, like the reference wheel.
    for q in 0..4 {
        if inky {
            break;
        }
        let a = PI / 4.0 + q as f32 * PI / 2.0;
        p.line_segment(
            [at(a, HUB_R + 10.0), at(a, INNER_R - 8.0)],
            Stroke::new(1.0, wc().line),
        );
    }

    // The middle: the reactor's triangle, glowing in the colour; tap to
    // fold. It turns into place as the wheel opens.
    let _ = fill;
    let hub_size = r(HUB_R * 2.0)
        * if hovered == Some(Part::Hub) {
            1.08
        } else {
            1.0
        };
    let settle = (1.0 - soft_back_out(phase(t, 0.0, 0.8))) * TAU / 3.0;
    if inky {
        paint_ink_dots(painter, c, t, press_scale, view, hovered, ink_drop);
    } else if !crate::icons::paint_turned(
        &p,
        crate::icons::REACTOR_CORE,
        c,
        hub_size,
        accent,
        -settle,
    ) {
        p.circle(c, r(HUB_R), fill, Stroke::new(2.0, accent));
    }
}

// ----- Ink and paper: tool icons drawn in ink dots ---
//
// No ring: the tool icons themselves are made of cobalt dots on a soft
// patch of paper. Folded, all the dots sit in one round drop with the
// colour you last marked with at its heart; opening, they spiral out of it
// clockwise, tool by tool, and settle into the icons.

/// One dot of an icon: where in the icon's box (0–1), whether it is in the
/// icon's faint second tone, and a few fixed random numbers for its motion.
struct IconDot {
    u: f32,
    v: f32,
    faint: bool,
    size: f32,
    /// Direction it scatters in.
    ph: f32,
    /// How far it scatters.
    sc: f32,
    /// Where in the drop it sits when folded (0–1 of the drop's radius).
    rd: f32,
    /// Extra turn on the way out.
    swirl: f32,
    /// Extra wait before it leaves the drop (0–1).
    wait: f32,
}

/// The dots of an icon, sampled once from its picture.
fn icon_dots(svg: &'static str) -> &'static [IconDot] {
    static C: OnceLock<std::sync::Mutex<std::collections::HashMap<usize, &'static [IconDot]>>> =
        OnceLock::new();
    let mut map = C
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.entry(svg.as_ptr() as usize).or_insert_with(|| {
        let n = 96;
        let mut out = Vec::new();
        let mut seed = 4219u32 ^ (svg.len() as u32).wrapping_mul(2654435761);
        let mut rnd = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        if let Some(img) = crate::icons::rasterize(svg, Color32::WHITE, n as u32) {
            let alpha = |x: usize, y: usize| img.pixels()[y * n + x].a();
            for faint in [false, true] {
                let step = if faint { 1.0 / 22.0 } else { 1.0 / 42.0 };
                let mut y = step / 2.0;
                while y < 1.0 {
                    let mut x = step / 2.0;
                    while x < 1.0 {
                        let jx = x + (rnd() - 0.5) * step * 0.8;
                        let jy = y + (rnd() - 0.5) * step * 0.8;
                        let px = ((jx * n as f32) as usize).min(n - 1);
                        let py = ((jy * n as f32) as usize).min(n - 1);
                        let a = alpha(px, py);
                        // The line is solid; the second tone is faint.
                        let hit = if faint {
                            (25..150).contains(&a)
                        } else {
                            a >= 150
                        };
                        if hit {
                            out.push(IconDot {
                                u: jx,
                                v: jy,
                                faint,
                                size: if faint {
                                    0.7 + rnd() * 0.4
                                } else {
                                    0.85 + rnd() * 0.45
                                },
                                ph: rnd() * TAU,
                                sc: rnd(),
                                rd: rnd().sqrt(),
                                swirl: rnd(),
                                wait: rnd(),
                            });
                        }
                        x += step;
                    }
                    y += step;
                }
            }
        }
        Box::leak(out.into_boxed_slice())
    })
}

/// How big a dot icon is on the open wheel, in points.
const DOT_ICON: f32 = 34.0;

/// The tool icons in dots and the coloured middle. `ti` is how far open
/// (0 folded into the drop, 1 open), `press` the folded drop's press scale.
fn paint_ink_dots(
    p: &Painter,
    c: Pos2,
    ti: f32,
    press: f32,
    view: &WheelView,
    hovered: Option<Part>,
    // The dots make the folded drop (rather than coming out of the cube).
    drop: bool,
) {
    let ctx = p.ctx().clone();
    let tex = crate::inkhome::dot_texture(&ctx);
    let mut dots = crate::inkhome::Dots::new(tex, 6000);
    let accent = centre_colour(&ctx, rgb(view.ink.accent_rgb()));
    let now = ctx.input(|i| i.time) as f32;
    let drop_hover = if hovered == Some(Part::Hub) {
        1.06
    } else {
        1.0
    };
    let drop_r = CLOSED_R * 0.9 * press * drop_hover;
    let mid_r = (INNER_R + RING_R) / 2.0;
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        let svg = crate::icons::tool_svg(tool);
        let a = tool_angle(i);
        let pp = pop(p, Part::Tool(tool), hovered);
        let size = DOT_ICON * (1.0 + 0.1 * pp);
        let mid = c + Vec2::angled(a) * (mid_r + 3.0 * pp);
        let picked = tool == view.tool;
        let hover = hovered == Some(Part::Tool(tool));
        // The icon's move (it starts when the pointer reaches it).
        let pose = if ti > 0.95 {
            crate::icons::pose_for(&ctx, svg, mid, size)
        } else {
            crate::icons::Pose::REST
        };
        let origin = crate::icons::move_for(svg).origin;
        let scatter = pose.t.map_or(0.0, |t| (PI * t).sin() * 0.06);
        if hover {
            ctx.request_repaint();
        }
        for d in icon_dots(svg) {
            if d.u > pose.clip + 0.02 {
                continue;
            }
            let mut l = pose.apply((d.u, d.v), origin);
            l += Vec2::angled(d.ph) * scatter * (d.sc - 0.3);
            if hover {
                let dd = l.length();
                let wv = (dd * 26.0 - now * 9.0).sin() * 0.012;
                l += l / (dd + 0.01) * wv;
            }
            let home = mid + l * size - c;
            let (rh, ah) = (home.length(), home.y.atan2(home.x));
            // Out of the drop, spiralling clockwise into place.
            let wait = i as f32 * 0.04 + d.wait * 0.12;
            let e = soft_back_out(phase(ti, wait, wait + 0.5));
            let ad = ah - (0.7 + d.swirl);
            let rd = d.rd * drop_r;
            let r = rd + (rh - rd) * e;
            let ang = ad + (0.7 + d.swirl) * e.min(1.0);
            let pos = c + Vec2::angled(ang) * r;
            let col = match (d.faint, picked) {
                (true, true) => accent.gamma_multiply(0.85),
                (true, false) => crate::glass::PEN.gamma_multiply(0.42),
                (false, true) => crate::glass::PEN2,
                (false, false) => crate::glass::PEN,
            };
            let z = if d.faint { 1.5 } else { 2.0 }
                * d.size
                * if picked && !d.faint { 1.15 } else { 1.0 };
            let col = if drop {
                col
            } else {
                col.gamma_multiply(phase(ti, 0.0, 0.12))
            };
            dots.add(pos, z * (0.8 + 0.2 * e.clamp(0.0, 1.0)), col);
        }
    }
    // The middle: a round cluster in the colour you last marked with.
    let core = if drop {
        CLOSED_R * 0.45 * press * drop_hover
    } else {
        0.0
    };
    let rc = core
        + (HUB_R
            * if hovered == Some(Part::Hub) {
                1.08
            } else {
                1.0
            }
            - core)
            * ti;
    let mut seed = 77u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for _ in 0..420 {
        let (a, r, z) = (rnd() * TAU, rnd().sqrt(), 1.8 + rnd() * 0.9);
        dots.add(c + Vec2::angled(a) * r * rc, z, accent);
    }
    dots.paint(p);
}

// ----- The folded wheel: a building cube of dots ---
//
// Ported from Shubham's BuildingCube component: a lattice of dots on the
// surface of a cube (5 per edge) drops into place layer by layer while the
// cube turns. Once built it keeps turning (it builds again each time it
// comes back into view).

const CUBE_GRID: usize = 5;
const CUBE_CYCLE: f32 = 3.6;
const CUBE_SCALE: f32 = 0.62;
const CUBE_PITCH: f32 = -0.55;

struct CubeCell {
    p: [f32; 3],
    layer: usize,
    order: f32,
}

fn cube_cells() -> &'static [CubeCell] {
    static C: OnceLock<Vec<CubeCell>> = OnceLock::new();
    C.get_or_init(|| {
        let g = CUBE_GRID;
        let c = |v: usize| v as f32 / (g - 1) as f32 * 2.0 - 1.0;
        let mut list = Vec::new();
        for y in 0..g {
            for z in 0..g {
                for x in 0..g {
                    let surface =
                        x == 0 || y == 0 || z == 0 || x == g - 1 || y == g - 1 || z == g - 1;
                    if surface {
                        list.push(CubeCell {
                            p: [c(x), c(y), c(z)],
                            layer: y,
                            order: (x + z) as f32 / (2 * (g - 1)) as f32,
                        });
                    }
                }
            }
        }
        list
    })
}

/// Turns `v` by pitch (about x), yaw (about y) and roll (about z).
fn rotate3(v: [f32; 3], pitch: f32, yaw: f32, roll: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (x, z) = (v[0] * cy + v[2] * sy, -v[0] * sy + v[2] * cy);
    let (sp, cp) = pitch.sin_cos();
    let (y, z) = (v[1] * cp - z * sp, v[1] * sp + z * cp);
    let (sr, cr) = roll.sin_cos();
    [x * cr - y * sr, x * sr + y * cr, z]
}

/// Perspective onto a square `s` points across centred on `c`: the point,
/// its scale and its depth (0 far, 1 near).
fn project3(q: [f32; 3], c: Pos2, s: f32) -> (Pos2, f32, f32) {
    let f = 3.0 / (3.0 - q[2]);
    let pos = c + Vec2::new(q[0], q[1]) * f * s * 0.42;
    (pos, f, ((q[2] + 1.0) / 2.0).clamp(0.0, 1.0))
}

/// Light colours (yellow) deepened a little so dots in them read on a white
/// page.
fn deepen(ink: Color32) -> Color32 {
    let lum = (0.3 * ink.r() as f32 + 0.59 * ink.g() as f32 + 0.11 * ink.b() as f32) / 255.0;
    if lum > 0.6 {
        let k = 0.6 / lum;
        Color32::from_rgb(
            (ink.r() as f32 * k) as u8,
            (ink.g() as f32 * k) as u8,
            (ink.b() as f32 * k) as u8,
        )
    } else {
        ink
    }
}

/// Dots with a faint dark halo under light ones, so white icons still
/// read over a white page with nothing behind them.
struct HaloDots {
    back: crate::inkhome::Dots,
    front: crate::inkhome::Dots,
}

impl HaloDots {
    fn new(tex: &egui::TextureHandle, n: usize) -> Self {
        HaloDots {
            back: crate::inkhome::Dots::new(tex, n),
            front: crate::inkhome::Dots::new(tex, n),
        }
    }
    fn add(&mut self, at: Pos2, d: f32, col: Color32) {
        if light(col) {
            let a = col.a() as f32 / 255.0;
            self.back
                .add(at, d * 2.2, Color32::from_black_alpha((70.0 * a) as u8));
        }
        self.front.add(at, d, col);
    }
    fn paint(self, p: &Painter) {
        self.back.paint(p);
        self.front.paint(p);
    }
}

fn light(c: Color32) -> bool {
    let a = (c.a() as f32).max(1.0);
    (0.3 * c.r() as f32 + 0.59 * c.g() as f32 + 0.11 * c.b() as f32) / a > 0.6
}

/// Text with a soft dark shadow when it is light (nothing behind it).
fn halo_text(p: &Painter, at: Pos2, text: String, font: FontId, col: Color32) {
    if light(col) {
        for o in [
            Vec2::new(0.0, 1.0),
            Vec2::new(0.8, 0.6),
            Vec2::new(-0.8, 0.6),
        ] {
            p.text(
                at + o,
                Align2::CENTER_CENTER,
                &text,
                font.clone(),
                Color32::from_black_alpha(90),
            );
        }
    }
    p.text(at, Align2::CENTER_CENTER, text, font, col);
}

/// The middle's colour: it follows the colour you mark with, blending
/// over a moment when that changes, with a little swell.
fn centre_colour(ctx: &egui::Context, target: Color32) -> Color32 {
    let id = Id::unique("wheel-centre-colour");
    let now = ctx.input(|i| i.time);
    let (from, to, at) = ctx
        .data(|d| d.get_temp::<(Color32, Color32, f64)>(id))
        .unwrap_or((target, target, 0.0));
    let k = ((now - at) as f32 / 0.45).clamp(0.0, 1.0);
    let shown = lerp_colour(from, to, k * k * (3.0 - 2.0 * k));
    if to != target {
        ctx.data_mut(|d| d.insert_temp(id, (shown, target, now)));
        ctx.request_repaint();
        return shown;
    }
    if k < 1.0 {
        ctx.request_repaint();
    }
    shown
}

/// Where cube dot `i` sits right now on a built cube `s` points across.
fn cube_point(ctx: &egui::Context, c: Pos2, s: f32, i: usize) -> Pos2 {
    let cells = cube_cells();
    let cell = &cells[i % cells.len()];
    let yaw = ctx.input(|x| x.time) as f32 * 0.6 + PI / 4.0;
    let q = [
        cell.p[0] * CUBE_SCALE,
        cell.p[1] * CUBE_SCALE,
        cell.p[2] * CUBE_SCALE,
    ];
    project3(rotate3(q, CUBE_PITCH, yaw, 0.0), c, s).0
}

/// The small buttons on the left arc, drawn in dots like the tools, each
/// with its own move. Their dots come out of the drop (dot circle) or the
/// cube, and go back in when it folds.
#[allow(clippy::too_many_arguments)]
fn paint_dot_buttons(
    p: &Painter,
    c: Pos2,
    k: f32,
    t: f32,
    hide: f32,
    view: &WheelView,
    hovered: Option<Part>,
    press: f32,
) {
    if t <= 0.0 || hide <= 0.0 {
        return;
    }
    let ctx = p.ctx().clone();
    let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    let grid = view.grid();
    let accent = centre_colour(&ctx, rgb(view.ink.accent_rgb()));
    let line = if grid { wc().ink } else { crate::glass::PEN };
    let cube_s = {
        let folded = CLOSED_R * 2.2 * press;
        folded + (46.0 - folded) * ease(t * 1.4)
    };
    let drop_r = CLOSED_R * 0.9 * press;
    let now = ctx.input(|i| i.time) as f32;
    let tex = crate::inkhome::dot_texture(&ctx);
    let mut dots = HaloDots::new(tex, 3000);
    for (i, b) in Button::ALL.into_iter().enumerate() {
        let part = Part::Button(b);
        let enabled = view.part_enabled(part);
        let hover = hovered == Some(part) && enabled;
        let pp = pop(p, part, hovered);
        let bt = phase(t, 0.25 + i as f32 * 0.035, 0.8 + i as f32 * 0.035);
        let bc = c + button_offset(i) * k;
        let on = b == Button::Merge && view.merge;
        let col = if on {
            deepen(accent)
        } else if enabled {
            line
        } else {
            line.gamma_multiply(0.3)
        };
        let svg = crate::icons::button_svg(b);
        let size = 22.0 * (1.0 + 0.15 * pp);
        let pose = if t > 0.95 && enabled {
            crate::icons::pose_for(&ctx, svg, bc, size)
        } else {
            crate::icons::Pose::REST
        };
        let origin = crate::icons::move_for(svg).origin;
        let scatter = pose.t.map_or(0.0, |t| (PI * t).sin() * 0.06);
        if hover {
            ctx.request_repaint();
        }
        for (j, d) in icon_dots(svg).iter().enumerate() {
            if d.u > pose.clip + 0.02 {
                continue;
            }
            let mut l = pose.apply((d.u, d.v), origin);
            l += Vec2::angled(d.ph) * scatter * (d.sc - 0.3);
            if hover {
                let dd = l.length();
                l += l / (dd + 0.01) * (dd * 26.0 - now * 9.0).sin() * 0.012;
            }
            let home = bc + l * size;
            let src = if grid {
                cube_point(&ctx, c, cube_s, j * 7 + i * 13)
            } else {
                c + Vec2::angled(d.ph) * d.rd * drop_r
            };
            let e = ease(phase(bt, d.wait * 0.3, d.wait * 0.3 + 0.7));
            let base = if d.faint {
                col.gamma_multiply(0.4)
            } else {
                col
            };
            let shown = lerp_colour(accent, base, e).gamma_multiply(hide);
            let z = if d.faint { 1.1 } else { 1.45 } * d.size;
            dots.add(src + (home - src) * e, z, shown);
        }
    }
    dots.paint(p);
}

/// The cube opened: its dots fly out and become the eight tool icons in a
/// 3 by 3 grid, and a small cube keeps turning in the middle. Folding, the
/// icons' dots fly back and make the cube again. No outlines: a soft patch
/// keeps them readable. `t` is how far open.
fn paint_grid(p: &Painter, c: Pos2, t: f32, press: f32, view: &WheelView, hovered: Option<Part>) {
    let ctx = p.ctx().clone();
    let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    let accent = centre_colour(&ctx, rgb(view.ink.accent_rgb()));
    let deep = deepen(accent);
    let hub_hover = hovered == Some(Part::Hub);
    let folded = CLOSED_R * 2.2 * press;
    let opened = 46.0 * if hub_hover { 1.08 } else { 1.0 };
    let cube_s = folded + (opened - folded) * ease(t * 1.4);

    if t > 0.0 {
        // The zoom strip above the grid.
        let mut zp = p.clone();
        zp.multiply_opacity(phase(t, 0.5, 1.0));
        let zoom_ink = if view.has_doc {
            wc().ink
        } else {
            wc().disabled
        };
        for (i, part) in ZOOM_PARTS.into_iter().enumerate() {
            let lift = 3.0 * pop(&zp, part, hovered);
            let rect = zoom_rect(i).translate(c.to_vec2() - Vec2::new(0.0, lift));
            let on = hovered == Some(part) && view.has_doc;
            let (text, size) = match part {
                Part::ZoomOut => ("−".to_string(), 16.0),
                Part::ZoomIn => ("+".to_string(), 16.0),
                _ => (format!("{:.0}%", view.zoom * 100.0), 11.0),
            };
            halo_text(
                &zp,
                rect.center(),
                text,
                FontId::proportional(size * if on { 1.2 } else { 1.0 }),
                zoom_ink,
            );
        }
    }

    let tex = crate::inkhome::dot_texture(&ctx);
    let mut dots = HaloDots::new(tex, 6000);
    let line = wc().ink;
    let now = ctx.input(|i| i.time) as f32;
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        let tt = phase(t, 0.04 + i as f32 * 0.04, 0.66 + i as f32 * 0.04);
        if tt <= 0.0 {
            continue;
        }
        let part = Part::Tool(tool);
        let pp = pop(p, part, hovered);
        let picked = tool == view.tool;
        let hover = hovered == Some(part);
        let mid = c + grid_spot(i);
        let size = GRID_TILE * (1.0 + 0.06 * pp);
        let mut lp = p.clone();
        lp.multiply_opacity(phase(tt, 0.7, 1.0));
        halo_text(
            &lp,
            mid + Vec2::new(0.0, size * 0.33),
            tool.label().to_string(),
            FontId::proportional(9.5),
            if picked { deep } else { wc().ink },
        );
        // The icon, in dots, with its little move on hover.
        let svg = crate::icons::tool_svg(tool);
        let isz = 30.0 * (1.0 + 0.1 * pp);
        let at = mid - Vec2::new(0.0, size * 0.09);
        let pose = if t > 0.95 {
            crate::icons::pose_for(&ctx, svg, at, isz)
        } else {
            crate::icons::Pose::REST
        };
        let origin = crate::icons::move_for(svg).origin;
        let scatter = pose.t.map_or(0.0, |t| (PI * t).sin() * 0.06);
        if hover {
            ctx.request_repaint();
        }
        for (j, d) in icon_dots(svg).iter().enumerate() {
            if d.u > pose.clip + 0.02 {
                continue;
            }
            let mut l = pose.apply((d.u, d.v), origin);
            l += Vec2::angled(d.ph) * scatter * (d.sc - 0.3);
            if hover {
                let dd = l.length();
                let wv = (dd * 26.0 - now * 9.0).sin() * 0.012;
                l += l / (dd + 0.01) * wv;
            }
            let home = at + l * isz;
            let e = ease(phase(tt, d.wait * 0.3, d.wait * 0.3 + 0.7));
            // Each dot leaves from (and folds back into) a dot of the cube.
            let src = cube_point(&ctx, c, cube_s, j * 5 + i * 11);
            let col = match (d.faint, picked) {
                (true, true) => deep.gamma_multiply(0.55),
                (true, false) => line.gamma_multiply(0.35),
                (false, true) => deep,
                (false, false) => line,
            };
            // On the way they are in the cube's colour.
            let col = lerp_colour(deep, col, e);
            let z = if d.faint { 1.3 } else { 1.7 } * d.size;
            // Curve a little on the way, so they stream rather than slide.
            let mid_way = (src + (home - src) * 0.5) + (home - src).rot90() * 0.18;
            let a = src + (mid_way - src) * e;
            let b = mid_way + (home - mid_way) * e;
            dots.add(a + (b - a) * e, z, col);
        }
    }
    // The cube thins out while its dots are away and gathers again small
    // in the middle (and the other way round when it folds).
    let fade = 1.0 - 0.9 * (PI * t.clamp(0.0, 1.0)).sin();
    paint_building_cube(p, c, cube_s, accent, hub_hover, fade);
    dots.paint(p);
}

fn lerp_colour(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_premultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

/// The building cube, `s` points across, in `ink`.
fn paint_building_cube(p: &Painter, c: Pos2, s: f32, ink: Color32, hover: bool, fade: f32) {
    let ctx = p.ctx();
    let now = ctx.input(|i| i.time);
    let time = now as f32;
    ctx.request_repaint();
    let ease = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    // Builds when it first shows (or shows again after a while), then
    // stays built and keeps turning.
    let id = Id::unique("building-cube");
    let (start, last) = ctx
        .data(|d| d.get_temp::<(f64, f64)>(id))
        .unwrap_or((now, now));
    let start = if now - last > 0.3 { now } else { start };
    ctx.data_mut(|d| d.insert_temp(id, (start, now)));
    let t = ((now - start) as f32 / CUBE_CYCLE).min(1.0);
    let yaw = time * 0.6 + PI / 4.0;
    let r = (s / 30.0).max(1.0) * if hover { 1.2 } else { 1.0 };
    let ink = deepen(ink);
    let mut drawn: Vec<(Pos2, f32, f32, f32)> = cube_cells()
        .iter()
        .map(|cell| {
            let start = cell.layer as f32 / CUBE_GRID as f32 * 0.62 + cell.order * 0.1;
            let k = ease((t - start) / 0.14);
            // Each dot drops into place from above its slot.
            let placed = [
                cell.p[0] * CUBE_SCALE,
                cell.p[1] * CUBE_SCALE + (1.0 - k) * 0.7,
                cell.p[2] * CUBE_SCALE,
            ];
            let (pos, scale, depth) = project3(rotate3(placed, CUBE_PITCH, yaw, 0.0), c, s);
            (pos, scale, depth, k)
        })
        .collect();
    // Back to front, so nearer dots draw over farther ones.
    drawn.sort_by(|a, b| a.2.total_cmp(&b.2));
    let tex = crate::inkhome::dot_texture(ctx);
    let mut dots = crate::inkhome::Dots::new(tex, drawn.len());
    for (pos, scale, depth, k) in drawn {
        let alpha = (k * (0.45 + depth * 0.55) * if hover { 1.2 } else { 1.0 }).min(1.0);
        dots.add(pos, 2.0 * r * scale, ink.gamma_multiply(alpha * fade));
    }
    dots.paint(p);
}

/// The folded wheel: a reactor-style disc (an original drawing in the
/// style of a 3D-printed reactor): a thick dark ring, light panels split by
/// dark struts, a large inverted triangle with a small one inside it, and
/// that inner triangle glowing in the colour last marked with.
///
/// `open` (0 folded, 1 open) turns the whole frame a third of a turn and
/// spreads it out for the opening animation; `scale` makes it give under a
/// press and lift while dragged.
fn paint_reactor(p: &Painter, c: Pos2, open: f32, scale: f32, ink: Ink, hover: bool) {
    let accent = rgb(ink.accent_rgb());
    let r = CLOSED_R * scale * (1.0 + open * 0.55);
    // Glow round the disc, in the colour.
    for k in 0..9 {
        let f = 1.0 - k as f32 / 9.0;
        p.circle_stroke(
            c,
            r + 1.0 + k as f32 * 1.4,
            Stroke::new(1.6, accent.gamma_multiply(0.2 * f * f)),
        );
    }
    shadow(p, c + Vec2::new(0.0, (scale - 1.0).max(0.0) * 40.0), r);
    // The disc itself is a vector icon (assets/icons/reactor.svg), drawn
    // sharp at its exact size; it turns a third of a turn as it opens.
    if !crate::icons::paint_turned(
        p,
        crate::icons::REACTOR,
        c,
        r * 2.0,
        accent,
        open * TAU / 3.0,
    ) {
        p.circle_filled(c, r, Color32::from_rgb(0x22, 0x24, 0x2a));
        p.circle_filled(c, r * 0.45, accent);
    }
    if hover {
        p.circle_stroke(c, r + 2.0, Stroke::new(2.0, accent));
    }
}

/// A value that follows `target` like a spring (a little overshoot), kept
/// between frames. Asks for repaints until it settles.
fn spring(ctx: &egui::Context, id: Id, target: f32, stiffness: f32, damping: f32) -> f32 {
    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
    let (mut x, mut v) = ctx
        .data(|d| d.get_temp::<(f32, f32)>(id))
        .unwrap_or((target, 0.0));
    // Small steps keep a stiff spring steady even when a frame is slow.
    let steps = (dt / (1.0 / 480.0)).ceil().max(1.0);
    let h = dt / steps;
    for _ in 0..steps as usize {
        let a = stiffness * (target - x) - damping * v;
        v += a * h;
        x += v * h;
    }
    if (target - x).abs() < 0.0005 && v.abs() < 0.001 {
        x = target;
        v = 0.0;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v)));
    x
}

/// Where the wheel is drawn: it trails behind the pointer a little when
/// dragged and settles with a small wobble, so moving it feels physical.
fn trailing(ctx: &egui::Context, id: Id, target: Pos2, snap: bool) -> Pos2 {
    if snap {
        ctx.data_mut(|d| d.insert_temp(id, (target, Vec2::ZERO)));
        return target;
    }
    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
    let (mut x, mut v) = ctx
        .data(|d| d.get_temp::<(Pos2, Vec2)>(id))
        .unwrap_or((target, Vec2::ZERO));
    let steps = (dt / (1.0 / 480.0)).ceil().max(1.0);
    let h = dt / steps;
    for _ in 0..steps as usize {
        let a = (target - x) * 320.0 - v * 26.0;
        v += a * h;
        x += v * h;
    }
    if (target - x).length() < 0.2 && v.length() < 1.0 {
        x = target;
        v = Vec2::ZERO;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v)));
    x
}

fn shadow_rect(painter: &Painter, rect: Rect) {
    if wc().hard_shadow {
        painter.rect_filled(
            rect.translate(Vec2::new(3.0, 3.0)),
            CornerRadius::same(4),
            crate::glass::INK,
        );
        return;
    }
    let s = Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(45),
    };
    painter.add(s.as_shape(rect, CornerRadius::same(4)));
}

/// Black or white, whichever reads better on `c`.
fn text_on(c: [u8; 3]) -> Color32 {
    let lum = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    if lum > 150.0 {
        Color32::from_black_alpha(150)
    } else {
        Color32::from_white_alpha(200)
    }
}

/// Text centred at `at`, turned to run along angle `a` (kept the right way
/// up).
fn turned_text(p: &Painter, at: Pos2, a: f32, text: &str, size: f32, colour: Color32) {
    let a = if a.cos() < 0.0 { a + PI } else { a };
    let galley = p.layout_no_wrap(text.to_string(), FontId::proportional(size), colour);
    let s = galley.size();
    let pos = at - Vec2::angled(a) * (s.x / 2.0) - Vec2::angled(a + PI / 2.0) * (s.y / 2.0);
    p.add(egui::epaint::TextShape::new(pos, galley, colour).with_angle(a));
}

/// The colour layer: a light disc that grows out of the wheel, the dark
/// band of priority colours and greys sweeping round it, and colour tiles
/// that fly out from the wheel and settle in ragged columns.
fn paint_layer(p: &Painter, c: Pos2, tp: f32, turn: f32, ink: Ink, hovered: Option<Part>) {
    let grow = egui::emath::easing::cubic_out(phase(tp, 0.0, 0.55));
    let mut lp = p.clone();
    lp.multiply_opacity(phase(tp, 0.0, 0.25));
    let disc_r = RING_R + (DISC_R - RING_R) * grow;
    shadow(&lp, c, disc_r);
    lp.circle(c, disc_r, wc().layer, Stroke::new(1.0, wc().line));
    lp.circle_stroke(c, disc_r - 1.5, Stroke::new(wc().outline, wc().rim));

    // The band's dark backing sweeps open both ways from the top.
    let sweep = egui::emath::easing::cubic_out(phase(tp, 0.08, 0.5));
    if sweep > 0.0 {
        sector(
            &lp,
            c,
            (BAND_IN - 2.0, BAND_OUT + 2.0),
            (-PI / 2.0 - PI * sweep, -PI / 2.0 + PI * sweep),
            wc().band,
            Stroke::NONE,
        );
    }

    for (i, cell) in cells().iter().enumerate() {
        let local = ((tp - cell.delay) / 0.4).clamp(0.0, 1.0);
        if local <= 0.0 {
            continue;
        }
        let is_hover = hovered == Some(Part::Swatch(i));
        let chosen = cell.ink == ink;
        let mut cp = lp.clone();
        if cell.band {
            let s = egui::emath::easing::cubic_out(local);
            let gap = if matches!(cell.ink, Ink::Priority(_)) {
                0.012
            } else {
                0.004
            };
            let a = cell.a + turn;
            let half = cell.half - gap;
            let (r0, r1) = (cell.r0 + 1.0, cell.r0 + 1.0 + (cell.r1 - cell.r0 - 2.0) * s);
            let lift = if chosen { 4.0 } else { 0.0 } + 6.0 * pop(&cp, Part::Swatch(i), hovered);
            let stroke = if chosen {
                Stroke::new(2.0, Color32::WHITE)
            } else {
                Stroke::NONE
            };
            match cell.ink {
                Ink::Priority(pr) => {
                    sector(
                        &cp,
                        c,
                        (r0, r1 + lift),
                        (a - half, a + half),
                        rgb(pr.fill_rgb()),
                        stroke,
                    );
                    sector(
                        &cp,
                        c,
                        (r1 + lift - 5.0 * s, r1 + lift),
                        (a - half, a + half),
                        rgb(pr.accent_rgb()),
                        Stroke::NONE,
                    );
                    if s > 0.8 {
                        cp.text(
                            c + Vec2::angled(a) * ((r0 + r1 + lift - 5.0) / 2.0),
                            Align2::CENTER_CENTER,
                            &cell.label,
                            FontId::proportional(13.0),
                            wc().ink,
                        );
                    }
                }
                Ink::Custom(col) => {
                    sector(
                        &cp,
                        c,
                        (r0, r1 + lift),
                        (a - half, a + half),
                        rgb(col),
                        stroke,
                    );
                    if s > 0.8 && (cell.label == "White" || cell.label == "Black") {
                        turned_text(
                            &cp,
                            c + Vec2::angled(a) * ((r0 + r1) / 2.0),
                            a + PI / 2.0,
                            &cell.label,
                            8.0,
                            text_on(col),
                        );
                    }
                }
            }
            continue;
        }
        // A tile: flies out from the band with a slight swirl, grows and
        // lands with a small overshoot.
        let e = soft_back_out(local);
        let mid_final = (cell.r0 + cell.r1) / 2.0;
        let mut mid = BAND_OUT + (mid_final - BAND_OUT) * e;
        let a = cell.a + turn + (1.0 - e) * (jitter(i as u32 * 31 + 7) - 0.5) * 0.7;
        let scale = 0.45 + 0.55 * egui::emath::easing::cubic_out(local);
        cp.multiply_opacity(phase(local, 0.0, 0.35));
        let pp = pop(&cp, Part::Swatch(i), hovered);
        let (stroke, lift) = if is_hover || chosen {
            (Stroke::new(1.5, wc().ink), 4.0 + 3.0 * pp)
        } else {
            (Stroke::NONE, 3.0 * pp)
        };
        mid += lift;
        let hh = TILE_H / 2.0 * scale;
        let half = (cell.half - 0.006) * scale;
        let col = cell.ink.fill_rgb();
        sector(
            &cp,
            c,
            (mid - hh, mid + hh),
            (a - half, a + half),
            rgb(col),
            stroke,
        );
        if local >= 1.0 {
            turned_text(
                &cp,
                c + Vec2::angled(a) * mid,
                a,
                &cell.label,
                7.0,
                text_on(col),
            );
        }
    }

    // Inside the disc: the chosen colour and a hint.
    let info = phase(tp, 0.45, 0.85);
    if info > 0.0 {
        let mut ip = lp.clone();
        ip.multiply_opacity(info);
        let at = c + Vec2::new((RING_R + DISC_R) / 2.0 + 6.0, -8.0);
        ip.circle(
            at,
            15.0,
            rgb(ink.fill_rgb()),
            Stroke::new(2.0, rgb(ink.accent_rgb())),
        );
        let name = match ink {
            Ink::Priority(pr) => pr.label().to_string(),
            Ink::Custom(col) => format!("#{:02X}{:02X}{:02X}", col[0], col[1], col[2]),
        };
        ip.text(
            at + Vec2::new(0.0, 24.0),
            Align2::CENTER_TOP,
            name,
            FontId::proportional(11.0),
            wc().ink,
        );
        ip.text(
            c + Vec2::new(0.0, (RING_R + DISC_R) / 2.0 + 8.0),
            Align2::CENTER_CENTER,
            "Drag to turn · tap a colour",
            FontId::proportional(10.5),
            wc().muted,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(deg: f32, r: f32) -> Vec2 {
        Vec2::angled(deg.to_radians()) * r
    }

    fn hit_open(v: Vec2) -> Option<Part> {
        hit(v, true, false, 0.0)
    }

    #[test]
    fn closed_wheel_is_just_the_hub() {
        assert_eq!(hit(Vec2::ZERO, false, false, 0.0), Some(Part::Hub));
        assert_eq!(
            hit(at(30.0, CLOSED_R - 1.0), false, false, 0.0),
            Some(Part::Hub)
        );
        assert_eq!(hit(at(30.0, CLOSED_R + 2.0), false, false, 0.0), None);
    }

    #[test]
    fn inner_disc_has_zoom_controls() {
        let r = (HUB_R + INNER_R) / 2.0;
        assert_eq!(hit_open(at(-90.0, r)), Some(Part::ZoomReset)); // top
        assert_eq!(hit_open(at(0.0, r)), Some(Part::ZoomIn)); // right
        assert_eq!(hit_open(at(180.0, r)), Some(Part::ZoomOut)); // left
        assert_eq!(hit_open(at(90.0, r)), Some(Part::Body)); // bottom
        assert_eq!(hit_open(at(45.0, HUB_R - 1.0)), Some(Part::Hub));
    }

    #[test]
    fn tools_go_clockwise_from_the_top() {
        let r = (INNER_R + RING_R) / 2.0;
        let half = 360.0 / Tool::ALL.len() as f32 / 2.0;
        for (i, tool) in Tool::ALL.into_iter().enumerate() {
            let deg = tool_angle(i).to_degrees();
            assert_eq!(hit_open(at(deg, r)), Some(Part::Tool(tool)), "{tool:?}");
            assert_eq!(hit_open(at(deg - half + 2.0, r)), Some(Part::Tool(tool)));
            assert_eq!(hit_open(at(deg + half - 2.0, r)), Some(Part::Tool(tool)));
        }
        assert_eq!(hit_open(at(-90.0, r)), Some(Part::Tool(Tool::Cursor)));
    }

    #[test]
    fn colour_strip_sits_under_the_wheel() {
        for (i, p) in Priority::ALL.into_iter().enumerate() {
            let v = chip_rect(i).center().to_vec2();
            assert_eq!(hit_open(v), Some(Part::Colour(p)), "{p:?}");
        }
        assert_eq!(hit_open(chip_rect(4).center().to_vec2()), Some(Part::More));
        // Left to right, below the ring.
        assert!(chip_rect(0).center().x < chip_rect(3).center().x);
        assert!(chip_rect(0).top() > RING_R);
        // Clear of the buttons and inside the wheel's reach.
        for i in 0..CHIPS {
            let r = chip_rect(i);
            for corner in [r.left_bottom(), r.right_bottom()] {
                assert!(corner.to_vec2().length() < reach(true, false));
            }
            for b in 0..Button::ALL.len() {
                let d = (r.center().to_vec2() - button_offset(b)).length();
                assert!(d > BUTTON_R + CHIP_W / 2.0, "chip {i} near button {b}");
            }
        }
    }

    #[test]
    fn opens_beside_the_pointer_and_stays_in_the_window() {
        let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 860.0));
        for grid in [false, true] {
            for at in [
                Pos2::new(400.0, 300.0),
                Pos2::new(1200.0, 300.0),
                Pos2::new(400.0, 800.0),
                Pos2::new(1250.0, 840.0),
            ] {
                let want = beside(at, window, grid);
                let (c, left) = keep_open_in(want, window);
                // Nothing of it under the pointer.
                let v = at - c;
                assert!(v.length() > RING_R + 15.0, "{at:?} {c:?}");
                assert!(hit_styled(v, true, false, 0.0, grid).is_none(), "{at:?}");
                // The buttons stay on the right.
                assert!(!left, "{at:?} {c:?}");
            }
        }
        let c = beside(Pos2::new(400.0, 300.0), window, true);
        assert!(c.x > 400.0 && c.y > 300.0);
    }

    #[test]
    fn buttons_only_when_the_colour_layer_is_closed() {
        for (i, b) in Button::ALL.into_iter().enumerate() {
            assert_eq!(hit_open(button_offset(i)), Some(Part::Button(b)));
            // Under the open layer they are part of its disc.
            assert_eq!(hit(button_offset(i), true, true, 0.0), Some(Part::Layer));
        }
        assert_eq!(hit_open(at(0.0, BUTTON_ORBIT)), None);
    }

    #[test]
    fn colour_layer_has_priorities_greys_and_tiles() {
        let all = cells();
        // The band starts with P1–P4 at the top, P1 left of P2.
        let band_mid = (BAND_IN + BAND_OUT) / 2.0;
        for (i, p) in Priority::ALL.into_iter().enumerate() {
            assert_eq!(all[i].ink, Ink::Priority(p));
        }
        assert_eq!(
            hit(at(-91.0, band_mid), true, true, 0.0),
            Some(Part::Swatch(1))
        );
        assert_eq!(
            hit(at(-89.0, band_mid), true, true, 0.0),
            Some(Part::Swatch(2))
        );
        // Then 24 greys, white to black.
        assert_eq!(all[4].ink, Ink::Custom([255, 255, 255]));
        assert_eq!(all[4 + GREYS - 1].ink, Ink::Custom([0, 0, 0]));
        // Every tile column has 4 to 8 tiles; every tile is reachable.
        let tiles = &all[4 + GREYS..];
        assert!(tiles.len() >= COLUMNS * 4 && tiles.len() <= COLUMNS * MAX_TILES);
        for (j, cell) in tiles.iter().enumerate() {
            let v = Vec2::angled(cell.a) * ((cell.r0 + cell.r1) / 2.0);
            assert_eq!(
                hit(v, true, true, 0.0),
                Some(Part::Swatch(4 + GREYS + j)),
                "{}",
                cell.label
            );
            assert!(matches!(cell.ink, Ink::Custom(_)));
        }
        // Inside the disc but off the wheel: the layer itself.
        assert_eq!(hit(at(0.0, 180.0), true, true, 0.0), Some(Part::Layer));
        // Far outside: nothing.
        assert_eq!(hit(at(0.0, LAYER_OUT + 5.0), true, true, 0.0), None);
    }

    #[test]
    fn turning_the_layer_moves_the_colours() {
        let band_mid = (BAND_IN + BAND_OUT) / 2.0;
        let p1 = cells()[0].a;
        let turn = 1.0;
        let v = Vec2::angled(p1 + turn) * band_mid;
        assert_eq!(hit(v, true, true, turn), Some(Part::Swatch(0)));
        assert_ne!(hit(v, true, true, 0.0), Some(Part::Swatch(0)));
    }

    #[test]
    fn resting_on_tools_and_colours_picks_them_but_not_buttons() {
        let view = WheelView {
            has_doc: true,
            zoom: 1.0,
            ink: Ink::Priority(Priority::P1),
            tool: Tool::Highlight,
            can_copy: true,
            can_undo: true,
            can_redo: true,
            merge: false,
            fav_stamps: Vec::new(),
            fav_stickers: Vec::new(),
            style: Default::default(),
        };
        assert!(matches!(
            hover_pick(Part::Tool(Tool::Pen), &view),
            Some(Action::Tool(Tool::Pen))
        ));
        // Already chosen: nothing to do.
        assert!(hover_pick(Part::Tool(Tool::Highlight), &view).is_none());
        assert!(hover_pick(Part::Colour(Priority::P1), &view).is_none());
        assert!(matches!(
            hover_pick(Part::Colour(Priority::P3), &view),
            Some(Action::Ink(Ink::Priority(Priority::P3)))
        ));
        for b in Button::ALL {
            assert!(hover_pick(Part::Button(b), &view).is_none());
        }
        assert!(hover_pick(Part::Hub, &view).is_none());
    }

    #[test]
    fn sticker_rings_sit_apart_from_the_wheel() {
        // The clear gap between the wheel and the stamps.
        assert_eq!(hit_stickers(at(0.0, RING_R + 20.0), 4, 5, 0.0), None);
        assert_eq!(hit_stickers(at(0.0, 10.0), 4, 5, 0.0), Some(Part::Hub));
        // Stamps inside, the first at the top.
        let mid = (STAMP_IN + STAMP_OUT) / 2.0;
        assert_eq!(
            hit_stickers(at(270.0, mid), 4, 5, 0.0),
            Some(Part::Stamp(0))
        );
        assert_eq!(hit_stickers(at(0.0, mid), 4, 5, 0.0), Some(Part::Stamp(1)));
        // Stickers outside: the tray tile at the top, then favourites.
        let mid = (STICK_IN + STICK_OUT) / 2.0;
        assert_eq!(hit_stickers(at(270.0, mid), 4, 5, 0.0), Some(Part::Library));
        assert_eq!(
            hit_stickers(at(330.0, mid), 4, 5, 0.0),
            Some(Part::FavSticker(0))
        );
        assert_eq!(hit_stickers(at(0.0, STICK_OUT + 20.0), 4, 5, 0.0), None);
    }

    #[test]
    fn grid_has_the_cube_in_the_middle_and_tools_round_it() {
        let h = |v: Vec2| hit_styled(v, true, false, 0.0, true);
        assert_eq!(h(Vec2::ZERO), Some(Part::Hub));
        for (i, tool) in Tool::ALL.into_iter().enumerate() {
            assert_eq!(h(grid_spot(i)), Some(Part::Tool(tool)));
        }
        assert_eq!(h(Vec2::new(0.0, -CHIP_Y)), Some(Part::ZoomReset));
        assert_eq!(
            h(Vec2::new(0.0, CHIP_Y)),
            Some(Part::Colour(Priority::ALL[2]))
        );
        // Folded, it is still just the cube.
        assert_eq!(
            hit_styled(Vec2::ZERO, false, false, 0.0, true),
            Some(Part::Hub)
        );
    }

    #[test]
    fn angle_diff_wraps() {
        assert!((angle_diff(0.1, TAU - 0.1) - 0.2).abs() < 1e-5);
        assert!((angle_diff(TAU - 0.1, 0.1) + 0.2).abs() < 1e-5);
    }

    #[test]
    fn hsl_matches_known_colours() {
        assert_eq!(hsl(0.0, 1.0, 0.5), [255, 0, 0]);
        assert_eq!(hsl(120.0, 1.0, 0.5), [0, 255, 0]);
        assert_eq!(hsl(240.0, 1.0, 0.5), [0, 0, 255]);
        assert_eq!(hsl(0.0, 0.0, 1.0), [255, 255, 255]);
    }

    #[test]
    fn wheel_is_kept_inside_the_window() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let c = clamp_center(Pos2::new(-50.0, 700.0), 100.0, bounds);
        assert_eq!(c, Pos2::new(106.0, 494.0));
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        assert_eq!(
            clamp_center(Pos2::new(0.0, 0.0), 100.0, tiny),
            Pos2::new(50.0, 50.0)
        );
    }
}
