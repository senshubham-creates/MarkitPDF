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
}

impl ThemeName {
    pub const ALL: [ThemeName; 3] = [ThemeName::Glass, ThemeName::Frosted, ThemeName::Classic];

    pub fn label(self) -> &'static str {
        match self {
            ThemeName::Glass => "Glass",
            ThemeName::Frosted => "Frosted glass",
            ThemeName::Classic => "Classic",
        }
    }

    fn index(self) -> u8 {
        self as u8
    }

    fn from_index(i: u8) -> Self {
        Self::ALL.get(i as usize).copied().unwrap_or_default()
    }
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

/// The system blue, as on macOS.
pub fn accent(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x0a, 0x84, 0xff)
    } else {
        Color32::from_rgb(0x00, 0x7a, 0xff)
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
    };
    match (t, dark) {
        (ThemeName::Classic, _) => solid,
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
    look_for(current().0, dark).rim
}

pub fn shadow(dark: bool) -> Shadow {
    look_for(current().0, dark).shadow
}

pub const RADIUS: u8 = 18;
/// Space between a floating panel and the window edge.
pub const INSET: i8 = 10;

/// A floating glass panel: inset from the window edges by `outer`.
pub fn panel_frame(dark: bool, outer: Margin, inner: Margin) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill(dark))
        .stroke(rim(dark))
        .corner_radius(CornerRadius::same(RADIUS))
        .shadow(shadow(dark))
        .outer_margin(outer)
        .inner_margin(inner)
}

/// A light sheen over the top of a pane, as on real glass. Paint it after
/// the pane's fill (it is faint enough to sit over text).
pub fn sheen(painter: &Painter, rect: Rect, radius: f32, dark: bool) {
    let h = (rect.height() * 0.35).min(70.0);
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
    if !look_for(current().0, dark).backdrop {
        painter.rect_filled(rect, 0.0, Color32::from_gray(if dark { 40 } else { 228 }));
        return;
    }
    let (top, bottom) = if dark {
        (Color32::from_rgb(16, 19, 30), Color32::from_rgb(24, 20, 40))
    } else {
        (
            Color32::from_rgb(232, 238, 250),
            Color32::from_rgb(244, 236, 246),
        )
    };
    let mut mesh = Mesh::default();
    for (p, c) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.left_bottom(), bottom),
        (rect.right_bottom(), bottom),
    ] {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));

    // Soft blobs of colour, placed by fractions of the window.
    let blobs: [([f32; 2], f32, [u8; 3]); 5] = if dark {
        [
            ([0.12, 0.15], 0.55, [40, 90, 210]),
            ([0.85, 0.10], 0.50, [130, 60, 190]),
            ([0.55, 0.85], 0.60, [20, 120, 150]),
            ([0.05, 0.90], 0.45, [170, 50, 120]),
            ([0.95, 0.75], 0.40, [60, 70, 200]),
        ]
    } else {
        [
            ([0.10, 0.12], 0.55, [140, 180, 255]),
            ([0.88, 0.08], 0.50, [205, 170, 255]),
            ([0.55, 0.90], 0.60, [150, 225, 215]),
            ([0.02, 0.85], 0.45, [255, 195, 170]),
            ([0.95, 0.70], 0.45, [170, 200, 255]),
        ]
    };
    let alpha = if dark { 95 } else { 120 };
    let size = rect.size().max_elem();
    for ([fx, fy], fr, [r, g, b]) in blobs {
        let c = rect.min + Vec2::new(fx * rect.width(), fy * rect.height());
        radial(painter, c, fr * size, rgba(r, g, b, alpha));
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
        let dark = theme == Theme::Dark;
        ctx.style_mut_of(theme, |s| {
            *s = egui::Style {
                visuals: if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                },
                ..s.clone()
            };
            if name == ThemeName::Classic {
                s.spacing.item_spacing = Vec2::new(8.0, 6.0);
                s.spacing.button_padding = Vec2::new(10.0, 5.0);
                s.spacing.combo_height = 420.0;
                return;
            }
            let v = &mut s.visuals;
            let blue = accent(dark);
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
        });
    }
}
