//! The "ink and paper" start screen, in two looks: 2D (a page drawn in ink,
//! with pen doodles round the edges) and 3D (thousands of ink dots that
//! gather into an open book, above a stippled skyline of book stacks).
//! Both are cobalt ink on cream paper, whatever the computer's light or dark
//! mode, until the slider on top turns them to pale ink on matte black. They fit one landscape window: a big "pick up where
//! you left off" card on top, Recent and Latest notes below.
//!
//! Everything is painted with egui shapes and meshes, so it works the same
//! on wgpu and OpenGL. The dots are worked out on the CPU each frame (the
//! maths is the mock-up's WebGL shader, ported) and drawn as small textured
//! quads.

use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use eframe::egui::{
    self, Color32, CursorIcon, FontFamily, FontId, Galley, Id, Mesh, Painter, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, Vec2,
    epaint::Vertex,
    pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::home::{DocSummary, Home, HomeAction, ago, truncate_words};
use crate::icons;
use crate::model::{Ink, Priority};
use crate::phone;
use crate::store::StartScreen;

// ---------- Paper and ink ----------

/// How dark the screen is now: 0 is ink on cream paper, 1 is pale ink on
/// matte black. It slides between them.
static NIGHT: AtomicU32 = AtomicU32::new(0);

pub fn set_night(k: f32) {
    NIGHT.store(k.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

fn night() -> f32 {
    f32::from_bits(NIGHT.load(Ordering::Relaxed))
}

/// A colour by day, and the one it turns into at night.
fn shade(day: u32, dark: u32) -> Color32 {
    let k = night();
    let part = |at: u32| {
        let (a, b) = ((day >> at) & 255, (dark >> at) & 255);
        (a as f32 + (b as f32 - a as f32) * k).round() as u8
    };
    Color32::from_rgb(part(16), part(8), part(0))
}

fn paper_c() -> Color32 {
    shade(0xf9f2e3, 0x0e0e10)
}
fn paper2_c() -> Color32 {
    shade(0xefe6d0, 0x080809)
}
fn sheet_c() -> Color32 {
    shade(0xfdf8ec, 0x161619)
}
/// The pen: cobalt, paler at night.
fn ink_c() -> Color32 {
    shade(0x2743a8, 0x8fa6f5)
}
fn ink2_c() -> Color32 {
    shade(0x1b2550, 0xece6d8)
}
fn soft_c() -> Color32 {
    shade(0x4a557a, 0xa4a8ba)
}

fn see_through(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn rule() -> Color32 {
    see_through(ink_c(), 71)
}

fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// The P colours, always shown with their P label.
fn ink_colour(ink: Ink) -> Color32 {
    match ink.priority() {
        Some(Priority::P1) => Color32::from_rgb(0xd9, 0x46, 0x3e),
        Some(Priority::P2) => Color32::from_rgb(0x2f, 0x6f, 0xe4),
        Some(Priority::P3) => Color32::from_rgb(0xf0, 0xb9, 0x0f),
        Some(Priority::P4) => Color32::from_rgb(0x7d, 0x85, 0x97),
        None => {
            let [r, g, b] = ink.accent_rgb();
            Color32::from_rgb(r, g, b)
        }
    }
}

fn chip_text(ink: Ink) -> Color32 {
    match ink.priority() {
        Some(Priority::P3) => Color32::from_rgb(0x1d, 0x24, 0x33),
        Some(_) => Color32::WHITE,
        None => {
            let [r, g, b] = ink.accent_rgb();
            if (r as u32 * 3 + g as u32 * 6 + b as u32) / 10 > 150 {
                Color32::from_rgb(0x1d, 0x24, 0x33)
            } else {
                Color32::WHITE
            }
        }
    }
}

fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ink-serif".into()))
}
fn serif_md(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ink-serif-medium".into()))
}
fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ink-sans".into()))
}
fn sans_sb(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ink-sans-semibold".into()))
}

/// Lays out `s`, wrapped at `width`, at most `rows` rows (cut with "…").
fn text(
    p: &Painter,
    s: &str,
    font: FontId,
    colour: Color32,
    width: f32,
    rows: usize,
    line_height: Option<f32>,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        s.to_owned(),
        TextFormat {
            font_id: font,
            color: colour,
            line_height,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: width.max(10.0),
        max_rows: rows,
        break_anywhere: rows == 1,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

/// 0..1 eased like CSS cubic-bezier(.2,.8,.2,1): fast, then settling.
fn out(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    1.0 - (1.0 - k).powi(3)
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn in_out(k: f32) -> f32 {
    smooth(0.0, 1.0, k)
}

/// Entrance: fades in and rises 14 points, `delay` seconds in.
fn rise(t: f32, delay: f32) -> (f32, f32) {
    let e = out((t - delay) / 0.9);
    (e, 14.0 * (1.0 - e))
}

fn faded(p: &Painter, a: f32) -> Painter {
    let mut p = p.clone();
    p.multiply_opacity(a);
    p
}

// ---------- Textures ----------

struct Textures {
    dot: TextureHandle,
    grain: TextureHandle,
    matte: TextureHandle,
    logo: Option<TextureHandle>,
}

fn textures(ctx: &egui::Context) -> &'static Textures {
    static T: OnceLock<Textures> = OnceLock::new();
    T.get_or_init(|| {
        // A round pen dot, soft at the rim.
        let n = 32usize;
        let mut px = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                let d = ((x as f32 + 0.5 - n as f32 / 2.0).powi(2)
                    + (y as f32 + 0.5 - n as f32 / 2.0).powi(2))
                .sqrt();
                let a = (1.0 - smooth(n as f32 / 2.0 - 3.0, n as f32 / 2.0, d)) * 255.0;
                let a = a as u8;
                px.push(Color32::from_rgba_premultiplied(a, a, a, a));
            }
        }
        let dot = ctx.load_texture(
            "ink-dot",
            egui::ColorImage::new([n, n], px),
            egui::TextureOptions::LINEAR,
        );
        // Paper grain: fine brown speckles, tiled.
        let g = 192usize;
        let mut rng = Rng(9001.0);
        let grain_px = (0..g * g)
            .map(|_| {
                let v = rng.next();
                let a = (v * v * v * 46.0) as u8;
                Color32::from_rgba_unmultiplied(115, 97, 64, a)
            })
            .collect();
        let grain = ctx.load_texture(
            "ink-grain",
            egui::ColorImage::new([g, g], grain_px),
            egui::TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..egui::TextureOptions::LINEAR
            },
        );
        // The same in pale grey, for the matte black theme's panels.
        let matte_px = (0..g * g)
            .map(|_| {
                let v = rng.next();
                let a = (v * v * v * 15.0) as u8;
                Color32::from_rgba_unmultiplied(215, 212, 205, a)
            })
            .collect();
        let matte = ctx.load_texture(
            "matte-grain",
            egui::ColorImage::new([g, g], matte_px),
            egui::TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..egui::TextureOptions::LINEAR
            },
        );
        let logo = icons::rasterize(LOGO, Color32::BLACK, 96)
            .map(|img| ctx.load_texture("ink-logo", img, egui::TextureOptions::LINEAR));
        Textures {
            dot,
            grain,
            matte,
            logo,
        }
    })
}

const LOGO: &str = include_str!("../assets/icon/markitpdf.svg");

/// Cream paper with a little grain, behind the whole window.
pub fn paper_backdrop(p: &Painter, rect: Rect) {
    let tex = textures(p.ctx());
    let mut m = Mesh::default();
    let i = m.vertices.len() as u32;
    for (pos, c) in [
        (rect.left_top(), paper_c()),
        (rect.right_top(), paper_c()),
        (rect.right_bottom(), paper2_c()),
        (rect.left_bottom(), paper2_c()),
    ] {
        m.vertices.push(Vertex {
            pos,
            uv: egui::epaint::WHITE_UV,
            color: c,
        });
    }
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i, i + 2, i + 3);
    p.add(Shape::mesh(m));
    let tile = 192.0;
    p.image(
        tex.grain.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(rect.width() / tile, rect.height() / tile)),
        fade(Color32::WHITE, 1.0 - night()),
    );
    if night() > 0.0 {
        matte_grain(&faded(p, night()), rect);
    }
}

/// A very fine grain over a panel, so that flat black looks matte.
pub fn matte_grain(p: &Painter, rect: Rect) {
    let tile = 192.0;
    p.image(
        textures(p.ctx()).matte.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(rect.width() / tile, rect.height() / tile)),
        Color32::WHITE,
    );
}

/// The round pen-dot texture.
pub(crate) fn dot_texture(ctx: &egui::Context) -> &'static TextureHandle {
    &textures(ctx).dot
}

/// Batches round dots into one mesh.
pub(crate) struct Dots {
    mesh: Mesh,
}

impl Dots {
    pub(crate) fn new(tex: &TextureHandle, n: usize) -> Dots {
        let mut mesh = Mesh::with_texture(tex.id());
        mesh.reserve_vertices(n * 4);
        mesh.reserve_triangles(n * 2);
        Dots { mesh }
    }
    pub(crate) fn add(&mut self, c: Pos2, d: f32, colour: Color32) {
        let r = d / 2.0;
        let m = &mut self.mesh;
        let i = m.vertices.len() as u32;
        for (dx, dy, u, v) in [
            (-r, -r, 0.0, 0.0),
            (r, -r, 1.0, 0.0),
            (r, r, 1.0, 1.0),
            (-r, r, 0.0, 1.0),
        ] {
            m.vertices.push(Vertex {
                pos: pos2(c.x + dx, c.y + dy),
                uv: pos2(u, v),
                color: colour,
            });
        }
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i, i + 2, i + 3);
    }
    pub(crate) fn paint(self, p: &Painter) {
        if !self.mesh.is_empty() {
            p.add(Shape::mesh(self.mesh));
        }
    }
}

// ---------- Motion ----------

#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
    goal: f32,
    k: f32,
}

impl Spring {
    fn new(k: f32) -> Spring {
        Spring {
            k,
            ..Default::default()
        }
    }
    /// Critically damped: no wobble, no overshoot.
    fn step(&mut self, dt: f32) {
        for _ in 0..2 {
            let h = dt / 2.0;
            self.v += ((self.goal - self.x) * self.k * self.k - 2.0 * self.k * self.v) * h;
            self.x += self.v * h;
        }
    }
}

/// The mock-up's little random number maker, so the dots land the same way
/// every time.
struct Rng(f64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = (self.0 * 16807.0) % 2147483647.0;
        (self.0 / 2147483647.0) as f32
    }
}

struct BookDot {
    seed: [f32; 4],
    uv: [f32; 2],
    role: u8,
}

const BN: usize = 18000;

fn book_dots() -> Vec<BookDot> {
    let mut r = Rng(4219.0);
    (0..BN)
        .map(|_| {
            let k = r.next();
            let role = if k < 0.27 {
                0
            } else if k < 0.54 {
                1
            } else if k < 0.63 {
                2
            } else if k < 0.72 {
                3
            } else if k < 0.76 {
                4
            } else if k < 0.9 {
                5
            } else {
                6
            };
            let seed = [r.next(), r.next(), r.next(), r.next()];
            let uv = [r.next(), r.next()];
            BookDot { seed, uv, role }
        })
        .collect()
}

struct SkyDot {
    pos: Vec2,
    info: [f32; 4],
    page: bool,
}

struct Sky {
    width: f32,
    dots: Vec<SkyDot>,
}

const SKY_H: f32 = 320.0;

/// The skyline: far hills stippled lightly, then rows and stacks of books
/// along the ground (and the odd plant), each dot landing when the pen gets
/// there; plus five loose pages that drift across. `y` runs up from the
/// bottom.
fn build_sky(w: f32) -> Sky {
    let h = SKY_H;
    let mut r = Rng(77.0);
    let mut dots = Vec::new();
    #[allow(clippy::too_many_arguments)]
    fn dot(dots: &mut Vec<SkyDot>, x: f32, y: f32, t: f32, depth: f32, a: f32, s: f32, page: bool) {
        dots.push(SkyDot {
            pos: vec2(x, y),
            info: [t, depth, a, s],
            page,
        });
    }
    let reveal =
        |r: &mut Rng, x: f32, y: f32| 0.35 + (x / w) * 2.2 + (y / h) * 0.6 + r.next() * 0.12;
    let line = |r: &mut Rng,
                dots: &mut Vec<SkyDot>,
                x0: f32,
                y0: f32,
                x1: f32,
                y1: f32,
                a: f32,
                step: f32| {
        let n = ((x1 - x0).hypot(y1 - y0) / step).max(2.0);
        let mut i = 0.0;
        while i <= n {
            let x = x0 + (x1 - x0) * i / n + (r.next() - 0.5) * 0.6;
            let y = y0 + (y1 - y0) * i / n + (r.next() - 0.5) * 0.6;
            let t = reveal(r, x, y);
            let s = 1.5 + r.next() * 0.6;
            dot(dots, x, y, t, 1.0, a, s, false);
            i += 1.0;
        }
    };
    let hatch = |r: &mut Rng,
                 dots: &mut Vec<SkyDot>,
                 x: f32,
                 y: f32,
                 bw: f32,
                 bh: f32,
                 dens: f32,
                 dir: f32| {
        let n = (bw * bh * dens) as usize;
        for _ in 0..n {
            let px = x + r.next() * bw;
            let py = y + r.next() * bh;
            let shade = 0.25 + 0.75 * ((px - x) / bw);
            let m = ((px * dir - py) / 4.2).rem_euclid(1.0);
            if m < 0.34 && r.next() < shade {
                let t = reveal(r, px, py);
                let s = 1.2 + r.next() * 0.4;
                dot(dots, px, py, t, 1.0, 0.55, s, false);
            }
        }
    };
    let book =
        |r: &mut Rng, dots: &mut Vec<SkyDot>, x: f32, y: f32, bw: f32, bh: f32, standing: bool| {
            line(r, dots, x, y, x + bw, y, 0.95, 1.4);
            line(r, dots, x + bw, y, x + bw, y + bh, 0.95, 1.4);
            line(r, dots, x + bw, y + bh, x, y + bh, 0.95, 1.4);
            line(r, dots, x, y + bh, x, y, 0.95, 1.4);
            if standing {
                line(
                    r,
                    dots,
                    x + 2.0,
                    y + bh * 0.82,
                    x + bw - 2.0,
                    y + bh * 0.82,
                    0.8,
                    1.4,
                );
                line(
                    r,
                    dots,
                    x + 2.0,
                    y + bh * 0.16,
                    x + bw - 2.0,
                    y + bh * 0.16,
                    0.8,
                    1.4,
                );
            } else {
                let mut k = x + bw - 9.0;
                while k < x + bw - 1.0 {
                    line(r, dots, k, y + 2.0, k, y + bh - 2.0, 0.55, 1.8);
                    k += 2.2;
                }
            }
            hatch(
                r,
                dots,
                x + 1.0,
                y + 1.0,
                bw - 2.0,
                bh - 2.0,
                if standing { 0.22 } else { 0.16 },
                if standing { 1.0 } else { -1.0 },
            );
        };
    // Far hills, rising toward the big book.
    let book_x = w * if w > 860.0 { 0.72 } else { 0.5 };
    let ridge = |x: f32| {
        70.0 + 26.0 * (x * 0.006 + 1.0).sin()
            + 16.0 * (x * 0.017).sin()
            + 150.0 * (-((x - book_x) / (w * 0.16)).powi(2)).exp()
    };
    for _ in 0..(w * 3.0) as usize {
        let x = r.next() * w;
        let top = ridge(x);
        let y = 14.0 + r.next().powf(1.6) * top;
        if r.next() < 0.85 - (y / top) * 0.55 {
            let t = reveal(&mut r, x, y) - 0.3;
            let s = 1.1 + r.next() * 0.4;
            dot(&mut dots, x, y, t, 0.35, 0.15, s, false);
        }
    }
    let mut x = 0.0;
    while x < w {
        let top = ridge(x);
        let t = reveal(&mut r, x, top) - 0.3;
        dot(&mut dots, x, 14.0 + top, t, 0.35, 0.38, 1.3, false);
        x += 1.6;
    }
    // Stacks and rows of books along the ground.
    let mut x = -10.0;
    while x < w {
        let kind = r.next();
        if kind < 0.55 {
            let n = 3 + (r.next() * 7.0) as usize;
            let mut i = 0;
            while i < n && x < w {
                let bw = 11.0 + r.next() * 13.0;
                let bh = 46.0 + r.next() * 78.0;
                book(&mut r, &mut dots, x, 14.0, bw, bh, true);
                x += bw + 1.0;
                i += 1;
            }
        } else if kind < 0.9 {
            let mut y = 14.0;
            let n = 2 + (r.next() * 5.0) as usize;
            let base = 74.0 + r.next() * 60.0;
            for i in 0..n {
                let bw = base - i as f32 * (4.0 + r.next() * 8.0);
                let bh = 11.0 + r.next() * 9.0;
                let off = (r.next() - 0.5) * 14.0;
                book(
                    &mut r,
                    &mut dots,
                    x + (base - bw) / 2.0 + off,
                    y,
                    bw,
                    bh,
                    false,
                );
                y += bh;
            }
            x += base + 4.0;
        } else {
            // A small plant in a pot, for life.
            let cx = x + 16.0;
            line(&mut r, &mut dots, cx - 9.0, 14.0, cx + 9.0, 14.0, 0.9, 1.4);
            line(&mut r, &mut dots, cx - 9.0, 14.0, cx - 11.0, 34.0, 0.9, 1.4);
            line(&mut r, &mut dots, cx + 9.0, 14.0, cx + 11.0, 34.0, 0.9, 1.4);
            line(
                &mut r,
                &mut dots,
                cx - 12.0,
                34.0,
                cx + 12.0,
                34.0,
                0.9,
                1.4,
            );
            for _ in 0..260 {
                let rr = r.next().sqrt() * 22.0;
                let t = r.next() * TAU;
                let px = cx + t.cos() * rr;
                let py = 58.0 + t.sin() * rr * 0.9;
                if r.next() < 0.6 + 0.4 * (px - cx) / 22.0 {
                    let rt = reveal(&mut r, px, py);
                    let s = 1.5 + r.next();
                    dot(&mut dots, px, py, rt, 1.0, 0.75, s, false);
                }
            }
            line(&mut r, &mut dots, cx, 34.0, cx, 46.0, 0.9, 1.4);
            x += 40.0;
        }
        x += 6.0 + r.next() * 16.0;
    }
    line(&mut r, &mut dots, -10.0, 13.0, w + 10.0, 13.0, 1.0, 1.1);
    line(&mut r, &mut dots, -10.0, 10.0, w + 10.0, 10.0, 0.5, 2.4);
    // Five loose pages: outlines plus a few lines of writing.
    for id in 0..5 {
        let pw = 34.0 + (id % 2) as f32 * 8.0;
        let ph = pw * 1.3;
        let mut edge = |x0: f32, y0: f32, x1: f32, y1: f32| {
            let n = (x1 - x0).hypot(y1 - y0) / 1.5;
            let mut i = 0.0;
            while i <= n {
                dot(
                    &mut dots,
                    x0 + (x1 - x0) * i / n,
                    y0 + (y1 - y0) * i / n,
                    id as f32,
                    0.0,
                    1.0,
                    1.4,
                    true,
                );
                i += 1.0;
            }
        };
        edge(-pw / 2.0, -ph / 2.0, pw / 2.0, -ph / 2.0);
        edge(pw / 2.0, -ph / 2.0, pw / 2.0, ph / 2.0);
        edge(pw / 2.0, ph / 2.0, -pw / 2.0, ph / 2.0);
        edge(-pw / 2.0, ph / 2.0, -pw / 2.0, -ph / 2.0);
        for row in 0..5 {
            let y = ph / 2.0 - 10.0 - row as f32 * 7.0;
            let len = (pw - 12.0) * if row == 4 { 0.5 } else { 0.85 };
            edge(-pw / 2.0 + 6.0, y, -pw / 2.0 + 6.0 + len, y);
        }
    }
    Sky { width: w, dots }
}

/// A pen doodle: its strokes as lines (in a 60 by 60 box) and where it sits.
struct Doodle {
    lines: Vec<Vec<Pos2>>,
    length: f32,
    /// Left and top, as fractions of the window; size in points; turn in degrees.
    at: (f32, f32),
    size: f32,
    turn: f32,
}

const DOODLES: [(&str, f32, f32, f32, f32); 10] = [
    // pencil, paperclip, star, spiral, coffee cup, magnifier, light bulb,
    // arrow squiggle, bookmark, glasses
    (
        "M10 50 L14 38 L42 10 L50 18 L22 46 Z M14 38 L22 46 M38 14 L46 22",
        3.0,
        14.0,
        70.0,
        -8.0,
    ),
    (
        "M22 44 V18 a8 8 0 0 1 16 0 V42 a12 12 0 0 1 -24 0 V22",
        92.0,
        22.0,
        58.0,
        18.0,
    ),
    (
        "M30 8 L35 24 L52 24 L38 34 L43 50 L30 40 L17 50 L22 34 L8 24 L25 24 Z",
        95.0,
        62.0,
        44.0,
        8.0,
    ),
    (
        "M30 30 m0 -2 a2 2 0 1 1 -2 2 a5 5 0 1 1 5 5 a9 9 0 1 1 -9 -9 a13 13 0 1 1 13 13",
        2.0,
        52.0,
        56.0,
        0.0,
    ),
    (
        "M14 24 h26 v14 a10 10 0 0 1 -10 10 h-6 a10 10 0 0 1 -10 -10 Z M40 28 h4 a5 5 0 0 1 0 10 h-4 M22 18 q2 -4 0 -8 M30 18 q2 -4 0 -8",
        4.0,
        84.0,
        70.0,
        -4.0,
    ),
    (
        "M14 26 a12 12 0 1 0 24 0 a12 12 0 1 0 -24 0 M35 35 L50 50",
        93.0,
        84.0,
        60.0,
        0.0,
    ),
    (
        "M30 8 a14 14 0 0 1 8 25 v7 h-16 v-7 a14 14 0 0 1 8 -25 Z M24 44 h12 M26 48 h8",
        50.0,
        93.0,
        46.0,
        6.0,
    ),
    (
        "M6 40 q10 -20 20 -4 t20 -10 M42 18 l6 8 l-9 3",
        35.0,
        1.5,
        64.0,
        0.0,
    ),
    ("M20 8 h20 v44 l-10 -8 l-10 8 Z", 68.0, 2.0, 40.0, 12.0),
    (
        "M8 30 a8 8 0 1 0 16 0 a8 8 0 1 0 -16 0 M36 30 a8 8 0 1 0 16 0 a8 8 0 1 0 -16 0 M24 30 q6 -4 12 0",
        20.0,
        94.0,
        58.0,
        -6.0,
    ),
];

/// Turns SVG path data into lines, curves cut into short steps.
fn flatten(d: &str) -> Vec<Vec<Pos2>> {
    use resvg::usvg;
    use usvg::tiny_skia_path::PathSegment;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60" width="60" height="60"><path d="{d}" fill="none" stroke="black"/></svg>"#
    );
    let Ok(tree) = usvg::Tree::from_str(&svg, &usvg::Options::default()) else {
        return Vec::new();
    };
    let mut out: Vec<Vec<Pos2>> = Vec::new();
    fn walk(g: &usvg::Group, out: &mut Vec<Vec<Pos2>>) {
        for node in g.children() {
            match node {
                usvg::Node::Group(g) => walk(g, out),
                usvg::Node::Path(path) => {
                    let mut cur = Pos2::ZERO;
                    let mut start = Pos2::ZERO;
                    for seg in path.data().segments() {
                        match seg {
                            PathSegment::MoveTo(p) => {
                                cur = pos2(p.x, p.y);
                                start = cur;
                                out.push(vec![cur]);
                            }
                            PathSegment::LineTo(p) => {
                                cur = pos2(p.x, p.y);
                                if let Some(l) = out.last_mut() {
                                    l.push(cur);
                                }
                            }
                            PathSegment::QuadTo(a, b) => {
                                let (p0, p1, p2) = (cur, pos2(a.x, a.y), pos2(b.x, b.y));
                                if let Some(l) = out.last_mut() {
                                    for i in 1..=10 {
                                        let t = i as f32 / 10.0;
                                        let u = 1.0 - t;
                                        l.push(
                                            (p0.to_vec2() * u * u
                                                + p1.to_vec2() * 2.0 * u * t
                                                + p2.to_vec2() * t * t)
                                                .to_pos2(),
                                        );
                                    }
                                }
                                cur = p2;
                            }
                            PathSegment::CubicTo(a, b, c) => {
                                let (p0, p1, p2, p3) =
                                    (cur, pos2(a.x, a.y), pos2(b.x, b.y), pos2(c.x, c.y));
                                if let Some(l) = out.last_mut() {
                                    for i in 1..=12 {
                                        let t = i as f32 / 12.0;
                                        let u = 1.0 - t;
                                        l.push(
                                            (p0.to_vec2() * u * u * u
                                                + p1.to_vec2() * 3.0 * u * u * t
                                                + p2.to_vec2() * 3.0 * u * t * t
                                                + p3.to_vec2() * t * t * t)
                                                .to_pos2(),
                                        );
                                    }
                                }
                                cur = p3;
                            }
                            PathSegment::Close => {
                                if let Some(l) = out.last_mut() {
                                    l.push(start);
                                }
                                cur = start;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    walk(tree.root(), &mut out);
    out.retain(|l| l.len() > 1);
    out
}

fn doodles() -> Vec<Doodle> {
    DOODLES
        .iter()
        .map(|(d, x, y, size, turn)| {
            let lines = flatten(d);
            let length = lines
                .iter()
                .map(|l| l.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>())
                .sum();
            Doodle {
                lines,
                length,
                at: (x / 100.0, y / 100.0),
                size: *size,
                turn: *turn,
            }
        })
        .collect()
}

/// What moves on the start screen, kept between frames.
pub struct Motion {
    born: Option<f64>,
    last: f64,
    clock: f32,
    w: Spring,
    away: Spring,
    push: Spring,
    par: Spring,
    tilt: Vec2,
    tilt_goal: Vec2,
    pointer: Vec2,
    spin: f32,
    spin_v: f32,
    dragging: bool,
    turn_at: f32,
    leaving: Option<(f64, PathBuf)>,
    book: Vec<BookDot>,
    sky: Option<Sky>,
    doodles: Vec<Doodle>,
    covers: Vec<Option<(TextureHandle, TextureHandle)>>,
}

impl Default for Motion {
    fn default() -> Self {
        Motion {
            born: None,
            last: 0.0,
            clock: 0.0,
            w: Spring::new(2.4),
            away: Spring::new(3.2),
            push: Spring::new(7.0),
            par: Spring::new(2.0),
            tilt: Vec2::ZERO,
            tilt_goal: Vec2::ZERO,
            pointer: vec2(9.0, 9.0),
            spin: 0.0,
            spin_v: 0.0,
            dragging: false,
            turn_at: 3.4,
            leaving: None,
            book: Vec::new(),
            sky: None,
            doodles: Vec::new(),
            covers: Vec::new(),
        }
    }
}

impl Motion {
    /// Plays the opening again.
    fn replay(&mut self) {
        self.born = None;
        self.w = Spring::new(2.4);
        self.away = Spring::new(3.2);
        self.leaving = None;
        self.turn_at = 3.4;
    }
}

// ---------- The book of dots ----------

const PW: f32 = 0.6;
const PH: f32 = 0.84;

fn h1(k: f32) -> f32 {
    let v = (k as f64 * 12.9898).sin() * 43758.5453;
    (v - v.floor()) as f32
}

fn bend(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    0.2 * (1.0 - (-u * 6.0).exp()) - 0.05 * u
}

/// Lines of writing on a page: 0 for bare paper, 1 for text, 2 for the
/// heading; and which row.
fn writing(uv: [f32; 2], side: f32) -> (f32, f32) {
    let v = 1.0 - uv[1];
    let row = (v * 19.0).floor();
    let f = (v * 19.0).fract();
    let mut len = if row == 1.0 {
        0.55
    } else {
        0.72 + 0.26 * h1(row + side * 31.0)
    };
    if row.rem_euclid(6.0) == 5.0 {
        len *= 0.55;
    }
    let u = if side < 0.5 { 1.0 - uv[0] } else { uv[0] };
    let t = row > 0.0 && row < 18.0 && u > 0.12 && u < 0.12 + 0.78 * len && f > 0.34 && f < 0.7;
    (
        if t {
            if row == 1.0 { 2.0 } else { 1.0 }
        } else {
            0.0
        },
        row,
    )
}

fn page_pt(side: f32, uv: [f32; 2]) -> [f32; 3] {
    [
        if side < 0.5 { -1.0 } else { 1.0 } * (0.015 + uv[0] * PW),
        (uv[1] - 0.5) * PH,
        bend(uv[0]),
    ]
}

/// GLSL's `rot(a) * v`.
fn rot(a: f32, x: f32, y: f32) -> (f32, f32) {
    let (s, c) = a.sin_cos();
    (c * x + s * y, -s * x + c * y)
}

fn step(edge: f32, x: f32) -> f32 {
    if x >= edge { 1.0 } else { 0.0 }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

struct BookFrame {
    t: f32,
    w: f32,
    turn: f32,
    spin: f32,
    push: f32,
    away: f32,
    tilt: Vec2,
    pointer: Vec2,
}

const PITCH: f32 = 0.4;
const ZOOM: f32 = 1.38;

/// Where one dot is: screen offset (-1..1, y up), size, colour and alpha.
fn book_dot(d: &BookDot, u: &BookFrame) -> Option<(Vec2, f32, [f32; 3], f32)> {
    let s4 = d.seed;
    let uv = d.uv;
    let r0 = 0.32 + 0.72 * s4[2].powf(1.1);
    let a0 = s4[1] * TAU + u.t * 0.12 / (0.35 + r0 * r0);
    let mut dust = [
        a0.cos() * r0 * 0.86,
        a0.sin() * r0 * 0.86,
        (s4[3] - 0.5) * 0.24 * r0 * 0.86,
    ];
    (dust[1], dust[2]) = rot(0.2, dust[1], dust[2]);

    let mut b: [f32; 3];
    let alpha: f32;
    let (mut row, mut side, mut kind, mut line) = (-1.0, 0.0, 0.0, 0.0);
    match d.role {
        0 | 1 => {
            side = d.role as f32;
            b = page_pt(side, uv);
            (kind, row) = writing(uv, side);
            alpha = if kind > 0.5 {
                0.9
            } else {
                // Bare paper, but a few dots of grain and shade in the gutter.
                (step(0.93, s4[3]) * 0.35).max(step(s4[3], 0.75 - uv[0] * 7.0) * 0.6)
            };
        }
        2 => {
            // The page turning over.
            let p = u.turn;
            let x = uv[0];
            let a = p * PI + 0.55 * (p * PI).sin() * (x - 0.35);
            b = [
                a.cos() * (0.015 + x * PW),
                (uv[1] - 0.5) * PH,
                bend(x) * (1.0 - a.sin().abs()) + a.sin() * x * PW * 0.9,
            ];
            side = 1.0;
            (kind, row) = writing(uv, if p < 0.5 { 1.0 } else { 0.0 });
            let edge = s4[3] > 0.7;
            if edge {
                b = [
                    a.cos() * (0.015 + PW),
                    (uv[1] - 0.5) * PH,
                    bend(1.0) * (1.0 - a.sin().abs()) + a.sin() * PW * 0.9,
                ];
                kind = 0.0;
                line = 1.0;
            }
            alpha = (if edge {
                1.0
            } else if kind > 0.5 {
                0.8
            } else {
                0.0
            }) * smooth(0.0, 0.05, p)
                * (1.0 - smooth(0.95, 1.0, p));
        }
        3 => {
            // The block of pages under each side, hatched.
            let e = (s4[3] * 4.0).floor();
            let dd = uv[1];
            let z = mix(-0.06, 0.0, dd);
            if e < 1.5 {
                b = [
                    if e < 0.5 { -1.0 } else { 1.0 } * (0.015 + PW),
                    (uv[0] - 0.5) * PH,
                    bend(1.0) + z,
                ];
            } else {
                let x = uv[0] * 2.0 - 1.0;
                b = [
                    x.signum() * (0.015 + x.abs() * PW),
                    if e < 2.5 { -0.5 } else { 0.5 } * PH,
                    bend(x.abs()) + z,
                ];
            }
            alpha = step(0.55, (dd * 7.0).fract()) * 0.9;
        }
        4 => {
            b = [
                (uv[0] - 0.5) * (2.0 * PW + 0.1),
                (uv[1] - 0.5) * (PH + 0.06),
                -0.075,
            ];
            let rim = (uv[0] - 0.5).abs().max((uv[1] - 0.5).abs());
            alpha = smooth(0.47, 0.5, rim);
            line = 1.0;
        }
        5 => {
            // Outlines of both pages and the spine, like a pen line.
            side = step(0.5, s4[3]);
            let t = uv[0] * 4.0;
            let q = if t < 1.0 {
                [t, 0.0]
            } else if t < 2.0 {
                [1.0, t - 1.0]
            } else if t < 3.0 {
                [3.0 - t, 1.0]
            } else {
                [0.0, 4.0 - t]
            };
            b = page_pt(side, q);
            for (i, v) in b.iter_mut().enumerate() {
                *v += (s4[i] - 0.5) * 0.004;
            }
            alpha = 1.0;
            line = 1.0;
        }
        _ => {
            // Its shadow on the table, cross-hatched.
            let q = [(uv[0] - 0.5) * 1.75, (uv[1] - 0.5) * 1.25];
            b = [q[0] + 0.06, q[1] - 0.05, -0.09];
            let l = (q[0] / 0.82).hypot(q[1] / 0.58);
            let inside = 1.0 - smooth(0.82, 1.0, l);
            let hatch = step(0.72, ((q[0] + q[1]) * 26.0).rem_euclid(1.0))
                .max(step(0.8, ((q[0] - q[1]) * 26.0).rem_euclid(1.0)) * step(l, 0.6));
            alpha = inside * hatch * 0.3;
        }
    }
    b[1] += 0.012 * (u.t * 0.9).sin();
    // Lying open, tilted toward you as if read on a laptop screen.
    (b[1], b[2]) = rot(PITCH, b[1], b[2]);
    b[1] -= 0.06;
    for v in &mut b {
        *v *= ZOOM;
    }

    let order = 0.55 * (b[0].hypot(b[1]) * 1.3).clamp(0.0, 1.0) + 0.45 * s4[0];
    let w = smooth(order * 0.55, order * 0.55 + 0.45, u.w);
    let wa = 0.06 + 0.28 * s4[3] * s4[3];
    let mut p = [0.0; 3];
    for i in 0..3 {
        let wander = (s4[i] * 40.0 + u.t * (0.8 + s4[3])).sin() * wa;
        p[i] = mix(dust[i], b[i], w) + wander * w * (1.0 - w) * 2.2;
    }
    let dust_a = (0.18 + 0.55 * s4[2].powi(3)) * smooth(0.24, 0.4, r0);
    let mut a = mix(dust_a, alpha, w);
    if a < 0.01 {
        return None;
    }

    (p[0], p[2]) = rot(u.spin + u.tilt.x, p[0], p[2]);
    (p[1], p[2]) = rot(u.tilt.y, p[1], p[2]);
    let go = smooth(0.0, 1.0, u.away * 1.6 - s4[0] * 0.6);
    p[0] *= 1.0 + go * (0.6 + 1.4 * s4[1]);
    p[1] *= 1.0 + go * (0.6 + 1.4 * s4[1]);
    p[2] += go * (1.2 + 2.2 * s4[3]);
    a *= 1.0 - go;
    if a < 0.01 {
        return None;
    }

    let persp = 3.6 / (3.6 - p[2].min(2.9));
    let mut s = vec2(p[0], p[1]) * persp;
    let dv = s - u.pointer;
    s += dv / (dv.length() + 0.02) * (-dv.length_sq() * 14.0).exp() * u.push * 0.14;

    let k = 0.25 + 0.5 * smooth(-0.6, 0.8, -s.y);
    let ink = [ink_c().r() as f32, ink_c().g() as f32, ink_c().b() as f32];
    let ink2 = [
        ink2_c().r() as f32,
        ink2_c().g() as f32,
        ink2_c().b() as f32,
    ];
    let mut c = [
        mix(ink[0], ink2[0], k),
        mix(ink[1], ink2[1], k),
        mix(ink[2], ink2[2], k),
    ];
    let mut lit = 0.0;
    let mut hc = c;
    if kind > 0.5 {
        if side > 0.5 && (row == 3.0 || row == 4.0) {
            hc = [217.0, 70.0, 62.0];
            lit = 1.0;
        }
        if side > 0.5 && row == 8.0 {
            hc = [240.0, 184.0, 15.0];
            lit = 1.0;
        }
        if side < 0.5 && (row == 6.0 || row == 7.0) {
            hc = [47.0, 111.0, 228.0];
            lit = 1.0;
        }
        if side > 0.5 && row == 13.0 {
            hc = [125.0, 133.0, 151.0];
            lit = 1.0;
        }
    }
    let m = lit * smooth(0.6, 1.0, w);
    for i in 0..3 {
        c[i] = mix(c[i], hc[i], m);
    }
    let size = (0.0042 + 0.0034 * s4[3])
        * (1.0 + 0.5 * lit * w)
        * if kind > 1.5 { 1.35 } else { 1.0 }
        * if line > 0.5 { 1.15 } else { 1.0 };
    let size = mix(
        (0.0035 + 0.007 * s4[2] * s4[2]) * (0.6 + 0.8 * s4[3]),
        size,
        w,
    );
    Some((s, size * persp, c, a.clamp(0.0, 1.0)))
}

// ---------- Covers ----------

const ARTS: [&str; 4] = [
    // orbit, head, leaf, page (100 by 70)
    r#"<ellipse cx="50" cy="38" rx="40" ry="14"/><ellipse cx="50" cy="38" rx="40" ry="14" transform="rotate(60 50 38)"/><ellipse cx="50" cy="38" rx="40" ry="14" transform="rotate(-60 50 38)"/><circle cx="50" cy="38" r="5" fill="currentColor"/><circle cx="88" cy="35" r="2.5" fill="currentColor"/>"#,
    r#"<path d="M38 66c0-9-6-12-8-20-3-12 4-30 22-30 15 0 24 10 24 22 0 5-2 8-1 11l5 7-6 2c1 4 0 8-6 8h-7v6"/><path d="M45 28c4-6 14-6 17 1M47 36c5-3 10-2 13 2" stroke-dasharray="2 3"/>"#,
    r#"<path d="M20 62C26 26 58 10 84 8c-2 30-22 52-64 54Z"/><path d="M20 62C40 44 56 30 78 14M38 50l-4-14M50 40l-2-16M62 30v-12M46 46l14 0M58 36h12"/>"#,
    r#"<path d="M30 8h30l12 12v46H30Z"/><path d="M60 8v12h12M38 32h26M38 40h26M38 48h18"/>"#,
];

const MINI_ARTS: [&str; 4] = [
    // the same, small (24 by 30)
    r#"<ellipse cx="12" cy="18" rx="9" ry="3.5"/><ellipse cx="12" cy="18" rx="9" ry="3.5" transform="rotate(60 12 18)"/><circle cx="12" cy="18" r="1.4" fill="currentColor"/>"#,
    r#"<path d="M8 28c0-3-3-4-3-8 0-5 3-9 8-9 4 0 7 3 7 7 0 2 1 3 2 4l-2 1v3h-4v2"/>"#,
    r#"<path d="M5 27C6 16 14 11 21 10c0 9-6 16-16 17ZM5 27 18 13"/>"#,
    r#"<path d="M6 8h9l4 4v16H6ZM9 17h7M9 21h7"/>"#,
];

/// Cover colour and its ink, and whether it needs an outline (pale covers).
const COVERS: [(&str, &str, bool); 4] = [
    ("#2340b0", "#f4efe2", false),
    ("#f4efe2", "#2340b0", true),
    ("#14205e", "#e9dfc6", false),
    ("#dfe5f6", "#14205e", true),
];

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Breaks a title into at most `rows` lines of about `chars` characters.
fn wrap_title(s: &str, chars: usize, rows: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let word: String = word.chars().take(chars).collect();
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > chars {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            let keep: String = last.chars().take(chars.saturating_sub(1)).collect();
            *last = format!("{}…", keep.trim_end());
        }
    }
    lines
}

fn svg_options() -> &'static resvg::usvg::Options<'static> {
    static O: OnceLock<resvg::usvg::Options<'static>> = OnceLock::new();
    O.get_or_init(|| {
        let mut o = resvg::usvg::Options::default();
        o.fontdb_mut()
            .load_font_data(crate::rich::NEWSREADER.to_vec());
        o.fontdb_mut().load_font_data(crate::rich::INTER.to_vec());
        o
    })
}

fn render_svg(svg: &str, w: u32, h: u32) -> Option<egui::ColorImage> {
    let tree = resvg::usvg::Tree::from_str(svg, svg_options()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    let size = tree.size();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height()),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .pixels()
        .iter()
        .map(|p| Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha()))
        .collect();
    Some(egui::ColorImage::new([w as usize, h as usize], pixels))
}

/// A drawn cover for a PDF (big, with its title) and a small one.
fn make_covers(
    ctx: &egui::Context,
    i: usize,
    d: &DocSummary,
) -> Option<(TextureHandle, TextureHandle)> {
    let (cv, ct, pale) = COVERS[i % COVERS.len()];
    let art = (d
        .recent
        .title
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize)
        % ARTS.len();
    let outline = if pale {
        r##"<rect x=".5" y=".5" width="119" height="159" rx="4" fill="none" stroke="#2743a8" stroke-width="1"/>"##
    } else {
        ""
    };
    let lines = wrap_title(&d.recent.title, 13, 3);
    let mut title = String::new();
    for (k, l) in lines.iter().enumerate() {
        title.push_str(&format!(
            r#"<text x="16" y="{}" font-size="14.5" font-weight="600">{}</text>"#,
            24.0 + k as f32 * 16.0,
            escape(l)
        ));
    }
    let sub = if d.recent.page_count > 0 {
        format!("{} pages", d.recent.page_count)
    } else {
        "PDF".into()
    };
    let sub_y = 24.0 + lines.len() as f32 * 16.0 + 2.0;
    let big = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="160" viewBox="0 0 120 160">
<defs><linearGradient id="sp" x1="0" x2="1"><stop offset="0" stop-color="#000" stop-opacity=".28"/><stop offset=".7" stop-color="#000" stop-opacity=".05"/><stop offset="1" stop-color="#fff" stop-opacity=".18"/></linearGradient>
<pattern id="st" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect x="5" width="1" height="6" fill="#fff" fill-opacity=".07"/></pattern>
<clipPath id="c"><rect width="120" height="160" rx="4"/></clipPath></defs>
<g clip-path="url(#c)"><rect width="120" height="160" fill="{cv}"/><rect width="120" height="160" fill="url(#st)"/><rect width="9" height="160" fill="url(#sp)"/></g>{outline}
<g font-family="Newsreader" fill="{ct}">{title}</g>
<text x="16" y="{sub_y}" font-family="Inter" font-size="9" fill="{ct}" fill-opacity=".85">{sub}</text>
<svg x="14" y="82" width="98" height="70" viewBox="0 0 100 70" fill="none" stroke="{ct}" stroke-width="1.2">{art}</svg>
</svg>"##,
        art = ARTS[art].replace("currentColor", ct),
    );
    let mini = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="48" viewBox="0 0 36 48">
<rect width="36" height="48" rx="2" fill="{cv}"/>{line}<rect width="4" height="48" fill="#000" fill-opacity=".25"/>
<svg x="8" y="5" width="24" height="39" viewBox="0 0 24 30" fill="none" stroke="{ct}" stroke-width="1">{art}</svg></svg>"##,
        line = if pale {
            r##"<rect x=".5" y=".5" width="35" height="47" rx="2" fill="none" stroke="#2743a8"/>"##
        } else {
            ""
        },
        art = MINI_ARTS[art].replace("currentColor", ct),
    );
    let big = render_svg(&big, 360, 480)?;
    let mini = render_svg(&mini, 144, 192)?;
    Some((
        ctx.load_texture("ink-cover", big, egui::TextureOptions::LINEAR),
        ctx.load_texture("ink-mini", mini, egui::TextureOptions::LINEAR),
    ))
}

/// Draws a texture on a card that swings open about its left edge by
/// `angle` (radians), seen with some perspective; `lift` raises it toward you.
fn swung(
    p: &Painter,
    tex: &TextureHandle,
    rect: Rect,
    angle: f32,
    lift: f32,
    turn: f32,
    tint: Color32,
) {
    let persp = 700.0;
    let c = rect.center();
    let cols = 8;
    let mut m = Mesh::with_texture(tex.id());
    for j in 0..=cols {
        let u = j as f32 / cols as f32;
        let x3 = rect.left() + u * rect.width() * angle.cos();
        let z = u * rect.width() * angle.sin() - lift;
        let k = persp / (persp + z);
        for v in [0.0, 1.0] {
            let y = rect.top() + v * rect.height();
            let pos = pos2(c.x + (x3 - c.x) * k, c.y + (y - c.y) * k);
            m.vertices.push(Vertex {
                pos,
                uv: pos2(u, v),
                color: tint,
            });
        }
    }
    for j in 0..cols as u32 {
        let a = j * 2;
        m.add_triangle(a, a + 1, a + 2);
        m.add_triangle(a + 1, a + 3, a + 2);
    }
    if turn != 0.0 {
        m.rotate(egui::emath::Rot2::from_angle(turn), rect.left_bottom());
    }
    p.add(Shape::mesh(m));
}

// ---------- Pieces shared by both looks ----------

/// A card drawn like a pen sketch: cream sheet with one ink outline.
fn sheet_card(p: &Painter, r: Rect, fill: Color32) {
    p.rect_filled(r, 16.0, fill);
    p.rect_stroke(r, 16.0, Stroke::new(1.5, ink_c()), StrokeKind::Inside);
}

fn chip_size(p: &Painter, ink: Ink, count: Option<usize>, font: f32) -> (Arc<Galley>, Vec2) {
    let label = ink.priority().map(|q| q.short()).unwrap_or("");
    let t = match count {
        Some(n) => format!("{label} {n}"),
        None => label.to_string(),
    };
    let g = p.layout_no_wrap(t, sans_sb(font), chip_text(ink));
    let size = vec2(g.size().x.max(8.0) + 10.0, 16.0);
    (g, size)
}

/// The P label on its colour. Returns its width.
fn chip(p: &Painter, at: Pos2, ink: Ink, count: Option<usize>, font: f32) -> f32 {
    let (g, size) = chip_size(p, ink, count, font);
    let r = Rect::from_min_size(at, size);
    p.rect_filled(r, 3.0, ink_colour(ink));
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    size.x
}

fn chips(p: &Painter, at: Pos2, d: &DocSummary, font: f32) -> f32 {
    let mut x = at.x;
    for (i, q) in Priority::ALL.iter().enumerate() {
        if d.counts[i] > 0 {
            x += chip(p, pos2(x, at.y), Ink::Priority(*q), Some(d.counts[i]), font) + 4.0;
        }
    }
    x - at.x
}

fn chips_width(p: &Painter, d: &DocSummary, font: f32) -> f32 {
    Priority::ALL
        .iter()
        .enumerate()
        .filter(|(i, _)| d.counts[*i] > 0)
        .map(|(i, q)| chip_size(p, Ink::Priority(*q), Some(d.counts[i]), font).1.x + 4.0)
        .sum()
}

/// A pill button. Returns whether it was clicked, and its width.
#[allow(clippy::too_many_arguments)]
fn pill(
    ui: &egui::Ui,
    p: &Painter,
    id: Id,
    at: Pos2,
    icon: Option<&'static str>,
    label: &str,
    filled: bool,
    size: f32,
) -> (bool, f32) {
    let g = p.layout_no_wrap(
        label.to_owned(),
        if filled { sans_sb(size) } else { sans(size) },
        if filled { paper_c() } else { ink_c() },
    );
    let icon_w = if icon.is_some() { 29.0 } else { 0.0 };
    let w = g.size().x + icon_w + if filled { 44.0 } else { 40.0 };
    let rect = Rect::from_min_size(at, vec2(w, 44.0));
    let resp = ui.interact(rect, id, Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(id.with("h"), resp.hovered(), 0.25);
    let press = if resp.is_pointer_button_down_on() {
        0.97
    } else {
        1.0
    };
    let r = Rect::from_center_size(rect.center() - vec2(0.0, hover), rect.size() * press);
    if filled {
        p.rect_filled(r, 22.0, if resp.hovered() { ink2_c() } else { ink_c() });
    } else {
        if resp.hovered() {
            p.rect_filled(r, 22.0, fade(ink_c(), 0.06));
        }
        p.rect_stroke(r, 22.0, Stroke::new(1.0, ink_c()), StrokeKind::Inside);
    }
    let mut x = r.left() + if filled { 22.0 } else { 20.0 };
    if let Some(svg) = icon {
        icons::paint(
            p,
            svg,
            pos2(x + 10.0, r.center().y),
            20.0,
            if filled { paper_c() } else { ink_c() },
        );
        x += icon_w;
    }
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, ink_c());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    (resp.clicked(), w)
}

/// The big card's words: what you read last, your latest highlight, and
/// the buttons.
struct HeroText {
    eyebrow: Arc<Galley>,
    title: Arc<Galley>,
    sub: Arc<Galley>,
    quote: Option<(Ink, Arc<Galley>)>,
    warning: Option<Arc<Galley>>,
    can_continue: bool,
    open_label: &'static str,
    /// The buttons go one under the other (upright phones).
    stacked: bool,
}

impl HeroText {
    fn new(p: &Painter, home: &Home, width: f32, title_size: f32) -> HeroText {
        let Some(d) = home.docs.first() else {
            return HeroText {
                eyebrow: p.layout_no_wrap("Welcome to MarkitPDF".into(), sans_sb(13.0), ink_c()),
                title: text(
                    p,
                    "Open a PDF to start reading",
                    serif_md(title_size),
                    ink2_c(),
                    width,
                    2,
                    None,
                ),
                sub: text(
                    p,
                    "Highlight in four colours, P1 to P4, keep notes beside them, and come back to where you left off.",
                    sans(15.0),
                    soft_c(),
                    width.min(560.0),
                    3,
                    None,
                ),
                quote: None,
                warning: None,
                can_continue: false,
                open_label: "Open a PDF…",
                stacked: false,
            };
        };
        let mut sub = Vec::new();
        if d.recent.page_count > 0 {
            let at = d.recent.last_page.min(d.recent.page_count - 1);
            sub.push(format!("Page {} of {}", at + 1, d.recent.page_count));
        }
        sub.push(format!(
            "{} mark{}",
            d.marks,
            if d.marks == 1 { "" } else { "s" }
        ));
        let when = ago(&d.recent.opened_at, time::OffsetDateTime::now_utc());
        if !when.is_empty() {
            sub.push(format!("Opened {}", when.to_lowercase()));
        }
        let quote = if home.missing {
            None
        } else {
            d.latest.as_ref().map(|(ink, words)| {
                let (_, chip) = chip_size(p, *ink, None, 10.0);
                let lead = if ink.priority().is_some() {
                    chip.x + 6.0
                } else {
                    0.0
                };
                let mut job = LayoutJob::default();
                job.append(
                    &format!("“{}”", truncate_words(words, 190)),
                    lead,
                    TextFormat {
                        font_id: serif(19.0),
                        color: ink2_c(),
                        line_height: Some(27.5),
                        ..Default::default()
                    },
                );
                job.wrap = TextWrapping {
                    max_width: (width - 18.0).min(560.0),
                    max_rows: 3,
                    break_anywhere: false,
                    overflow_character: Some('…'),
                };
                (*ink, p.layout_job(job))
            })
        };
        let warning = home.missing.then(|| {
            text(
                p,
                &format!(
                    "This PDF isn't at {} any more. Open it again from where it is now.",
                    d.recent.path.display()
                ),
                sans(14.0),
                shade(0xb8322c, 0xff9a90),
                width.min(560.0),
                3,
                None,
            )
        });
        HeroText {
            eyebrow: p.layout_no_wrap("Pick up where you left off".into(), sans_sb(13.0), ink_c()),
            title: text(
                p,
                &d.recent.title,
                serif_md(title_size),
                ink2_c(),
                width,
                2,
                None,
            ),
            sub: text(p, &sub.join(" · "), sans(15.0), soft_c(), width, 2, None),
            quote,
            warning,
            can_continue: !home.missing,
            open_label: "Open another PDF…",
            stacked: !home.missing && width < 400.0,
        }
    }

    fn quote_gap(&self) -> (f32, f32) {
        (16.0, 20.0)
    }

    fn height(&self) -> f32 {
        let (qa, qb) = self.quote_gap();
        let mut h = self.eyebrow.size().y + 10.0 + self.title.size().y + 10.0 + self.sub.size().y;
        if let Some((_, q)) = &self.quote {
            h += qa + q.size().y + qb;
        } else if let Some(w) = &self.warning {
            h += qa + w.size().y + qb;
        } else {
            h += 22.0;
        }
        h + if self.stacked { 98.0 } else { 44.0 }
    }

    /// Paints the words; `t` is seconds since the screen appeared and
    /// `delays` the entrance delays. Returns a button press.
    fn paint(
        &self,
        ui: &egui::Ui,
        p: &Painter,
        at: Pos2,
        t: f32,
        delays: [f32; 5],
        bar_grows: bool,
    ) -> Option<bool> {
        let mut y = at.y;
        let piece = |delay: f32| {
            let (a, dy) = rise(t, delay);
            (faded(p, a), dy)
        };
        let (pp, dy) = piece(delays[0]);
        pp.galley(pos2(at.x, y + dy), self.eyebrow.clone(), ink_c());
        y += self.eyebrow.size().y + 10.0;
        let (pp, dy) = piece(delays[1]);
        pp.galley(pos2(at.x, y + dy), self.title.clone(), ink2_c());
        y += self.title.size().y + 10.0;
        let (pp, dy) = piece(delays[2]);
        pp.galley(pos2(at.x, y + dy), self.sub.clone(), soft_c());
        y += self.sub.size().y;
        let (qa, qb) = self.quote_gap();
        let (pp, dy) = piece(delays[3]);
        if let Some((ink, q)) = &self.quote {
            y += qa;
            let h = q.size().y;
            let grow = if bar_grows { out((t - 0.6) / 0.5) } else { 1.0 };
            pp.line_segment(
                [
                    pos2(at.x + 1.0, y + dy),
                    pos2(at.x + 1.0, y + dy + h * grow),
                ],
                Stroke::new(2.5, ink_colour(*ink)),
            );
            if ink.priority().is_some() {
                chip(&pp, pos2(at.x + 18.0, y + dy + 6.0), *ink, None, 10.0);
            }
            pp.galley(pos2(at.x + 18.0, y + dy), q.clone(), ink2_c());
            y += h + qb;
        } else if let Some(w) = &self.warning {
            y += qa;
            pp.galley(pos2(at.x, y + dy), w.clone(), ink2_c());
            y += w.size().y + qb;
        } else {
            y += 22.0;
        }
        let (pp, dy) = piece(delays[4]);
        let mut x = at.x;
        let mut pressed = None;
        if self.can_continue {
            let (c, w) = pill(
                ui,
                &pp,
                Id::unique("ink-continue"),
                pos2(x, y + dy),
                Some(icons::BOOK_OPEN),
                "Continue reading",
                true,
                15.0,
            );
            if c {
                pressed = Some(true);
            }
            if self.stacked {
                y += 54.0;
            } else {
                x += w + 12.0;
            }
        }
        let (c, _) = pill(
            ui,
            &pp,
            Id::unique("ink-open"),
            pos2(x, y + dy),
            if self.can_continue {
                None
            } else {
                Some(icons::FILE_PLUS)
            },
            self.open_label,
            !self.can_continue,
            15.0,
        );
        if c {
            pressed = Some(false);
        }
        pressed
    }
}

fn heading(p: &Painter, at: Pos2, title: &str, extra: Option<String>) -> f32 {
    let g = p.layout_no_wrap(title.into(), serif_md(24.0), ink2_c());
    let h = g.size().y;
    let w = g.size().x;
    p.galley(at, g, ink2_c());
    if let Some(e) = extra {
        let s = p.layout_no_wrap(e, sans(13.0), soft_c());
        let sy = at.y + h - s.size().y - 4.0;
        p.galley(pos2(at.x + w + 12.0, sy), s, soft_c());
    }
    h
}

fn progress(p: &Painter, r: Rect, frac: f32, grow: f32) {
    p.rect_filled(r, 2.0, rule());
    let mut f = r;
    f.set_width(r.width() * frac.clamp(0.03, 1.0) * grow);
    p.rect_filled(f, 2.0, ink_c());
}

fn doc_frac(d: &DocSummary) -> Option<f32> {
    (d.recent.page_count > 0).then(|| (d.recent.last_page + 1) as f32 / d.recent.page_count as f32)
}

fn doc_meta(d: &DocSummary) -> String {
    let when = ago(&d.recent.opened_at, time::OffsetDateTime::now_utc());
    match (d.recent.page_count > 0, when.is_empty()) {
        (true, false) => format!(
            "Page {} of {} · {when}",
            d.recent.last_page + 1,
            d.recent.page_count
        ),
        (true, true) => format!("Page {} of {}", d.recent.last_page + 1, d.recent.page_count),
        (false, false) => format!("Opened {}", when.to_lowercase()),
        (false, true) => String::new(),
    }
}

fn dashed(p: &Painter, r: Rect, radius: f32) {
    let stroke = Stroke::new(1.5, ink_c());
    let k = radius;
    let pts = [
        vec![pos2(r.left() + k, r.top()), pos2(r.right() - k, r.top())],
        vec![
            pos2(r.right(), r.top() + k),
            pos2(r.right(), r.bottom() - k),
        ],
        vec![
            pos2(r.right() - k, r.bottom()),
            pos2(r.left() + k, r.bottom()),
        ],
        vec![pos2(r.left(), r.bottom() - k), pos2(r.left(), r.top() + k)],
    ];
    for line in pts {
        p.extend(Shape::dashed_line(&line, stroke, 4.0, 3.0));
    }
    // Round corners, drawn in short arcs.
    for (c, a0) in [
        (pos2(r.left() + k, r.top() + k), 180.0f32),
        (pos2(r.right() - k, r.top() + k), 270.0),
        (pos2(r.right() - k, r.bottom() - k), 0.0),
        (pos2(r.left() + k, r.bottom() - k), 90.0),
    ] {
        let pts: Vec<Pos2> = (0..=6)
            .map(|i| {
                let a = (a0 + i as f32 * 15.0).to_radians();
                c + vec2(a.cos(), a.sin()) * k
            })
            .collect();
        p.add(Shape::line(pts, stroke));
    }
}

fn hover_cursor(ui: &egui::Ui, r: &egui::Response) {
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

/// Seconds since the screen appeared, and the time step.
fn tick(m: &mut Motion, now: f64) -> (f32, f32) {
    let born = *m.born.get_or_insert(now);
    let dt = if m.last > 0.0 {
        ((now - m.last) as f32).clamp(0.0, 0.05)
    } else {
        0.0
    };
    m.last = now;
    m.clock += dt;
    ((now - born) as f32, dt)
}

// ---------- The screen ----------

impl Home {
    /// Shows the ink start screen in 2D or 3D.
    pub fn show_ink(
        &mut self,
        ui: &mut egui::Ui,
        look: StartScreen,
        dark: bool,
    ) -> Option<HomeAction> {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let mut action = None;
        let (t, dt) = tick(&mut self.ink, now);
        ctx.request_repaint();
        if self.ink.covers.len() != self.docs.len() {
            self.ink.covers = self
                .docs
                .iter()
                .enumerate()
                .map(|(i, d)| make_covers(&ctx, i, d))
                .collect();
        }
        if self.ink.doodles.is_empty() {
            self.ink.doodles = doodles();
        }
        let view = ui.max_rect();
        let three = look == StartScreen::Ink3D;

        // Layers fixed to the window, behind the cards.
        if three {
            self.paint_sky(ui, view, t, dt);
        } else {
            self.paint_doodles(ui.painter(), view, t);
        }

        let pad = (view.width() * 0.04).clamp(16.0, 48.0);
        let width = view.width().min(1240.0) - 2.0 * pad;
        let mut inner = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt("ink-home")
            .show(ui, |ui| {
                let left = ui.max_rect().center().x - width / 2.0;
                let top = ui.max_rect().top();
                let p = ui.painter().clone();
                let mut y = top;
                y = self.nav(ui, &p, pos2(left, y), width, look, dark, &mut action);
                y = if three {
                    self.page_3d(ui, &p, pos2(left, y), width, view, t, dt, &mut action)
                } else {
                    self.page_2d(ui, &p, pos2(left, y), width, view, t, &mut action)
                };
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), y - top), Sense::hover());
                inner = Some(rect);
            });

        // Continue reading in 3D: the dots fly toward you first.
        if let Some((at, path)) = &self.ink.leaving
            && now - at > 0.65
        {
            action = Some(HomeAction::Open(path.clone(), None));
            self.ink.leaving = None;
        }
        action
    }

    #[allow(clippy::too_many_arguments)]
    fn nav(
        &mut self,
        ui: &egui::Ui,
        p: &Painter,
        at: Pos2,
        width: f32,
        look: StartScreen,
        dark: bool,
        action: &mut Option<HomeAction>,
    ) -> f32 {
        let h = 56.0;
        let mid = at.y + h / 2.0;
        let tex = textures(ui.ctx());
        if let Some(logo) = &tex.logo {
            p.image(
                logo.id(),
                Rect::from_center_size(pos2(at.x + 15.0, mid), Vec2::splat(30.0)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let g = p.layout_no_wrap("MarkitPDF".into(), serif(18.0), ink2_c());
        p.galley(pos2(at.x + 39.0, mid - g.size().y / 2.0), g, ink2_c());
        p.line_segment(
            [pos2(at.x, at.y + h), pos2(at.x + width, at.y + h)],
            Stroke::new(1.0, rule()),
        );
        // Right side: the 2D and 3D tabs.
        let mut x = at.x + width;
        for (label, which) in [("3D", StartScreen::Ink3D), ("2D", StartScreen::Ink2D)] {
            let g = p.layout_no_wrap(label.into(), sans_sb(13.0), ink_c());
            let w = g.size().x + 26.0;
            let r = Rect::from_center_size(pos2(x - w / 2.0, mid), vec2(w, 30.0));
            let resp = ui
                .interact(r, Id::unique(("ink-tab", label)), Sense::click())
                .on_hover_text(if which == StartScreen::Ink3D {
                    "Ink dots that gather into a book"
                } else {
                    "A page drawn in ink"
                });
            hover_cursor(ui, &resp);
            if look == which {
                p.rect_filled(r, 15.0, sheet_c());
                p.rect_stroke(r, 15.0, Stroke::new(1.0, ink_c()), StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(r, 15.0, fade(ink_c(), 0.06));
            }
            p.galley(r.center() - g.size() / 2.0, g, ink_c());
            if resp.clicked() && look != which {
                *action = Some(HomeAction::Look(which));
                self.ink.replay();
            }
            x -= w + 8.0;
        }
        // The light and dark slider.
        let track = Rect::from_center_size(pos2(x - 12.0 - 27.0, mid), vec2(54.0, 28.0));
        let resp = ui.interact(track, Id::unique("ink-night"), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, dark, "Dark start screen")
        });
        hover_cursor(ui, &resp);
        let k = night();
        let line = if resp.hovered() || resp.has_focus() {
            1.6
        } else {
            1.0
        };
        p.rect_filled(track, 14.0, sheet_c());
        p.rect_stroke(track, 14.0, Stroke::new(line, ink_c()), StrokeKind::Inside);
        let knob = pos2(track.left() + 14.0 + 26.0 * k, mid);
        for (svg, side) in [(icons::SUN, 14.0), (icons::MOON, 40.0)] {
            let here = 1.0 - ((knob.x - track.left() - side).abs() / 26.0).min(1.0);
            if here < 1.0 {
                let c = fade(ink_c(), 0.55 * (1.0 - here));
                icons::paint(p, svg, pos2(track.left() + side, mid), 14.0, c);
            }
        }
        p.circle_filled(knob, 11.0, ink_c());
        let svg = if k < 0.5 { icons::SUN } else { icons::MOON };
        icons::paint(p, svg, knob, 14.0, paper_c());
        if resp.clicked() {
            *action = Some(HomeAction::Dark(!dark));
        }
        resp.on_hover_text(if dark { "Light" } else { "Dark" });
        at.y + h
    }

    fn footer(&self, p: &Painter, at: Pos2, width: f32, three: bool, t: f32) -> f32 {
        let cmd = if cfg!(target_os = "macos") {
            "⌘O"
        } else {
            "Ctrl+O"
        };
        let mut hints = Vec::new();
        if !phone::is_phone() {
            hints.push(format!("{cmd} Open"));
            hints.push("Drop a PDF anywhere on this window".into());
        }
        if three {
            hints.push("Drag the book to turn it".into());
        }
        hints.push(
            phone::say(
                "Right-click a page for the tool wheel",
                "Hold a page for the tool wheel",
            )
            .into(),
        );
        let g = p.layout_no_wrap(hints.join("      "), sans(12.0), soft_c());
        let (a, dy) = rise(t, 0.6);
        let pp = faded(p, a);
        let r = Rect::from_center_size(
            pos2(at.x + width / 2.0, at.y + 16.0 + dy),
            g.size() + vec2(32.0, 8.0),
        );
        if three {
            pp.rect_filled(r, 14.0, see_through(paper_c(), 230));
        }
        pp.galley(r.center() - g.size() / 2.0, g, soft_c());
        at.y + 32.0
    }

    // ---------- 3D ----------

    #[allow(clippy::too_many_arguments)]
    fn page_3d(
        &mut self,
        ui: &egui::Ui,
        p: &Painter,
        at: Pos2,
        width: f32,
        view: Rect,
        t: f32,
        dt: f32,
        action: &mut Option<HomeAction>,
    ) -> f32 {
        let card_fill = see_through(sheet_c(), 214);
        let mut y = at.y + 14.0;
        // The big card: the book of dots, then the words.
        // On an upright phone everything goes one under the other.
        let narrow = phone::narrow(width);
        let book = if narrow {
            (width * 0.72).min(view.height() * 0.32)
        } else {
            370.0f32.min(view.height() * 0.4).max(220.0)
        };
        let text_x = if narrow { 22.0 } else { 30.0 + book + 44.0 };
        let text_w = width - text_x - if narrow { 22.0 } else { 44.0 };
        let title_size = (view.width() * 0.034).clamp(30.0, 46.0);
        let hero = HeroText::new(p, self, text_w, title_size);
        let h = if narrow {
            book + hero.height() + 30.0
        } else {
            book.max(hero.height()) + 24.0
        };
        let card = Rect::from_min_size(pos2(at.x, y), vec2(width, h));
        let (a, dy) = rise(t, 0.0);
        let pc = faded(p, a);
        sheet_card(&pc, card.translate(vec2(0.0, dy)), card_fill);
        let book_at = if narrow {
            pos2(at.x + (width - book) / 2.0, y + 4.0 + dy)
        } else {
            pos2(at.x + 30.0, y + (h - book) / 2.0 + dy)
        };
        self.paint_book(
            ui,
            p,
            Rect::from_min_size(book_at, Vec2::splat(book)),
            t,
            dt,
        );
        let ty = if narrow {
            y + book + 10.0
        } else {
            y + (h - hero.height()) / 2.0
        };
        if let Some(go) = hero.paint(
            ui,
            p,
            pos2(at.x + text_x, ty),
            t,
            [0.0, 0.1, 0.18, 0.26, 0.34],
            false,
        ) {
            self.press(go, true, action);
        }
        y += h + 18.0;

        // Recent, on a shelf; latest notes, on index cards.
        let gap = 26.0;
        let left_w = if narrow {
            width
        } else {
            (width - gap) * 1.35 / 2.35
        };
        let right_w = if narrow { width } else { width - gap - left_w };
        let pad = 22.0;
        let inner_l = left_w - 2.0 * pad;
        // Upright phones: rows of three on the shelf.
        let per_row = if narrow { 3 } else { 5 };
        let cols = per_row as f32;
        let col_gap = 14.0;
        let col_w = (inner_l - (cols - 1.0) * col_gap) / cols;
        let cover_h = col_w * 4.0 / 3.0;
        let others: Vec<usize> = (1..self.docs.len()).take(4).collect();
        let spot = |k: usize| {
            vec2(
                (k % per_row) as f32 * (col_w + col_gap),
                (k / per_row) as f32 * (cover_h + 92.0),
            )
        };
        let shelf_h = (cover_h + 92.0) * (others.len() / per_row + 1) as f32;
        let head_h = 32.0 + 12.0;
        let notes = &self.notes[..self.notes.len().min(3)];
        let note_cards: Vec<(Arc<Galley>, Arc<Galley>, Ink)> = notes
            .iter()
            .map(|n| {
                let lead = if n.ink.priority().is_some() {
                    chip_size(p, n.ink, None, 9.0).1.x + 6.0
                } else {
                    0.0
                };
                let mut job = LayoutJob::default();
                job.append(
                    &n.text,
                    lead,
                    TextFormat {
                        font_id: serif(16.0),
                        color: ink2_c(),
                        line_height: Some(24.0),
                        ..Default::default()
                    },
                );
                job.wrap = TextWrapping {
                    max_width: right_w - 2.0 * pad - 28.0,
                    max_rows: 2,
                    break_anywhere: false,
                    overflow_character: Some('…'),
                };
                let src = format!(
                    "{} · p. {}",
                    self.docs
                        .get(n.doc)
                        .map(|d| d.recent.title.as_str())
                        .unwrap_or(""),
                    n.page + 1
                );
                (
                    p.layout_job(job),
                    text(
                        p,
                        &src,
                        sans(12.0),
                        soft_c(),
                        right_w - 2.0 * pad - 28.0,
                        1,
                        None,
                    ),
                    n.ink,
                )
            })
            .collect();
        let notes_h: f32 = note_cards
            .iter()
            .map(|(g, s, _)| g.size().y + 6.0 + s.size().y + 18.0 + 8.0)
            .sum::<f32>()
            .max(60.0);
        let (row_h, notes_card_h) = if narrow {
            (head_h + shelf_h + 40.0, head_h + notes_h + 40.0)
        } else {
            let h = head_h + shelf_h.max(notes_h) + 40.0;
            (h, h)
        };

        let lr = Rect::from_min_size(pos2(at.x, y), vec2(left_w, row_h));
        let (a, dy) = rise(t, 0.42);
        let pc = faded(p, a);
        sheet_card(&pc, lr.translate(vec2(0.0, dy)), card_fill);
        heading(
            &pc,
            pos2(lr.left() + pad, lr.top() + 20.0 + dy),
            "Recent",
            Some(match others.len() {
                0 => "Nothing else yet".into(),
                1 => "1 PDF".into(),
                n => format!("{n} PDFs"),
            }),
        );
        let sy = lr.top() + 20.0 + head_h;
        for (k, &i) in others.iter().enumerate() {
            let at = pos2(lr.left() + pad, sy) + spot(k);
            if self.volume(ui, p, at, col_w, i, t, 0.5 + k as f32 * 0.09) {
                *action = Some(HomeAction::Open(self.docs[i].recent.path.clone(), None));
            }
        }
        // The drop tile.
        let k = others.len();
        let delay = 0.5 + k as f32 * 0.09;
        let e = out((t - delay) / 0.8);
        let tile = Rect::from_min_size(
            pos2(lr.left() + pad, sy - 26.0 * (1.0 - e)) + spot(k),
            vec2(col_w, cover_h),
        );
        let resp = ui.interact(tile, Id::unique("ink-drop3"), Sense::click());
        hover_cursor(ui, &resp);
        let pt = faded(p, e);
        if resp.hovered() {
            pt.rect_filled(tile, 6.0, fade(ink_c(), 0.05));
        }
        dashed(&pt, tile, 6.0);
        icons::paint(
            &pt,
            icons::DROP,
            pos2(tile.center().x, tile.center().y - 24.0),
            26.0,
            ink_c(),
        );
        let g = text(
            &pt,
            phone::say("Drop a PDF here or click to choose", "Tap to choose a PDF"),
            sans(11.5),
            ink_c(),
            col_w - 16.0,
            4,
            None,
        );
        let gx = tile.center().x - g.size().x / 2.0;
        pt.galley(pos2(gx, tile.center().y - 4.0), g, ink_c());
        if resp.clicked() {
            *action = Some(HomeAction::Pick);
        }

        let rr = if narrow {
            y += row_h + 18.0;
            Rect::from_min_size(pos2(at.x, y), vec2(right_w, notes_card_h))
        } else {
            Rect::from_min_size(pos2(at.x + left_w + gap, y), vec2(right_w, row_h))
        };
        let (a, dy) = rise(t, 0.48);
        let pc = faded(p, a);
        sheet_card(&pc, rr.translate(vec2(0.0, dy)), card_fill);
        heading(
            &pc,
            pos2(rr.left() + pad, rr.top() + 20.0 + dy),
            "Latest notes",
            None,
        );
        let mut ny = rr.top() + 20.0 + head_h;
        if note_cards.is_empty() {
            let g = text(
                &pc,
                "Highlight something and your notes show up here.",
                sans(13.0),
                soft_c(),
                right_w - 2.0 * pad,
                3,
                None,
            );
            pc.galley(pos2(rr.left() + pad, ny + dy), g, soft_c());
        }
        for (i, (g, src, ink)) in note_cards.into_iter().enumerate() {
            let ch = g.size().y + 6.0 + src.size().y + 18.0;
            let delay = 0.6 + i as f32 * 0.1;
            let e = out((t - delay) / 0.8);
            let r = Rect::from_min_size(pos2(rr.left() + pad, ny), vec2(right_w - 2.0 * pad, ch));
            let id = Id::unique(("ink-note3", i));
            let resp = ui.interact(r, id, Sense::click());
            hover_cursor(ui, &resp);
            let hv = ui
                .ctx()
                .animate_bool_with_time(id.with("h"), resp.hovered(), 0.35);
            let r = r.translate(vec2(4.0 * hv, -26.0 * (1.0 - e)));
            let pn = faded(p, e);
            pn.rect_filled(r, 6.0, see_through(shade(0xfffcf3, 0x202024), 184));
            pn.rect_stroke(r, 6.0, Stroke::new(1.0, rule()), StrokeKind::Inside);
            let tx = r.left() + 14.0;
            let ty = r.top() + 10.0;
            // Ruled like an index card.
            for row in &g.rows {
                let ly = ty + row.rect().bottom() - 0.5;
                pn.line_segment(
                    [pos2(tx, ly), pos2(r.right() - 14.0, ly)],
                    Stroke::new(1.0, rule()),
                );
            }
            if ink.priority().is_some() {
                chip(&pn, pos2(tx, ty + 4.0), ink, None, 9.0);
            } else {
                pn.circle_filled(pos2(tx + 5.0, ty + 12.0), 5.0, ink_colour(ink));
            }
            let gh = g.size().y;
            pn.galley(pos2(tx, ty), g, ink2_c());
            pn.galley(pos2(tx, ty + gh + 6.0), src, soft_c());
            if resp.clicked()
                && let Some(n) = notes.get(i)
                && let Some(d) = self.docs.get(n.doc)
            {
                *action = Some(HomeAction::Open(d.recent.path.clone(), Some(n.page)));
            }
            ny += ch + 8.0;
        }
        y += notes_card_h;
        self.footer(p, pos2(at.x, y + 14.0), width, true, t) + 12.0
    }

    /// One PDF on the shelf: its cover (which swings open a little when
    /// you point at it) and below it, the title, progress and P labels.
    #[allow(clippy::too_many_arguments)]
    fn volume(
        &self,
        ui: &egui::Ui,
        p: &Painter,
        at: Pos2,
        w: f32,
        i: usize,
        t: f32,
        delay: f32,
    ) -> bool {
        let d = &self.docs[i];
        let h = w * 4.0 / 3.0;
        let e = out((t - delay) / 0.8);
        let id = Id::unique(("ink-vol", i));
        let full = Rect::from_min_size(at, vec2(w, h + 92.0));
        let resp = ui
            .interact(full, id, Sense::click())
            .on_hover_text(&d.recent.title);
        hover_cursor(ui, &resp);
        let hv = ui
            .ctx()
            .animate_bool_with_time(id.with("h"), resp.hovered(), 0.5);
        let pv = faded(p, e);
        let drop = -26.0 * (1.0 - e);
        let turn = (-3.0f32).to_radians() * (1.0 - e);
        let cover = Rect::from_min_size(pos2(at.x, at.y + drop), vec2(w, h));
        // Shadow, then the pages showing as it swings, then the cover.
        pv.rect_filled(cover.translate(vec2(4.0, 5.0)), 4.0, rule());
        pv.rect_filled(cover.translate(vec2(3.0, 4.0)), 4.0, paper2_c());
        let soft = see_through(shade(0x14205e, 0x000000), (30.0 + 40.0 * hv) as u8);
        pv.rect_filled(
            cover
                .translate(vec2(6.0 + 8.0 * hv, 10.0 + 4.0 * hv))
                .shrink(2.0),
            6.0,
            soft,
        );
        if hv > 0.01 {
            pv.rect_filled(cover.shrink2(vec2(0.0, 2.0)), 3.0, sheet_c());
            for k in 0..5 {
                let x = cover.right() - 3.0 - k as f32 * 3.0;
                pv.line_segment(
                    [pos2(x, cover.top() + 5.0), pos2(x, cover.bottom() - 5.0)],
                    Stroke::new(0.6, rule()),
                );
            }
        }
        match self.ink.covers.get(i).and_then(|c| c.as_ref()) {
            Some((big, _)) => swung(
                &pv,
                big,
                cover,
                24.0f32.to_radians() * hv,
                10.0 * hv,
                turn,
                Color32::WHITE,
            ),
            None => {
                pv.rect_filled(cover, 4.0, ink_c());
            }
        }
        let mut y = at.y + h + 7.0 + drop.min(0.0) * 0.0;
        let tg = text(&pv, &d.recent.title, sans_sb(12.0), ink2_c(), w, 1, None);
        let th = tg.size().y;
        pv.galley(pos2(at.x, y), tg, ink2_c());
        y += th + 6.0;
        if let Some(f) = doc_frac(d) {
            progress(
                &pv,
                Rect::from_min_size(pos2(at.x, y), vec2(w, 3.0)),
                f,
                out((t - 0.6) / 1.2),
            );
        }
        y += 9.0;
        let mg = text(&pv, &doc_meta(d), sans(11.0), soft_c(), w, 2, None);
        let mh = mg.size().y;
        pv.galley(pos2(at.x, y), mg, soft_c());
        y += mh + 5.0;
        // Fit as many P labels as there's room for.
        let mut x = at.x;
        for (k, q) in Priority::ALL.iter().enumerate() {
            if d.counts[k] > 0 {
                let (_, s) = chip_size(&pv, Ink::Priority(*q), Some(d.counts[k]), 9.0);
                if x + s.x > at.x + w + 0.5 {
                    break;
                }
                x += chip(&pv, pos2(x, y), Ink::Priority(*q), Some(d.counts[k]), 9.0) + 3.0;
            }
        }
        resp.clicked()
    }

    /// The book of ink dots, over (and a little beyond) `rect`.
    fn paint_book(&mut self, ui: &egui::Ui, p: &Painter, rect: Rect, t: f32, dt: f32) {
        if self.ink.book.is_empty() {
            self.ink.book = book_dots();
        }
        let m = &mut self.ink;
        // Drag to turn it; the pointer tilts it and pushes dots aside.
        let resp = ui.interact(rect, Id::unique("ink-book"), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if resp.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }
        let hover = ui.input(|i| i.pointer.hover_pos());
        let window = ui.ctx().content_rect();
        if let Some(h) = hover {
            let half = rect.width() / 2.0;
            let x = (h.x - rect.center().x) / half;
            let y = -(h.y - rect.center().y) / half;
            m.tilt_goal = vec2(x.clamp(-1.0, 1.0) * 0.25, y.clamp(-1.0, 1.0) * 0.16);
            m.pointer = vec2(x, y);
            m.push.goal = if x.hypot(y) < 1.1 { 1.0 } else { 0.0 };
            m.par.goal = ((h.x - window.left()) / window.width()) * 2.0 - 1.0;
        } else {
            m.tilt_goal = Vec2::ZERO;
            m.push.goal = 0.0;
            m.par.goal = 0.0;
        }
        if resp.dragged() {
            let st = resp.drag_delta().x / rect.width() * 3.2;
            m.spin += st;
            m.spin_v = (m.spin_v * 0.6 + st * 24.0).clamp(-9.0, 9.0);
            m.dragging = true;
        } else {
            if resp.drag_stopped() {
                m.dragging = false;
            }
            m.spin_v *= (-dt * 2.2).exp();
            m.spin += m.spin_v * dt;
        }
        if t > 0.9 {
            m.w.goal = 1.0;
        }
        m.away.goal = if m.leaving.is_some() { 1.0 } else { 0.0 };
        m.w.step(dt);
        m.away.step(dt);
        m.push.step(dt);
        m.par.step(dt);
        let f = 1.0 - (-dt * 5.0).exp();
        m.tilt += (m.tilt_goal - m.tilt) * f;
        let mut turn = 0.0;
        if m.w.x > 0.98 && t > m.turn_at {
            let k = (t - m.turn_at) % 9.0;
            if k < 2.2 {
                turn = in_out(k / 2.2);
            }
        }
        let frame = BookFrame {
            t: m.clock,
            w: m.w.x,
            turn,
            spin: m.spin + 0.05 * (m.clock * 0.17).sin(),
            push: m.push.x,
            away: m.away.x,
            tilt: m.tilt,
            pointer: m.pointer,
        };
        let ppp = ui.ctx().pixels_per_point();
        let half = rect.width() / 2.0;
        let tex = textures(ui.ctx());
        let mut dots = Dots::new(&tex.dot, BN);
        let clip = rect.expand(rect.width() * 0.2);
        for d in &m.book {
            let Some((s, size, c, a)) = book_dot(d, &frame) else {
                continue;
            };
            let pos = rect.center() + vec2(s.x, -s.y) * half;
            if !clip.contains(pos) {
                continue;
            }
            let dia = (size * half).max(1.0 / ppp) + 0.6 / ppp;
            let col = Color32::from_rgba_unmultiplied(
                c[0] as u8,
                c[1] as u8,
                c[2] as u8,
                (a * 255.0) as u8,
            );
            dots.add(pos, dia * 1.15, col);
        }
        dots.paint(&p.with_clip_rect(clip.intersect(p.clip_rect())));
    }

    /// The pen skyline along the bottom of the window.
    fn paint_sky(&mut self, ui: &egui::Ui, view: Rect, t: f32, dt: f32) {
        let w = view.width();
        if self
            .ink
            .sky
            .as_ref()
            .is_none_or(|s| (s.width - w).abs() > 40.0)
        {
            self.ink.sky = Some(build_sky(w));
        }
        if self.ink.book.is_empty() {
            // The pointer's parallax is worked out with the book; until
            // then (first frame) it's still.
            self.ink.par.step(dt);
        }
        let Some(sky) = &self.ink.sky else { return };
        let par = self.ink.par.x;
        let tex = textures(ui.ctx());
        let mut dots = Dots::new(&tex.dot, sky.dots.len());
        let ink = [
            ink_c().r() as f32 * 0.6 + ink2_c().r() as f32 * 0.4,
            ink_c().g() as f32 * 0.6 + ink2_c().g() as f32 * 0.4,
            ink_c().b() as f32 * 0.6 + ink2_c().b() as f32 * 0.4,
        ];
        let bottom = view.bottom();
        let page_a = smooth(2.5, 4.0, t) * 0.55;
        for d in &sky.dots {
            let mut p = d.pos;
            let mut a = d.info[2];
            let mut size = d.info[3];
            if !d.page {
                let lt = t - d.info[0];
                if lt < 0.0 {
                    continue;
                }
                let k = (lt / 0.45).clamp(0.0, 1.0);
                let e = 1.0 - (1.0 - k).powi(3);
                p += vec2(par * d.info[1] * 16.0, (1.0 - e) * 7.0);
                a *= e * (0.92 + 0.08 * (t * 1.1 + d.pos.x * 0.03).sin());
                size *= 1.0 + (1.0 - e) * 1.4;
            } else {
                if page_a <= 0.0 {
                    continue;
                }
                let id = d.info[0];
                let sp = 11.0 + id * 4.0;
                let span = w + 260.0;
                let cx = (t * sp + id * 430.0).rem_euclid(span) - 130.0;
                let cy = 170.0 + 34.0 * id.rem_euclid(3.0) + 12.0 * (t * 0.5 + id * 2.1).sin();
                let mut q = p;
                q.x *= (t * 0.7 + id * 1.7).cos();
                let (qx, qy) = rot(0.35 * (t * 0.33 + id).sin(), q.x, q.y);
                p = vec2(cx + qx + par * 30.0, cy + qy);
                a *= page_a;
            }
            let col = Color32::from_rgba_unmultiplied(
                ink[0] as u8,
                ink[1] as u8,
                ink[2] as u8,
                (a.clamp(0.0, 1.0) * 255.0) as u8,
            );
            dots.add(pos2(view.left() + p.x, bottom - p.y), size, col);
        }
        dots.paint(ui.painter());
    }

    // ---------- 2D ----------

    #[allow(clippy::too_many_arguments)]
    fn page_2d(
        &mut self,
        ui: &egui::Ui,
        p: &Painter,
        at: Pos2,
        width: f32,
        view: Rect,
        t: f32,
        action: &mut Option<HomeAction>,
    ) -> f32 {
        let mut y = at.y + 16.0;
        let narrow = phone::narrow(width);
        let page = if narrow {
            vec2(168.0, 220.0)
        } else {
            vec2(205.0, 268.0)
        };
        let text_x = if narrow { 22.0 } else { 40.0 + page.x + 48.0 };
        let text_w = width - text_x - if narrow { 22.0 } else { 40.0 };
        let title_size = (view.width() * 0.042).clamp(32.0, 50.0);
        let hero = HeroText::new(p, self, text_w, title_size);
        let h = if narrow {
            page.y + hero.height() + 66.0
        } else {
            page.y.max(hero.height()) + 40.0
        };
        let card = Rect::from_min_size(pos2(at.x, y), vec2(width, h));
        let (a, dy) = rise(t, 0.0);
        sheet_card(&faded(p, a), card.translate(vec2(0.0, dy)), sheet_c());
        let page_at = if narrow {
            pos2(at.x + (width - page.x) / 2.0, y + 22.0)
        } else {
            pos2(at.x + 40.0, y + (h - page.y) / 2.0)
        };
        let pr = Rect::from_min_size(page_at, page);
        let text_y = if narrow {
            y + 22.0 + page.y + 22.0
        } else {
            y + (h - hero.height()) / 2.0
        };
        if self.paint_ink_page(ui, p, pr, t) && hero.can_continue {
            self.press(true, false, action);
        }
        if let Some(go) = hero.paint(
            ui,
            p,
            pos2(at.x + text_x, text_y),
            t,
            [0.12, 0.17, 0.22, 0.28, 0.34],
            true,
        ) {
            self.press(go, false, action);
        }
        y += h + 20.0;

        // Recent and latest notes, side by side.
        let gap = 26.0;
        let col = if narrow { width } else { (width - gap) / 2.0 };
        let pad = 22.0;
        let head_h = 32.0 + 14.0;
        let others: Vec<usize> = (1..self.docs.len()).take(3).collect();
        let rows_h = others.len().max(1) as f32 * 64.0 + 8.0 + 44.0;
        let notes = &self.notes[..self.notes.len().min(3)];
        let note_w = col - 2.0 * pad - 16.0 - 44.0;
        let note_rows: Vec<(Arc<Galley>, Arc<Galley>, Ink)> = notes
            .iter()
            .map(|n| {
                let src = format!(
                    "{} · p. {}",
                    self.docs
                        .get(n.doc)
                        .map(|d| d.recent.title.as_str())
                        .unwrap_or(""),
                    n.page + 1
                );
                (
                    text(p, &n.text, serif(17.0), ink2_c(), note_w, 2, Some(23.0)),
                    text(p, &src, sans(12.0), soft_c(), note_w, 1, None),
                    n.ink,
                )
            })
            .collect();
        let notes_h: f32 = note_rows
            .iter()
            .map(|(g, s, _)| g.size().y + 4.0 + s.size().y + 18.0)
            .sum::<f32>()
            .max(40.0);
        let (row_h, notes_card_h) = if narrow {
            (head_h + rows_h + 40.0, head_h + notes_h + 40.0)
        } else {
            let h = head_h + rows_h.max(notes_h) + 40.0;
            (h, h)
        };

        let lr = Rect::from_min_size(pos2(at.x, y), vec2(col, row_h));
        let (a, dy) = rise(t, 0.42);
        let pc = faded(p, a);
        let lr_d = lr.translate(vec2(0.0, dy));
        sheet_card(&pc, lr_d, sheet_c());
        heading(
            &pc,
            pos2(lr_d.left() + pad, lr_d.top() + 20.0),
            "Recent",
            None,
        );
        let mut ry = lr_d.top() + 20.0 + head_h;
        if others.is_empty() {
            let g = text(
                &pc,
                "PDFs you open show up here.",
                sans(13.0),
                soft_c(),
                col - 2.0 * pad,
                2,
                None,
            );
            pc.galley(pos2(lr_d.left() + pad + 8.0, ry + 8.0), g, soft_c());
            ry += 64.0;
        }
        for &i in &others {
            let r = Rect::from_min_size(pos2(lr_d.left() + pad, ry), vec2(col - 2.0 * pad, 62.0));
            if self.row_2d(ui, &pc, r, i, t) {
                *action = Some(HomeAction::Open(self.docs[i].recent.path.clone(), None));
            }
            ry += 64.0;
        }
        let dr = Rect::from_min_size(
            pos2(lr_d.left() + pad, ry + 8.0),
            vec2(col - 2.0 * pad, 44.0),
        );
        let resp = ui.interact(dr, Id::unique("ink-drop2"), Sense::click());
        hover_cursor(ui, &resp);
        if resp.hovered() {
            pc.rect_filled(dr, 10.0, fade(ink_c(), 0.05));
        }
        dashed(&pc, dr, 10.0);
        let g = pc.layout_no_wrap(
            phone::say("Drop a PDF anywhere on this window", "Tap to choose a PDF").into(),
            sans(13.0),
            ink_c(),
        );
        let gx = dr.center().x - (g.size().x + 28.0) / 2.0;
        icons::paint(
            &pc,
            icons::DROP,
            pos2(gx + 10.0, dr.center().y),
            20.0,
            ink_c(),
        );
        pc.galley(
            pos2(gx + 28.0, dr.center().y - g.size().y / 2.0),
            g,
            ink_c(),
        );
        if resp.clicked() {
            *action = Some(HomeAction::Pick);
        }

        let rr = if narrow {
            y += row_h + 18.0;
            Rect::from_min_size(pos2(at.x, y), vec2(col, notes_card_h))
        } else {
            Rect::from_min_size(pos2(at.x + col + gap, y), vec2(col, row_h))
        };
        let (a, dy) = rise(t, 0.48);
        let pc = faded(p, a);
        let rr = rr.translate(vec2(0.0, dy));
        sheet_card(&pc, rr, sheet_c());
        heading(
            &pc,
            pos2(rr.left() + pad, rr.top() + 20.0),
            "Latest notes",
            None,
        );
        let mut ny = rr.top() + 20.0 + head_h;
        if note_rows.is_empty() {
            let g = text(
                &pc,
                "Highlight something and your notes show up here.",
                sans(13.0),
                soft_c(),
                col - 2.0 * pad,
                3,
                None,
            );
            pc.galley(pos2(rr.left() + pad + 8.0, ny + 8.0), g, soft_c());
        }
        for (i, (g, src, ink)) in note_rows.into_iter().enumerate() {
            let rh = g.size().y + 4.0 + src.size().y + 18.0;
            let r = Rect::from_min_size(pos2(rr.left() + pad, ny), vec2(col - 2.0 * pad, rh));
            let resp = ui.interact(r, Id::unique(("ink-note2", i)), Sense::click());
            hover_cursor(ui, &resp);
            if resp.hovered() {
                pc.rect_filled(r, 10.0, paper_c());
            }
            let tx = r.left() + 8.0 + 44.0;
            let ty = r.top() + 9.0;
            if ink.priority().is_some() {
                chip(&pc, pos2(r.left() + 8.0, ty + 3.0), ink, None, 10.0);
            } else {
                pc.circle_filled(pos2(r.left() + 16.0, ty + 11.0), 6.0, ink_colour(ink));
            }
            // An underline in the note's colour sweeps under the words.
            let sweep = out((t - (0.9 + i as f32 * 0.15)) / 0.7);
            let total: f32 = g.rows.iter().map(|r| r.rect().width()).sum();
            let mut left = total * sweep;
            for row in &g.rows {
                let rw = row.rect().width();
                let wdt = left.min(rw);
                left -= wdt;
                if wdt <= 0.0 {
                    break;
                }
                let ly = ty + row.rect().bottom() - 1.0;
                let lx = tx + row.rect().left();
                pc.line_segment(
                    [pos2(lx, ly), pos2(lx + wdt, ly)],
                    Stroke::new(2.0, ink_colour(ink)),
                );
            }
            let gh = g.size().y;
            pc.galley(pos2(tx, ty), g, ink2_c());
            pc.galley(pos2(tx, ty + gh + 4.0), src, soft_c());
            if resp.clicked()
                && let Some(n) = notes.get(i)
                && let Some(d) = self.docs.get(n.doc)
            {
                *action = Some(HomeAction::Open(d.recent.path.clone(), Some(n.page)));
            }
            ny += rh;
        }
        y += notes_card_h;
        self.footer(p, pos2(at.x, y + 16.0), width, false, t) + 16.0
    }

    /// A recent PDF in the 2D list: small cover, title, progress, P labels.
    fn row_2d(&self, ui: &egui::Ui, p: &Painter, r: Rect, i: usize, t: f32) -> bool {
        let d = &self.docs[i];
        let id = Id::unique(("ink-row2", i));
        let resp = ui.interact(r, id, Sense::click());
        hover_cursor(ui, &resp);
        let hv = ui
            .ctx()
            .animate_bool_with_time(id.with("h"), resp.hovered(), 0.45);
        if resp.hovered() {
            p.rect_filled(r, 10.0, paper_c());
        }
        let mini = Rect::from_min_size(pos2(r.left() + 8.0, r.center().y - 24.0), vec2(36.0, 48.0));
        p.rect_filled(mini.translate(vec2(2.0, 2.0)), 3.0, rule());
        match self.ink.covers.get(i).and_then(|c| c.as_ref()) {
            Some((_, small)) => swung(
                p,
                small,
                mini,
                (30.0f32).to_radians() * hv,
                0.0,
                0.0,
                Color32::WHITE,
            ),
            None => {
                p.rect_filled(mini, 3.0, ink_c());
            }
        }
        let cw = chips_width(p, d, 10.0);
        let tx = mini.right() + 14.0;
        let tw = r.right() - 8.0 - cw - 10.0 - tx;
        let g = text(p, &d.recent.title, sans_sb(15.0), ink2_c(), tw, 1, None);
        let gh = g.size().y;
        let ty = r.top() + 7.0;
        p.galley(pos2(tx, ty), g, ink2_c());
        if let Some(f) = doc_frac(d) {
            progress(
                p,
                Rect::from_min_size(pos2(tx, ty + gh + 5.0), vec2(tw.min(220.0), 3.0)),
                f,
                out((t - 0.6) / 1.2),
            );
        }
        let mg = text(p, &doc_meta(d), sans(12.0), soft_c(), tw, 1, None);
        p.galley(pos2(tx, ty + gh + 12.0), mg, soft_c());
        chips(p, pos2(r.right() - 8.0 - cw, r.center().y - 8.0), d, 10.0);
        resp.clicked()
    }

    /// The page you were on, drawn in ink: it settles in, your highlights
    /// sweep across, and it drifts gently. Returns true when clicked.
    fn paint_ink_page(&self, ui: &egui::Ui, p: &Painter, rect: Rect, t: f32) -> bool {
        let id = Id::unique("ink-page");
        let resp = ui.interact(rect, id, Sense::click());
        hover_cursor(ui, &resp);
        let hv = ui
            .ctx()
            .animate_bool_with_time(id.with("h"), resp.hovered(), 0.5);
        let settle = {
            let k = ((t - 0.15) / 1.0).clamp(0.0, 1.0);
            1.0 - (1.0 - k).powi(4)
        };
        let drift = if t > 1.4 {
            let ph = ((t - 1.4) / 7.0) % 2.0;
            in_out(if ph < 1.0 { ph } else { 2.0 - ph })
        } else {
            0.0
        } * (1.0 - hv);
        let angle = (-4.0 + 3.0 * hv - 12.0 * (1.0 - settle)).to_radians();
        let scale = (1.0 + 0.03 * hv) * (0.93 + 0.07 * settle);
        let shift = vec2(0.0, -8.0 * hv - 4.0 * drift + 28.0 * (1.0 - settle));
        let pp = faded(p, settle.min(1.0) * 1.0);
        let k = rect.width() / 230.0;
        let c = rect.center();
        let (s, co) = angle.sin_cos();
        let tf = |x: f32, y: f32| {
            let v = vec2((x - 115.0) * k, (y - 150.0) * k) * scale;
            c + vec2(v.x * co - v.y * s, v.x * s + v.y * co) + shift
        };
        let poly = |pts: &[(f32, f32)]| pts.iter().map(|&(x, y)| tf(x, y)).collect::<Vec<_>>();
        let outline = [
            (6.0, 9.0),
            (196.0, 6.0),
            (224.0, 34.0),
            (226.0, 294.0),
            (8.0, 296.0),
        ];
        // Shadow, offset like a print.
        let shadow: Vec<Pos2> = outline.iter().map(|&(x, y)| tf(x + 5.0, y + 6.0)).collect();
        pp.add(Shape::convex_polygon(
            shadow,
            fade(ink_c(), 0.12),
            Stroke::NONE,
        ));
        pp.add(Shape::convex_polygon(
            poly(&outline),
            shade(0xfffdf6, 0x1d1d21),
            Stroke::NONE,
        ));
        pp.add(Shape::closed_line(
            poly(&outline),
            Stroke::new(1.6 * k, ink_c()),
        ));
        pp.add(Shape::convex_polygon(
            poly(&[(196.0, 6.0), (224.0, 34.0), (197.0, 33.0)]),
            shade(0xefe9d8, 0x2a2a30),
            Stroke::new(1.4 * k, ink_c()),
        ));
        // The heading line.
        pp.add(Shape::line(
            (0..=10)
                .map(|i| {
                    let f = i as f32 / 10.0;
                    tf(26.0 + 110.0 * f, 38.0 - 0.5 * (f * PI).sin())
                })
                .collect(),
            Stroke::new(5.0 * k, fade(ink2_c(), 0.85)),
        ));
        const W: [f32; 19] = [
            92.0, 86.0, 95.0, 88.0, 54.0, 90.0, 97.0, 84.0, 62.0, 93.0, 87.0, 96.0, 89.0, 58.0,
            91.0, 85.0, 94.0, 90.0, 66.0,
        ];
        let marks = |i: usize| -> Option<Color32> {
            match i {
                3 | 4 => Some(Color32::from_rgb(0xe5, 0x61, 0x5a)),
                8 => Some(Color32::from_rgb(0xf3, 0xc4, 0x32)),
                12 | 13 => Some(Color32::from_rgb(0x5f, 0x8f, 0xf0)),
                17 => Some(Color32::from_rgb(0x9a, 0xa1, 0xb0)),
                _ => None,
            }
        };
        let mut n = 0;
        for (i, w) in W.iter().enumerate() {
            let y = 64.0 + i as f32 * 11.4;
            let len = 180.0 * w / 100.0;
            let x = 26.0;
            if let Some(col) = marks(i) {
                let sweep = out((t - (0.8 + 0.15 * n as f32)) / 0.55);
                n += 1;
                if sweep > 0.0 {
                    let x1 = x - 3.0 + (len + 6.0) * sweep;
                    pp.add(Shape::convex_polygon(
                        poly(&[
                            (x - 3.0, y - 5.0),
                            (x1, y - 5.0),
                            (x1, y + 4.0),
                            (x - 3.0, y + 4.0),
                        ]),
                        fade(col, 0.75),
                        Stroke::NONE,
                    ));
                }
            }
            let pts: Vec<Pos2> = (0..=12)
                .map(|j| {
                    let f = j as f32 / 12.0;
                    let wob = if f < 0.5 {
                        -0.8 * (f * 2.0 * PI).sin()
                    } else {
                        0.4 * ((f - 0.5) * 2.0 * PI).sin()
                    };
                    tf(x + len * f, y + wob)
                })
                .collect();
            pp.add(Shape::line(pts, Stroke::new(1.6 * k, fade(ink2_c(), 0.55))));
        }
        // A pen squiggle in the corner, like a signature.
        let sq: Vec<Pos2> = (0..=16)
            .map(|j| {
                let f = j as f32 / 16.0;
                tf(
                    150.0 + 44.0 * f,
                    282.0 - 6.0 * (f * 2.0 * PI).sin() - 4.0 * f,
                )
            })
            .collect();
        pp.add(Shape::line(sq, Stroke::new(1.3 * k, ink_c())));
        resp.clicked()
    }

    /// Pen doodles round the edges of the window, drawn in by hand, then
    /// bobbing gently.
    fn paint_doodles(&self, p: &Painter, view: Rect, t: f32) {
        let stroke_col = fade(ink_c(), 0.42);
        for (i, d) in self.ink.doodles.iter().enumerate() {
            let draw = {
                let k = ((t - (0.3 + i as f32 * 0.16)) / 1.8).clamp(0.0, 1.0);
                in_out(k)
            };
            if draw <= 0.0 {
                continue;
            }
            let bob_start = 2.4 + i as f32 * 0.4;
            let bob = if t > bob_start {
                let ph = ((t - bob_start) / 9.0) % 2.0;
                in_out(if ph < 1.0 { ph } else { 2.0 - ph })
            } else {
                0.0
            };
            let s = d.size;
            let left = view.left() + view.width() * d.at.0 - s * d.at.0;
            let top = view.top() + view.height() * d.at.1 - s * d.at.1;
            let centre = pos2(left + s / 2.0, top + s / 2.0 - 6.0 * bob);
            let angle = (d.turn + 2.0 * bob).to_radians();
            let (sn, cs) = angle.sin_cos();
            let k = s / 60.0;
            let tf = |q: Pos2| {
                let v = (q - pos2(30.0, 30.0)) * k;
                centre + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs)
            };
            let mut left_len = d.length * draw;
            for line in &d.lines {
                if left_len <= 0.0 {
                    break;
                }
                let mut pts = vec![tf(line[0])];
                for w in line.windows(2) {
                    let seg = w[0].distance(w[1]);
                    if seg >= left_len {
                        let f = left_len / seg.max(1e-3);
                        pts.push(tf(w[0] + (w[1] - w[0]) * f));
                        left_len = 0.0;
                        break;
                    }
                    left_len -= seg;
                    pts.push(tf(w[1]));
                }
                p.add(Shape::line(pts, Stroke::new(1.5, stroke_col)));
            }
        }
    }

    /// Continue reading (`go`) or open another PDF.
    fn press(&mut self, go: bool, three: bool, action: &mut Option<HomeAction>) {
        if !go {
            *action = Some(HomeAction::Pick);
            return;
        }
        let Some(d) = self.docs.first() else {
            *action = Some(HomeAction::Pick);
            return;
        };
        if three {
            if self.ink.leaving.is_none() {
                self.ink.leaving = Some((self.ink.last, d.recent.path.clone()));
            }
        } else {
            *action = Some(HomeAction::Open(d.recent.path.clone(), None));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_wrap_and_are_cut() {
        assert_eq!(
            wrap_title("Classical Mechanics", 13, 3),
            vec!["Classical", "Mechanics"]
        );
        let long = wrap_title("one two three four five six seven eight nine ten", 9, 2);
        assert_eq!(long.len(), 2);
        assert!(long[1].ends_with('…'));
    }

    #[test]
    fn doodles_have_strokes() {
        let d = doodles();
        assert_eq!(d.len(), 10);
        assert!(d.iter().all(|d| !d.lines.is_empty() && d.length > 20.0));
    }

    #[test]
    fn dots_gather_into_a_book() {
        let dots = book_dots();
        assert_eq!(dots.len(), BN);
        let frame = |w: f32| BookFrame {
            t: 5.0,
            w,
            turn: 0.0,
            spin: 0.0,
            push: 0.0,
            away: 0.0,
            tilt: Vec2::ZERO,
            pointer: vec2(9.0, 9.0),
        };
        // Gathered, the book sits inside its box; scattered, the dust
        // reaches further out.
        let spread = |w: f32| {
            dots.iter()
                .filter_map(|d| book_dot(d, &frame(w)))
                .map(|(s, ..)| s.length())
                .fold(0.0f32, f32::max)
        };
        assert!(spread(1.0) < 1.25);
        assert!(spread(0.0) > spread(1.0) * 0.6);
        let shown = dots
            .iter()
            .filter(|d| book_dot(d, &frame(1.0)).is_some())
            .count();
        assert!(shown > BN / 4, "only {shown} dots show");
    }

    #[test]
    fn skyline_fills_the_width() {
        let sky = build_sky(1200.0);
        assert!(sky.dots.len() > 3000);
        assert!(sky.dots.iter().filter(|d| !d.page).all(|d| d.pos.y < SKY_H));
        assert_eq!(
            sky.dots
                .iter()
                .filter(|d| d.page)
                .map(|d| d.info[0] as usize)
                .max(),
            Some(4)
        );
    }
}
