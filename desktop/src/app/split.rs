//! Two PDFs side by side. `MarkitApp::doc` is always the one being worked
//! on; the other waits in a [`Pane`]. Pressing it makes it the one in hand,
//! and both stay where they are in the window.

use super::side::small_button;
use super::*;
use crate::icons;

const HEADER: f32 = 32.0;

/// The PDF that isn't in hand.
pub(super) struct Pane {
    /// `None` until a PDF is chosen for it.
    pub(super) doc: Option<OpenDoc>,
    zoom: f32,
    /// It is on the left.
    left: bool,
    /// The zoom with one PDF, for when this one is closed.
    zoom_before: f32,
    /// The width the zooms were last made to fit.
    fitted: Option<f32>,
}

enum PaneAction {
    Close { left: bool },
    Pick,
    Open(PathBuf),
}

impl MarkitApp {
    /// Opens a second pane, or closes it.
    pub(super) fn toggle_split(&mut self) {
        if self.pane.is_some() {
            self.close_pane();
            return;
        }
        let Some(doc) = &mut self.doc else { return };
        doc.scroll_to_page = Some(doc.current_page);
        self.pane = Some(Pane {
            doc: None,
            zoom: self.zoom,
            left: false,
            zoom_before: self.zoom,
            fitted: None,
        });
    }

    /// Closes the pane that isn't in hand.
    fn close_pane(&mut self) {
        self.remember_page();
        if let Some(p) = self.pane.take() {
            self.zoom = p.zoom_before;
        }
        if let Some(doc) = &mut self.doc {
            doc.popup_at = None;
            doc.scroll_to_page = Some(doc.current_page);
        }
    }

    /// Makes the other PDF the one in hand.
    pub(super) fn swap_panes(&mut self) {
        if self.pane.as_ref().is_none_or(|p| p.doc.is_none()) {
            return;
        }
        self.stop_reading();
        self.close_diagram_now();
        let mut placing = None;
        if let Some(doc) = &mut self.doc {
            doc.finish_editing();
            doc.selection = None;
            doc.popup_at = None;
            doc.cite = None;
            placing = doc.placing.take();
            doc.snip = None;
        }
        self.save_now();
        self.remember_page();
        if let Some(pane) = &mut self.pane {
            std::mem::swap(&mut self.doc, &mut pane.doc);
            std::mem::swap(&mut self.zoom, &mut pane.zoom);
            pane.left = !pane.left;
        }
        if let Some(doc) = &mut self.doc {
            doc.placing = placing;
        }
    }

    /// A press on the other PDF brings it to hand, before anything else
    /// looks at that press.
    pub(super) fn press_other_pane(&mut self, ctx: &egui::Context) {
        let Some(view) = self
            .pane
            .as_ref()
            .and_then(|p| p.doc.as_ref())
            .map(|d| d.view)
        else {
            return;
        };
        if self.covered() || !matches!(self.shot, Shot::Idle) {
            return;
        }
        let at = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let Some(at) = at.filter(|p| view.contains(*p)) else {
            return;
        };
        // Not through a menu, the bar or the wheel.
        let over = ctx
            .layer_id_at(at)
            .is_some_and(|l| l.order != egui::Order::Background);
        let on_wheel = !self.no_wheel()
            && self.wheel.center.is_some_and(|c| {
                let layer = self.wheel.palette_open || self.wheel.stickers_open;
                at.distance(c) <= wheel::reach(self.wheel.open, layer)
            });
        if !over && !on_wheel {
            self.swap_panes();
        }
    }

    /// Opens a PDF in the empty pane.
    pub(super) fn open_beside(&mut self, path: &Path) {
        // (Only the PDF in hand takes a place to start at.)
        self.pending_page = None;
        self.pending_note = None;
        match self.try_open(path) {
            Ok(new) if self.doc.as_ref().is_some_and(|d| d.doc_id == new.doc_id) => {
                self.status = Some(("That PDF is open here already".into(), false));
            }
            Ok(new) => {
                self.status = None;
                if let Some(pane) = &mut self.pane {
                    pane.doc = Some(new);
                    pane.fitted = None;
                }
            }
            Err(e) => {
                self.status = Some((format!("Could not open {}: {e:#}", path.display()), true));
            }
        }
    }

    /// Both PDFs, side by side.
    pub(super) fn two_panes(&mut self, ui: &mut egui::Ui, tools: &PageTools) -> Option<Snipped> {
        let pane = self.pane.as_mut()?;
        let doc = self.doc.as_mut()?;
        let full = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(full);
        let middle = full.center().x.round();
        let half = full.width() / 2.0;
        // Fit both to their halves, and again when the window changes,
        // in proportion to what you have zoomed since.
        match pane.fitted {
            Some(was) if (was - half).abs() > 1.0 => {
                let k = half / was.max(1.0);
                for z in [&mut self.zoom, &mut pane.zoom] {
                    *z = (*z * k).clamp(MIN_ZOOM, MAX_ZOOM);
                }
                pane.fitted = Some(half);
            }
            Some(_) => {}
            None => {
                self.zoom = fit_zoom(&doc.pdf.page_sizes, half);
                if let Some(d) = &pane.doc {
                    pane.zoom = fit_zoom(&d.pdf.page_sizes, half);
                }
                pane.fitted = Some(half);
            }
        }
        let mut snipped = None;
        let mut action = None;
        let other_left = pane.left;
        for left in [true, false] {
            let mut rect = full;
            if left {
                rect.max.x = middle;
            } else {
                rect.min.x = middle + 1.0;
            }
            let other = left == other_left;
            let (top, body) = rect.split_top_bottom_at_y(rect.top() + HEADER);
            let title = match (other, &pane.doc) {
                (false, _) => doc.title.clone(),
                (true, Some(d)) => d.title.clone(),
                (true, None) => String::new(),
            };
            let salt = if left { "pane-left" } else { "pane-right" };
            let new = egui::UiBuilder::new().id_salt((salt, "top")).max_rect(top);
            if ui.scope_builder(new, |ui| header(ui, &title, !other)).inner {
                action = Some(PaneAction::Close { left });
            }
            let new = egui::UiBuilder::new().id_salt(salt).max_rect(body);
            ui.scope_builder(new, |ui| {
                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                let tools = PageTools {
                    right: !left,
                    in_hand: !other,
                    ..*tools
                };
                match (other, &mut pane.doc) {
                    (false, _) => snipped = pages_view(ui, doc, &tools, &mut self.zoom),
                    (true, Some(d)) => drop(pages_view(ui, d, &tools, &mut pane.zoom)),
                    (true, None) => {
                        action = choose(ui, &self.recent, &doc.doc_id).or(action.take())
                    }
                }
            });
        }
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().vline(middle + 0.5, full.y_range(), line);
        match action {
            Some(PaneAction::Close { left }) => {
                if left != other_left {
                    // The one in hand: the other takes its place.
                    if self.pane.as_ref().is_some_and(|p| p.doc.is_some()) {
                        self.swap_panes();
                    }
                }
                self.close_pane();
            }
            Some(PaneAction::Pick) => {
                if let Some(path) = files::pick_pdf(files::PdfFor::Beside) {
                    self.open_beside(&path);
                }
            }
            Some(PaneAction::Open(path)) => self.open_beside(&path),
            None => {}
        }
        snipped
    }
}

/// A pane's name and its close button. Returns whether to close it.
fn header(ui: &mut egui::Ui, title: &str, in_hand: bool) -> bool {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(8.0);
        let close = small_button(ui, icons::CLOSE, 12.0, false, "Close this side").clicked();
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(14.0);
            let text = RichText::new(title).size(14.0);
            let text = if in_hand { text.strong() } else { text.weak() };
            let r = ui.add(egui::Label::new(text).truncate().selectable(false));
            if in_hand && !title.is_empty() {
                let y = r.rect.bottom() + 3.0;
                let line = Stroke::new(2.0, glass::accent(ui.visuals().dark_mode));
                ui.painter().hline(r.rect.x_range(), y, line);
            }
        });
        close
    })
    .inner
}

/// Choosing the second PDF.
fn choose(ui: &mut egui::Ui, recent: &[RecentDoc], open: &str) -> Option<PaneAction> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.18).min(140.0));
        ui.label(glass::title("Choose the second PDF", 20.0));
        ui.add_space(12.0);
        if ui
            .add_sized([200.0, 36.0], egui::Button::new("Open a PDF…"))
            .clicked()
        {
            action = Some(PaneAction::Pick);
        }
        let others: Vec<_> = recent.iter().filter(|r| r.doc_id != open).take(8).collect();
        if !others.is_empty() {
            ui.add_space(18.0);
            ui.weak("Recent PDFs");
            ui.add_space(4.0);
        }
        for r in others {
            let button = egui::Button::new(&r.title)
                .truncate()
                .frame_when_inactive(false);
            let wide = ui.available_width().min(360.0);
            if ui.add_sized([wide, 30.0], button).clicked() {
                action = Some(PaneAction::Open(r.path.clone()));
            }
        }
    });
    action
}
