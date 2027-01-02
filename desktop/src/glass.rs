//! The look of the app: frosted glass panels floating over a soft, colourful
//! backdrop, like macOS (Liquid Glass) and iPadOS. Panels are rounded and
//! inset from the window edges, see-through, with a bright rim along their
//! edge and a soft shadow under them. Works in light and dark mode.

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Mesh, Painter, Pos2, Rect, Shadow, Shape, Stroke, Theme,
    Vec2, epaint::Vertex,
};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU8, Ordering};

/// The app's themes. More can be added here: each one is a [`Look`] for
/// light and dark mode and a [`WheelColours`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeName {
    /// Clear glass: see-through panels and wheel.
    #[default]
    Glass,
    /// Frosted glass: milkier panels, a white wheel.
    Frosted,
    /// Solid panels, no backdrop.
    Classic,
    /// Anime/comic: a red-to-yellow sunburst, thick black ink outlines,
    /// hard comic shadows and Bangers lettering.
    Shonen,
    /// Ink and paper: cobalt pen ink on cream paper (always light), and a
    /// tool wheel made of ink-dot blots.
    Ink,
    /// A black, matte interface (always dark) round white pages.
    Matte,
}

impl ThemeName {
    pub const ALL: [ThemeName; 6] = [
        ThemeName::Glass,
        ThemeName::Frosted,
        ThemeName::Classic,
        ThemeName::Shonen,
        ThemeName::Ink,
        ThemeName::Matte,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeName::Glass => "Glass",
            ThemeName::Frosted => "Frosted glass",
            ThemeName::Classic => "Classic",
            ThemeName::Shonen => "Shōnen Burst",
            ThemeName::Ink => "Ink and paper",
            ThemeName::Matte => "Matte black",
        }
    }

    fn index(self) -> u8 {
        self as u8
    }

    fn from_index(i: u8) -> Self {
        Self::ALL.get(i as usize).copied().unwrap_or_default()
    }
}

/// The colours behind Glass and Frosted glass in light mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tint {
    #[default]
    WhiteRed,
    Rose,
    Sunrise,
    Ice,
    Pearl,
    /// The first one: blue, lilac, mint and peach.
    Mixed,
}

/// A wash of colour: top and bottom, soft blobs on it (place and radius as
/// fractions of the window, colour), the edge of panes, and the fill of the
/// bar over selected text.
struct Wash {
    top: [u8; 3],
    bottom: [u8; 3],
    blobs: [([f32; 2], f32, [u8; 3]); 5],
    rim: [u8; 4],
    bar: [u8; 3],
}

impl Tint {
    pub const ALL: [Tint; 6] = [
        Tint::WhiteRed,
        Tint::Rose,
        Tint::Sunrise,
        Tint::Ice,
        Tint::Pearl,
        Tint::Mixed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tint::WhiteRed => "White and red",
            Tint::Rose => "Rose",
            Tint::Sunrise => "Sunrise",
            Tint::Ice => "Ice blue",
            Tint::Pearl => "Pearl",
            Tint::Mixed => "Mixed",
        }
    }

    fn wash(self) -> Wash {
        match self {
            Tint::WhiteRed => Wash {
                top: [255, 255, 255],
                bottom: [255, 241, 240],
                blobs: [
                    ([0.02, 0.90], 0.60, [255, 92, 98]),
                    ([0.97, 0.06], 0.50, [255, 128, 128]),
                    ([0.55, 0.50], 0.50, [255, 255, 255]),
                    ([0.10, 0.10], 0.40, [255, 232, 230]),
                    ([0.98, 0.85], 0.35, [255, 196, 192]),
                ],
                rim: [0xf0, 0xb4, 0xb4, 255],
                bar: [0xff, 0xf0, 0xef],
            },
            Tint::Rose => Wash {
                top: [255, 246, 248],
                bottom: [253, 234, 241],
                blobs: [
                    ([0.05, 0.10], 0.55, [255, 176, 196]),
                    ([0.90, 0.08], 0.50, [255, 214, 224]),
                    ([0.55, 0.90], 0.60, [248, 170, 200]),
                    ([0.02, 0.85], 0.45, [255, 206, 206]),
                    ([0.95, 0.72], 0.45, [240, 186, 216]),
                ],
                rim: [0xec, 0xb5, 0xc8, 255],
                bar: [0xff, 0xf0, 0xf5],
            },
            Tint::Sunrise => Wash {
                top: [255, 250, 243],
                bottom: [255, 240, 234],
                blobs: [
                    ([0.08, 0.10], 0.55, [255, 214, 160]),
                    ([0.90, 0.06], 0.50, [255, 190, 170]),
                    ([0.55, 0.92], 0.60, [255, 150, 140]),
                    ([0.02, 0.85], 0.45, [255, 122, 120]),
                    ([0.95, 0.70], 0.45, [255, 206, 170]),
                ],
                rim: [0xf0, 0xbd, 0xa6, 255],
                bar: [0xff, 0xf3, 0xea],
            },
            Tint::Ice => Wash {
                top: [250, 253, 255],
                bottom: [234, 243, 255],
                blobs: [
                    ([0.08, 0.10], 0.55, [150, 196, 255]),
                    ([0.90, 0.08], 0.50, [206, 228, 255]),
                    ([0.55, 0.90], 0.60, [168, 210, 255]),
                    ([0.02, 0.85], 0.45, [190, 216, 255]),
                    ([0.95, 0.70], 0.45, [140, 188, 255]),
                ],
                rim: [0xaa, 0xc8, 0xee, 255],
                bar: [0xef, 0xf6, 0xff],
            },
            Tint::Pearl => Wash {
                top: [251, 251, 252],
                bottom: [240, 239, 241],
                blobs: [
                    ([0.08, 0.10], 0.55, [222, 226, 234]),
                    ([0.90, 0.08], 0.50, [246, 226, 226]),
                    ([0.55, 0.90], 0.60, [214, 216, 224]),
                    ([0.02, 0.85], 0.45, [238, 218, 216]),
                    ([0.95, 0.70], 0.45, [226, 228, 236]),
                ],
                rim: [0xc9, 0xca, 0xd2, 255],
                bar: [0xf6, 0xf5, 0xf7],
            },
            Tint::Mixed => Wash {
                top: [232, 238, 250],
                bottom: [244, 236, 246],
                blobs: [
                    ([0.10, 0.12], 0.55, [140, 180, 255]),
                    ([0.88, 0.08], 0.50, [205, 170, 255]),
                    ([0.55, 0.90], 0.60, [150, 225, 215]),
                    ([0.02, 0.85], 0.45, [255, 195, 170]),
                    ([0.95, 0.70], 0.45, [170, 200, 255]),
                ],
                rim: [255, 255, 255, 235],
                bar: [0xfa, 0xfa, 0xfd],
            },
        }
    }

    /// A small picture of it, to choose by.
    pub fn swatch(self, painter: &Painter, rect: Rect) {
        let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        paint_wash(&p, rect, &self.wash(), 120);
    }
}

static TINT: AtomicU8 = AtomicU8::new(0);

pub fn set_tint(tint: Tint) {
    TINT.store(tint as u8, Ordering::Relaxed);
}

fn tint() -> Tint {
    let i = TINT.load(Ordering::Relaxed) as usize;
    Tint::ALL.get(i).copied().unwrap_or_default()
}

/// Whether the theme in use shows the chosen [`Tint`].
pub fn tinted(theme: ThemeName, dark: bool) -> bool {
    !dark && matches!(theme, ThemeName::Glass | ThemeName::Frosted)
}

/// The fill and edge of the bar over selected text.
pub fn bar_colours(dark: bool) -> (Color32, Stroke) {
    let (theme, _) = current();
    if tinted(theme, dark) {
        let w = tint().wash();
        let [r, g, b] = w.bar;
        // White edges don't show against a white page.
        let edge = if tint() == Tint::Mixed {
            Color32::from_rgb(0xcf, 0xd4, 0xe6)
        } else {
            rim(dark).color
        };
        return (Color32::from_rgb(r, g, b), Stroke::new(1.0, edge));
    }
    let look = look_for(theme, dark);
    let fill = match (theme, dark) {
        (ThemeName::Ink, _) => SHEET,
        (ThemeName::Matte, _) => MATTE_CARD,
        (ThemeName::Shonen, false) | (ThemeName::Classic, false) => Color32::WHITE,
        (ThemeName::Shonen, true) => Color32::from_rgb(42, 34, 36),
        _ => Color32::from_rgb(0x2b, 0x2e, 0x3a),
    };
    (fill, look.rim)
}

pub fn bar_frame(dark: bool, round: u8) -> egui::Frame {
    let (fill, edge) = bar_colours(dark);
    let shadow = match current().0 {
        ThemeName::Ink => Shadow::NONE,
        ThemeName::Shonen => hard_shadow(4, 4),
        _ => Shadow {
            offset: [0, 5],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 120 } else { 45 }),
        },
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(edge)
        .shadow(shadow)
        .corner_radius(CornerRadius::same(if comic() { 5 } else { round }))
        .inner_margin(Margin::symmetric(7, 5))
}

/// The theme and light/dark mode in use this frame (the wheel reads it).
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_current(theme: ThemeName, dark: bool) {
    CURRENT.store(theme.index() | (u8::from(dark) << 4), Ordering::Relaxed);
}

pub fn current() -> (ThemeName, bool) {
    let v = CURRENT.load(Ordering::Relaxed);
    (ThemeName::from_index(v & 0x0f), v & 0x10 != 0)
}

/// The system blue, as on macOS (comic red in Shōnen Burst).
pub fn accent(dark: bool) -> Color32 {
    if comic() {
        return COMIC_RED;
    }
    if ink() {
        return PEN;
    }
    if dark {
        Color32::from_rgb(0x0a, 0x84, 0xff)
    } else {
        Color32::from_rgb(0x00, 0x7a, 0xff)
    }
}

/// The comic theme is in use.
pub fn comic() -> bool {
    current().0 == ThemeName::Shonen
}

/// The ink and paper theme is in use.
pub fn ink() -> bool {
    current().0 == ThemeName::Ink
}

/// Ink and paper: cobalt pen ink, a darker ink, and cream paper.
pub const PEN: Color32 = Color32::from_rgb(0x27, 0x43, 0xa8);
pub const PEN2: Color32 = Color32::from_rgb(0x1b, 0x25, 0x50);
pub const PAPER: Color32 = Color32::from_rgb(0xf9, 0xf2, 0xe3);
pub const SHEET: Color32 = Color32::from_rgb(0xfd, 0xf8, 0xec);

/// Matte black: panels, cards on them, and their edges.
const MATTE: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0c);
const MATTE_CARD: Color32 = Color32::from_rgb(0x15, 0x15, 0x14);
const MATTE_LINE: Color32 = Color32::from_rgb(0x2e, 0x2d, 0x2b);

/// Comic ink, red and yellow.
pub const INK: Color32 = Color32::from_rgb(17, 17, 17);
pub const COMIC_RED: Color32 = Color32::from_rgb(226, 32, 32);
pub const COMIC_YELLOW: Color32 = Color32::from_rgb(255, 214, 0);
/// Outlines in dark mode.
pub const NIGHT_INK: Color32 = Color32::from_rgb(255, 196, 0);

/// A hard comic shadow: solid ink, offset down and right, no blur.
pub fn hard_shadow(dx: i8, dy: i8) -> Shadow {
    Shadow {
        offset: [dx, dy],
        blur: 0,
        spread: 0,
        color: INK,
    }
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// How panels look in a theme.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub dark: bool,
    /// A soft wash of colour behind everything (else a plain colour).
    pub backdrop: bool,
    /// Panels (notes, footer).
    pub fill: Color32,
    /// Cards on a panel (notes), and the selected one.
    pub inner: Color32,
    pub inner_raised: Color32,
    /// The bright edge of a pane.
    pub rim: Stroke,
    pub shadow: Shadow,
    /// Strength of the light sheen along a panel's top (0: none).
    pub sheen: u8,
}

pub fn look() -> Look {
    let (t, dark) = current();
    look_for(t, dark)
}

pub fn look_for(theme: ThemeName, dark: bool) -> Look {
    let shadow = |a_dark: u8, a_light: u8| Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: if dark {
            Color32::from_black_alpha(a_dark)
        } else {
            rgba(40, 50, 90, a_light)
        },
    };
    match (theme, dark) {
        // Always light: cream sheets with one pen outline, no shadow.
        (ThemeName::Ink, _) => Look {
            dark: false,
            backdrop: true,
            fill: rgba(0xfd, 0xf8, 0xec, 240),
            inner: rgba(255, 252, 243, 235),
            inner_raised: Color32::from_rgb(0xff, 0xfd, 0xf6),
            rim: Stroke::new(1.5, PEN),
            shadow: Shadow::NONE,
            sheen: 0,
        },
        // True black, flat panels a shade up from it, no gloss or shadow.
        (ThemeName::Matte, _) => Look {
            dark: true,
            backdrop: false,
            fill: MATTE,
            inner: MATTE_CARD,
            inner_raised: Color32::from_rgb(0x1f, 0x1f, 0x1e),
            rim: Stroke::new(1.0, MATTE_LINE),
            shadow: Shadow::NONE,
            sheen: 0,
        },
        (ThemeName::Glass, true) => Look {
            dark,
            backdrop: true,
            fill: rgba(30, 32, 44, 60),
            inner: rgba(255, 255, 255, 12),
            inner_raised: rgba(255, 255, 255, 30),
            rim: Stroke::new(1.0, rgba(255, 255, 255, 60)),
            shadow: shadow(45, 0),
            sheen: 22,
        },
        (ThemeName::Glass, false) => Look {
            dark,
            backdrop: true,
            fill: rgba(255, 255, 255, 45),
            inner: rgba(255, 255, 255, 60),
            inner_raised: rgba(255, 255, 255, 150),
            rim: Stroke::new(1.2, rgba(255, 255, 255, 235)),
            shadow: shadow(0, 22),
            sheen: 80,
        },
        (ThemeName::Frosted, true) => Look {
            dark,
            backdrop: true,
            fill: rgba(34, 36, 46, 150),
            inner: rgba(255, 255, 255, 14),
            inner_raised: rgba(255, 255, 255, 28),
            rim: Stroke::new(1.0, rgba(255, 255, 255, 38)),
            shadow: shadow(110, 0),
            sheen: 18,
        },
        (ThemeName::Frosted, false) => Look {
            dark,
            backdrop: true,
            fill: rgba(255, 255, 255, 140),
            inner: rgba(255, 255, 255, 120),
            inner_raised: rgba(255, 255, 255, 200),
            rim: Stroke::new(1.0, rgba(255, 255, 255, 210)),
            shadow: shadow(0, 45),
            sheen: 70,
        },
        (ThemeName::Classic, true) => Look {
            dark,
            backdrop: false,
            fill: Color32::from_gray(27),
            inner: Color32::from_gray(38),
            inner_raised: Color32::from_gray(52),
            rim: Stroke::new(1.0, Color32::from_gray(60)),
            shadow: shadow(90, 0),
            sheen: 0,
        },
        (ThemeName::Shonen, false) => Look {
            dark,
            backdrop: true,
            fill: rgba(255, 255, 255, 248),
            inner: Color32::WHITE,
            inner_raised: Color32::from_rgb(255, 247, 214),
            rim: Stroke::new(2.5, INK),
            shadow: hard_shadow(6, 6),
            sheen: 0,
        },
        (ThemeName::Shonen, true) => Look {
            dark,
            backdrop: true,
            fill: rgba(30, 24, 26, 248),
            inner: Color32::from_rgb(42, 34, 36),
            inner_raised: Color32::from_rgb(64, 42, 36),
            // At night the ink lines glow yellow, so they show on dark panels.
            rim: Stroke::new(2.5, NIGHT_INK),
            shadow: hard_shadow(6, 6),
            sheen: 0,
        },
        (ThemeName::Classic, false) => Look {
            dark,
            backdrop: false,
            fill: Color32::from_gray(248),
            inner: Color32::WHITE,
            inner_raised: Color32::from_gray(246),
            rim: Stroke::new(1.0, Color32::from_gray(210)),
            shadow: shadow(0, 30),
            sheen: 0,
        },
    }
}

/// The wheel's colours in the current theme.
#[derive(Clone, Copy, Debug)]
pub struct WheelColours {
    pub ring: Color32,
    pub layer: Color32,
    pub inner: Color32,
    pub band: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub disabled: Color32,
    pub hover: Color32,
    pub active_bg: Color32,
    pub rim: Color32,
    /// Shadows under the wheel's parts (clear glass keeps them faint, as a
    /// shadow shows through the glass).
    pub shadow: u8,
    /// Width of the outlines; comic themes draw thick ink.
    pub outline: f32,
    /// Solid comic shadows instead of soft ones.
    pub hard_shadow: bool,
}

pub fn wheel() -> WheelColours {
    let (t, dark) = current();
    let solid = WheelColours {
        ring: Color32::from_rgb(0xfb, 0xfb, 0xfb),
        layer: Color32::from_rgb(0xf3, 0xf3, 0xf2),
        inner: Color32::from_rgb(0xf0, 0xf0, 0xf2),
        band: Color32::from_rgb(0x2c, 0x2c, 0x2e),
        line: Color32::from_rgb(0xdd, 0xdd, 0xe2),
        ink: Color32::from_rgb(0x22, 0x22, 0x26),
        muted: Color32::from_rgb(0x8a, 0x8a, 0x93),
        disabled: Color32::from_rgb(0xc4, 0xc4, 0xc8),
        hover: Color32::from_rgb(0xe8, 0xee, 0xfb),
        active_bg: Color32::from_rgb(0x1f, 0x1f, 0x23),
        rim: Color32::TRANSPARENT,
        shadow: 60,
        outline: 1.5,
        hard_shadow: false,
    };
    match (t, dark) {
        (ThemeName::Classic, _) => solid,
        (ThemeName::Matte, _) => WheelColours {
            ring: MATTE_CARD,
            layer: MATTE_CARD,
            inner: Color32::from_rgb(0x1f, 0x1f, 0x1e),
            band: Color32::BLACK,
            line: MATTE_LINE,
            ink: Color32::from_rgb(0xee, 0xec, 0xe7),
            muted: Color32::from_rgb(0xb5, 0xb2, 0xab),
            disabled: Color32::from_rgb(0x6d, 0x6b, 0x67),
            hover: Color32::from_rgb(0x2c, 0x2c, 0x2a),
            active_bg: accent(true),
            rim: Color32::from_rgb(0x45, 0x43, 0x40),
            shadow: 0,
            ..solid
        },
        // The blots are drawn by the wheel itself; these are the paper and
        // pen lines round them.
        (ThemeName::Ink, _) => WheelColours {
            ring: rgba(0xfd, 0xf8, 0xec, 245),
            layer: Color32::from_rgb(0xfd, 0xf8, 0xec),
            inner: Color32::from_rgb(0xfd, 0xf8, 0xec),
            band: PEN2,
            line: rgba(39, 67, 168, 90),
            ink: PEN2,
            muted: Color32::from_rgb(0x4a, 0x55, 0x7a),
            disabled: rgba(39, 67, 168, 80),
            hover: rgba(39, 67, 168, 30),
            active_bg: PEN2,
            rim: PEN,
            shadow: 0,
            outline: 1.2,
            hard_shadow: false,
        },
        (ThemeName::Frosted, _) => WheelColours {
            ring: rgba(0xfb, 0xfb, 0xfd, 222),
            layer: rgba(0xf4, 0xf4, 0xf7, 214),
            inner: rgba(0xec, 0xee, 0xf4, 200),
            rim: rgba(255, 255, 255, 235),
            ..solid
        },
        (ThemeName::Glass, false) => WheelColours {
            ring: rgba(255, 255, 255, 105),
            layer: rgba(250, 250, 255, 100),
            inner: rgba(255, 255, 255, 70),
            band: rgba(0x2c, 0x2c, 0x2e, 215),
            line: rgba(255, 255, 255, 170),
            ink: Color32::from_rgb(0x16, 0x16, 0x1a),
            muted: Color32::from_rgb(0x55, 0x55, 0x60),
            hover: rgba(255, 255, 255, 170),
            rim: rgba(255, 255, 255, 245),
            shadow: 22,
            ..solid
        },
        (ThemeName::Glass, true) => WheelColours {
            ring: rgba(26, 28, 38, 172),
            layer: rgba(26, 28, 38, 160),
            inner: rgba(255, 255, 255, 18),
            band: rgba(10, 10, 14, 200),
            line: rgba(255, 255, 255, 45),
            ink: Color32::from_rgb(0xf2, 0xf2, 0xf6),
            muted: Color32::from_rgb(0xc4, 0xc4, 0xd0),
            disabled: Color32::from_rgb(0x84, 0x84, 0x90),
            hover: rgba(70, 76, 96, 215),
            active_bg: accent(true),
            rim: rgba(255, 255, 255, 90),
            shadow: 30,
            ..solid
        },
        (ThemeName::Shonen, false) => WheelColours {
            ring: Color32::WHITE,
            layer: Color32::WHITE,
            inner: Color32::from_rgb(255, 246, 214),
            band: INK,
            line: INK,
            ink: INK,
            muted: Color32::from_rgb(70, 56, 56),
            disabled: Color32::from_rgb(190, 180, 180),
            hover: COMIC_YELLOW,
            active_bg: COMIC_RED,
            rim: INK,
            shadow: 255,
            outline: 3.0,
            hard_shadow: true,
        },
        (ThemeName::Shonen, true) => WheelColours {
            ring: Color32::from_rgb(30, 24, 26),
            layer: Color32::from_rgb(30, 24, 26),
            inner: Color32::from_rgb(52, 38, 36),
            band: INK,
            line: Color32::from_rgb(90, 70, 70),
            ink: Color32::from_rgb(250, 244, 236),
            muted: Color32::from_rgb(220, 200, 190),
            disabled: Color32::from_rgb(110, 96, 96),
            hover: Color32::from_rgb(150, 60, 0),
            active_bg: COMIC_RED,
            rim: NIGHT_INK,
            shadow: 255,
            outline: 3.0,
            hard_shadow: true,
        },
    }
}

// Kept for callers that only need one colour.
pub fn fill(dark: bool) -> Color32 {
    look_for(current().0, dark).fill
}

pub fn inner_fill(dark: bool, raised: bool) -> Color32 {
    let l = look_for(current().0, dark);
    if raised { l.inner_raised } else { l.inner }
}

pub fn rim(dark: bool) -> Stroke {
    let rim = look_for(current().0, dark).rim;
    if !tinted(current().0, dark) {
        return rim;
    }
    let [r, g, b, a] = tint().wash().rim;
    Stroke::new(rim.width, rgba(r, g, b, a))
}

pub fn shadow(dark: bool) -> Shadow {
    let mut shadow = look_for(current().0, dark).shadow;
    if tinted(current().0, dark) && tint() != Tint::Mixed {
        // In the glass's own colour: panes are see-through, and a grey
        // shadow behind them would make them muddy.
        let [r, g, b, _] = tint().wash().rim;
        shadow.color = rgba(r, g, b, 50);
    }
    shadow
}

pub const RADIUS: u8 = 18;

/// Corner radius of panels: comic panels are squarer.
pub fn radius() -> u8 {
    if comic() { 6 } else { RADIUS }
}

/// Corner radius of note cards.
pub fn card_radius() -> u8 {
    if comic() { 4 } else { 14 }
}

/// The shadow under a note card (only comic cards have one).
pub fn card_shadow() -> Shadow {
    if comic() {
        hard_shadow(4, 4)
    } else {
        Shadow::NONE
    }
}

/// Width of a card's outline when it is selected.
pub fn card_active_width() -> f32 {
    if comic() { 3.0 } else { 1.5 }
}

/// A title: comic lettering (Bangers, capitals, a little larger) in
/// Shōnen Burst, otherwise bold.
pub fn title(text: &str, size: f32) -> egui::RichText {
    if comic() {
        egui::RichText::new(text.to_uppercase())
            .family(crate::rich::comic_family())
            .size(size * 1.35)
    } else if ink() {
        egui::RichText::new(text)
            .family(egui::FontFamily::Name("ink-serif-medium".into()))
            .size(size * 1.25)
    } else {
        egui::RichText::new(text).strong().font(semibold(size))
    }
}

/// The app's heavier lettering, for headings and names.
pub fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(crate::rich::SEMIBOLD.into()))
}

/// The name on a banner: the largest text in a panel.
pub fn heading(text: &str) -> egui::RichText {
    if ink() || current().0 == ThemeName::Matte {
        egui::RichText::new(text)
            .family(egui::FontFamily::Name("ink-serif-medium".into()))
            .size(23.0)
    } else {
        title(text, 19.0)
    }
}
/// Space between a floating panel and the window edge.
pub const INSET: i8 = 10;

/// A floating glass panel: inset from the window edges by `outer`.
pub fn panel_frame(dark: bool, outer: Margin, inner: Margin) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill(dark))
        .stroke(rim(dark))
        .corner_radius(CornerRadius::same(radius()))
        .shadow(shadow(dark))
        .outer_margin(outer)
        .inner_margin(inner)
}

/// A light sheen over the top of a pane, as on real glass. Paint it after
/// the pane's fill (it is faint enough to sit over text).
pub fn sheen(painter: &Painter, rect: Rect, radius: f32, dark: bool) {
    let h = (rect.height() * 0.35).min(70.0);
    if current().0 == ThemeName::Matte {
        crate::inkhome::matte_grain(painter, rect.shrink(1.0));
        return;
    }
    let top = look_for(current().0, dark).sheen;
    if top == 0 {
        return;
    }
    let r = Rect::from_min_size(
        rect.min + Vec2::new(radius * 0.6, 1.0),
        Vec2::new(rect.width() - radius * 1.2, h),
    );
    let mut mesh = Mesh::default();
    let c0 = rgba(255, 255, 255, top);
    let c1 = Color32::TRANSPARENT;
    mesh.colored_vertex(r.left_top(), c0);
    mesh.colored_vertex(r.right_top(), c0);
    mesh.colored_vertex(r.left_bottom(), c1);
    mesh.colored_vertex(r.right_bottom(), c1);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// The backdrop behind everything: a soft wash of colour, like a desktop
/// picture seen through frosted glass.
pub fn backdrop(painter: &Painter, rect: Rect, dark: bool) {
    if ink() {
        crate::inkhome::paper_backdrop(painter, rect);
        return;
    }
    if comic() {
        sunburst(painter, rect, dark);
        return;
    }
    if current().0 == ThemeName::Matte {
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        return;
    }
    if !look_for(current().0, dark).backdrop {
        painter.rect_filled(rect, 0.0, Color32::from_gray(if dark { 40 } else { 228 }));
        return;
    }
    if !dark {
        paint_wash(painter, rect, &tint().wash(), 120);
        return;
    }
    let night = Wash {
        top: [16, 19, 30],
        bottom: [24, 20, 40],
        blobs: [
            ([0.12, 0.15], 0.55, [40, 90, 210]),
            ([0.85, 0.10], 0.50, [130, 60, 190]),
            ([0.55, 0.85], 0.60, [20, 120, 150]),
            ([0.05, 0.90], 0.45, [170, 50, 120]),
            ([0.95, 0.75], 0.40, [60, 70, 200]),
        ],
        rim: [0; 4],
        bar: [0; 3],
    };
    paint_wash(painter, rect, &night, 95);
}

fn paint_wash(painter: &Painter, rect: Rect, w: &Wash, alpha: u8) {
    let solid = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let mut mesh = Mesh::default();
    for (p, c) in [
        (rect.left_top(), w.top),
        (rect.right_top(), w.top),
        (rect.left_bottom(), w.bottom),
        (rect.right_bottom(), w.bottom),
    ] {
        mesh.colored_vertex(p, solid(c));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
    // Soft blobs of colour, placed by fractions of the window.
    let size = rect.size().max_elem();
    for ([fx, fy], fr, [r, g, b]) in w.blobs {
        let c = rect.min + Vec2::new(fx * rect.width(), fy * rect.height());
        radial(painter, c, fr * size, rgba(r, g, b, alpha));
    }
}

/// The comic backdrop: rays bursting out from a point up and left of the
/// middle, yellow at the heart running out to orange and red, with a few
/// thin speed lines.
pub fn sunburst(painter: &Painter, rect: Rect, dark: bool) {
    let c = rect.min + Vec2::new(rect.width() * 0.32, rect.height() * 0.4);
    let far = rect.size().length() * 1.1;
    let mid_r = far * 0.32;
    let rgb = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    // (centre, middle, edge) colours of the two kinds of ray.
    let (a, b) = if dark {
        (
            [[210, 130, 20], [150, 44, 10], [56, 8, 10]],
            [[185, 96, 12], [112, 22, 10], [36, 5, 8]],
        )
    } else {
        (
            [[255, 238, 120], [255, 188, 0], [248, 88, 10]],
            [[255, 222, 84], [255, 132, 0], [212, 26, 20]],
        )
    };
    painter.rect_filled(rect, 0.0, rgb(b[2]));
    const RAYS: usize = 44;
    let mut mesh = Mesh::default();
    for i in 0..RAYS {
        let [c0, c1, c2] = if i % 2 == 0 { a } else { b };
        let (c0, c1, c2) = (rgb(c0), rgb(c1), rgb(c2));
        // Rays of slightly uneven width look hand drawn.
        let wob = |k: usize| ((k as f32 * 12.9898).sin() * 43758.545).fract().abs() * 0.35;
        let a0 = (i as f32 + wob(i)) / RAYS as f32 * TAU;
        let a1 = (i as f32 + 1.0 + wob(i + 1)) / RAYS as f32 * TAU;
        let (d0, d1) = (Vec2::angled(a0), Vec2::angled(a1));
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(c, c0);
        mesh.colored_vertex(c + d0 * mid_r, c1);
        mesh.colored_vertex(c + d1 * mid_r, c1);
        mesh.colored_vertex(c + d0 * far, c2);
        mesh.colored_vertex(c + d1 * far, c2);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 1, base + 2, base + 3);
        mesh.add_triangle(base + 2, base + 3, base + 4);
    }
    painter.add(Shape::mesh(mesh));
    // A bright flash at the heart of the burst.
    radial(
        painter,
        c,
        rect.size().max_elem() * 0.28,
        if dark {
            rgba(255, 170, 60, 70)
        } else {
            rgba(255, 255, 230, 170)
        },
    );
    // Speed lines: thin streaks heading out from the burst, near the edges.
    let line = if dark {
        rgba(255, 200, 120, 40)
    } else {
        rgba(255, 255, 255, 120)
    };
    for k in 0..36 {
        let f = ((k as f32 * 78.233).sin() * 43758.545).fract().abs();
        let ang = k as f32 / 36.0 * TAU + f * 0.08;
        let d = Vec2::angled(ang);
        let r0 = far * (0.38 + f * 0.2);
        let r1 = r0 + far * (0.12 + 0.1 * f);
        painter.line_segment([c + d * r0, c + d * r1], Stroke::new(1.0 + 1.5 * f, line));
    }
}

/// A round patch of `colour` fading to nothing at radius `r`.
fn radial(painter: &Painter, c: Pos2, r: f32, colour: Color32) {
    const N: u32 = 48;
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: c,
        uv: egui::epaint::WHITE_UV,
        color: colour,
    });
    // A middle ring keeps the fade smooth (not a cone).
    let mid = colour.gamma_multiply(0.45);
    for i in 0..N {
        let a = i as f32 / N as f32 * TAU;
        let d = Vec2::angled(a);
        mesh.colored_vertex(c + d * r * 0.5, mid);
        mesh.colored_vertex(c + d * r, Color32::TRANSPARENT);
    }
    for i in 0..N {
        let j = (i + 1) % N;
        let (m0, o0, m1, o1) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
        mesh.add_triangle(0, m0, m1);
        mesh.add_triangle(m0, o0, m1);
        mesh.add_triangle(m1, o0, o1);
    }
    painter.add(Shape::mesh(mesh));
}

/// Sets the glass look on egui's widgets, for both light and dark mode.
pub fn install(ctx: &egui::Context, name: ThemeName) {
    let (_, dark_now) = current();
    set_current(name, dark_now);
    for theme in [Theme::Dark, Theme::Light] {
        // (Matte black is dark in both modes.)
        let dark = theme == Theme::Dark || name == ThemeName::Matte;
        ctx.style_mut_of(theme, |s| {
            *s = egui::Style {
                visuals: if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                },
                ..s.clone()
            };
            s.text_styles
                .insert(egui::TextStyle::Heading, egui::FontId::proportional(18.0));
            if name == ThemeName::Classic {
                s.spacing.item_spacing = Vec2::new(8.0, 6.0);
                s.spacing.button_padding = Vec2::new(10.0, 5.0);
                s.spacing.combo_height = 420.0;
                return;
            }
            if name == ThemeName::Shonen {
                comic_visuals(s, dark);
                return;
            }
            if name == ThemeName::Ink {
                // Light in both modes: the paper never turns dark.
                s.visuals = egui::Visuals::light();
                ink_visuals(s);
                return;
            }
            let v = &mut s.visuals;
            let blue = if dark {
                Color32::from_rgb(0x0a, 0x84, 0xff)
            } else {
                Color32::from_rgb(0x00, 0x7a, 0xff)
            };
            v.panel_fill = Color32::TRANSPARENT;
            v.window_fill = if dark {
                rgba(40, 42, 54, 250)
            } else {
                rgba(250, 250, 253, 252)
            };
            v.window_stroke = rim(dark);
            v.window_shadow = shadow(dark);
            v.window_corner_radius = CornerRadius::same(14);
            v.menu_corner_radius = CornerRadius::same(12);
            v.popup_shadow = Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(if dark { 110 } else { 40 }),
            };
            v.extreme_bg_color = match (name, dark) {
                (ThemeName::Glass, true) => rgba(0, 0, 0, 45),
                (ThemeName::Glass, false) => rgba(255, 255, 255, 120),
                (_, true) => rgba(0, 0, 0, 70),
                (_, false) => rgba(255, 255, 255, 170),
            };
            v.faint_bg_color = inner_fill(dark, false);
            v.selection.bg_fill = blue.gamma_multiply(if dark { 0.55 } else { 0.35 });
            // Text on the selection colour (selected menu items).
            v.selection.stroke = Stroke::new(
                1.0,
                if dark {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(0, 60, 150)
                },
            );
            v.hyperlink_color = blue;
            v.text_cursor.stroke = Stroke::new(2.0, blue);

            let round = CornerRadius::same(8);
            let w = &mut v.widgets;
            w.noninteractive.bg_stroke = Stroke::new(
                1.0,
                if dark {
                    rgba(255, 255, 255, 22)
                } else {
                    rgba(30, 40, 80, 22)
                },
            );
            w.noninteractive.corner_radius = round;
            w.inactive.weak_bg_fill = if dark {
                rgba(255, 255, 255, 20)
            } else {
                rgba(255, 255, 255, 150)
            };
            w.inactive.bg_fill = w.inactive.weak_bg_fill;
            // A faint outline so boxes (checkboxes, fields) show on glass.
            w.inactive.bg_stroke = Stroke::new(
                1.0,
                if dark {
                    rgba(255, 255, 255, 45)
                } else {
                    rgba(20, 30, 60, 50)
                },
            );
            w.inactive.corner_radius = round;
            w.hovered.weak_bg_fill = if dark {
                rgba(255, 255, 255, 38)
            } else {
                rgba(255, 255, 255, 225)
            };
            w.hovered.bg_fill = w.hovered.weak_bg_fill;
            w.hovered.bg_stroke = Stroke::new(1.0, blue.gamma_multiply(0.6));
            w.hovered.corner_radius = round;
            w.active.weak_bg_fill = blue.gamma_multiply(if dark { 0.5 } else { 0.25 });
            w.active.bg_fill = w.active.weak_bg_fill;
            w.active.bg_stroke = Stroke::new(1.0, blue);
            w.active.corner_radius = round;
            w.open.weak_bg_fill = w.hovered.weak_bg_fill;
            w.open.bg_fill = w.hovered.weak_bg_fill;
            w.open.corner_radius = round;

            s.spacing.item_spacing = Vec2::new(8.0, 6.0);
            s.spacing.button_padding = Vec2::new(10.0, 5.0);
            s.spacing.menu_margin = Margin::same(8);
            s.spacing.window_margin = Margin::same(12);
            s.spacing.combo_height = 420.0;
            if name == ThemeName::Matte {
                matte_visuals(&mut s.visuals);
            }
        });
    }
}

/// Matte black: flat greys in place of see-through white.
fn matte_visuals(v: &mut egui::Visuals) {
    let grey = Color32::from_gray;
    v.window_fill = MATTE_CARD;
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x3a, 0x39, 0x36));
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.extreme_bg_color = grey(0x06);
    v.faint_bg_color = MATTE_CARD;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke.color = MATTE_LINE;
    w.noninteractive.fg_stroke.color = Color32::from_rgb(0xb9, 0xb6, 0xb0);
    w.inactive.weak_bg_fill = Color32::from_rgb(0x1f, 0x1f, 0x1e);
    w.inactive.bg_fill = w.inactive.weak_bg_fill;
    w.inactive.bg_stroke.color = Color32::from_rgb(0x3e, 0x3d, 0x3a);
    w.inactive.fg_stroke.color = Color32::from_rgb(0xd2, 0xcf, 0xc9);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x2c, 0x2c, 0x2a);
    w.hovered.bg_fill = w.hovered.weak_bg_fill;
    w.hovered.fg_stroke.color = Color32::from_rgb(0xf3, 0xf1, 0xec);
    w.active.fg_stroke.color = Color32::from_rgb(0xf3, 0xf1, 0xec);
    w.open.weak_bg_fill = w.hovered.weak_bg_fill;
    w.open.bg_fill = w.hovered.weak_bg_fill;
}

/// Widgets in Ink and paper: cream boxes with pen outlines, cobalt when
/// chosen, dark blue ink for text.
fn ink_visuals(s: &mut egui::Style) {
    let v = &mut s.visuals;
    v.override_text_color = Some(PEN2);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = SHEET;
    v.window_stroke = Stroke::new(1.5, PEN);
    v.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: rgba(20, 32, 94, 30),
    };
    v.popup_shadow = v.window_shadow;
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = Color32::from_rgb(0xff, 0xfd, 0xf6);
    v.faint_bg_color = PAPER;
    v.selection.bg_fill = rgba(39, 67, 168, 60);
    v.selection.stroke = Stroke::new(1.0, PEN2);
    v.hyperlink_color = PEN;
    v.text_cursor.stroke = Stroke::new(2.0, PEN);
    let round = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, rgba(39, 67, 168, 70));
    w.noninteractive.fg_stroke = Stroke::new(1.0, PEN2);
    w.noninteractive.corner_radius = round;
    w.inactive.weak_bg_fill = rgba(255, 252, 243, 200);
    w.inactive.bg_fill = w.inactive.weak_bg_fill;
    w.inactive.bg_stroke = Stroke::new(1.0, rgba(39, 67, 168, 110));
    w.inactive.fg_stroke = Stroke::new(1.0, PEN2);
    w.inactive.corner_radius = round;
    w.hovered.weak_bg_fill = rgba(39, 67, 168, 22);
    w.hovered.bg_fill = w.hovered.weak_bg_fill;
    w.hovered.bg_stroke = Stroke::new(1.0, PEN);
    w.hovered.fg_stroke = Stroke::new(1.5, PEN2);
    w.hovered.corner_radius = round;
    w.active.weak_bg_fill = rgba(39, 67, 168, 50);
    w.active.bg_fill = w.active.weak_bg_fill;
    w.active.bg_stroke = Stroke::new(1.5, PEN);
    w.active.fg_stroke = Stroke::new(1.5, PEN2);
    w.active.corner_radius = round;
    w.open.weak_bg_fill = w.hovered.weak_bg_fill;
    w.open.bg_fill = w.hovered.weak_bg_fill;
    w.open.corner_radius = round;
    s.spacing.item_spacing = Vec2::new(8.0, 6.0);
    s.spacing.button_padding = Vec2::new(10.0, 5.0);
    s.spacing.menu_margin = Margin::same(8);
    s.spacing.window_margin = Margin::same(12);
    s.spacing.combo_height = 420.0;
}

/// Widgets in Shōnen Burst: white (or dark) boxes with ink outlines and
/// hard shadows, yellow when hovered, red when pressed, comic headings.
fn comic_visuals(s: &mut egui::Style, dark: bool) {
    let look = look_for(ThemeName::Shonen, dark);
    let v = &mut s.visuals;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = if dark {
        Color32::from_rgb(34, 27, 29)
    } else {
        Color32::from_rgb(255, 253, 246)
    };
    v.window_stroke = look.rim;
    v.window_shadow = hard_shadow(6, 6);
    v.popup_shadow = hard_shadow(4, 4);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(5);
    v.extreme_bg_color = if dark {
        Color32::from_rgb(20, 16, 18)
    } else {
        Color32::WHITE
    };
    v.faint_bg_color = look.inner;
    v.selection.bg_fill = if dark { COMIC_RED } else { COMIC_YELLOW };
    v.selection.stroke = Stroke::new(1.0, if dark { Color32::WHITE } else { INK });
    v.hyperlink_color = if dark {
        Color32::from_rgb(255, 120, 90)
    } else {
        Color32::from_rgb(190, 20, 20)
    };
    v.text_cursor.stroke = Stroke::new(2.0, COMIC_RED);

    let round = CornerRadius::same(4);
    let outline = if dark {
        NIGHT_INK.gamma_multiply(0.85)
    } else {
        INK
    };
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.5, outline.gamma_multiply(0.5));
    w.noninteractive.corner_radius = round;
    w.inactive.weak_bg_fill = look.inner;
    w.inactive.bg_fill = look.inner;
    w.inactive.bg_stroke = Stroke::new(1.5, outline);
    w.inactive.corner_radius = round;
    w.hovered.weak_bg_fill = if dark {
        Color32::from_rgb(120, 50, 10)
    } else {
        COMIC_YELLOW
    };
    w.hovered.bg_fill = w.hovered.weak_bg_fill;
    w.hovered.bg_stroke = Stroke::new(2.0, outline);
    w.hovered.corner_radius = round;
    w.active.weak_bg_fill = COMIC_RED;
    w.active.bg_fill = COMIC_RED;
    w.active.bg_stroke = Stroke::new(2.0, outline);
    w.active.fg_stroke = Stroke::new(1.5, if dark { Color32::WHITE } else { INK });
    w.active.corner_radius = round;
    w.open.weak_bg_fill = w.hovered.weak_bg_fill;
    w.open.bg_fill = w.hovered.weak_bg_fill;
    w.open.corner_radius = round;

    s.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(26.0, crate::rich::comic_family()),
    );
    s.spacing.item_spacing = Vec2::new(8.0, 6.0);
    s.spacing.button_padding = Vec2::new(10.0, 5.0);
    s.spacing.menu_margin = Margin::same(8);
    s.spacing.window_margin = Margin::same(12);
    s.spacing.combo_height = 420.0;
}
