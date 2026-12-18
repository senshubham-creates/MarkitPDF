//! The look of the app: frosted glass panels floating over a soft, colourful
//! backdrop, like macOS (Liquid Glass) and iPadOS. Panels are rounded and
//! inset from the window edges, see-through, with a bright rim along their
//! edge and a soft shadow under them. Works in light and dark mode.

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Mesh, Painter, Pos2, Rect, Shadow, Shape, Stroke, Theme,
    Vec2, epaint::Vertex,
};
use std::f32::consts::TAU;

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

/// The see-through fill of a glass panel.
pub fn fill(dark: bool) -> Color32 {
    if dark {
        rgba(34, 36, 46, 150)
    } else {
        rgba(255, 255, 255, 140)
    }
}

/// A lighter pane of glass on top of a panel (note cards, fields).
pub fn inner_fill(dark: bool, raised: bool) -> Color32 {
    match (dark, raised) {
        (true, false) => rgba(255, 255, 255, 14),
        (true, true) => rgba(255, 255, 255, 28),
        (false, false) => rgba(255, 255, 255, 120),
        (false, true) => rgba(255, 255, 255, 200),
    }
}

/// The bright edge of a pane of glass.
pub fn rim(dark: bool) -> Stroke {
    if dark {
        Stroke::new(1.0, rgba(255, 255, 255, 38))
    } else {
        Stroke::new(1.0, rgba(255, 255, 255, 210))
    }
}

pub fn shadow(dark: bool) -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: if dark {
            Color32::from_black_alpha(110)
        } else {
            rgba(40, 50, 90, 45)
        },
    }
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
    let top = if dark { 18 } else { 70 };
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
pub fn install(ctx: &egui::Context) {
    for theme in [Theme::Dark, Theme::Light] {
        let dark = theme == Theme::Dark;
        ctx.style_mut_of(theme, |s| {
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
            v.extreme_bg_color = if dark {
                rgba(0, 0, 0, 70)
            } else {
                rgba(255, 255, 255, 170)
            };
            v.faint_bg_color = inner_fill(dark, false);
            v.selection.bg_fill = blue.gamma_multiply(if dark { 0.55 } else { 0.35 });
            v.selection.stroke = Stroke::new(1.0, blue);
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
            w.inactive.bg_stroke = rim(dark);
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
