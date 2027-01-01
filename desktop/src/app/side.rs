//! The side panel: a bar on top that switches between the PDF's contents,
//! bookmarks, notes and search.

use super::banner::{self, Banner};
use super::*;
use crate::find;
use crate::icons;
use crate::model::{Bookmark, Link};
use crate::outline::{Key as MarkKey, Row, Tree};
use crate::pdf::OutlineItem;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    Contents,
    Bookmarks,
    #[default]
    Notes,
    Search,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Part {
    #[default]
    Sections,
    Pages,
    Figures,
}

/// What the side panel shows and is in the middle of.
#[derive(Default)]
pub(super) struct Side {
    pub tab: Tab,
    pub part: Part,
    /// The PDF this is for; most of the rest starts over with another one.
    doc_id: String,
    /// Scroll the page pictures to the page you are on.
    show_page: bool,
    bookmarks: BookmarksUi,
    pub links: LinksUi,
    search: SearchUi,
    /// Something to say in the footer.
    pub notice: Option<String>,
}

#[derive(Default)]
struct BookmarksUi {
    query: String,
    /// The pencil: bookmarks show rename and delete.
    editing: bool,
    /// The bookmark being renamed, and its new name.
    renaming: Option<(MarkKey, String)>,
    /// The name of the bookmark being added.
    adding: Option<String>,
    focus: bool,
    closed: Vec<String>,
    /// Scroll to this one on the next frame.
    reveal: Option<MarkKey>,
}

/// The links of one note, opened with its paperclip.
#[derive(Default)]
pub(super) struct LinksUi {
    open: Option<String>,
    /// The form to add a link is open.
    form: bool,
    url: String,
    name: String,
    error: bool,
    focus: bool,
}

#[derive(Default)]
struct SearchUi {
    query: String,
    all_notes: bool,
    focus: bool,
    /// Scroll the list to the chosen match.
    reveal: bool,
    /// A note was picked: go to it.
    to_note: bool,
    /// Notes in other PDFs, read when they are first searched.
    others: Option<Vec<OtherDoc>>,
}

struct OtherDoc {
    path: PathBuf,
    title: String,
    state: DocState,
}

/// What the notes part of the panel needs from the app.
pub(super) struct NotesCtx<'a> {
    pub fmt: &'a mut (rich::NoteFont, f32),
    pub diagram_open: Option<&'a str>,
    pub notion: NotionButtons,
    pub store: Option<&'a Store>,
    pub recent: &'a [RecentDoc],
}

impl Side {
    /// Opens Search with the keyboard in it.
    pub fn start_search(&mut self) {
        self.tab = Tab::Search;
        self.search.focus = true;
    }

    fn start(&mut self, doc: &OpenDoc) {
        if self.doc_id == doc.doc_id {
            return;
        }
        let tree = Tree::new(&doc.outline, &doc.state);
        *self = Side {
            // Opened at a note: show it.
            tab: if doc.scroll_notes_to_active {
                Tab::Notes
            } else {
                self.tab
            },
            part: self.part,
            doc_id: doc.doc_id.clone(),
            show_page: true,
            bookmarks: BookmarksUi {
                closed: tree.closed_at_first(),
                ..Default::default()
            },
            ..Default::default()
        };
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    doc: &mut OpenDoc,
    side: &mut Side,
    notes: NotesCtx<'_>,
) -> Option<NotesRequest> {
    side.start(doc);
    // A mark was made or clicked on the page: show its note. (Not in the
    // middle of a search: the note is there when you go back to them.)
    if std::mem::take(&mut side.search.to_note)
        || (doc.scroll_notes_to_active && side.tab != Tab::Search)
    {
        side.tab = Tab::Notes;
    }
    ui.add_space(6.0);
    if let Some(tab) = tab_bar(ui, side.tab) {
        side.show_page = true;
        side.search.focus = tab == Tab::Search;
        side.tab = tab;
    }
    if side.tab != Tab::Search {
        doc.find.set_query("");
    }
    match side.tab {
        Tab::Notes => notes_panel(
            ui,
            doc,
            notes.fmt,
            notes.diagram_open,
            notes.notion,
            &mut side.links,
            &mut side.notice,
        ),
        Tab::Contents => contents(ui, doc, side),
        Tab::Bookmarks => {
            bookmarks(ui, doc, side);
            None
        }
        Tab::Search => search(ui, doc, side, &notes),
    }
}

// ----- pieces --------------------------------------------------------------

/// A rounded bar behind a row of choices.
fn bar_frame(ui: &egui::Ui) -> egui::Frame {
    let dark = ui.visuals().dark_mode;
    egui::Frame::NONE
        .fill(glass::inner_fill(dark, false))
        .stroke(glass::rim(dark))
        .corner_radius(CornerRadius::same(glass::card_radius().min(12)))
        .inner_margin(Margin::same(2))
}

/// One choice in a bar: lit when chosen.
fn choice(ui: &mut egui::Ui, size: Vec2, on: bool, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
    let v = ui.visuals();
    let r = CornerRadius::same(glass::card_radius().min(9));
    let p = ui.painter();
    if on {
        p.rect(
            rect.shrink(0.5),
            r,
            v.widgets.hovered.weak_bg_fill,
            v.widgets.inactive.bg_stroke,
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, r, v.widgets.inactive.weak_bg_fill);
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            r,
            Stroke::new(2.0, glass::accent(v.dark_mode)),
            egui::StrokeKind::Inside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The bar on top of the panel. Returns the tab that was pressed.
fn tab_bar(ui: &mut egui::Ui, now: Tab) -> Option<Tab> {
    let tabs = [
        (Tab::Contents, icons::CONTENTS, "Contents", 1),
        (Tab::Bookmarks, icons::BOOKMARKS, "Bookmarks", 0),
        (Tab::Notes, icons::NOTE, "Notes", 2),
        (Tab::Search, icons::SEARCH, "Search", 1),
    ];
    let mut pressed = None;
    let dark = ui.visuals().dark_mode;
    bar_frame(ui).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            let w = ui.available_width() / tabs.len() as f32;
            for (tab, svg, name, tone) in tabs {
                let resp = choice(ui, Vec2::new(w, 34.0), tab == now, name);
                icons::paint(
                    ui.painter(),
                    svg,
                    resp.rect.center(),
                    21.0,
                    icons::colour(tone, dark),
                );
                let tip = if tab == Tab::Search {
                    let key = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        Key::F,
                    ));
                    format!("Search ({key})")
                } else {
                    name.to_string()
                };
                if resp.on_hover_text(tip).clicked() {
                    pressed = Some(tab);
                }
            }
        });
    });
    pressed
}

/// A small bar of words in the middle of the panel.
fn words<T: Copy + PartialEq>(ui: &mut egui::Ui, now: &mut T, items: &[(T, &str)]) -> bool {
    let font = FontId::proportional(13.0);
    let mut changed = false;
    bar_frame(ui).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (item, text) in items {
            let w = ui
                .painter()
                .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
                + 20.0;
            let on = *item == *now;
            let resp = choice(ui, Vec2::new(w, 26.0), on, text);
            let v = ui.visuals();
            let colour = if on {
                v.strong_text_color()
            } else {
                v.text_color()
            };
            ui.painter().text(
                resp.rect.center(),
                Align2::CENTER_CENTER,
                text,
                font.clone(),
                colour,
            );
            if resp.clicked() && !on {
                *now = *item;
                changed = true;
            }
        }
    });
    changed
}

const ICON_BUTTON: Vec2 = Vec2::new(30.0, 28.0);

/// A small icon button in the text colour.
pub(super) fn small_button(
    ui: &mut egui::Ui,
    svg: &'static str,
    size: f32,
    on: bool,
    tip: &str,
) -> egui::Response {
    let v = ui.visuals();
    let colour = if on {
        glass::accent(v.dark_mode)
    } else {
        v.strong_text_color()
    };
    icon_choice(ui, svg, size, on, colour, tip)
}

/// A small icon button in its own colour.
pub(super) fn tinted_button(
    ui: &mut egui::Ui,
    svg: &'static str,
    size: f32,
    colour: Color32,
    tip: &str,
) -> egui::Response {
    icon_choice(ui, svg, size, false, colour, tip)
}

fn icon_choice(
    ui: &mut egui::Ui,
    svg: &'static str,
    size: f32,
    on: bool,
    colour: Color32,
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(ICON_BUTTON, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
    if resp.hovered() || on || resp.has_focus() {
        let fill = ui.visuals().widgets.hovered.weak_bg_fill;
        ui.painter().rect_filled(rect, 7.0, fill);
    }
    icons::paint(ui.painter(), svg, rect.center(), size, colour);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// Whether Enter was pressed in this one-line box. Takes the key, so the
/// page doesn't also use it.
fn entered(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))
}

/// "1 page", "2 pages".
fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn line_at(ui: &egui::Ui, rect: Rect, y: f32) {
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(rect.x_range(), y, line);
}

// ----- contents ------------------------------------------------------------

fn contents(ui: &mut egui::Ui, doc: &mut OpenDoc, side: &mut Side) -> Option<NotesRequest> {
    let line = match side.part {
        Part::Sections => match doc.outline.iter().map(sections_in).sum() {
            0 => String::new(),
            n if doc.headings.done => format!("{}, found in the text", count(n, "section")),
            n => count(n, "section"),
        },
        Part::Pages => count(doc.pdf.page_count(), "page"),
        Part::Figures => match doc.figures.found.len() {
            0 => String::new(),
            n => count(n, "figure"),
        },
    };
    banner::show(ui, Banner::Contents, &line);
    let (mut arrange, mut beside) = (false, true);
    ui.horizontal(|ui| {
        if words(
            ui,
            &mut side.part,
            &[
                (Part::Sections, "Sections"),
                (Part::Pages, "Pages"),
                (Part::Figures, "Figures"),
            ],
        ) {
            side.show_page = true;
        }
        beside = ui.available_width() > 76.0;
        if side.part == Part::Pages && beside {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                arrange = arrange_button(ui);
            });
        }
    });
    // In a slim panel, under the row.
    if side.part == Part::Pages && !beside {
        arrange = arrange_button(ui);
    }
    if arrange {
        return Some(NotesRequest::Arrange);
    }
    ui.add_space(4.0);
    match side.part {
        Part::Sections => sections(ui, doc),
        Part::Pages => page_pictures(ui, doc, std::mem::take(&mut side.show_page)),
        Part::Figures => figures(ui, doc),
    }
    None
}

fn arrange_button(ui: &mut egui::Ui) -> bool {
    ui.button("Arrange")
        .on_hover_text("Reorder, rotate, delete or split pages, or add another PDF")
        .clicked()
}

/// A section and all those in it.
fn sections_in(item: &OutlineItem) -> usize {
    1 + item.children.iter().map(sections_in).sum::<usize>()
}

/// Looks for sections in the text of a PDF that has no list of them. Says
/// whether it is still looking.
fn find_sections(ui: &mut egui::Ui, doc: &mut OpenDoc) -> bool {
    if !doc.outline.is_empty() || doc.headings.done {
        return false;
    }
    if let Some(found) = doc.headings.step(&mut doc.pdf, Duration::from_millis(8)) {
        doc.outline = found;
        return false;
    }
    ui.ctx().request_repaint();
    ui.add_space(8.0);
    ui.weak(format!(
        "Looking for sections… page {} of {}",
        doc.headings.page(),
        doc.pdf.page_count()
    ));
    true
}

fn sections(ui: &mut egui::Ui, doc: &mut OpenDoc) {
    if find_sections(ui, doc) {
        return;
    }
    if doc.outline.is_empty() {
        ui.add_space(8.0);
        ui.weak(if doc.headings.no_text {
            "These pages are pictures without text, so no sections can be found. Pages \
             shows every page, and you can add your own bookmarks."
        } else {
            "No sections were found in this PDF. Pages shows every page, and you can add \
             your own bookmarks."
        });
        return;
    }
    let mut go = None;
    ScrollArea::vertical()
        .id_salt("sections")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            section_rows(ui, &doc.outline, 0, &mut go);
        });
    if let Some((page, y)) = go {
        doc.go_to(page, y, 0.04);
    }
}

fn section_rows(
    ui: &mut egui::Ui,
    items: &[OutlineItem],
    depth: usize,
    go: &mut Option<(usize, Option<f32>)>,
) {
    for (n, item) in items.iter().enumerate() {
        let indent = 8.0 + 18.0 * depth.min(6) as f32;
        let width = (ui.available_width() - indent - 8.0).max(40.0);
        // The main sections stand out; those in them are smaller.
        let (text, pad) = if depth == 0 {
            (
                RichText::new(&item.title)
                    .font(glass::semibold(15.0))
                    .strong(),
                21.0,
            )
        } else {
            (RichText::new(&item.title).size(13.0), 13.0)
        };
        let galley = egui::WidgetText::from(text).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            width,
            egui::TextStyle::Body,
        );
        let size = Vec2::new(ui.available_width(), galley.size().y + pad);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, item.page.is_some(), &item.title)
        });
        if ui.is_rect_visible(rect) {
            let v = ui.visuals();
            if (resp.hovered() || resp.has_focus()) && item.page.is_some() {
                ui.painter()
                    .rect_filled(rect, 6.0, v.widgets.inactive.weak_bg_fill);
            }
            let at = Pos2::new(
                rect.left() + indent,
                rect.center().y - galley.size().y / 2.0,
            );
            ui.painter().galley(at, galley, v.text_color());
            if depth == 0 && n > 0 {
                line_at(ui, rect, rect.top());
            }
        }
        if let Some(page) = item.page
            && resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Page {}", page + 1))
                .clicked()
        {
            *go = Some((page, item.y));
        }
        section_rows(ui, &item.children, depth + 1, go);
    }
}

/// Width small page pictures are drawn at, in pixels.
const THUMB_PX: u32 = 360;
/// Most page pictures kept at once.
const MAX_THUMBS: usize = 90;

/// Small page pictures (`None` if one couldn't be drawn).
pub(super) type Thumbs = HashMap<usize, Option<TextureHandle>>;

/// A small picture of a page. Draws at most one new one a frame.
pub(super) fn page_picture(
    thumbs: &mut Thumbs,
    pdf: &crate::pdf::PdfDoc,
    ctx: &egui::Context,
    page: usize,
    name: usize,
    drawn: &mut bool,
) -> Option<TextureHandle> {
    if let Some(t) = thumbs.get(&page) {
        return t.clone();
    }
    if std::mem::replace(drawn, true) {
        ctx.request_repaint();
        return None;
    }
    if thumbs.len() >= MAX_THUMBS
        && let Some(far) = thumbs.keys().copied().max_by_key(|p| p.abs_diff(page))
    {
        thumbs.remove(&far);
    }
    let size = pdf.page_sizes.get(page).copied().unwrap_or((1.0, 1.0));
    let width = crate::pdf::width_within(size, THUMB_PX, 4096);
    let drawing = width.and_then(|w| pdf.render(page, w).ok());
    let tex = drawing.map(|(w, h, rgba)| {
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        ctx.load_texture(format!("thumb-{name}-{page}"), img, TextureOptions::LINEAR)
    });
    thumbs.insert(page, tex.clone());
    tex
}

impl OpenDoc {
    /// Scrolls the pages to a spot, `down` of the way down the window.
    pub(super) fn go_to(&mut self, page: usize, y: Option<f32>, down: f32) {
        self.scroll_to_page = Some(page);
        self.scroll_to_spot = y.map(|y| (y, down));
    }
}

fn page_pictures(ui: &mut egui::Ui, doc: &mut OpenDoc, show_current: bool) {
    let mut go = None;
    let mut drawn = false;
    ScrollArea::vertical()
        .id_salt("page-pictures")
        .auto_shrink(false)
        .show(ui, |ui| {
            let gap = 14.0;
            let full = ui.available_width() - 4.0;
            let cols = ((full + gap) / 170.0).floor().clamp(2.0, 6.0) as usize;
            let w = (full - gap * (cols - 1) as f32) / cols as f32;
            let sizes = doc.pdf.page_sizes.clone();
            for (row, chunk) in sizes.chunks(cols).enumerate() {
                let tall = chunk
                    .iter()
                    .map(|(pw, ph)| (w * ph / pw.max(1.0)).min(w * 1.8))
                    .fold(0.0, f32::max);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(full, tall + 24.0), Sense::hover());
                for (k, (pw, ph)) in chunk.iter().enumerate() {
                    let page = row * cols + k;
                    let h = (w * ph / pw.max(1.0)).min(w * 1.8);
                    let cell = Rect::from_min_size(
                        rect.min + Vec2::new(k as f32 * (w + gap) + 2.0, 2.0),
                        Vec2::new(w - 4.0, h - 4.0),
                    );
                    let current = doc.current_page == page;
                    if current && show_current {
                        ui.scroll_to_rect(cell, Some(Align::Center));
                    }
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    let resp =
                        ui.interact(cell, ui.scope_id().with(("page", page)), Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Page {}", page + 1),
                        )
                    });
                    let p = ui.painter();
                    p.rect_filled(cell, 3.0, Color32::WHITE);
                    if let Some(t) =
                        page_picture(&mut doc.thumbs, &doc.pdf, ui.ctx(), page, 0, &mut drawn)
                    {
                        p.image(
                            t.id(),
                            cell,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    let v = ui.visuals();
                    if current || resp.hovered() || resp.has_focus() {
                        let blue = glass::accent(v.dark_mode);
                        p.rect_stroke(
                            cell.expand(2.0),
                            4.0,
                            Stroke::new(
                                2.5,
                                if current {
                                    blue
                                } else {
                                    blue.gamma_multiply(0.5)
                                },
                            ),
                            egui::StrokeKind::Middle,
                        );
                    }
                    p.text(
                        Pos2::new(cell.center().x, cell.bottom() + 12.0),
                        Align2::CENTER_CENTER,
                        format!("Page {}", page + 1),
                        FontId::proportional(12.0),
                        if current {
                            v.strong_text_color()
                        } else {
                            v.text_color()
                        },
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        go = Some(page);
                    }
                }
                ui.add_space(6.0);
            }
        });
    if let Some(page) = go {
        doc.go_to(page, None, 0.0);
    }
}

fn figures(ui: &mut egui::Ui, doc: &mut OpenDoc) {
    let at = doc.figures.step(&mut doc.pdf, Duration::from_millis(6));
    if let Some(page) = at {
        ui.weak(format!(
            "Looking… page {} of {}",
            page + 1,
            doc.pdf.page_count()
        ));
        ui.ctx().request_repaint();
    } else if doc.figures.found.is_empty() {
        ui.add_space(8.0);
        ui.weak("No figures or tables with a caption were found in this PDF.");
        return;
    }
    let mut go = None;
    let mut drawn = false;
    let dark = ui.visuals().dark_mode;
    ScrollArea::vertical()
        .id_salt("figures")
        .auto_shrink(false)
        .show(ui, |ui| {
            for (n, f) in doc.figures.found.clone().iter().enumerate() {
                let (pw, ph) = doc.pdf.page_sizes[f.page];
                let inner = ui.available_width() - 20.0;
                let h = (inner * f.area.h / f.area.w.max(1.0)).min(230.0);
                let galley = ui.painter().layout(
                    f.caption.clone(),
                    FontId::proportional(14.5),
                    ui.visuals().strong_text_color(),
                    inner,
                );
                let size = Vec2::new(ui.available_width(), h + galley.size().y + 44.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &f.caption)
                });
                if ui.is_rect_visible(rect) {
                    let p = ui.painter().clone();
                    p.rect(
                        rect.shrink(1.0),
                        glass::card_radius() as f32,
                        glass::inner_fill(dark, resp.hovered() || resp.has_focus()),
                        glass::rim(dark),
                        egui::StrokeKind::Inside,
                    );
                    let pic =
                        Rect::from_min_size(rect.min + Vec2::splat(10.0), Vec2::new(inner, h));
                    p.rect_filled(pic, 6.0, Color32::WHITE);
                    if let Some(t) =
                        page_picture(&mut doc.thumbs, &doc.pdf, ui.ctx(), f.page, 0, &mut drawn)
                    {
                        // The part of the page with the figure, whole.
                        let k = (pic.width() / f.area.w).min(pic.height() / f.area.h);
                        let shown = Rect::from_center_size(
                            pic.center(),
                            Vec2::new(f.area.w * k, f.area.h * k),
                        );
                        p.image(
                            t.id(),
                            shown,
                            Rect::from_min_max(
                                Pos2::new(f.area.x / pw, f.area.y / ph),
                                Pos2::new((f.area.x + f.area.w) / pw, (f.area.y + f.area.h) / ph),
                            ),
                            Color32::WHITE,
                        );
                    }
                    let at = Pos2::new(pic.left(), pic.bottom() + 8.0);
                    let under = at + Vec2::new(0.0, galley.size().y + 2.0);
                    p.galley(at, galley, Color32::WHITE);
                    p.text(
                        under,
                        Align2::LEFT_TOP,
                        format!("Page {}", f.page + 1),
                        FontId::proportional(12.0),
                        ui.visuals().weak_text_color(),
                    );
                }
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    go = Some(n);
                }
                ui.add_space(6.0);
            }
        });
    if let Some(f) = go.and_then(|n| doc.figures.found.get(n)).cloned() {
        doc.go_to(f.page, Some(f.area.y), 0.1);
    }
}

// ----- bookmarks -----------------------------------------------------------

const ROW_H: f32 = 34.0;
const STEP: f32 = 22.0;

enum MarkAction {
    Go(usize, Option<f32>),
    Toggle(String),
    Rename(MarkKey, String),
    Save,
    Remove(MarkKey),
}

fn bookmarks(ui: &mut egui::Ui, doc: &mut OpenDoc, side: &mut Side) {
    if find_sections(ui, doc) {
        return;
    }
    let tree = Tree::new(&doc.outline, &doc.state);
    let b = &mut side.bookmarks;
    let parents = tree.parents();
    banner::show(ui, Banner::Bookmarks, &format!("{} saved", tree.len()));
    let tip = format!("Add a bookmark to page {}", doc.current_page + 1);
    if tree.is_empty() && b.adding.is_none() {
        ui.weak("This PDF has no bookmarks of its own. Save the page you are on:");
        ui.add_space(4.0);
        if ui.button(tip).clicked() {
            b.adding = Some(String::new());
            b.focus = true;
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // The box, and the buttons after it.
        let buttons = if parents.is_empty() { 2.0 } else { 3.0 };
        let w = ui.available_width() - buttons * (ICON_BUTTON.x + 4.0);
        ui.add_sized(
            [w, 28.0],
            TextEdit::singleline(&mut b.query)
                .hint_text("Search")
                .align(egui::Align2::LEFT_CENTER),
        );
        if small_button(
            ui,
            icons::EDIT,
            17.0,
            b.editing,
            "Rename or delete bookmarks",
        )
        .clicked()
        {
            b.editing = !b.editing;
            b.renaming = None;
        }
        if small_button(ui, icons::MARK_ADD, 20.0, b.adding.is_some(), &tip).clicked() {
            b.adding = match b.adding {
                Some(_) => None,
                None => Some(String::new()),
            };
            b.renaming = None;
            b.focus = b.adding.is_some();
        }
        if !parents.is_empty()
            && small_button(ui, icons::MARK_ALL, 20.0, false, "Open or close all").clicked()
        {
            b.closed = if b.closed.is_empty() {
                parents.clone()
            } else {
                Vec::new()
            };
        }
    });
    ui.add_space(4.0);

    // The form to add one, above the list.
    let mut add = false;
    let mut cancel = false;
    if let Some(name) = &mut b.adding {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, 28.0), Sense::hover());
            let blue = glass::accent(ui.visuals().dark_mode);
            icons::paint(ui.painter(), icons::MARK_OWN, r.center(), 20.0, blue);
            let (resp, button) = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = ui.button("Add");
                    let resp = ui.add_sized(
                        [ui.available_width(), 28.0],
                        TextEdit::singleline(name)
                            .hint_text(format!("Name page {}", doc.current_page + 1))
                            .char_limit(200)
                            .align(egui::Align2::LEFT_CENTER),
                    );
                    (resp, button)
                })
                .inner;
            if std::mem::take(&mut b.focus) {
                resp.request_focus();
            }
            add = entered(ui, &resp) | button.clicked();
            cancel = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
        });
        ui.add_space(4.0);
    }
    if cancel {
        b.adding = None;
    }
    if add && let Some(name) = b.adding.take() {
        let name = name.trim();
        let id = model::new_id();
        doc.checkpoint();
        doc.state.bookmarks.push(Bookmark {
            id: id.clone(),
            name: if name.is_empty() {
                format!("Page {}", doc.current_page + 1)
            } else {
                name.to_string()
            },
            page: doc.current_page,
            created_at: model::now_string(),
        });
        doc.mark_dirty();
        b.query.clear();
        b.reveal = Some(MarkKey::Own(id));
    }

    let tree = Tree::new(&doc.outline, &doc.state);
    let rows = tree.rows(&|p| b.closed.iter().any(|c| c == p), &b.query);
    if rows.is_empty() {
        if !b.query.trim().is_empty() {
            ui.weak("No bookmark has that name.");
        }
        return;
    }
    let mut action = None;
    let mut list = ScrollArea::vertical()
        .id_salt("bookmarks")
        .auto_shrink(false);
    if let Some(key) = b.reveal.take()
        && let Some(n) = rows.iter().position(|r| r.key == key)
    {
        let y = n as f32 * ROW_H - ui.available_height() / 2.0;
        list = list.vertical_scroll_offset(y.max(0.0));
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    list.show_rows(ui, ROW_H, rows.len(), |ui, range| {
        for row in &rows[range] {
            if let Some(a) = bookmark_row(ui, row, b) {
                action = Some(a);
            }
        }
    });
    match action {
        None => {}
        Some(MarkAction::Go(page, y)) => doc.go_to(page, y, 0.04),
        Some(MarkAction::Toggle(p)) => toggle(&mut b.closed, &p),
        Some(MarkAction::Rename(key, name)) => {
            b.renaming = Some((key, name));
            b.adding = None;
            b.focus = true;
        }
        Some(MarkAction::Save) => {
            if let Some((key, name)) = b.renaming.take() {
                let name = name.trim().to_string();
                let same = rows.iter().any(|r| r.key == key && r.name == name);
                if !name.is_empty() && !same {
                    doc.checkpoint();
                    match key {
                        MarkKey::Pdf(p) => {
                            doc.state.outline_edits.insert(p, Some(name));
                        }
                        MarkKey::Own(id) => {
                            if let Some(m) = doc.state.bookmarks.iter_mut().find(|m| m.id == id) {
                                m.name = name;
                            }
                        }
                    }
                    doc.mark_dirty();
                }
            }
        }
        Some(MarkAction::Remove(key)) => {
            doc.checkpoint();
            match key {
                MarkKey::Pdf(p) => {
                    doc.state.outline_edits.insert(p, None);
                }
                MarkKey::Own(id) => doc.state.bookmarks.retain(|m| m.id != id),
            }
            doc.mark_dirty();
            side.notice = Some("Bookmark deleted. Undo brings it back.".into());
        }
    }
}

fn bookmark_row(ui: &mut egui::Ui, row: &Row, b: &mut BookmarksUi) -> Option<MarkAction> {
    let mut action = None;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
    let dark = ui.visuals().dark_mode;
    let blue = glass::accent(dark);
    let text = ui.visuals().text_color();
    let strong = ui.visuals().strong_text_color();
    let weak = ui.visuals().weak_text_color();
    let salt = match &row.key {
        MarkKey::Pdf(p) => format!("pdf-{p}"),
        MarkKey::Own(id) => id.clone(),
    };
    // The lines of the tree.
    let line = Stroke::new(1.0, weak.gamma_multiply(0.55));
    let depth = row.lines.len().saturating_sub(1).min(8);
    let skip = row.lines.len() - 1 - depth;
    for (d, goes_on) in row.lines.iter().skip(skip).enumerate() {
        let x = rect.left() + 8.0 + d as f32 * STEP;
        if d == depth {
            let end = if *goes_on {
                rect.bottom()
            } else {
                rect.center().y
            };
            ui.painter().vline(x, rect.top()..=end, line);
            ui.painter().hline(x..=x + 11.0, rect.center().y, line);
        } else if *goes_on {
            ui.painter().vline(x, rect.y_range(), line);
        }
    }
    // The ribbon; it opens and closes the ones under it.
    let x = rect.left() + 20.0 + depth as f32 * STEP;
    let ribbon = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(26.0, ROW_H));
    let own = matches!(row.key, MarkKey::Own(_));
    let (svg, colour) = match (own, row.has_children, row.closed) {
        (true, ..) => (icons::MARK_OWN, blue),
        (_, false, _) => (icons::MARK, strong),
        (_, true, true) => (icons::MARK_CLOSED, strong),
        (_, true, false) => (icons::MARK_OPEN, strong),
    };
    if row.has_children
        && let MarkKey::Pdf(p) = &row.key
    {
        let resp = ui
            .interact(ribbon, ui.scope_id().with(("fold", &salt)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, true, !row.closed, &row.name)
        });
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(
                ribbon.shrink2(Vec2::new(0.0, 4.0)),
                6.0,
                ui.visuals().widgets.inactive.weak_bg_fill,
            );
        }
        if resp.clicked() {
            action = Some(MarkAction::Toggle(p.clone()));
        }
    }
    icons::paint(ui.painter(), svg, ribbon.center(), 20.0, colour);

    let body = Rect::from_min_max(
        Pos2::new(ribbon.right() + 2.0, rect.top()),
        Pos2::new(rect.right() - 4.0, rect.bottom()),
    );
    // Renaming: a box in place of the name.
    if let Some((key, name)) = &mut b.renaming
        && *key == row.key
    {
        let mut line = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let resp = line.add_sized(
            [body.width() - 54.0, 26.0],
            TextEdit::singleline(name)
                .char_limit(200)
                .align(egui::Align2::LEFT_CENTER),
        );
        if std::mem::take(&mut b.focus) {
            resp.request_focus();
        }
        if entered(&line, &resp) | line.button("Save").clicked() {
            return Some(MarkAction::Save);
        }
        if resp.lost_focus() && line.input(|i| i.key_pressed(Key::Escape)) {
            b.renaming = None;
        }
        return action;
    }

    let side_w = if b.editing { 62.0 } else { 40.0 };
    let name_rect = Rect::from_min_max(body.min, Pos2::new(body.right() - side_w, body.bottom()));
    let resp = ui.interact(
        name_rect,
        ui.scope_id().with(("name", &salt)),
        Sense::click(),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, row.page.is_some(), &row.name)
    });
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(
            name_rect.shrink2(Vec2::new(0.0, 3.0)),
            6.0,
            ui.visuals().widgets.inactive.weak_bg_fill,
        );
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        row.name.clone(),
        if depth == 0 {
            glass::semibold(14.5)
        } else {
            FontId::proportional(13.0)
        },
        if own || depth == 0 { strong } else { text },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(name_rect.width() - 8.0);
    let galley = ui.painter().layout_job(job);
    let cut = galley.elided;
    ui.painter().galley(
        Pos2::new(
            name_rect.left() + 4.0,
            name_rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text,
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let resp = if cut {
        resp.on_hover_text(&row.name)
    } else {
        resp
    };
    if let Some(page) = row.page
        && resp.clicked()
    {
        action = Some(MarkAction::Go(page, row.y));
    }

    let right = Rect::from_min_max(Pos2::new(name_rect.right(), body.top()), body.max);
    if b.editing {
        let mut line = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right)
                .id_salt(("edit", &salt))
                .layout(Layout::right_to_left(Align::Center)),
        );
        line.spacing_mut().item_spacing.x = 2.0;
        if bin_button(&mut line, "Delete this bookmark").clicked() {
            action = Some(MarkAction::Remove(row.key.clone()));
        }
        if small_button(
            &mut line,
            icons::RENAME,
            18.0,
            false,
            "Rename this bookmark",
        )
        .clicked()
        {
            action = Some(MarkAction::Rename(row.key.clone(), row.name.clone()));
        }
    } else if let Some(page) = row.page {
        let g =
            ui.painter()
                .layout_no_wrap((page + 1).to_string(), FontId::proportional(11.5), weak);
        let chip = Rect::from_center_size(
            Pos2::new(
                right.right() - g.size().x.max(10.0) / 2.0 - 7.0,
                right.center().y,
            ),
            Vec2::new(g.size().x.max(10.0) + 12.0, 21.0),
        );
        ui.painter()
            .rect_filled(chip, 6.0, ui.visuals().widgets.inactive.weak_bg_fill);
        ui.painter().galley(chip.center() - g.size() / 2.0, g, weak);
    }
    action
}

// ----- search --------------------------------------------------------------

fn search(
    ui: &mut egui::Ui,
    doc: &mut OpenDoc,
    side: &mut Side,
    notes: &NotesCtx<'_>,
) -> Option<NotesRequest> {
    let s = &mut side.search;
    banner::show(ui, Banner::Search, "");
    let resp = ui.add_sized(
        [ui.available_width(), 30.0],
        TextEdit::singleline(&mut s.query)
            .hint_text("Search")
            .align(egui::Align2::LEFT_CENTER),
    );
    if std::mem::take(&mut s.focus) {
        resp.request_focus();
        // All of it selected, so typing starts a new search.
        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), resp.id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(s.query.chars().count()),
        )));
        st.store(ui.ctx(), resp.id);
    }
    // Enter goes to the next match, Shift+Enter to the one before; the
    // keyboard stays in the box.
    let mut step = None;
    if resp.lost_focus() {
        step = ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::SHIFT, Key::Enter) {
                Some(false)
            } else if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                Some(true)
            } else {
                None
            }
        });
        if step.is_some() {
            resp.request_focus();
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        words(
            ui,
            &mut s.all_notes,
            &[(false, "This PDF"), (true, "All notes")],
        )
    });
    ui.add_space(4.0);
    doc.find.set_query(if s.all_notes { "" } else { &s.query });
    if s.query.trim().chars().count() < find::MIN_QUERY {
        ui.weak("Type at least two letters.");
        return None;
    }
    if s.all_notes {
        return search_notes(ui, doc, s, notes);
    }

    let at = doc.find.step(&mut doc.pdf, Duration::from_millis(8));
    if at.is_some() {
        ui.ctx().request_repaint();
    }
    let n = doc.find.hits.len();
    if n == 0 && at.is_none() {
        ui.label(format!(
            "“{}” is not in this PDF. Try All notes.",
            s.query.trim()
        ));
        return None;
    }
    ui.horizontal(|ui| {
        let more = if n >= find::MAX_HITS { "+" } else { "" };
        let text = match (doc.find.current, at) {
            (Some(k), _) => format!("{} of {n}{more}", k + 1),
            (None, Some(p)) => format!("{n} found, page {} of {}", p + 1, doc.pdf.page_count()),
            (None, None) => format!("{n}{more} found"),
        };
        ui.weak(text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if small_button(ui, icons::DOWN, 14.0, false, "Next match (Enter)").clicked() {
                step = Some(true);
            }
            if small_button(ui, icons::UP, 14.0, false, "Match before (Shift+Enter)").clicked() {
                step = Some(false);
            }
        });
    });
    let mut picked = None;
    if let Some(forward) = step {
        let page = doc.current_page;
        doc.find.go(forward, page);
        picked = doc.find.current;
        s.reveal = true;
    }
    let reveal = std::mem::take(&mut s.reveal);
    ScrollArea::vertical()
        .id_salt("matches")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (k, hit) in doc.find.hits.iter().enumerate() {
                let on = doc.find.current == Some(k);
                let head = format!("Page {}", hit.page + 1);
                let resp = result_row(ui, on, &head, &[(&hit.around, false)]);
                if on && reveal {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    picked = Some(k);
                }
            }
        });
    if let Some(k) = picked {
        doc.find.current = Some(k);
        if let Some(h) = doc.find.hits.get(k) {
            let (page, y) = (h.page, h.rects.first().map(|r| r.y));
            doc.go_to(page, y, 0.33);
        }
    }
    None
}

/// A search result: a small heading and lines with the match marked.
fn result_row(
    ui: &mut egui::Ui,
    on: bool,
    head: &str,
    lines: &[(&[String; 3], bool)],
) -> egui::Response {
    let v = ui.visuals();
    let dark = v.dark_mode;
    let (text, strong, weak) = (v.text_color(), v.strong_text_color(), v.weak_text_color());
    let size = 14.0;
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width() - 20.0;
    let fmt = |size: f32, colour: Color32, italics: bool| egui::TextFormat {
        font_id: FontId::proportional(size),
        color: colour,
        italics,
        line_height: Some(size * 1.4),
        ..Default::default()
    };
    job.append(head, 0.0, fmt(11.5, weak, false));
    for (around, quote) in lines {
        let colour = if *quote { weak } else { text };
        job.append("\n", 0.0, fmt(size, colour, *quote));
        job.append(&around[0], 0.0, fmt(size, colour, *quote));
        job.append(
            &around[1],
            0.0,
            egui::TextFormat {
                background: if dark {
                    Color32::from_rgba_unmultiplied(255, 190, 60, 110)
                } else {
                    Color32::from_rgba_unmultiplied(255, 200, 60, 150)
                },
                ..fmt(size, strong, *quote)
            },
        );
        job.append(&around[2], 0.0, fmt(size, colour, *quote));
    }
    let galley = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), galley.size().y + 18.0),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, head));
    if ui.is_rect_visible(rect) {
        if on || resp.hovered() || resp.has_focus() {
            ui.painter()
                .rect_filled(rect, 0.0, glass::inner_fill(dark, on));
        }
        if on {
            let bar = Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()));
            ui.painter().rect_filled(bar, 0.0, glass::accent(dark));
        }
        ui.painter()
            .galley(rect.min + Vec2::new(10.0, 9.0), galley, text);
        line_at(ui, rect, rect.bottom());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A note that has the searched words: in its text, its quote, or its links.
struct Found {
    /// `None` for the open PDF, else which of the others.
    other: Option<usize>,
    id: String,
    page: usize,
    lines: Vec<([String; 3], bool)>,
}

fn notes_with(state: &DocState, other: Option<usize>, query: &str, out: &mut Vec<Found>) {
    for id in state.sorted_ids() {
        let Some(e) = state.find(&id) else { continue };
        let mut lines = Vec::new();
        if let Some(a) = find::in_text(&e.merged_text(), query) {
            lines.push((a, true));
        }
        if let Some(a) = find::in_text(&rich::plain(&e.note), query) {
            lines.push((a, false));
        }
        for l in &e.links {
            if let Some(a) = find::in_text(&l.name, query).or_else(|| find::in_text(&l.url, query))
            {
                lines.push((a, false));
            }
        }
        if !lines.is_empty() {
            out.push(Found {
                other,
                id,
                page: e.first_page(),
                lines,
            });
        }
    }
    for m in &state.marks {
        if let Some(a) = m.text().and_then(|t| find::in_text(&rich::plain(t), query)) {
            out.push(Found {
                other,
                id: m.id.clone(),
                page: m.page,
                lines: vec![(a, false)],
            });
        }
    }
}

fn search_notes(
    ui: &mut egui::Ui,
    doc: &mut OpenDoc,
    s: &mut SearchUi,
    notes: &NotesCtx<'_>,
) -> Option<NotesRequest> {
    let others = s.others.get_or_insert_with(|| {
        let Some(store) = notes.store else {
            return Vec::new();
        };
        notes
            .recent
            .iter()
            .filter(|r| r.doc_id != doc.doc_id)
            .map(|r| OtherDoc {
                path: r.path.clone(),
                title: r.title.clone(),
                state: store.load_doc(&r.doc_id),
            })
            .collect()
    });
    let mut found = Vec::new();
    notes_with(&doc.state, None, &s.query, &mut found);
    for (k, o) in others.iter().enumerate() {
        notes_with(&o.state, Some(k), &s.query, &mut found);
    }
    if found.is_empty() {
        ui.label(format!("No note mentions “{}”.", s.query.trim()));
        return None;
    }
    ui.weak(format!("{} found in your notes", found.len()));
    ui.add_space(4.0);
    let mut request = None;
    let mut mine = None;
    ScrollArea::vertical()
        .id_salt("found-notes")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for f in &found {
                let title = f.other.map_or(doc.title.as_str(), |k| &others[k].title);
                let head = format!("{}, page {}", truncate(title, 40), f.page + 1);
                let lines: Vec<_> = f.lines.iter().map(|(a, q)| (a, *q)).collect();
                if result_row(ui, false, &head, &lines).clicked() {
                    match f.other {
                        None => mine = Some((f.id.clone(), f.page)),
                        Some(k) => {
                            request = Some(NotesRequest::OpenNote {
                                path: others[k].path.clone(),
                                page: f.page,
                                id: f.id.clone(),
                            });
                        }
                    }
                }
            }
        });
    if let Some((id, page)) = mine {
        doc.show_note(&id, page);
        s.to_note = true;
    }
    request
}

impl OpenDoc {
    /// Goes to a note on its page, and to its card in the notes.
    pub(super) fn show_note(&mut self, id: &str, page: usize) {
        let y = self
            .state
            .find(id)
            .and_then(|e| e.segments.iter().min_by_key(|s| (s.page, s.char_start)))
            .and_then(|s| s.rects.first())
            .map(|r| r.y);
        self.go_to(page, y, 0.33);
        if self.state.find(id).is_some() {
            self.active = Some(id.to_string());
            self.scroll_notes_to_active = true;
        }
    }

    /// Marks the searched words on page `i`.
    pub(super) fn paint_matches(
        &self,
        i: usize,
        painter: &egui::Painter,
        to_screen: impl Fn(&PageRect) -> Rect,
    ) {
        for (k, h) in self
            .find
            .hits
            .iter()
            .enumerate()
            .filter(|(_, h)| h.page == i)
        {
            let on = self.find.current == Some(k);
            for r in &h.rects {
                let sr = to_screen(r).expand(1.0);
                let a = if on { 130 } else { 95 };
                painter.rect_filled(sr, 2.0, Color32::from_rgba_unmultiplied(255, 165, 30, a));
                if on {
                    let edge = Stroke::new(2.0, Color32::from_rgb(0xb8, 0x5c, 0x00));
                    painter.rect_stroke(sr, 2.0, edge, egui::StrokeKind::Outside);
                }
            }
        }
    }
}

// ----- links ---------------------------------------------------------------

impl LinksUi {
    pub fn is_open(&self, id: &str) -> bool {
        self.open.as_deref() == Some(id)
    }

    /// Opens a note's links, or closes them. With none yet, straight to
    /// the form.
    pub fn toggle(&mut self, id: &str, has_links: bool) {
        *self = if self.is_open(id) {
            LinksUi::default()
        } else {
            LinksUi {
                open: Some(id.to_string()),
                form: !has_links,
                focus: !has_links,
                ..Default::default()
            }
        };
    }
}

/// The paperclip on a note, with the number of links.
pub(super) fn clip_button(ui: &mut egui::Ui, count: usize, open: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let colour = icons::colour(0, dark);
    let text = ui.painter().layout_no_wrap(
        if count > 0 {
            count.to_string()
        } else {
            String::new()
        },
        FontId::proportional(13.0),
        colour,
    );
    let w = if count > 0 {
        34.0 + text.size().x
    } else {
        34.0
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let label = match count {
        0 => "Add a link".to_string(),
        1 => "1 link".to_string(),
        n => format!("{n} links"),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &label));
    let v = ui.visuals();
    if resp.hovered() || open || resp.has_focus() {
        ui.painter()
            .rect_filled(rect, 7.0, v.widgets.hovered.weak_bg_fill);
    }
    let c = Pos2::new(rect.left() + 16.0, rect.center().y);
    icons::paint(ui.painter(), icons::LINKS, c, 20.0, colour);
    if count > 0 {
        let at = Pos2::new(rect.left() + 27.0, rect.center().y - text.size().y / 2.0);
        ui.painter().galley(at, text, colour);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub(super) enum LinkChange {
    Add(Link),
    Remove(usize),
}

/// The links under a note: a plus to add one, a minus on each to take it
/// out. The form shows only after the plus, or when there are none yet.
pub(super) fn links_box(
    ui: &mut egui::Ui,
    links: &[Link],
    state: &mut LinksUi,
) -> Option<LinkChange> {
    let mut change = None;
    let mut close = false;
    let v = ui.visuals();
    let fill = v.window_fill;
    let stroke = v.widgets.inactive.bg_stroke;
    egui::Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(glass::card_radius().min(12)))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.strong("Links");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let form = state.form || links.is_empty();
                    let (svg, tip) = if form {
                        (icons::CLOSE, "Cancel")
                    } else {
                        (icons::PLUS, "Add a link")
                    };
                    if small_button(ui, svg, 14.0, false, tip).clicked() {
                        if links.is_empty() {
                            close = true;
                        } else {
                            state.form = !state.form;
                            state.focus = state.form;
                            state.url.clear();
                            state.name.clear();
                            state.error = false;
                        }
                    }
                });
            });
            for (k, l) in links.iter().enumerate() {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 38.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.set_width(w);
                            let blue = ui.visuals().hyperlink_color;
                            let resp = ui
                                .add(
                                    egui::Label::new(RichText::new(l.label()).color(blue).strong())
                                        .sense(Sense::click())
                                        .truncate(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(&l.url);
                            if l.label() != l.host() {
                                ui.weak(RichText::new(l.host()).size(12.0));
                            }
                            if resp.clicked() && crate::web::is_web(&l.url) {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(&l.url));
                            }
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_button(ui, icons::MINUS, 14.0, false, "Remove this link").clicked()
                        {
                            change = Some(LinkChange::Remove(k));
                        }
                    });
                });
            }
            if !(state.form || links.is_empty()) {
                return;
            }
            let url = ui.add_sized(
                [ui.available_width(), 28.0],
                TextEdit::singleline(&mut state.url)
                    .hint_text("Paste a link")
                    .align(egui::Align2::LEFT_CENTER),
            );
            if std::mem::take(&mut state.focus) {
                url.request_focus();
                url.scroll_to_me(None);
            }
            if url.changed() {
                state.error = false;
            }
            if state.error {
                ui.colored_label(
                    icons::colour(0, ui.visuals().dark_mode),
                    "Enter a web address, like example.com",
                );
            }
            let name = ui.add_sized(
                [ui.available_width(), 28.0],
                TextEdit::singleline(&mut state.name)
                    .hint_text("Name (optional)")
                    .align(egui::Align2::LEFT_CENTER),
            );
            let button = ui.add_sized([ui.available_width(), 28.0], egui::Button::new("Add link"));
            if entered(ui, &url) | entered(ui, &name) | button.clicked() {
                match Link::new(&state.url, &state.name) {
                    Some(l) => {
                        change = Some(LinkChange::Add(l));
                        state.form = false;
                        state.url.clear();
                        state.name.clear();
                    }
                    None => {
                        state.error = true;
                        state.focus = true;
                    }
                }
            }
        });
    if close {
        *state = LinksUi::default();
    }
    change
}
