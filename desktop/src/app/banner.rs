//! The banner on top of each part of the side panel: its name, large, and
//! a small pen drawing of its own.

use super::*;
use crate::glass::ThemeName;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Banner {
    /// A contents page with a turned-up corner.
    Contents,
    /// Books on a shelf, three with ribbons.
    Bookmarks,
    /// A highlighted text with a note in its margin.
    Notes,
    /// A magnifier over lines of text.
    Search,
}

/// The size of the drawings.
const ART: Vec2 = Vec2::new(324.0, 54.0);
const HEIGHT: f32 = 56.0;
/// Below this size a drawing is left out.
const SMALLEST: f32 = 0.55;

impl Banner {
    fn title(self) -> &'static str {
        match self {
            Banner::Contents => "Contents",
            Banner::Bookmarks => "Bookmarks",
            Banner::Notes => "Notes",
            Banner::Search => "Search",
        }
    }

    fn svg(self) -> &'static str {
        match self {
            Banner::Contents => include_str!("../../assets/banners/contents.svg"),
            Banner::Bookmarks => include_str!("../../assets/banners/bookmarks.svg"),
            Banner::Notes => include_str!("../../assets/banners/notes.svg"),
            Banner::Search => include_str!("../../assets/banners/search.svg"),
        }
    }

    /// Where the drawing starts, from the left.
    fn art_left(self) -> f32 {
        match self {
            Banner::Contents | Banner::Bookmarks => 148.0,
            Banner::Notes => 132.0,
            Banner::Search => 132.0,
        }
    }
}

/// The pen, the paper, and the soft fill behind Search.
fn colours(dark: bool) -> (Color32, Color32, Color32) {
    let rgb = Color32::from_rgb;
    match glass::current().0 {
        ThemeName::Matte => (
            rgb(0xe9, 0xe4, 0xd8),
            rgb(0x14, 0x14, 0x14),
            Color32::from_white_alpha(10),
        ),
        ThemeName::Ink => (glass::PEN, rgb(0xff, 0xfd, 0xf6), glass::PAPER),
        _ if dark => (
            rgb(0xb9, 0xc8, 0xff),
            rgb(0x23, 0x28, 0x42),
            Color32::from_white_alpha(16),
        ),
        _ => (
            glass::PEN,
            rgb(0xff, 0xfd, 0xfb),
            Color32::from_rgba_unmultiplied(255, 255, 255, 140),
        ),
    }
}

/// How large a drawing is shown beside a name that ends at `title_right`
/// (1.0 is its full size), or `None` where there is no room for it.
fn art_scale(width: f32, title_right: f32, art_left: f32) -> Option<f32> {
    let k = ((width - title_right - 10.0) / (ART.x - art_left)).min(HEIGHT / ART.y);
    (k >= SMALLEST).then_some(k)
}

fn picture(ctx: &egui::Context, which: Banner, pen: Color32, paper: Color32) -> TextureHandle {
    type Key = (Banner, Color32, Color32, u32);
    static CACHE: OnceLock<Mutex<HashMap<Key, TextureHandle>>> = OnceLock::new();
    let w = (ART.x * HEIGHT / ART.y * ctx.pixels_per_point()).ceil() as u32;
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // (Moving the window between screens makes new ones.)
    if cache.len() > 24 {
        cache.clear();
    }
    cache
        .entry((which, pen, paper, w))
        .or_insert_with(|| {
            let img = draw(which, pen, paper, w)
                .unwrap_or_else(|| egui::ColorImage::filled([1, 1], Color32::TRANSPARENT));
            ctx.load_texture("banner", img, TextureOptions::LINEAR)
        })
        .clone()
}

fn draw(which: Banner, pen: Color32, paper: Color32, w: u32) -> Option<egui::ColorImage> {
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    let svg = which
        .svg()
        .replace("PAPER", &hex(paper))
        .replace("currentColor", &hex(pen));
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let k = w as f32 / ART.x;
    let h = (ART.y * k).ceil() as u32;
    let mut map = resvg::tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut map.as_mut(),
    );
    Some(egui::ColorImage::from_rgba_premultiplied(
        [w as usize, h as usize],
        map.data(),
    ))
}

/// Shows the banner, with a small line (such as a count) under the name.
pub(super) fn show(ui: &mut egui::Ui, which: Banner, line: &str) {
    let dark = ui.visuals().dark_mode;
    let (pen, paper, wash) = colours(dark);
    ui.add_space(4.0);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), HEIGHT), Sense::hover());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{} {line}", which.title()))
    });
    ui.add_space(6.0);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let rim = glass::rim(dark);
    let (fill, round, pad) = match which {
        Banner::Contents => (
            paper,
            CornerRadius {
                se: 0,
                ..CornerRadius::same(4)
            },
            12.0,
        ),
        Banner::Notes => (paper, CornerRadius::same(4), 12.0),
        Banner::Search => (wash, CornerRadius::same(28), 20.0),
        // No box: the shelf is the edge.
        Banner::Bookmarks => (Color32::TRANSPARENT, CornerRadius::ZERO, 4.0),
    };
    if which != Banner::Bookmarks {
        p.rect_filled(rect, round, fill);
    }

    // The name, and the line under it.
    let strong = ui.visuals().strong_text_color();
    let name = egui::WidgetText::from(glass::heading(which.title()).color(strong)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Heading,
    );
    let small = p.layout_no_wrap(
        line.to_string(),
        FontId::proportional(11.5),
        ui.visuals().weak_text_color(),
    );
    let gap = 1.0;
    let tall = name.size().y
        + if line.is_empty() {
            0.0
        } else {
            gap + small.size().y
        };
    let at = Pos2::new(rect.left() + pad, rect.center().y - tall / 2.0);
    let wide = name.size().x.max(small.size().x);

    if let Some(k) = art_scale(rect.width(), pad + wide, which.art_left()) {
        // At the right edge, standing on the bottom one.
        // On whole pixels, or its thin lines blur.
        let ppp = ui.ctx().pixels_per_point();
        let corner = ((rect.max - ART * k) * ppp).round() / ppp;
        let art = Rect::from_min_size(corner, ART * k);
        let tex = picture(ui.ctx(), which, pen, paper);
        p.image(
            tex.id(),
            art,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        if which == Banner::Contents {
            for (n, y) in [("1", 10.0), ("2", 22.0), ("3", 34.0), ("4", 46.0)] {
                p.text(
                    art.min + Vec2::new(286.0, y) * k,
                    Align2::RIGHT_CENTER,
                    n,
                    glass::semibold(10.0 * k),
                    pen,
                );
            }
        }
    }
    match which {
        Banner::Bookmarks => {
            let y = rect.bottom() - 3.0;
            p.hline(rect.x_range(), y, Stroke::new(1.2, pen));
        }
        _ => {
            p.rect_stroke(rect, round, rim, egui::StrokeKind::Inside);
        }
    }
    let name_h = name.size().y;
    p.galley(at, name, strong);
    if !line.is_empty() {
        p.galley(at + Vec2::new(0.0, name_h + gap), small, strong);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_banner_draws_something_of_its_own() {
        let all = [
            Banner::Contents,
            Banner::Bookmarks,
            Banner::Notes,
            Banner::Search,
        ];
        let drawn: Vec<_> = all
            .iter()
            .map(|b| draw(*b, glass::PEN, Color32::WHITE, 324).expect("a drawing"))
            .collect();
        for (i, a) in drawn.iter().enumerate() {
            assert!(a.pixels().iter().any(|p| p.a() > 200), "{:?}", all[i]);
            assert!(drawn[..i].iter().all(|b| b.pixels() != a.pixels()));
        }
    }

    #[test]
    fn a_drawing_shrinks_and_then_goes_to_leave_room_for_the_name() {
        let full = art_scale(400.0, 100.0, 150.0).unwrap();
        assert!((full - HEIGHT / ART.y).abs() < 0.001);
        let less = art_scale(250.0, 100.0, 150.0).unwrap();
        assert!(less < 1.0);
        assert!(250.0 - (ART.x - 150.0) * less >= 110.0 - 0.01);
        assert_eq!(art_scale(180.0, 100.0, 150.0), None);
    }
}
