//! The MarkitPDF window: the PDF pages, the notes panel, and a round tool
//! wheel floating over them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, TextEdit, TextureHandle, TextureOptions, Vec2,
};

use crate::composite::{self, PixelHighlight};
use crate::model::{self, DocState, PageRect, Priority, Segment};
use crate::pdf::PdfDoc;
use crate::selection;
use crate::store::{self, RecentDoc, Settings, Store};
use crate::wheel::{self, Action, Tool, WheelState, WheelView};

/// Egui points per PDF point at 100% zoom (PDF is 72 dpi, screens ~96).
const BASE_SCALE: f32 = 96.0 / 72.0;
const PAGE_GAP: f32 = 16.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 5.0;
/// How many not-yet-rendered pages to draw per frame, to keep scrolling smooth.
const RENDERS_PER_FRAME: usize = 2;
const SAVE_DELAY: Duration = Duration::from_millis(400);

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Highlighter colour. The selected note's highlight is a little deeper,
/// without changing its hue (mixing in the accent turned yellow orange).
fn highlight_rgb(p: Priority, strong: bool) -> [u8; 3] {
    let fill = p.fill_rgb();
    if !strong {
        return fill;
    }
    fill.map(|v| (v as u16 * 88 / 100) as u8)
}

/// A text selection on one page, as character indexes.
#[derive(Clone, Copy, Debug)]
struct Selection {
    page: usize,
    anchor: usize,
    head: usize,
}

impl Selection {
    fn range(&self) -> (usize, usize) {
        selection::range(self.anchor, self.head)
    }
}

/// A rendered page kept on the GPU, plus the plain render so highlights can
/// be repainted without asking PDFium again.
struct PageTexture {
    width_px: u32,
    height_px: u32,
    base: Vec<u8>,
    texture: TextureHandle,
    /// Fingerprint of the highlights painted into `texture`.
    painted: Option<u64>,
}

struct OpenDoc {
    pdf: PdfDoc,
    doc_id: String,
    title: String,
    state: DocState,
    /// Set when notes changed and have not been written yet.
    dirty_since: Option<Instant>,
    textures: HashMap<usize, PageTexture>,
    selection: Option<Selection>,
    /// The highlight popup is open for the current selection, at this point.
    popup_at: Option<Pos2>,
    /// The excerpt selected in the notes panel (also where merged highlights go).
    active: Option<String>,
    /// Newest excerpt, used as the merge target when nothing is selected.
    last_created: Option<String>,
    /// Scroll the pages so this page is at the top, on the next frame.
    scroll_to_page: Option<usize>,
    /// Scroll the notes panel to the active card, on the next frame.
    scroll_notes_to_active: bool,
    current_page: usize,
}

impl OpenDoc {
    fn mark_dirty(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }
}

pub struct MarkitApp {
    store: Option<Store>,
    recent: Vec<RecentDoc>,
    doc: Option<OpenDoc>,
    zoom: f32,
    /// Colour, Merge highlights, notes panel and wheel position; saved.
    settings: Settings,
    wheel: WheelState,
    /// The Recent menu opened from the wheel, at this point.
    recent_menu: Option<Pos2>,
    /// Last title sent to the window, so it is only sent when it changes.
    window_title: String,
    /// One-line message in the footer, e.g. "Saved" or an error.
    status: Option<(String, bool)>,
    /// A problem that stops the app from working (e.g. PDFium missing).
    fatal: Option<String>,
    pending_open: Option<PathBuf>,
}

impl MarkitApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open_path: Option<PathBuf>) -> Self {
        // Ctrl +/- zoom the PDF, not the whole interface.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.global_style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8.0, 6.0);
            s.spacing.button_padding = Vec2::new(10.0, 5.0);
        });

        let (store, status) = match Store::open_default() {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some((format!("Notes can't be saved: {e:#}"), true))),
        };
        let recent = store.as_ref().map(|s| s.recent()).unwrap_or_default();
        let settings = store.as_ref().map(|s| s.settings()).unwrap_or_default();
        let wheel = WheelState {
            center: settings.wheel_center.map(|[x, y]| Pos2::new(x, y)),
            open: settings.wheel_open,
        };
        let fatal = crate::pdf::pdfium().err().map(|e| format!("{e:#}"));
        MarkitApp {
            store,
            recent,
            doc: None,
            zoom: 1.0,
            settings,
            wheel,
            recent_menu: None,
            window_title: String::new(),
            status,
            fatal,
            pending_open: open_path,
        }
    }

    // ----- documents -------------------------------------------------------

    fn open_path(&mut self, path: &Path) {
        self.save_now();
        match self.try_open(path) {
            Ok(doc) => {
                self.status = None;
                self.doc = Some(doc);
            }
            Err(e) => {
                self.status = Some((format!("Could not open {}: {e:#}", path.display()), true))
            }
        }
    }

    fn try_open(&mut self, path: &Path) -> anyhow::Result<OpenDoc> {
        let bytes = std::fs::read(path)?;
        let doc_id = store::doc_id_for(&bytes);
        let pdf = PdfDoc::open(bytes)?;
        let title = pdf.title().unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let state = self
            .store
            .as_ref()
            .map(|s| s.load_doc(&doc_id))
            .unwrap_or_default();
        if let Some(store) = &self.store {
            match store.touch_recent(RecentDoc {
                doc_id: doc_id.clone(),
                title: title.clone(),
                path: path.to_path_buf(),
                opened_at: model::now_string(),
            }) {
                Ok(list) => self.recent = list,
                Err(e) => self.status = Some((format!("{e:#}"), true)),
            }
        }
        Ok(OpenDoc {
            pdf,
            doc_id,
            title,
            state,
            dirty_since: None,
            textures: HashMap::new(),
            selection: None,
            popup_at: None,
            active: None,
            last_created: None,
            scroll_to_page: Some(0),
            scroll_notes_to_active: false,
            current_page: 0,
        })
    }

    fn pick_and_open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open a PDF")
            .add_filter("PDF", &["pdf"])
            .pick_file()
        {
            self.open_path(&path);
        }
    }

    fn save_now(&mut self) {
        let (Some(doc), Some(store)) = (self.doc.as_mut(), self.store.as_ref()) else {
            return;
        };
        if doc.dirty_since.is_none() {
            return;
        }
        match store.save_doc(&doc.doc_id, &doc.state) {
            Ok(()) => {
                doc.dirty_since = None;
                self.status = Some(("All changes saved".into(), false));
            }
            Err(e) => self.status = Some((format!("Save failed: {e:#}"), true)),
        }
    }

    fn export_markdown(&mut self) {
        let Some(doc) = &self.doc else { return };
        let md = model::export_markdown(&doc.title, &doc.state);
        let name = format!("{} notes.md", sanitize_file_name(&doc.title));
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export notes as Markdown")
            .set_file_name(name)
            .add_filter("Markdown", &["md"])
            .save_file()
        {
            self.status = Some(match std::fs::write(&path, md) {
                Ok(()) => (format!("Exported to {}", path.display()), false),
                Err(e) => (format!("Export failed: {e}"), true),
            });
        }
    }

    fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
        if let Some(doc) = &mut self.doc {
            doc.popup_at = None;
        }
    }

    // ----- frame -----------------------------------------------------------

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Option<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")))
        });
        if let Some(p) = dropped {
            self.pending_open = Some(p);
        }

        let (open, zoom_in, zoom_out, zoom_reset, pinch) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, Key::O),
                i.consume_key(egui::Modifiers::COMMAND, Key::Plus)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Equals),
                i.consume_key(egui::Modifiers::COMMAND, Key::Minus),
                i.consume_key(egui::Modifiers::COMMAND, Key::Num0),
                i.zoom_delta(),
            )
        });
        if open {
            self.pick_and_open();
        }
        if zoom_in {
            self.set_zoom(self.zoom * 1.2);
        }
        if zoom_out {
            self.set_zoom(self.zoom / 1.2);
        }
        if zoom_reset {
            self.set_zoom(1.0);
        }
        if (pinch - 1.0).abs() > f32::EPSILON {
            self.set_zoom(self.zoom * pinch);
        }
    }

    fn save_settings(&mut self) {
        self.settings.wheel_center = self.wheel.center.map(|c| [c.x, c.y]);
        self.settings.wheel_open = self.wheel.open;
        if let Some(store) = &self.store
            && let Err(e) = store.save_settings(&self.settings)
        {
            self.status = Some((format!("Settings not saved: {e:#}"), true));
        }
    }

    /// The round, movable tool wheel (replaces a toolbar along the top).
    fn tool_wheel(&mut self, ui: &mut egui::Ui) {
        let view = WheelView {
            has_doc: self.doc.is_some(),
            zoom: self.zoom,
            colour: self.settings.colour,
            merge: self.settings.merge,
            notes_visible: self.settings.notes_visible,
            can_copy: self.doc.as_ref().is_some_and(|d| d.selection.is_some()),
        };
        let out = wheel::show(ui, &mut self.wheel, &view);
        let dragging = ui.ctx().dragged_id().is_some();
        let mut save = out.changed && !dragging;
        if ui.ctx().input(|i| i.pointer.any_released()) && out.changed {
            save = true;
        }
        match out.action {
            None => {}
            Some(Action::ZoomIn) => self.set_zoom(self.zoom * 1.2),
            Some(Action::ZoomOut) => self.set_zoom(self.zoom / 1.2),
            Some(Action::ZoomReset) => self.set_zoom(1.0),
            Some(Action::Colour(p)) => {
                self.settings.colour = p;
                save = true;
                // With text selected, picking a colour highlights it.
                if let Some(doc) = &mut self.doc
                    && doc.selection.is_some()
                {
                    add_highlight(doc, p, self.settings.merge);
                }
            }
            Some(Action::Tool(Tool::Merge)) => {
                self.settings.merge = !self.settings.merge;
                save = true;
            }
            Some(Action::Tool(Tool::Notes)) => {
                self.settings.notes_visible = !self.settings.notes_visible;
                save = true;
            }
            Some(Action::Tool(Tool::Copy)) => {
                if let Some(doc) = &mut self.doc
                    && let Some(sel) = doc.selection
                {
                    let (s, e) = sel.range();
                    ui.ctx()
                        .copy_text(selection::text_for_range(doc.pdf.chars(sel.page), s, e));
                    doc.popup_at = None;
                    self.status = Some(("Copied".into(), false));
                }
            }
            Some(Action::Tool(Tool::Export)) => self.export_markdown(),
            Some(Action::Tool(Tool::Open)) => self.pick_and_open(),
            Some(Action::Tool(Tool::Recent)) => {
                self.recent_menu = if self.recent_menu.is_some() {
                    None
                } else {
                    Some(out.recent_anchor.center())
                };
            }
        }
        if save {
            self.save_settings();
        }
        self.recent_menu_popup(ui.ctx(), out.center);
    }

    fn recent_menu_popup(&mut self, ctx: &egui::Context, wheel_center: Pos2) {
        let Some(anchor) = self.recent_menu else {
            return;
        };
        // Open the menu on the side of the wheel with more room.
        let screen = ctx.content_rect();
        let to_right = wheel_center.x < screen.center().x;
        let pivot = if to_right {
            Align2::LEFT_CENTER
        } else {
            Align2::RIGHT_CENTER
        };
        let pos = if to_right {
            Pos2::new(wheel_center.x + wheel::COLOUR_ACTIVE_OUT + 8.0, anchor.y)
        } else {
            Pos2::new(wheel_center.x - wheel::COLOUR_ACTIVE_OUT - 8.0, anchor.y)
        };
        let current = self.doc.as_ref().map(|d| d.doc_id.clone());
        let mut close = false;
        let area = egui::Area::new(Id::unique("recent-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .pivot(pivot)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(220.0);
                    ui.label(RichText::new("Recent PDFs").strong());
                    if self.recent.is_empty() {
                        ui.weak("No recent PDFs yet");
                    }
                    for r in self.recent.clone() {
                        let is_current = current.as_deref() == Some(r.doc_id.as_str());
                        let resp = ui
                            .add(egui::Button::selectable(is_current, truncate(&r.title, 60)))
                            .on_hover_text(r.path.display().to_string());
                        if resp.clicked() {
                            if !is_current {
                                self.pending_open = Some(r.path.clone());
                            }
                            close = true;
                        }
                    }
                });
            });
        // A press on the wheel is left to the wheel (its Recent tool toggles
        // the menu); a press anywhere else closes it.
        let on_wheel = |p: Pos2| p.distance(wheel_center) <= wheel::COLOUR_ACTIVE_OUT;
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !on_wheel(p))
        });
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if close || esc || clicked_outside {
            self.recent_menu = None;
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(doc) = &self.doc {
                ui.label(RichText::new(truncate(&doc.title, 60)).strong())
                    .on_hover_text(&doc.title);
                ui.separator();
                ui.weak(format!(
                    "Page {} of {}",
                    doc.current_page + 1,
                    doc.pdf.page_count()
                ));
                ui.separator();
                ui.weak(format!(
                    "{} note{}",
                    doc.state.excerpts.len(),
                    if doc.state.excerpts.len() == 1 {
                        ""
                    } else {
                        "s"
                    }
                ));
                ui.separator();
            }
            let saving = self.doc.as_ref().is_some_and(|d| d.dirty_since.is_some());
            match &self.status {
                Some((msg, true)) => {
                    ui.colored_label(Color32::from_rgb(0xdc, 0x26, 0x26), msg);
                }
                _ if saving => {
                    ui.weak("Saving…");
                }
                Some((msg, false)) => {
                    ui.weak(msg);
                }
                None => {}
            }
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.25).max(24.0));
            if let Some(err) = &self.fatal {
                ui.label(RichText::new("PDF engine not found").size(20.0).strong());
                ui.add_space(8.0);
                ui.label(
                    "MarkitPDF needs the PDFium library file next to the app \
                     (pdfium.dll on Windows, libpdfium.dylib on macOS).",
                );
                ui.add_space(8.0);
                ui.weak(err);
                return;
            }
            ui.label(
                RichText::new("Open a PDF to start highlighting")
                    .size(20.0)
                    .strong(),
            );
            ui.add_space(6.0);
            ui.weak("Or drop a PDF onto this window.");
            ui.add_space(12.0);
            let open =
                egui::Button::new(RichText::new("Open PDF…").color(Color32::WHITE).size(15.0))
                    .fill(Color32::from_rgb(0x25, 0x63, 0xeb));
            if ui.add(open).clicked() {
                self.pick_and_open();
            }
            if !self.recent.is_empty() {
                ui.add_space(24.0);
                ui.label(RichText::new("Recent").strong());
                for r in self.recent.clone() {
                    if ui
                        .link(truncate(&r.title, 70))
                        .on_hover_text(r.path.display().to_string())
                        .clicked()
                    {
                        self.pending_open = Some(r.path.clone());
                    }
                }
            }
        });
    }
}

impl eframe::App for MarkitApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(p) = self.pending_open.take() {
            self.open_path(&p);
        }
        self.handle_input(&ctx);

        let title = match &self.doc {
            Some(d) => format!("{} – MarkitPDF", d.title),
            None => "MarkitPDF".into(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }

        egui::Panel::bottom("footer")
            .exact_size(26.0)
            .show(ui, |ui| self.footer(ui));

        if self.doc.is_some() && self.settings.notes_visible {
            egui::Panel::right("notes")
                .resizable(true)
                .default_size(340.0)
                .min_size(240.0)
                .show(ui, |ui| {
                    if let Some(doc) = &mut self.doc {
                        notes_panel(ui, doc);
                    }
                });
        }

        let page_bg = if ctx.global_style().visuals.dark_mode {
            Color32::from_gray(40)
        } else {
            Color32::from_gray(228)
        };
        egui::CentralPanel::default_margins()
            .frame(egui::Frame::NONE.fill(page_bg))
            .show(ui, |ui| {
                let (zoom, merge, colour) = (self.zoom, self.settings.merge, self.settings.colour);
                if let Some(doc) = &mut self.doc {
                    pages_view(ui, doc, zoom, merge, colour);
                } else {
                    self.empty_state(ui);
                }
            });

        // On top of everything else, and movable.
        self.tool_wheel(ui);

        // Autosave shortly after the last change.
        if let Some(since) = self.doc.as_ref().and_then(|d| d.dirty_since) {
            let due = since + SAVE_DELAY;
            let now = Instant::now();
            if now >= due {
                self.save_now();
                // Show "saved" in the footer straight away.
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_now();
    }
}

// ----- pages ---------------------------------------------------------------

fn pages_view(ui: &mut egui::Ui, doc: &mut OpenDoc, zoom: f32, merge: bool, colour: Priority) {
    let ctx = ui.ctx().clone();
    let scale = zoom * BASE_SCALE;
    let ppp = ctx.pixels_per_point();

    // Layout: pages stacked vertically and centred.
    let sizes: Vec<Vec2> = doc
        .pdf
        .page_sizes
        .iter()
        .map(|&(w, h)| Vec2::new(w * scale, h * scale))
        .collect();
    let max_w = sizes.iter().map(|s| s.x).fold(0.0, f32::max);
    let content_w = (max_w + 2.0 * PAGE_GAP).max(ui.available_width());
    let mut tops = Vec::with_capacity(sizes.len());
    let mut y = PAGE_GAP;
    for s in &sizes {
        tops.push(y);
        y += s.y + PAGE_GAP;
    }
    let content_h = y;

    let mut area = ScrollArea::both().id_salt("pages").auto_shrink(false);
    if let Some(p) = doc.scroll_to_page.take()
        && let Some(&top) = tops.get(p)
    {
        area = area.vertical_scroll_offset((top - PAGE_GAP).max(0.0));
    }

    // Keyboard shortcuts that act on the selection.
    let (copy, escape, number, enter) = ctx.input_mut(|i| {
        let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
        let esc = i.consume_key(egui::Modifiers::NONE, Key::Escape);
        let num = [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
            .iter()
            .position(|k| i.key_pressed(*k) && i.modifiers.is_none());
        let enter = i.key_pressed(Key::Enter) && i.modifiers.is_none();
        (copy, esc, num, enter)
    });
    let typing = ctx.text_edit_focused();
    if escape {
        doc.selection = None;
        doc.popup_at = None;
    }
    if let Some(sel) = doc.selection {
        if copy && !typing {
            let (s, e) = sel.range();
            let text = selection::text_for_range(doc.pdf.chars(sel.page), s, e);
            ctx.copy_text(text);
        }
        if let Some(n) = number
            && !typing
        {
            add_highlight(doc, Priority::ALL[n], merge);
        } else if enter && !typing {
            // Enter highlights in the colour chosen on the wheel.
            add_highlight(doc, colour, merge);
        }
    }

    let mut rendered_this_frame = 0;
    let out = area.show_viewport(ui, |ui, viewport| {
        ui.set_min_size(Vec2::new(content_w, content_h));
        let origin = ui.max_rect().min;
        let visible = viewport.expand(400.0);

        // Track the page in the middle of the view for the footer.
        let mid = viewport.center().y;
        if let Some(p) = tops
            .iter()
            .zip(&sizes)
            .position(|(t, s)| mid >= *t && mid <= t + s.y + PAGE_GAP)
        {
            doc.current_page = p;
        }

        for (i, (&top, &size)) in tops.iter().zip(&sizes).enumerate() {
            let local = Rect::from_min_size(Pos2::new((content_w - size.x) / 2.0, top), size);
            if !local.intersects(visible) {
                continue;
            }
            let rect = local.translate(origin.to_vec2());
            let painter = ui.painter_at(rect.expand(4.0));

            // Shadow and white paper.
            painter.rect_filled(
                rect.translate(Vec2::new(0.0, 2.0)),
                2.0,
                Color32::from_black_alpha(40),
            );
            painter.rect_filled(rect, 0.0, Color32::WHITE);

            // Page image, rendered at screen resolution (re-rendered when zoom changes a lot).
            let want_px = (size.x * ppp).round().max(1.0) as u32;
            let stale = doc
                .textures
                .get(&i)
                .is_none_or(|t| (t.width_px as f32 - want_px as f32).abs() / want_px as f32 > 0.08);
            if stale && rendered_this_frame < RENDERS_PER_FRAME {
                rendered_this_frame += 1;
                match doc.pdf.render(i, want_px) {
                    Ok((w, h, rgba)) => {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            &rgba,
                        );
                        let texture =
                            ctx.load_texture(format!("page-{i}"), img, TextureOptions::LINEAR);
                        doc.textures.insert(
                            i,
                            PageTexture {
                                width_px: w,
                                height_px: h,
                                base: rgba,
                                texture,
                                painted: None,
                            },
                        );
                    }
                    Err(e) => {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("Page {} failed: {e}", i + 1),
                            FontId::proportional(14.0),
                            Color32::RED,
                        );
                    }
                }
            }
            // Highlights are painted into the page image (multiply, borderless).
            if let Some(t) = doc.textures.get_mut(&i) {
                let px_per_pt = t.width_px as f32 / doc.pdf.page_sizes[i].0;
                let mut hls = Vec::new();
                for ex in &doc.state.excerpts {
                    let rgb =
                        highlight_rgb(ex.priority, doc.active.as_deref() == Some(ex.id.as_str()));
                    for seg in ex.segments.iter().filter(|s| s.page == i) {
                        for r in &seg.rects {
                            hls.push(PixelHighlight {
                                x0: r.x * px_per_pt,
                                y0: r.y * px_per_pt,
                                x1: (r.x + r.w) * px_per_pt,
                                y1: (r.y + r.h) * px_per_pt,
                                rgb,
                            });
                        }
                    }
                }
                let key = composite::key(&hls);
                if t.painted != Some(key) {
                    let rgba = composite::multiply(&t.base, t.width_px, t.height_px, &hls);
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [t.width_px as usize, t.height_px as usize],
                        &rgba,
                    );
                    t.texture.set(img, TextureOptions::LINEAR);
                    t.painted = Some(key);
                }
            }
            if let Some(t) = doc.textures.get(&i) {
                painter.image(
                    t.texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Loading…",
                    FontId::proportional(14.0),
                    Color32::GRAY,
                );
            }

            let to_screen = |r: &PageRect| {
                Rect::from_min_size(
                    rect.min + Vec2::new(r.x, r.y) * scale,
                    Vec2::new(r.w, r.h) * scale,
                )
            };

            // Current selection.
            if let Some(sel) = doc.selection.filter(|s| s.page == i) {
                let (s, e) = sel.range();
                for r in selection::rects_for_range(doc.pdf.chars(i), s, e) {
                    painter.rect_filled(
                        to_screen(&r),
                        0.0,
                        Color32::from_rgba_unmultiplied(59, 130, 246, 90),
                    );
                }
            }

            // Pointer: drag to select text, click a highlight to open its note.
            let resp = ui.interact(rect, Id::unique(("page", i)), Sense::click_and_drag());
            let to_page = |p: Pos2| ((p - rect.min) / scale).to_pos2();
            if resp.hovered() && !doc.pdf.chars(i).is_empty() {
                ctx.set_cursor_icon(egui::CursorIcon::Text);
            }
            // A drag is only recognised after the pointer has moved a little,
            // so start the selection where the button went down.
            if resp.drag_started()
                && let Some(p) = ctx
                    .input(|i| i.pointer.press_origin())
                    .or(resp.interact_pointer_pos())
            {
                let pp = to_page(p);
                doc.popup_at = None;
                doc.selection =
                    selection::hit_char(doc.pdf.chars(i), pp.x, pp.y, 24.0).map(|c| Selection {
                        page: i,
                        anchor: c,
                        head: c,
                    });
            }
            if resp.dragged()
                && let (Some(p), Some(sel)) = (resp.interact_pointer_pos(), doc.selection.as_mut())
                && sel.page == i
            {
                let pp = to_page(p);
                if let Some(c) = selection::hit_char(doc.pdf.chars(i), pp.x, pp.y, f32::INFINITY) {
                    sel.head = c;
                }
                // Keep scrolling while dragging near the edge of the view.
                ui.scroll_to_rect(Rect::from_center_size(p, Vec2::splat(40.0)), None);
            }
            if resp.drag_stopped()
                && let (Some(sel), Some(p)) = (doc.selection, resp.interact_pointer_pos())
            {
                let (s, e) = sel.range();
                if selection::text_for_range(doc.pdf.chars(i), s, e).is_empty() {
                    doc.selection = None;
                } else {
                    doc.popup_at = Some(p + Vec2::new(0.0, 12.0));
                }
            }
            if resp.clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                let pp = to_page(p);
                doc.selection = None;
                doc.popup_at = None;
                let hit = doc.state.hit_test(i, pp.x, pp.y).map(|e| e.id.clone());
                doc.scroll_notes_to_active = hit.is_some();
                doc.active = hit;
            }
        }
    });

    if rendered_this_frame > 0 {
        ctx.request_repaint();
    }

    // Drop textures far away from the view to save memory.
    let view = out.state.clamped_offset().y..out.state.clamped_offset().y + out.inner_rect.height();
    doc.textures.retain(|i, _| {
        let top = tops[*i];
        let bottom = top + sizes[*i].y;
        bottom > view.start - 3000.0 && top < view.end + 3000.0
    });

    selection_popup(&ctx, doc, merge, colour);
}

fn selection_popup(ctx: &egui::Context, doc: &mut OpenDoc, merge: bool, colour: Priority) {
    let (Some(pos), Some(sel)) = (doc.popup_at, doc.selection) else {
        return;
    };
    let mut chosen: Option<Priority> = None;
    let mut copy = false;
    egui::Area::new(Id::unique("selection-popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.weak("Highlight");
                    for (n, p) in Priority::ALL.into_iter().enumerate() {
                        // The wheel's colour is outlined: Enter picks it.
                        let b = egui::Button::new(
                            RichText::new(p.short()).color(Color32::BLACK).strong(),
                        )
                        .fill(rgb(p.fill_rgb()))
                        .stroke(if p == colour {
                            Stroke::new(2.0, rgb(p.accent_rgb()))
                        } else {
                            Stroke::NONE
                        });
                        let hint = if p == colour {
                            format!("{} (key {} or Enter)", p.label(), n + 1)
                        } else {
                            format!("{} (key {})", p.label(), n + 1)
                        };
                        if ui.add(b).on_hover_text(hint).clicked() {
                            chosen = Some(p);
                        }
                    }
                    ui.separator();
                    if ui.button("Copy").clicked() {
                        copy = true;
                    }
                });
            });
        });
    if copy {
        let (s, e) = sel.range();
        let text = selection::text_for_range(doc.pdf.chars(sel.page), s, e);
        ctx.copy_text(text);
        doc.popup_at = None;
    }
    if let Some(p) = chosen {
        add_highlight(doc, p, merge);
    }
}

fn add_highlight(doc: &mut OpenDoc, priority: Priority, merge: bool) {
    let Some(sel) = doc.selection.take() else {
        return;
    };
    doc.popup_at = None;
    let (s, e) = sel.range();
    let chars = doc.pdf.chars(sel.page);
    // Store the text as one line: PDF line breaks are layout, not content.
    let text = selection::text_for_range(chars, s, e)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let rects = selection::rects_for_range(chars, s, e);
    if text.is_empty() || rects.is_empty() {
        return;
    }
    let now = model::now_string();
    let segment = Segment {
        id: model::new_id(),
        page: sel.page,
        text,
        char_start: s,
        char_end: e,
        rects,
        created_at: now.clone(),
    };
    let target = if merge {
        doc.active.clone().or_else(|| doc.last_created.clone())
    } else {
        None
    };
    let id = doc
        .state
        .add_highlight(segment, priority, target.as_deref(), &now);
    doc.last_created = Some(id.clone());
    doc.active = Some(id);
    doc.scroll_notes_to_active = true;
    doc.mark_dirty();
}

// ----- notes panel ---------------------------------------------------------

fn notes_panel(ui: &mut egui::Ui, doc: &mut OpenDoc) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Notes").strong().size(15.0));
        ui.weak(format!("{}", doc.state.excerpts.len()));
    });
    ui.add_space(4.0);
    if doc.state.excerpts.is_empty() {
        ui.add_space(12.0);
        ui.weak("Select text on a page, then pick P1–P4 to highlight it. Your note for each highlight appears here and saves as you type.");
        return;
    }

    let mut delete: Option<String> = None;
    let mut goto: Option<(String, usize)> = None;
    let mut changed = false;
    let scroll_to_active = std::mem::take(&mut doc.scroll_notes_to_active);
    let dark = ui.visuals().dark_mode;

    ScrollArea::vertical()
        .id_salt("notes")
        .auto_shrink(false)
        .show(ui, |ui| {
            for id in doc.state.sorted_ids() {
                let is_active = doc.active.as_deref() == Some(id.as_str());
                let Some(ex) = doc.state.find_mut(&id) else {
                    continue;
                };
                let accent = rgb(ex.priority.accent_rgb());
                let card_bg = if dark {
                    Color32::from_gray(if is_active { 52 } else { 38 })
                } else if is_active {
                    Color32::from_gray(246)
                } else {
                    Color32::WHITE
                };
                let frame = egui::Frame::NONE
                    .fill(card_bg)
                    .corner_radius(CornerRadius::same(6))
                    .stroke(if is_active {
                        Stroke::new(1.5, accent)
                    } else {
                        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                    })
                    .inner_margin(Margin {
                        left: 14,
                        right: 10,
                        top: 8,
                        bottom: 8,
                    });
                let card = frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let mut p = ex.priority;
                        egui::ComboBox::from_id_salt(("prio", &id))
                            .selected_text(RichText::new(p.label()).color(accent).strong())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for opt in Priority::ALL {
                                    ui.selectable_value(
                                        &mut p,
                                        opt,
                                        RichText::new(opt.label()).color(rgb(opt.accent_rgb())),
                                    );
                                }
                            });
                        if p != ex.priority {
                            ex.priority = p;
                            ex.updated_at = model::now_string();
                            changed = true;
                        }
                        if ui
                            .link(ex.page_summary())
                            .on_hover_text("Go to page")
                            .clicked()
                        {
                            goto = Some((id.clone(), ex.first_page()));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button("Delete")
                                .on_hover_text("Delete highlight and note")
                                .clicked()
                            {
                                delete = Some(id.clone());
                            }
                        });
                    });
                    let quote = ex.merged_text();
                    let quote_label = egui::Label::new(
                        RichText::new(truncate(&quote, 320))
                            .italics()
                            .color(ui.visuals().weak_text_color()),
                    )
                    .sense(Sense::click());
                    if ui
                        .add(quote_label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        goto = Some((id.clone(), ex.first_page()));
                    }
                    ui.add_space(2.0);
                    // The note box grows with its text; edits save automatically.
                    let edit = TextEdit::multiline(&mut ex.note)
                        .hint_text("Add a note…")
                        .desired_rows(1)
                        .desired_width(f32::INFINITY);
                    let r = ui.add(edit);
                    if r.changed() {
                        ex.updated_at = model::now_string();
                        changed = true;
                    }
                    if r.gained_focus() {
                        goto = goto.take().or(Some((id.clone(), usize::MAX)));
                    }
                });
                // Accent strip on the left edge of the card.
                let r = card.response.rect;
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        r.min + Vec2::new(1.0, 1.0),
                        Pos2::new(r.min.x + 5.0, r.max.y - 1.0),
                    ),
                    CornerRadius {
                        nw: 6,
                        sw: 6,
                        ne: 0,
                        se: 0,
                    },
                    accent,
                );
                if is_active && scroll_to_active {
                    card.response.scroll_to_me(Some(Align::Center));
                }
                ui.add_space(6.0);
            }
        });

    if let Some((id, page)) = goto {
        doc.active = Some(id);
        if page != usize::MAX {
            doc.scroll_to_page = Some(page);
        }
    }
    if let Some(id) = delete {
        doc.state.remove(&id);
        if doc.active.as_deref() == Some(id.as_str()) {
            doc.active = None;
        }
        if doc.last_created.as_deref() == Some(id.as_str()) {
            doc.last_created = None;
        }
        changed = true;
    }
    if changed {
        doc.mark_dirty();
    }
}

// ----- helpers -------------------------------------------------------------

fn truncate(s: &str, max_chars: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

fn sanitize_file_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "MarkitPDF".into()
    } else {
        truncate(&cleaned, 80)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_counts_characters_not_bytes() {
        assert_eq!(truncate("héllo wörld", 20), "héllo wörld");
        assert_eq!(truncate("héllo wörld", 6), "héllo…");
    }

    #[test]
    fn file_names_are_safe_on_windows_and_mac() {
        assert_eq!(sanitize_file_name("a/b:c*?"), "a_b_c__");
        assert_eq!(sanitize_file_name("..."), "MarkitPDF");
    }
}
