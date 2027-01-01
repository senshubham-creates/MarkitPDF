//! The start screen, shown when no PDF is open: a big "pick up where you
//! left off" card for the PDF you read last (its page, your latest
//! highlight and a Continue button), then your other recent PDFs and your
//! latest notes from all of them.

use std::path::PathBuf;

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2,
};

use crate::glass;
use crate::icons;
use crate::model::{DocState, Ink, Priority};
use crate::pdf::PdfDoc;
use crate::store::{RecentDoc, Store};

/// What the start screen asked for.
pub enum HomeAction {
    /// Open this PDF, at this page (zero-based) if given, else where you left off.
    Open(PathBuf, Option<usize>),
    /// Show the file chooser.
    Pick,
    /// Switch the start screen's look.
    Look(crate::store::StartScreen),
}

/// A recent PDF with what you've marked in it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocSummary {
    pub recent: RecentDoc,
    /// Highlights of each priority, P1 to P4.
    pub counts: [usize; 4],
    /// Highlights, lines, text boxes and stickers.
    pub marks: usize,
    /// Your latest highlight: its colour and words.
    pub latest: Option<(Ink, String)>,
}

/// One of your latest notes, from any recent PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteRow {
    pub doc: usize,
    pub page: usize,
    pub ink: Ink,
    pub text: String,
    pub updated_at: String,
}

/// What the start screen shows, worked out once when it appears.
pub struct Home {
    pub docs: Vec<DocSummary>,
    pub notes: Vec<NoteRow>,
    /// The hero PDF's page, drawn small; `None` if it can't be read.
    page: Option<TextureHandle>,
    /// The hero PDF's file is not where it was.
    pub(crate) missing: bool,
    /// The ink start screen's motion.
    pub(crate) ink: crate::inkhome::Motion,
}

const MAX_NOTES: usize = 4;

/// Sums up the recent PDFs and finds your latest notes. `states[i]` holds
/// the notes of `recent[i]`.
pub fn summarize(recent: &[RecentDoc], states: &[DocState]) -> (Vec<DocSummary>, Vec<NoteRow>) {
    let mut docs = Vec::new();
    let mut notes = Vec::new();
    for (i, (r, st)) in recent.iter().zip(states).enumerate() {
        let mut counts = [0; 4];
        for e in &st.excerpts {
            if let Some(p) = e.priority {
                counts[Priority::ALL.iter().position(|q| *q == p).unwrap_or(0)] += 1;
            }
        }
        let latest = st
            .excerpts
            .iter()
            .filter(|e| !e.merged_text().trim().is_empty())
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
            .map(|e| (e.ink(), e.merged_text()));
        docs.push(DocSummary {
            recent: r.clone(),
            counts,
            marks: st.excerpts.len() + st.marks.len(),
            latest,
        });
        for e in &st.excerpts {
            // The note you wrote, else the words you marked.
            let note = crate::rich::plain(&e.note);
            let text = if note.trim().is_empty() {
                e.merged_text()
            } else {
                note
            };
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                continue;
            }
            notes.push(NoteRow {
                doc: i,
                page: e.first_page(),
                ink: e.ink(),
                text,
                updated_at: e.updated_at.clone(),
            });
        }
    }
    notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    notes.truncate(MAX_NOTES);
    (docs, notes)
}

/// "40 min ago", "Yesterday", "16 Dec": when `then` (RFC 3339) was, from `now`.
pub fn ago(then: &str, now: time::OffsetDateTime) -> String {
    use time::format_description::well_known::Rfc3339;
    let Ok(t) = time::OffsetDateTime::parse(then, &Rfc3339) else {
        return String::new();
    };
    let secs = (now - t).whole_seconds().max(0);
    let days = (now.date() - t.date()).whole_days();
    if secs < 60 {
        "Just now".into()
    } else if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if days == 0 {
        let h = secs / 3600;
        format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
    } else if days == 1 {
        "Yesterday".into()
    } else if days < 7 {
        format!("{days} days ago")
    } else {
        let m = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][usize::from(u8::from(t.month())) - 1];
        if t.year() == now.year() {
            format!("{} {m}", t.day())
        } else {
            format!("{} {m} {}", t.day(), t.year())
        }
    }
}

impl Home {
    pub fn build(ctx: &egui::Context, store: Option<&Store>, recent: &[RecentDoc]) -> Home {
        let states: Vec<DocState> = recent
            .iter()
            .map(|r| store.map(|s| s.load_doc(&r.doc_id)).unwrap_or_default())
            .collect();
        let (mut docs, notes) = summarize(recent, &states);
        let mut page = None;
        let mut missing = false;
        if let Some(first) = docs.first_mut() {
            match std::fs::read(&first.recent.path) {
                Ok(bytes) => {
                    if let Ok(pdf) = PdfDoc::open(bytes) {
                        let n = pdf.page_count();
                        first.recent.page_count = n;
                        let at = first.recent.last_page.min(n.saturating_sub(1));
                        let px = (240.0 * ctx.pixels_per_point()).round() as u32;
                        if let Ok((w, h, rgba)) = pdf.render(at, px) {
                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &rgba,
                            );
                            page = Some(ctx.load_texture(
                                "home-page",
                                img,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                }
                Err(_) => missing = true,
            }
        }
        Home {
            docs,
            notes,
            page,
            missing,
            ink: Default::default(),
        }
    }

    pub fn show(&self, ui: &mut egui::Ui) -> Option<HomeAction> {
        let mut action = None;
        let dark = ui.visuals().dark_mode;
        let width = ui.available_width().min(1100.0) - 40.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    ui.allocate_ui(Vec2::new(width, 0.0), |ui| {
                        ui.set_width(width);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            match self.docs.first() {
                                Some(d) => self.hero(ui, d, dark, &mut action),
                                None => welcome(ui, dark, &mut action),
                            }
                            ui.add_space(18.0);
                            if !self.docs.is_empty() {
                                self.lists(ui, dark, &mut action);
                                ui.add_space(14.0);
                            }
                            ui.vertical_centered(|ui| {
                                egui::Frame::NONE
                                    .fill(glass::inner_fill(dark, false))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 5))
                                    .show(ui, |ui| {
                                        ui.weak(crate::phone::say(
                                            "Drop a PDF anywhere on this window  ·  ⌘/Ctrl O open  \
                                     ·  Right-click a page for the tool wheel",
                                            "Hold a finger on a page for the tool wheel",
                                        ));
                                    });
                            });
                            ui.add_space(14.0);
                        });
                    });
                });
            });
        action
    }

    fn hero(&self, ui: &mut egui::Ui, d: &DocSummary, dark: bool, action: &mut Option<HomeAction>) {
        pane(dark, 28).show(ui, |ui| {
            ui.set_width(ui.available_width());
            glass::sheen(ui.painter(), ui.max_rect().expand(28.0), glass::radius() as f32, dark);
            beside_or_below(ui, |ui| {
                // The page you were on, a little tilted, like the app icon.
                let (rect, _) = ui.allocate_exact_size(Vec2::new(230.0, 300.0), Sense::hover());
                self.paint_page(ui, rect, dark);
                ui.add_space(30.0);
                ui.vertical(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(if glass::comic() {
                            "PICK UP WHERE YOU LEFT OFF!"
                        } else {
                            "PICK UP WHERE YOU LEFT OFF"
                        })
                        .size(12.0)
                        .strong()
                        .color(glass::accent(dark)),
                    );
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(glass::title(&d.recent.title, 28.0)).wrap());
                    ui.add_space(6.0);
                    let mut sub = Vec::new();
                    if d.recent.page_count > 0 {
                        sub.push(format!(
                            "Page {} of {}",
                            d.recent.last_page + 1,
                            d.recent.page_count
                        ));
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
                    ui.weak(RichText::new(sub.join("   ·   ")).size(14.0));
                    if self.missing {
                        ui.add_space(14.0);
                        ui.colored_label(
                            Color32::from_rgb(0xdc, 0x26, 0x26),
                            format!(
                                "This PDF isn't at {} any more. Open it again from where it is now.",
                                d.recent.path.display()
                            ),
                        );
                    } else if let Some((ink, text)) = &d.latest {
                        ui.add_space(16.0);
                        quote(ui, *ink, text, dark);
                    }
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        if !self.missing
                            && primary(ui, icons::BOOK_OPEN, "Continue reading").clicked()
                        {
                            *action = Some(HomeAction::Open(d.recent.path.clone(), None));
                        }
                        ui.add_space(6.0);
                        if secondary(ui, icons::FILE_PLUS, "Open another PDF…", dark).clicked() {
                            *action = Some(HomeAction::Pick);
                        }
                    });
                });
            });
        });
    }

    fn paint_page(&self, ui: &egui::Ui, rect: Rect, dark: bool) {
        let p = ui.painter();
        let size = match &self.page {
            Some(t) => {
                let s = t.resolution_vec2();
                let k = (rect.width() / s.x).min(rect.height() / s.y);
                s * k
            }
            None => Vec2::new(rect.width() * 0.8, rect.height() * 0.9),
        };
        let r = Rect::from_center_size(rect.center(), size);
        let angle = if glass::comic() { -0.05 } else { -0.07 };
        let rot = egui::emath::Rot2::from_angle(angle);
        let turn = |q: Pos2| rect.center() + rot * (q - rect.center());
        let corners = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ];
        // Shadow: a hard ink offset in Shōnen Burst, else a soft blur.
        if glass::comic() {
            let pts = corners
                .iter()
                .map(|c| turn(*c) + Vec2::new(6.0, 6.0))
                .collect();
            p.add(egui::Shape::convex_polygon(pts, glass::INK, Stroke::NONE));
        } else {
            for (grow, a) in [(10.0, 10u8), (6.0, 14), (3.0, 20)] {
                let rr = r.expand(grow).translate(Vec2::new(0.0, 6.0));
                let pts = [
                    rr.left_top(),
                    rr.right_top(),
                    rr.right_bottom(),
                    rr.left_bottom(),
                ]
                .iter()
                .map(|c| turn(*c))
                .collect();
                p.add(egui::Shape::convex_polygon(
                    pts,
                    Color32::from_black_alpha(if dark { a * 2 } else { a }),
                    Stroke::NONE,
                ));
            }
        }
        match &self.page {
            Some(t) => {
                let mut mesh = egui::Mesh::with_texture(t.id());
                mesh.add_rect_with_uv(
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                mesh.rotate(rot, rect.center());
                p.add(egui::Shape::mesh(mesh));
            }
            None => {
                let pts = corners.iter().map(|c| turn(*c)).collect();
                p.add(egui::Shape::convex_polygon(
                    pts,
                    Color32::WHITE,
                    Stroke::NONE,
                ));
                icons::paint(
                    p,
                    icons::FILE_PDF,
                    rect.center(),
                    64.0,
                    Color32::from_gray(150),
                );
            }
        }
        if glass::comic() {
            let pts: Vec<Pos2> = corners.iter().map(|c| turn(*c)).collect();
            p.add(egui::Shape::closed_line(pts, Stroke::new(3.0, glass::INK)));
        }
    }

    fn lists(&self, ui: &mut egui::Ui, dark: bool, action: &mut Option<HomeAction>) {
        let others = &self.docs[1..];
        let gap = 18.0;
        let narrow = crate::phone::narrow(ui.available_width());
        let col = if narrow {
            ui.available_width()
        } else {
            (ui.available_width() - gap) / 2.0
        };
        beside_or_below(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            ui.allocate_ui_with_layout(
                Vec2::new(col, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    pane(dark, 18).show(ui, |ui| {
                        ui.set_width(col - 36.0);
                        heading(ui, icons::RECENT, "Recent", icons::colour(1, dark));
                        if others.is_empty() {
                            ui.weak("PDFs you open show up here.");
                        }
                        for d in others.iter().take(5) {
                            if doc_row(ui, d, dark).clicked() {
                                *action = Some(HomeAction::Open(d.recent.path.clone(), None));
                            }
                        }
                        ui.add_space(6.0);
                        if drop_row(ui, dark).clicked() {
                            *action = Some(HomeAction::Pick);
                        }
                    });
                },
            );
            ui.allocate_ui_with_layout(
                Vec2::new(col, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    pane(dark, 18).show(ui, |ui| {
                        ui.set_width(col - 36.0);
                        heading(ui, icons::NOTES, "Latest notes", icons::colour(2, dark));
                        if self.notes.is_empty() {
                            ui.weak("Highlight something and your notes show up here.");
                        }
                        for n in &self.notes {
                            let d = &self.docs[n.doc];
                            if note_row(ui, n, &d.recent.title, dark).clicked() {
                                *action =
                                    Some(HomeAction::Open(d.recent.path.clone(), Some(n.page)));
                            }
                        }
                    });
                },
            );
        });
    }
}

/// No PDFs opened yet.
fn welcome(ui: &mut egui::Ui, dark: bool, action: &mut Option<HomeAction>) {
    pane(dark, 40).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            icons::paint(
                ui.painter(),
                icons::DROP,
                ui.cursor().min + Vec2::new(ui.available_width() / 2.0, 30.0),
                56.0,
                glass::accent(dark),
            );
            ui.add_space(70.0);
            ui.label(glass::title("Open a PDF to start highlighting", 24.0));
            ui.add_space(6.0);
            ui.weak("Or drop one anywhere on this window.");
            ui.add_space(16.0);
            if primary(ui, icons::FILE_PLUS, "Open PDF…").clicked() {
                *action = Some(HomeAction::Pick);
            }
        });
    });
}

fn pane(dark: bool, pad: i8) -> egui::Frame {
    glass::panel_frame(dark, Margin::ZERO, Margin::same(pad))
}

fn heading(ui: &mut egui::Ui, svg: &'static str, text: &str, colour: Color32) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        icons::paint(ui.painter(), svg, r.center(), 20.0, colour);
        ui.label(glass::title(text, 15.0));
    });
    ui.add_space(8.0);
}

/// The P label on its colour, or a plain swatch for a palette colour.
pub fn ink_chip(ui: &mut egui::Ui, ink: Ink, count: Option<usize>) {
    let (fill, text) = match ink.priority() {
        Some(Priority::P3) => (Color32::from_rgb(0xf5, 0xc5, 0x18), Color32::BLACK),
        Some(p) => {
            let [r, g, b] = p.accent_rgb();
            (Color32::from_rgb(r, g, b), Color32::WHITE)
        }
        None => {
            let [r, g, b] = ink.fill_rgb();
            (Color32::from_rgb(r, g, b), Color32::BLACK)
        }
    };
    let label = ink.priority().map(|p| p.short()).unwrap_or("");
    let t = match count {
        Some(n) => format!("{label} {n}"),
        None => label.to_string(),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(t, egui::FontId::proportional(11.0), text);
    let size = Vec2::new(galley.size().x.max(14.0) + 10.0, 16.0);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let comic = glass::comic();
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(if comic { 2 } else { 5 }), fill);
    if comic {
        p.rect_stroke(r, 2, Stroke::new(1.5, glass::INK), egui::StrokeKind::Inside);
    }
    p.galley(r.center() - galley.size() / 2.0, galley, text);
}

fn quote(ui: &mut egui::Ui, ink: Ink, text: &str, dark: bool) {
    let [r, g, b] = ink.accent_rgb();
    let bar = Color32::from_rgb(r, g, b);
    let shown = truncate_words(text, 220);
    let resp = egui::Frame::NONE
        .fill(glass::inner_fill(dark, false))
        .corner_radius(CornerRadius {
            nw: 0,
            sw: 0,
            ne: glass::card_radius(),
            se: glass::card_radius(),
        })
        .inner_margin(Margin {
            left: 16,
            right: 14,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_max_width(640.0);
            ui.horizontal_wrapped(|ui| {
                ink_chip(ui, ink, None);
                ui.label(RichText::new(format!("“{shown}”")).size(14.0));
            });
        })
        .response;
    let rr = resp.rect;
    ui.painter().rect_filled(
        Rect::from_min_max(rr.left_top(), Pos2::new(rr.left() + 4.0, rr.bottom())),
        0.0,
        bar,
    );
}

fn primary(ui: &mut egui::Ui, svg: &'static str, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let fill = glass::accent(dark);
    let comic = glass::comic();
    let label = if comic {
        text.to_uppercase()
    } else {
        text.to_string()
    };
    let rich = RichText::new(format!("       {label}"))
        .size(15.0)
        .strong()
        .color(Color32::WHITE);
    let resp = ui.add(
        egui::Button::new(rich)
            .fill(fill)
            .corner_radius(CornerRadius::same(if comic { 4 } else { 12 }))
            .stroke(if comic {
                Stroke::new(2.5, glass::INK)
            } else {
                Stroke::NONE
            })
            .min_size(Vec2::new(0.0, 42.0)),
    );
    icons::paint(
        ui.painter(),
        svg,
        Pos2::new(resp.rect.left() + 26.0, resp.rect.center().y),
        20.0,
        Color32::WHITE,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn secondary(ui: &mut egui::Ui, svg: &'static str, text: &str, dark: bool) -> egui::Response {
    let comic = glass::comic();
    let rich = RichText::new(format!("       {text}")).size(15.0);
    let resp = ui.add(
        egui::Button::new(rich)
            .fill(glass::inner_fill(dark, true))
            .corner_radius(CornerRadius::same(if comic { 4 } else { 12 }))
            .stroke(if comic {
                Stroke::new(2.5, glass::INK)
            } else {
                glass::rim(dark)
            })
            .min_size(Vec2::new(0.0, 42.0)),
    );
    icons::paint(
        ui.painter(),
        svg,
        Pos2::new(resp.rect.left() + 26.0, resp.rect.center().y),
        20.0,
        glass::accent(dark),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A clickable row that lights up under the pointer.
fn row(ui: &mut egui::Ui, dark: bool, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let id = ui.next_auto_id();
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let inner = egui::Frame::NONE
        .fill(if hovered {
            glass::inner_fill(dark, true)
        } else {
            Color32::TRANSPARENT
        })
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.interact(inner.response.rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn doc_row(ui: &mut egui::Ui, d: &DocSummary, dark: bool) -> egui::Response {
    let resp = row(ui, dark, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 34.0), Sense::hover());
            icons::paint(
                ui.painter(),
                icons::FILE_PDF,
                r.center(),
                26.0,
                icons::colour(0, dark),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for (i, p) in Priority::ALL.iter().enumerate().rev() {
                    if d.counts[i] > 0 {
                        ink_chip(ui, Ink::Priority(*p), Some(d.counts[i]));
                    }
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&d.recent.title).strong().size(14.0))
                            .truncate(),
                    );
                    let mut sub = Vec::new();
                    if d.recent.page_count > 0 {
                        sub.push(format!("Page {}", d.recent.last_page + 1));
                    }
                    sub.push(ago(&d.recent.opened_at, time::OffsetDateTime::now_utc()));
                    ui.weak(sub.join(" · "));
                });
            });
        });
    });
    resp.on_hover_text(d.recent.path.display().to_string())
}

/// Side by side, or one under the other on an upright phone.
fn beside_or_below(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    if crate::phone::narrow(ui.available_width()) {
        ui.vertical(add);
    } else {
        ui.horizontal_top(add);
    }
}

fn drop_row(ui: &mut egui::Ui, dark: bool) -> egui::Response {
    let resp = row(ui, dark, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(crate::phone::say(
                    "        Drop a PDF here, or click to choose one",
                    "        Tap to choose a PDF",
                ))
                .size(13.0),
            );
            ui.add_space(4.0);
        });
    });
    let r = resp.rect;
    let accent = glass::accent(dark);
    let galley_w = 300.0;
    icons::paint(
        ui.painter(),
        icons::DROP,
        Pos2::new(r.center().x - galley_w / 2.0 + 10.0, r.center().y),
        18.0,
        accent,
    );
    dashed_rect(ui.painter(), r, accent.gamma_multiply(0.6));
    resp
}

fn dashed_rect(p: &egui::Painter, r: Rect, colour: Color32) {
    let s = Stroke::new(1.5, colour);
    let r = r.shrink(1.0);
    for (a, b) in [
        (r.left_top(), r.right_top()),
        (r.right_top(), r.right_bottom()),
        (r.right_bottom(), r.left_bottom()),
        (r.left_bottom(), r.left_top()),
    ] {
        p.extend(egui::Shape::dashed_line(&[a, b], s, 6.0, 4.0));
    }
}

fn note_row(ui: &mut egui::Ui, n: &NoteRow, title: &str, _dark: bool) -> egui::Response {
    row(ui, _dark, |ui| {
        ui.horizontal_top(|ui| {
            ink_chip(ui, n.ink, None);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(truncate_words(&n.text, 90)).size(14.0))
                        .truncate(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("p. {} · {}", n.page + 1, title))
                            .size(12.0)
                            .weak(),
                    )
                    .truncate(),
                );
            });
        });
    })
}

/// Cuts `s` to about `max` characters at a word break, adding "…".
pub fn truncate_words(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > max / 2 => &cut[..i],
        _ => &cut[..],
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Excerpt, Segment};

    fn recent(id: &str) -> RecentDoc {
        RecentDoc {
            doc_id: id.into(),
            title: id.into(),
            path: PathBuf::from(format!("/{id}.pdf")),
            opened_at: "2026-12-18T20:00:00Z".into(),
            last_page: 0,
            page_count: 0,
        }
    }

    fn excerpt(p: Option<Priority>, text: &str, note: &str, page: usize, at: &str) -> Excerpt {
        Excerpt {
            id: at.into(),
            priority: p,
            colour: if p.is_none() { Some([1, 2, 3]) } else { None },
            style: Default::default(),
            segments: vec![Segment {
                id: at.into(),
                page,
                text: text.into(),
                char_start: 0,
                char_end: 0,
                rects: vec![],
                created_at: at.into(),
            }],
            note: note.into(),
            images: vec![],
            diagram: None,
            links: Vec::new(),
            hide: None,
            created_at: at.into(),
            updated_at: at.into(),
        }
    }

    #[test]
    fn counts_priorities_and_finds_latest_notes() {
        let mut a = DocState::new();
        a.excerpts
            .push(excerpt(Some(Priority::P1), "one", "", 3, "2026-12-01"));
        a.excerpts.push(excerpt(
            Some(Priority::P1),
            "two",
            "my note",
            4,
            "2026-12-03",
        ));
        a.excerpts.push(excerpt(None, "pal", "", 5, "2026-12-02"));
        let mut b = DocState::new();
        b.excerpts
            .push(excerpt(Some(Priority::P3), "three", "", 9, "2026-12-04"));
        let (docs, notes) = summarize(&[recent("a"), recent("b")], &[a, b]);
        assert_eq!(docs[0].counts, [2, 0, 0, 0]);
        assert_eq!(docs[0].marks, 3);
        assert_eq!(
            docs[0].latest,
            Some((Ink::Priority(Priority::P1), "two".into()))
        );
        assert_eq!(docs[1].counts, [0, 0, 1, 0]);
        // Newest first, from both PDFs; the written note beats the marked words.
        let got: Vec<_> = notes
            .iter()
            .map(|n| (n.doc, n.page, n.text.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (1, 9, "three"),
                (0, 4, "my note"),
                (0, 5, "pal"),
                (0, 3, "one")
            ]
        );
    }

    #[test]
    fn says_when_in_words() {
        use time::macros::datetime;
        let now = datetime!(2026-12-18 20:00 UTC);
        assert_eq!(ago("2026-12-18T19:59:30Z", now), "Just now");
        assert_eq!(ago("2026-12-18T19:20:00Z", now), "40 min ago");
        assert_eq!(ago("2026-12-18T17:00:00Z", now), "3 hours ago");
        assert_eq!(ago("2026-12-17T23:00:00Z", now), "Yesterday");
        assert_eq!(ago("2026-12-14T10:00:00Z", now), "4 days ago");
        assert_eq!(ago("2026-12-02T10:00:00Z", now), "2 Dec");
        assert_eq!(ago("2025-12-02T10:00:00Z", now), "2 Dec 2025");
        assert_eq!(ago("t", now), "");
    }

    #[test]
    fn cuts_long_quotes_at_a_word() {
        assert_eq!(truncate_words("short", 10), "short");
        assert_eq!(
            truncate_words("a delusion is a false belief", 16),
            "a delusion is a…"
        );
    }
}
