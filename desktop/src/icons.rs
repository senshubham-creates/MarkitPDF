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
        Button::Export => icon!("export"),
        Button::Stickers => icon!("smiley-sticker"),
        Button::Menu => icon!("list"),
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
    let rect = Rect::from_center_size(c, Vec2::splat(s));
    let mut mesh = egui::Mesh::with_texture(tex.id());
    mesh.add_rect_with_uv(
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    if angle != 0.0 {
        mesh.rotate(egui::emath::Rot2::from_angle(angle), c);
    }
    p.add(egui::Shape::mesh(mesh));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        let svgs = Tool::ALL
            .iter()
            .map(|t| tool_svg(*t))
            .chain(Button::ALL.iter().map(|b| button_svg(*b)));
        let home = [BOOK_OPEN, FILE_PLUS, FILE_PDF, RECENT, NOTES, DROP];
        for svg in svgs.chain([REACTOR, REACTOR_CORE]).chain(home) {
            let img = rasterize(svg, Color32::RED, 48).expect("icon draws");
            assert_eq!(img.resolution(), [48, 48]);
            // Something was drawn, in red.
            assert!(img.pixels().iter().any(|p| p.a() > 200 && p.r() > 200));
        }
    }
}
