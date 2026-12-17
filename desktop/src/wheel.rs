//! The round tool wheel that floats over the pages, in the style of a
//! drawing app's brush wheel.
//!
//! - Tap the coloured middle to open or close it.
//! - Drag any part of it to move it around the window.
//! - Open, the inner disc holds zoom (− 100% +), a ring around it holds the
//!   tools, and the highlight colours (P1 to P4) sit around the outside.
//!
//! Geometry and hit testing are plain functions so they can be unit-tested
//! without a window.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, LayerId, Order, Painter, Pos2,
    Rect, Sense, Shape, Stroke, Vec2, epaint::Shadow,
};

use crate::model::Priority;

// Radii, in points, of the open wheel.
/// The coloured middle (tap to open/close).
pub const HUB_R: f32 = 24.0;
/// The grey inner disc with the zoom controls.
pub const INNER_R: f32 = 66.0;
/// Outer edge of the white ring of tools.
pub const RING_R: f32 = 114.0;
/// The colour arcs around the outside.
pub const COLOUR_IN: f32 = 119.0;
pub const COLOUR_OUT: f32 = 143.0;
/// The chosen colour sticks out a little further.
pub const COLOUR_ACTIVE_OUT: f32 = 153.0;
/// Radius of the whole closed wheel.
pub const CLOSED_R: f32 = 31.0;
/// Space kept between the wheel and the window edge.
const EDGE: f32 = 6.0;
/// How long opening or closing takes.
const OPEN_SECS: f32 = 0.34;
/// Gap between two colour arcs, in radians.
const COLOUR_GAP: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Merge,
    Copy,
    Export,
    Notes,
    Recent,
    Open,
}

impl Tool {
    /// Clockwise from the top.
    pub const ALL: [Tool; 6] = [
        Tool::Merge,
        Tool::Copy,
        Tool::Export,
        Tool::Notes,
        Tool::Recent,
        Tool::Open,
    ];
}

/// A part of the wheel under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Hub,
    ZoomOut,
    ZoomIn,
    ZoomReset,
    Tool(Tool),
    Colour(Priority),
    /// On the wheel, but not on anything you can press (only drags it).
    Body,
}

/// What the wheel asks the app to do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ZoomOut,
    ZoomIn,
    ZoomReset,
    Tool(Tool),
    Colour(Priority),
}

/// Angle of `v` in radians, 0 pointing right, growing clockwise on screen
/// (egui's y axis points down), in `[0, TAU)`.
fn angle(v: Vec2) -> f32 {
    v.y.atan2(v.x).rem_euclid(TAU)
}

/// Middle angle of a tool's slice. Tool 0 is at the top.
pub fn tool_angle(i: usize) -> f32 {
    -PI / 2.0 + i as f32 * TAU / Tool::ALL.len() as f32
}

/// Middle angle of a colour's arc. P1 is top-left, then clockwise.
pub fn colour_angle(i: usize) -> f32 {
    -3.0 * PI / 4.0 + i as f32 * PI / 2.0
}

/// Which part of the wheel is at offset `v` from its centre.
pub fn hit(v: Vec2, open: bool) -> Option<Part> {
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
    if r < COLOUR_IN {
        return Some(Part::Body);
    }
    if r <= COLOUR_ACTIVE_OUT {
        let i = ((a + PI).rem_euclid(TAU) / (PI / 2.0)) as usize;
        return Some(Part::Colour(Priority::ALL[i.min(3)]));
    }
    None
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
}

/// What the wheel shows; read from the app each frame.
pub struct WheelView {
    pub has_doc: bool,
    pub zoom: f32,
    pub colour: Priority,
    pub merge: bool,
    pub notes_visible: bool,
    pub can_copy: bool,
}

impl WheelView {
    fn tool_enabled(&self, t: Tool) -> bool {
        match t {
            Tool::Open | Tool::Recent => true,
            Tool::Copy => self.can_copy,
            Tool::Merge | Tool::Export | Tool::Notes => self.has_doc,
        }
    }

    fn part_enabled(&self, p: Part) -> bool {
        match p {
            Part::Tool(t) => self.tool_enabled(t),
            Part::ZoomIn | Part::ZoomOut | Part::ZoomReset => self.has_doc,
            Part::Hub | Part::Colour(_) | Part::Body => true,
        }
    }

    fn hover_text(&self, p: Part) -> String {
        match p {
            Part::Hub => "Tap to open or close. Drag to move.".into(),
            Part::ZoomOut => "Zoom out (Ctrl/Cmd −)".into(),
            Part::ZoomIn => "Zoom in (Ctrl/Cmd +)".into(),
            Part::ZoomReset => "Reset zoom to 100% (Ctrl/Cmd 0)".into(),
            Part::Tool(Tool::Merge) => if self.merge {
                "Merge highlights is on: new highlights are added to the selected (or newest) note."
            } else {
                "Merge highlights is off: each highlight gets its own note."
            }
            .into(),
            Part::Tool(Tool::Copy) => "Copy the selected text (Ctrl/Cmd C)".into(),
            Part::Tool(Tool::Export) => "Export all notes as Markdown".into(),
            Part::Tool(Tool::Notes) => if self.notes_visible {
                "Hide the notes panel"
            } else {
                "Show the notes panel"
            }
            .into(),
            Part::Tool(Tool::Recent) => "Recent PDFs".into(),
            Part::Tool(Tool::Open) => "Open a PDF (Ctrl/Cmd O)".into(),
            Part::Colour(p) => format!(
                "{} highlight colour. With text selected, highlights it.",
                p.label()
            ),
            Part::Body => "Drag to move".into(),
        }
    }
}

/// What happened to the wheel this frame.
pub struct WheelOutput {
    pub action: Option<Action>,
    /// The wheel was moved, opened or closed: worth saving.
    pub changed: bool,
    /// Screen rect of the Recent tool, to place its menu next to it.
    pub recent_anchor: Rect,
    pub center: Pos2,
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Draws the wheel and handles its pointer input. Call after the panels, so
/// the wheel sits on top of the pages and notes.
pub fn show(ui: &mut egui::Ui, state: &mut WheelState, view: &WheelView) -> WheelOutput {
    let ctx = ui.ctx().clone();
    let bounds = ctx.content_rect();
    let id = Id::unique("tool-wheel");

    let t = ctx.animate_bool_with_time(id.with("open"), state.open, OPEN_SECS);
    let radius = CLOSED_R + (COLOUR_ACTIVE_OUT - CLOSED_R) * t;
    let start = state
        .center
        .unwrap_or(bounds.min + Vec2::new(COLOUR_ACTIVE_OUT + 24.0, COLOUR_ACTIVE_OUT + 24.0));
    let mut center = clamp_center(start, radius, bounds);
    let mut changed = state.center != Some(center) && state.center.is_some();

    // Only claim the pointer while it is over the round wheel, so the square
    // corners around it still reach the page underneath.
    let dragging = ctx.dragged_id() == Some(id);
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let over = pointer.and_then(|p| hit(p - center, t > 0.5));
    let mut action = None;
    let mut hovered_part = None;
    if over.is_some() || dragging {
        let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        if resp.dragged() {
            center = clamp_center(center + resp.drag_delta(), radius, bounds);
            changed = true;
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if let Some(part) = over {
            hovered_part = Some(part);
            let enabled = view.part_enabled(part);
            ctx.set_cursor_icon(match part {
                Part::Body => CursorIcon::Grab,
                _ if enabled => CursorIcon::PointingHand,
                _ => CursorIcon::Default,
            });
            if !resp.is_pointer_button_down_on() {
                resp.clone().on_hover_text_at_pointer(view.hover_text(part));
            }
            if resp.clicked() && enabled {
                match part {
                    Part::Hub => {
                        state.open = !state.open;
                        changed = true;
                    }
                    Part::ZoomOut => action = Some(Action::ZoomOut),
                    Part::ZoomIn => action = Some(Action::ZoomIn),
                    Part::ZoomReset => action = Some(Action::ZoomReset),
                    Part::Tool(tool) => action = Some(Action::Tool(tool)),
                    Part::Colour(p) => action = Some(Action::Colour(p)),
                    Part::Body => {}
                }
            }
        }
    }
    state.center = Some(center);

    // Paint above the pages and notes, below popups and menus.
    let painter = ctx.layer_painter(LayerId::new(Order::Middle, id));
    paint(&painter, center, t, view, hovered_part);

    let recent_i = Tool::ALL
        .iter()
        .position(|t| *t == Tool::Recent)
        .unwrap_or(0);
    let a = tool_angle(recent_i);
    let anchor = center + Vec2::angled(a) * RING_R;
    WheelOutput {
        action,
        changed,
        recent_anchor: Rect::from_center_size(anchor, Vec2::splat(1.0)),
        center,
    }
}

// ----- painting ------------------------------------------------------------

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

fn shadow(painter: &Painter, c: Pos2, r: f32, alpha: f32) {
    let s = Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha((60.0 * alpha) as u8),
    };
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.0));
    painter.add(s.as_shape(rect, CornerRadius::same(r.min(255.0) as u8)));
}

const RING_BG: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
const INNER_BG: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xf2);
const LINE: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xe2);
const INK: Color32 = Color32::from_rgb(0x22, 0x22, 0x26);
const MUTED: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x93);
const HOVER: Color32 = Color32::from_rgb(0xe8, 0xee, 0xfb);
const ACTIVE_BG: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x23);

fn tool_icon(t: Tool) -> &'static str {
    match t {
        Tool::Merge => "🔗",
        Tool::Copy => "📋",
        Tool::Export => "⬇",
        Tool::Notes => "📝",
        Tool::Recent => "🕘",
        Tool::Open => "📂",
    }
}

fn tool_label(t: Tool, view: &WheelView) -> &'static str {
    match t {
        Tool::Merge if view.merge => "Merge on",
        Tool::Merge => "Merge",
        Tool::Copy => "Copy",
        Tool::Export => "Export",
        Tool::Notes if view.notes_visible => "Notes",
        Tool::Notes => "Notes off",
        Tool::Recent => "Recent",
        Tool::Open => "Open",
    }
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

fn paint(painter: &Painter, c: Pos2, t: f32, view: &WheelView, hovered: Option<Part>) {
    let colour = view.colour;
    let fill = rgb(colour.fill_rgb());
    let accent = rgb(colour.accent_rgb());

    if t < 1.0 {
        // Closed: a small white disc with the colour in the middle and the
        // four colours as a thin band around it.
        let mut p = painter.clone();
        // The dot fades quickly while the open wheel grows out of it.
        p.set_opacity(1.0 - phase(t, 0.0, 0.35));
        shadow(&p, c, CLOSED_R, 1.0);
        p.circle_filled(c, CLOSED_R, RING_BG);
        for (i, pr) in Priority::ALL.into_iter().enumerate() {
            let a = colour_angle(i);
            let w = PI / 4.0 - 0.06;
            sector(
                &p,
                c,
                (CLOSED_R - 5.0, CLOSED_R - 1.0),
                (a - w, a + w),
                rgb(pr.accent_rgb()),
                Stroke::NONE,
            );
        }
        let hub_r = CLOSED_R - 9.0;
        p.circle(c, hub_r, fill, Stroke::new(2.5, accent));
        p.text(
            c,
            Align2::CENTER_CENTER,
            colour.short(),
            FontId::proportional(13.0),
            INK,
        );
        if hovered == Some(Part::Hub) {
            p.circle_stroke(
                c,
                CLOSED_R + 1.5,
                Stroke::new(2.0, Color32::from_rgb(0x25, 0x63, 0xeb)),
            );
        }
    }
    if t <= 0.0 {
        return;
    }

    // Open: grows out from the middle with a soft overshoot, then the tools
    // and colours appear one after another, clockwise.
    let mut p = painter.clone();
    p.set_opacity(phase(t, 0.0, 0.4));
    let k = CLOSED_R / RING_R + (1.0 - CLOSED_R / RING_R) * soft_back_out(phase(t, 0.0, 0.8));
    let r = |v: f32| v * k;

    shadow(&p, c, r(RING_R), 1.0);

    // Colour arcs around the outside.
    for (i, pr) in Priority::ALL.into_iter().enumerate() {
        let a = colour_angle(i);
        let grow = phase(t, 0.2 + 0.08 * i as f32, 0.75 + 0.08 * i as f32);
        if grow <= 0.0 {
            continue;
        }
        let mut p = p.clone();
        p.multiply_opacity(grow);
        // Each arc sweeps open from its middle.
        let w = (PI / 4.0 - COLOUR_GAP) * egui::emath::easing::cubic_out(grow);
        let active = pr == colour;
        let is_hover = hovered == Some(Part::Colour(pr));
        let out = if active || is_hover {
            COLOUR_ACTIVE_OUT
        } else {
            COLOUR_OUT
        };
        let stroke = if active {
            Stroke::new(2.0, INK)
        } else {
            Stroke::new(1.0, rgb(pr.accent_rgb()).gamma_multiply(0.6))
        };
        sector(
            &p,
            c,
            (r(COLOUR_IN), r(out)),
            (a - w, a + w),
            rgb(pr.fill_rgb()),
            stroke,
        );
        // A band of the stronger colour along the outer edge.
        sector(
            &p,
            c,
            (r(out - 4.0), r(out)),
            (a - w, a + w),
            rgb(pr.accent_rgb()),
            Stroke::NONE,
        );
        let mid = c + Vec2::angled(a) * r((COLOUR_IN + out - 4.0) / 2.0);
        p.text(
            mid,
            Align2::CENTER_CENTER,
            pr.short(),
            FontId::proportional(r(13.0)),
            INK,
        );
    }

    // White ring of tools.
    p.circle_filled(c, r(RING_R), RING_BG);
    p.circle_stroke(c, r(RING_R), Stroke::new(1.0, LINE));
    let n = Tool::ALL.len();
    let slice = TAU / n as f32;
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        let a = tool_angle(i);
        let mut p = p.clone();
        p.multiply_opacity(phase(t, 0.25 + 0.06 * i as f32, 0.6 + 0.06 * i as f32));
        let enabled = view.tool_enabled(tool);
        let is_on = tool == Tool::Merge && view.merge;
        let is_hover = hovered == Some(Part::Tool(tool)) && enabled;
        if is_on {
            // Like the chosen brush in a drawing app: a dark slice that
            // pokes out of the ring.
            sector(
                &p,
                c,
                (r(INNER_R), r(RING_R + 4.0)),
                (a - slice / 2.0, a + slice / 2.0),
                ACTIVE_BG,
                Stroke::NONE,
            );
        } else if is_hover {
            sector(
                &p,
                c,
                (r(INNER_R), r(RING_R)),
                (a - slice / 2.0, a + slice / 2.0),
                HOVER,
                Stroke::NONE,
            );
        }
        let ink = if is_on {
            Color32::WHITE
        } else if enabled {
            INK
        } else {
            Color32::from_gray(0xc4)
        };
        let mid = c + Vec2::angled(a) * r((INNER_R + RING_R) / 2.0);
        p.text(
            mid - Vec2::new(0.0, r(8.0)),
            Align2::CENTER_CENTER,
            tool_icon(tool),
            FontId::proportional(r(19.0)),
            ink,
        );
        let label_ink = if is_on {
            Color32::from_gray(0xdd)
        } else if enabled {
            MUTED
        } else {
            Color32::from_gray(0xcc)
        };
        p.text(
            mid + Vec2::new(0.0, r(12.0)),
            Align2::CENTER_CENTER,
            tool_label(tool, view),
            FontId::proportional(r(10.5)),
            label_ink,
        );
    }
    // Thin dividers between tools.
    for i in 0..n {
        let a = tool_angle(i) + slice / 2.0;
        p.line_segment(
            [
                c + Vec2::angled(a) * r(INNER_R + 6.0),
                c + Vec2::angled(a) * r(RING_R - 6.0),
            ],
            Stroke::new(1.0, LINE),
        );
    }

    // Grey inner disc: zoom out, zoom level, zoom in, colour name.
    p.circle(
        c,
        r(INNER_R),
        INNER_BG,
        Stroke::new(1.5, accent.gamma_multiply(0.7)),
    );
    let zoom_ink = if view.has_doc {
        INK
    } else {
        Color32::from_gray(0xc4)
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
                HOVER,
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
    p.text(
        at(PI / 2.0, 44.0),
        Align2::CENTER_CENTER,
        colour.label().split(' ').nth(1).unwrap_or(""),
        FontId::proportional(r(10.5)),
        MUTED,
    );
    // Short dividers between the four quarters, like the reference wheel.
    for q in 0..4 {
        let a = PI / 4.0 + q as f32 * PI / 2.0;
        p.line_segment(
            [at(a, HUB_R + 10.0), at(a, INNER_R - 8.0)],
            Stroke::new(1.0, LINE),
        );
    }

    // The coloured middle: tap to close.
    let hub_ring = if hovered == Some(Part::Hub) { 3.0 } else { 2.0 };
    p.circle(c, r(HUB_R), fill, Stroke::new(hub_ring, accent));
    p.text(
        c,
        Align2::CENTER_CENTER,
        colour.short(),
        FontId::proportional(r(14.0)),
        INK,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(deg: f32, r: f32) -> Vec2 {
        Vec2::angled(deg.to_radians()) * r
    }

    #[test]
    fn closed_wheel_is_just_the_hub() {
        assert_eq!(hit(Vec2::ZERO, false), Some(Part::Hub));
        assert_eq!(hit(at(30.0, CLOSED_R - 1.0), false), Some(Part::Hub));
        assert_eq!(hit(at(30.0, CLOSED_R + 2.0), false), None);
    }

    #[test]
    fn inner_disc_has_zoom_controls() {
        let r = (HUB_R + INNER_R) / 2.0;
        assert_eq!(hit(at(-90.0, r), true), Some(Part::ZoomReset)); // top
        assert_eq!(hit(at(0.0, r), true), Some(Part::ZoomIn)); // right
        assert_eq!(hit(at(180.0, r), true), Some(Part::ZoomOut)); // left
        assert_eq!(hit(at(90.0, r), true), Some(Part::Body)); // bottom
        assert_eq!(hit(at(45.0, HUB_R - 1.0), true), Some(Part::Hub));
    }

    #[test]
    fn tools_go_clockwise_from_the_top() {
        let r = (INNER_R + RING_R) / 2.0;
        for (i, tool) in Tool::ALL.into_iter().enumerate() {
            let deg = tool_angle(i).to_degrees();
            assert_eq!(hit(at(deg, r), true), Some(Part::Tool(tool)), "{tool:?}");
            // Still the same tool near both edges of its slice.
            assert_eq!(hit(at(deg - 25.0, r), true), Some(Part::Tool(tool)));
            assert_eq!(hit(at(deg + 25.0, r), true), Some(Part::Tool(tool)));
        }
    }

    #[test]
    fn colours_sit_around_the_outside() {
        let r = (COLOUR_IN + COLOUR_OUT) / 2.0;
        assert_eq!(hit(at(-135.0, r), true), Some(Part::Colour(Priority::P1)));
        assert_eq!(hit(at(-45.0, r), true), Some(Part::Colour(Priority::P2)));
        assert_eq!(hit(at(45.0, r), true), Some(Part::Colour(Priority::P3)));
        assert_eq!(hit(at(135.0, r), true), Some(Part::Colour(Priority::P4)));
        assert_eq!(hit(at(10.0, COLOUR_ACTIVE_OUT + 5.0), true), None);
    }

    #[test]
    fn wheel_is_kept_inside_the_window() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let c = clamp_center(Pos2::new(-50.0, 700.0), 100.0, bounds);
        assert_eq!(c, Pos2::new(106.0, 494.0));
        // A window smaller than the wheel centres it.
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        assert_eq!(
            clamp_center(Pos2::new(0.0, 0.0), 100.0, tiny),
            Pos2::new(50.0, 50.0)
        );
    }
}
