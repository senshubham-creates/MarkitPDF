//! The round tool wheel that floats over the pages, in the style of a
//! drawing app's brush wheel.
//!
//! - Tap the coloured middle to open or close it; drag any part to move it.
//! - Inner disc: zoom (− 100% +).
//! - Ring: the marking tools (highlight, underline, wavy underline, pen,
//!   text box, sticky note, eraser). The chosen tool is dark.
//! - Around the outside: the P1–P4 colours and "More", which opens a full
//!   palette around the wheel. Palette colours carry no priority.
//! - Small round buttons beside it: undo, redo, copy, paste, screenshot and
//!   a menu for files.
//!
//! Geometry and hit testing are plain functions so they can be unit-tested
//! without a window.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, LayerId, Order, Painter, Pos2,
    Rect, Sense, Shape, Stroke, Vec2, epaint::Shadow,
};

use crate::model::{Ink, Priority};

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
/// The palette's rings of colours, outside the colour arcs.
pub const PALETTE_IN: f32 = 160.0;
pub const PALETTE_RING: f32 = 18.0;
pub const PALETTE_RINGS: usize = 4;
pub const PALETTE_STEPS: usize = 24;
pub const PALETTE_OUT: f32 = PALETTE_IN + PALETTE_RING * PALETTE_RINGS as f32;
/// The small round buttons beside the wheel.
pub const BUTTON_ORBIT: f32 = 177.0;
pub const BUTTON_R: f32 = 16.0;
/// Radius of the whole closed wheel.
pub const CLOSED_R: f32 = 31.0;
/// Space kept between the wheel and the window edge.
const EDGE: f32 = 6.0;
/// How long opening or closing takes.
const OPEN_SECS: f32 = 0.34;
/// Gap between two colour arcs, in radians.
const COLOUR_GAP: f32 = 0.05;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
pub enum Tool {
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
    pub const ALL: [Tool; 7] = [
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Undo,
    Redo,
    Copy,
    Paste,
    Screenshot,
    Menu,
}

impl Button {
    pub const ALL: [Button; 6] = [
        Button::Undo,
        Button::Redo,
        Button::Copy,
        Button::Paste,
        Button::Screenshot,
        Button::Menu,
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
    /// The "More colours" arc that opens the palette.
    More,
    /// A palette colour, as an index into [`palette`].
    Swatch(usize),
    Button(Button),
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
    Ink(Ink),
    Button(Button),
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

/// Number of arcs around the outside: P1–P4 and "More".
const COLOUR_ARCS: usize = 5;

/// Middle angle of a colour arc: P1 top-left, then clockwise, "More" last.
pub fn colour_angle(i: usize) -> f32 {
    -PI / 2.0 - PI / COLOUR_ARCS as f32 + i as f32 * TAU / COLOUR_ARCS as f32
}

/// Centre of a small button, relative to the wheel's centre. They sit in an
/// arc on the left of the wheel.
pub fn button_offset(i: usize) -> Vec2 {
    let step = 13.0_f32.to_radians();
    let a = PI + (i as f32 - (Button::ALL.len() as f32 - 1.0) / 2.0) * step;
    Vec2::angled(a) * BUTTON_ORBIT
}

/// The palette, ring by ring from the inside out: light, medium and strong
/// colours in 24 hues, then 12 greys (white to black) and 12 earth tones.
pub fn palette() -> Vec<[u8; 3]> {
    let mut out = Vec::with_capacity(PALETTE_RINGS * PALETTE_STEPS);
    for (s, l) in [(0.95, 0.82), (0.85, 0.66), (0.85, 0.46)] {
        for i in 0..PALETTE_STEPS {
            out.push(hsl(i as f32 / PALETTE_STEPS as f32 * 360.0, s, l));
        }
    }
    for i in 0..12 {
        let v = (255.0 * (1.0 - i as f32 / 11.0)).round() as u8;
        out.push([v, v, v]);
    }
    for i in 0..12 {
        let h = 18.0 + i as f32 * 2.5;
        let l = 0.78 - i as f32 * 0.05;
        out.push(hsl(h, 0.45, l));
    }
    out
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

/// Which part of the wheel is at offset `v` from its centre.
pub fn hit(v: Vec2, open: bool, palette_open: bool) -> Option<Part> {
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
        let n = COLOUR_ARCS as f32;
        let i = ((a + PI / 2.0 + 2.0 * PI / n).rem_euclid(TAU) / (TAU / n)) as usize;
        return Some(match i {
            0..=3 => Part::Colour(Priority::ALL[i]),
            _ => Part::More,
        });
    }
    if palette_open {
        if (PALETTE_IN..=PALETTE_OUT).contains(&r) {
            let ring = (((r - PALETTE_IN) / PALETTE_RING) as usize).min(PALETTE_RINGS - 1);
            let step = TAU / PALETTE_STEPS as f32;
            // Swatch 0 is centred at the top.
            let i = ((a + PI / 2.0 + step / 2.0).rem_euclid(TAU) / step) as usize;
            return Some(Part::Swatch(
                ring * PALETTE_STEPS + i.min(PALETTE_STEPS - 1),
            ));
        }
        return None;
    }
    Button::ALL
        .iter()
        .enumerate()
        .find(|(i, _)| (v - button_offset(*i)).length() <= BUTTON_R + 1.0)
        .map(|(_, b)| Part::Button(*b))
}

/// How far the wheel reaches from its centre.
pub fn reach(open: bool, palette_open: bool) -> f32 {
    match (open, palette_open) {
        (false, _) => CLOSED_R,
        (true, true) => PALETTE_OUT + 2.0,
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
    pub palette_open: bool,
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
}

impl WheelView {
    fn part_enabled(&self, p: Part) -> bool {
        match p {
            Part::Button(Button::Undo) => self.can_undo,
            Part::Button(Button::Redo) => self.can_redo,
            Part::Button(Button::Copy) => self.can_copy,
            Part::Button(Button::Paste | Button::Screenshot) => self.has_doc,
            Part::ZoomIn | Part::ZoomOut | Part::ZoomReset => self.has_doc,
            _ => true,
        }
    }

    fn hover_text(&self, p: Part, palette: &[[u8; 3]]) -> String {
        match p {
            Part::Hub => "Tap to open or close. Drag to move.".into(),
            Part::ZoomOut => "Zoom out (Ctrl/Cmd −)".into(),
            Part::ZoomIn => "Zoom in (Ctrl/Cmd +)".into(),
            Part::ZoomReset => "Reset zoom to 100% (Ctrl/Cmd 0)".into(),
            Part::Tool(t) => t.hint().into(),
            Part::Colour(p) => format!(
                "{}. With text selected, marks it in this colour.",
                p.label()
            ),
            Part::More => "More colours (no priority)".into(),
            Part::Swatch(i) => {
                let c = palette.get(i).copied().unwrap_or_default();
                format!("#{:02X}{:02X}{:02X} (no priority)", c[0], c[1], c[2])
            }
            Part::Button(b) => match b {
                Button::Undo => "Undo (Ctrl/Cmd Z)",
                Button::Redo => "Redo (Ctrl/Cmd Shift Z)",
                Button::Copy => "Copy the selected text (Ctrl/Cmd C)",
                Button::Paste => "Paste copied text as a text box",
                Button::Screenshot => "Screenshot: drag a box over the page",
                Button::Menu => "Open, recent PDFs, save PDF, export",
            }
            .into(),
            Part::Body => "Drag to move".into(),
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
    let palette = palette();

    let t = ctx.animate_bool_with_time(id.with("open"), state.open, OPEN_SECS);
    let tp = ctx.animate_bool_with_time(
        id.with("palette"),
        state.open && state.palette_open,
        OPEN_SECS,
    );
    let full = reach(true, false) + (reach(true, true) - reach(true, false)) * tp;
    let radius = CLOSED_R + (full - CLOSED_R) * t;
    let start = state
        .center
        .unwrap_or(bounds.min + Vec2::splat(reach(true, false) + 24.0));
    let mut center = clamp_center(start, radius, bounds);
    let mut changed = state.center != Some(center) && state.center.is_some();

    // Only claim the pointer while it is over the round wheel, so the square
    // corners around it still reach the page underneath.
    let dragging = ctx.dragged_id() == Some(id);
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let palette_live = state.palette_open && tp > 0.5;
    let over = if hidden {
        None
    } else {
        pointer.and_then(|p| hit(p - center, t > 0.5, palette_live))
    };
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
                resp.clone()
                    .on_hover_text_at_pointer(view.hover_text(part, &palette));
            }
            if resp.clicked() && enabled {
                match part {
                    Part::Hub => {
                        state.open = !state.open;
                        state.palette_open = false;
                        changed = true;
                    }
                    Part::ZoomOut => action = Some(Action::ZoomOut),
                    Part::ZoomIn => action = Some(Action::ZoomIn),
                    Part::ZoomReset => action = Some(Action::ZoomReset),
                    Part::Tool(tool) => action = Some(Action::Tool(tool)),
                    Part::Colour(p) => {
                        state.palette_open = false;
                        action = Some(Action::Ink(Ink::Priority(p)));
                    }
                    Part::More => {
                        state.palette_open = !state.palette_open;
                    }
                    Part::Swatch(i) => {
                        state.palette_open = false;
                        if let Some(c) = palette.get(i) {
                            action = Some(Action::Ink(Ink::Custom(*c)));
                        }
                    }
                    Part::Button(b) => action = Some(Action::Button(b)),
                    Part::Body => {}
                }
            }
        }
    }
    state.center = Some(center);

    if !hidden {
        // Paint above the pages and notes, below popups and menus.
        let painter = ctx.layer_painter(LayerId::new(Order::Middle, id));
        paint(&painter, center, (t, tp), view, hovered_part, &palette);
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

fn shadow(painter: &Painter, c: Pos2, r: f32) {
    let s = Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(60),
    };
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.0));
    painter.add(s.as_shape(rect, CornerRadius::same(r.min(255.0) as u8)));
}

const RING_BG: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
const INNER_BG: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xf2);
const LINE: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xe2);
const INK: Color32 = Color32::from_rgb(0x22, 0x22, 0x26);
const MUTED: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x93);
const DISABLED: Color32 = Color32::from_rgb(0xc4, 0xc4, 0xc8);
const HOVER: Color32 = Color32::from_rgb(0xe8, 0xee, 0xfb);
const ACTIVE_BG: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x23);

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
            p.rect_filled(b2, 2.0, Color32::WHITE);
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
        Button::Menu => {
            for k in -1..=1 {
                let y = c.y + k as f32 * s * 0.16;
                p.line_segment(
                    [Pos2::new(c.x - s * 0.24, y), Pos2::new(c.x + s * 0.24, y)],
                    stroke,
                );
            }
        }
    }
}

/// `t` is how far the wheel is open, `tp` how far the palette is.
fn paint(
    painter: &Painter,
    c: Pos2,
    (t, tp): (f32, f32),
    view: &WheelView,
    hovered: Option<Part>,
    palette: &[[u8; 3]],
) {
    let ink = view.ink;
    let fill = rgb(ink.fill_rgb());
    let accent = rgb(ink.accent_rgb());

    if t < 1.0 {
        // Closed: a small white disc with the colour in the middle and the
        // four priority colours as a thin band around it.
        let mut p = painter.clone();
        // The dot fades quickly while the open wheel grows out of it.
        p.set_opacity(1.0 - phase(t, 0.0, 0.35));
        shadow(&p, c, CLOSED_R);
        p.circle_filled(c, CLOSED_R, RING_BG);
        for (i, pr) in Priority::ALL.into_iter().enumerate() {
            let a = -3.0 * PI / 4.0 + i as f32 * PI / 2.0;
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
            ink.short(),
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

    shadow(&p, c, r(RING_R));

    // The palette: rings of colours that sweep open around the wheel.
    if tp > 0.0 {
        let mut pp = p.clone();
        pp.multiply_opacity(phase(tp, 0.0, 0.5));
        let step = TAU / PALETTE_STEPS as f32;
        for (idx, col) in palette.iter().enumerate() {
            let ring = idx / PALETTE_STEPS;
            let i = idx % PALETTE_STEPS;
            // Each ring opens a little after the one inside it.
            let grow = phase(tp, 0.1 * ring as f32, 0.6 + 0.1 * ring as f32);
            if grow <= 0.0 {
                continue;
            }
            let r0 = PALETTE_IN + ring as f32 * PALETTE_RING;
            let a = -PI / 2.0 + i as f32 * step;
            let half = (step / 2.0 - 0.012) * grow;
            let is_hover = hovered == Some(Part::Swatch(idx));
            let chosen = ink == Ink::Custom(*col);
            let (lift, stroke) = if is_hover || chosen {
                (3.0, Stroke::new(2.0, INK))
            } else {
                (0.0, Stroke::NONE)
            };
            sector(
                &pp,
                c,
                (r(r0 + 1.0 - lift), r(r0 + PALETTE_RING - 1.0 + lift)),
                (a - half, a + half),
                rgb(*col),
                stroke,
            );
        }
    }

    // The small buttons beside the wheel (hidden while the palette is open).
    let buttons_t = phase(t, 0.45, 0.95) * (1.0 - phase(tp, 0.0, 0.4));
    if buttons_t > 0.0 {
        for (i, b) in Button::ALL.into_iter().enumerate() {
            let ti = phase(buttons_t, i as f32 * 0.05, 0.7 + i as f32 * 0.05);
            if ti <= 0.0 {
                continue;
            }
            let mut bp = p.clone();
            bp.multiply_opacity(ti);
            let bc = c + button_offset(i) * k;
            let enabled = view.part_enabled(Part::Button(b));
            let is_hover = hovered == Some(Part::Button(b)) && enabled;
            let br = r(BUTTON_R) * (0.6 + 0.4 * ti);
            shadow(&bp, bc, br);
            bp.circle(
                bc,
                br,
                if is_hover { HOVER } else { RING_BG },
                Stroke::new(1.0, LINE),
            );
            button_icon(&bp, b, bc, br * 1.8, if enabled { INK } else { DISABLED });
        }
    }

    // Colour arcs around the outside: P1–P4, then "More".
    for i in 0..COLOUR_ARCS {
        let a = colour_angle(i);
        let grow = phase(t, 0.2 + 0.07 * i as f32, 0.75 + 0.07 * i as f32);
        if grow <= 0.0 {
            continue;
        }
        let mut p = p.clone();
        p.multiply_opacity(grow);
        // Each arc sweeps open from its middle.
        let w = (PI / COLOUR_ARCS as f32 - COLOUR_GAP) * egui::emath::easing::cubic_out(grow);
        if i < 4 {
            let pr = Priority::ALL[i];
            let active = ink == Ink::Priority(pr);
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
        } else {
            // "More": a little rainbow, with the chosen palette colour on it.
            let active = matches!(ink, Ink::Custom(_));
            let is_hover = hovered == Some(Part::More);
            let out = if active || is_hover || tp > 0.5 {
                COLOUR_ACTIVE_OUT
            } else {
                COLOUR_OUT
            };
            let n = 12;
            for j in 0..n {
                let a0 = a - w + 2.0 * w * j as f32 / n as f32;
                let a1 = a - w + 2.0 * w * (j + 1) as f32 / n as f32;
                let col = hsl(j as f32 * 30.0, 0.85, 0.66);
                sector(
                    &p,
                    c,
                    (r(COLOUR_IN), r(out)),
                    (a0, a1 + 0.01),
                    rgb(col),
                    Stroke::NONE,
                );
            }
            if let Ink::Custom(col) = ink {
                sector(
                    &p,
                    c,
                    (r(COLOUR_IN + 4.0), r(out - 4.0)),
                    (a - w * 0.55, a + w * 0.55),
                    rgb(col),
                    Stroke::new(1.0, INK),
                );
            }
            if active {
                p.add(Shape::closed_line(
                    sector_points(c, r(COLOUR_IN), r(out), a - w, a + w),
                    Stroke::new(2.0, INK),
                ));
            }
            let mid = c + Vec2::angled(a) * r((COLOUR_IN + out) / 2.0);
            p.text(
                mid,
                Align2::CENTER_CENTER,
                "More",
                FontId::proportional(r(11.5)),
                INK,
            );
        }
    }

    // White ring of tools.
    p.circle_filled(c, r(RING_R), RING_BG);
    p.circle_stroke(c, r(RING_R), Stroke::new(1.0, LINE));
    let n = Tool::ALL.len();
    let slice = TAU / n as f32;
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        let a = tool_angle(i);
        let mut p = p.clone();
        p.multiply_opacity(phase(t, 0.25 + 0.05 * i as f32, 0.6 + 0.05 * i as f32));
        let is_on = tool == view.tool;
        let is_hover = hovered == Some(Part::Tool(tool));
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
        let ink_col = if is_on { Color32::WHITE } else { INK };
        let mid = c + Vec2::angled(a) * r((INNER_R + RING_R) / 2.0);
        // Marking tools show the chosen colour in their icon.
        let colour = match tool {
            Tool::Highlight | Tool::Sticky => fill,
            _ => accent,
        };
        tool_icon(
            &p,
            tool,
            mid - Vec2::new(0.0, r(7.0)),
            r(24.0),
            ink_col,
            colour,
        );
        let label_ink = if is_on {
            Color32::from_gray(0xdd)
        } else {
            MUTED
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
    let zoom_ink = if view.has_doc { INK } else { DISABLED };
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
    let name = match ink {
        Ink::Priority(pr) => pr.label().split(' ').nth(1).unwrap_or("").to_string(),
        Ink::Custom(_) => "No priority".into(),
    };
    p.text(
        at(PI / 2.0, 44.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(r(10.0)),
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
        ink.short(),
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
        assert_eq!(hit(Vec2::ZERO, false, false), Some(Part::Hub));
        assert_eq!(hit(at(30.0, CLOSED_R - 1.0), false, false), Some(Part::Hub));
        assert_eq!(hit(at(30.0, CLOSED_R + 2.0), false, false), None);
    }

    #[test]
    fn inner_disc_has_zoom_controls() {
        let r = (HUB_R + INNER_R) / 2.0;
        assert_eq!(hit(at(-90.0, r), true, false), Some(Part::ZoomReset)); // top
        assert_eq!(hit(at(0.0, r), true, false), Some(Part::ZoomIn)); // right
        assert_eq!(hit(at(180.0, r), true, false), Some(Part::ZoomOut)); // left
        assert_eq!(hit(at(90.0, r), true, false), Some(Part::Body)); // bottom
        assert_eq!(hit(at(45.0, HUB_R - 1.0), true, false), Some(Part::Hub));
    }

    #[test]
    fn tools_go_clockwise_from_the_top() {
        let r = (INNER_R + RING_R) / 2.0;
        let half = 360.0 / Tool::ALL.len() as f32 / 2.0;
        for (i, tool) in Tool::ALL.into_iter().enumerate() {
            let deg = tool_angle(i).to_degrees();
            assert_eq!(
                hit(at(deg, r), true, false),
                Some(Part::Tool(tool)),
                "{tool:?}"
            );
            // Still the same tool near both edges of its slice.
            assert_eq!(
                hit(at(deg - half + 2.0, r), true, false),
                Some(Part::Tool(tool))
            );
            assert_eq!(
                hit(at(deg + half - 2.0, r), true, false),
                Some(Part::Tool(tool))
            );
        }
        assert_eq!(
            hit(at(-90.0, r), true, false),
            Some(Part::Tool(Tool::Highlight))
        );
    }

    #[test]
    fn colours_and_more_sit_around_the_outside() {
        let r = (COLOUR_IN + COLOUR_OUT) / 2.0;
        for (i, p) in Priority::ALL.into_iter().enumerate() {
            let deg = colour_angle(i).to_degrees();
            assert_eq!(hit(at(deg, r), true, false), Some(Part::Colour(p)), "{p:?}");
            assert_eq!(hit(at(deg + 30.0, r), true, false), Some(Part::Colour(p)));
        }
        assert_eq!(
            hit(at(colour_angle(4).to_degrees(), r), true, false),
            Some(Part::More)
        );
        // P1 is top-left.
        assert!(colour_angle(0).to_degrees() < -90.0);
    }

    #[test]
    fn buttons_only_when_the_palette_is_closed() {
        for (i, b) in Button::ALL.into_iter().enumerate() {
            assert_eq!(hit(button_offset(i), true, false), Some(Part::Button(b)));
        }
        assert_eq!(hit(at(0.0, BUTTON_ORBIT), true, false), None);
        // With the palette open, that ring is palette colours instead.
        let p = hit(at(180.0, PALETTE_IN + 1.0), true, true);
        assert!(matches!(p, Some(Part::Swatch(_))), "{p:?}");
    }

    #[test]
    fn palette_rings_and_steps() {
        let pal = palette();
        assert_eq!(pal.len(), PALETTE_RINGS * PALETTE_STEPS);
        // Top of the innermost ring is swatch 0; the outer ring starts with
        // white and its 12th swatch is black.
        assert_eq!(
            hit(at(-90.0, PALETTE_IN + 2.0), true, true),
            Some(Part::Swatch(0))
        );
        let outer = (PALETTE_RINGS - 1) * PALETTE_STEPS;
        assert_eq!(
            hit(at(-90.0, PALETTE_OUT - 2.0), true, true),
            Some(Part::Swatch(outer))
        );
        assert_eq!(pal[outer], [255, 255, 255]);
        assert_eq!(pal[outer + 11], [0, 0, 0]);
        // Clockwise: the next swatch is to the right of the top.
        assert_eq!(
            hit(at(-90.0 + 15.0, PALETTE_IN + 2.0), true, true),
            Some(Part::Swatch(1))
        );
        assert_eq!(hit(at(0.0, PALETTE_OUT + 4.0), true, true), None);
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
        // A window smaller than the wheel centres it.
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        assert_eq!(
            clamp_center(Pos2::new(0.0, 0.0), 100.0, tiny),
            Pos2::new(50.0, 50.0)
        );
    }
}
