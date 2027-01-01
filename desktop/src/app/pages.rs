//! Arranging pages: another order, turned, left out, cut into several PDFs,
//! or with another PDF's pages added. Saving always makes a new file.

use std::collections::HashSet;

use super::side::{Thumbs, page_picture};
use super::*;
use crate::arrange::{self, Place, Source};
use crate::icons;

/// Another PDF whose pages were added.
struct Added {
    bytes: Vec<u8>,
    doc_id: String,
    title: String,
    state: DocState,
    outline: Vec<crate::pdf::OutlineItem>,
    pdf: PdfDoc,
    thumbs: Thumbs,
}

#[derive(Clone, PartialEq)]
struct Item {
    id: u64,
    place: Place,
    /// The PDF is cut after this page.
    cut: bool,
}

/// The pages being arranged.
pub(super) struct Arrange {
    doc_id: String,
    added: Vec<Added>,
    items: Vec<Item>,
    selected: HashSet<u64>,
    next_id: u64,
    before: Vec<Vec<Item>>,
    /// The page being dragged.
    drag: Option<u64>,
}

impl Arrange {
    fn add(&mut self, src: usize, pages: usize) {
        for page in 0..pages {
            self.items.push(Item {
                id: self.next_id,
                place: Place { src, page, turn: 0 },
                cut: false,
            });
            self.next_id += 1;
        }
    }

    /// Changes the pages, so that it can be undone.
    fn change(&mut self, f: impl FnOnce(&mut Vec<Item>, &HashSet<u64>)) {
        let was = self.items.clone();
        f(&mut self.items, &self.selected);
        if self.items != was {
            self.before.push(was);
        }
        let items = &self.items;
        self.selected.retain(|id| items.iter().any(|i| i.id == *id));
    }

    fn undo(&mut self) {
        if let Some(was) = self.before.pop() {
            self.items = was;
            let items = &self.items;
            self.selected.retain(|id| items.iter().any(|i| i.id == *id));
        }
    }

    /// The pages of each new PDF.
    fn parts(&self) -> Vec<Vec<Place>> {
        let mut out = vec![Vec::new()];
        for (i, item) in self.items.iter().enumerate() {
            if let Some(last) = out.last_mut() {
                last.push(item.place);
            }
            if item.cut && i + 1 < self.items.len() {
                out.push(Vec::new());
            }
        }
        out
    }
}

/// Moves the chosen pages one place left or right; ones at the end stay.
fn nudge(items: &mut [Item], chosen: &HashSet<u64>, right: bool) {
    let n = items.len();
    for k in 1..n {
        let (from, to) = if right {
            (n - 1 - k, n - k)
        } else {
            (k, k - 1)
        };
        if chosen.contains(&items[from].id) && !chosen.contains(&items[to].id) {
            items.swap(from, to);
        }
    }
}

/// Puts the chosen pages together, in front of what is at `to` now.
fn move_to(items: &mut Vec<Item>, chosen: &HashSet<u64>, to: usize) {
    let to = to.min(items.len());
    let at = items[..to]
        .iter()
        .filter(|i| !chosen.contains(&i.id))
        .count();
    let (moving, mut rest): (Vec<Item>, Vec<Item>) =
        items.drain(..).partition(|i| chosen.contains(&i.id));
    rest.splice(at..at, moving);
    *items = rest;
}

/// A button with an icon before its words.
fn tool(ui: &mut egui::Ui, on: bool, svg: &'static str, text: &str, tip: &str) -> bool {
    let size = Vec2::new(0.0, 30.0);
    let button = egui::Button::new(format!("       {text}")).min_size(size);
    let resp = ui.add_enabled(on, button).on_hover_text(tip);
    let v = ui.visuals();
    let colour = v
        .strong_text_color()
        .gamma_multiply(if on { 1.0 } else { 0.4 });
    let at = resp.rect.left_center() + Vec2::new(18.0, 0.0);
    icons::paint(ui.painter(), svg, at, 17.0, colour);
    resp.clicked()
}

/// A file name next to `path` that isn't taken: "Name 1.pdf", "Name 2.pdf"…
fn numbered(path: &Path, from: &mut usize) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    loop {
        let p = path.with_file_name(format!("{stem} {from}.pdf"));
        *from += 1;
        if !p.exists() {
            return p;
        }
    }
}

impl MarkitApp {
    pub(super) fn start_arranging(&mut self) {
        self.stop_reading();
        self.study = None;
        let Some(doc) = &mut self.doc else { return };
        doc.finish_editing();
        doc.popup_at = None;
        doc.selection = None;
        let mut a = Arrange {
            doc_id: doc.doc_id.clone(),
            added: Vec::new(),
            items: Vec::new(),
            selected: HashSet::new(),
            next_id: 0,
            before: Vec::new(),
            drag: None,
        };
        a.add(0, doc.pdf.page_count());
        self.arrange = Some(a);
    }

    /// Flashcards or the page arranger are shown instead of the pages.
    pub(super) fn covered(&self) -> bool {
        self.study.is_some() || self.arrange.is_some()
    }

    fn add_pages_from(&mut self, path: &Path) {
        let read = || -> anyhow::Result<Added> {
            let bytes = std::fs::read(path)?;
            let doc_id = store::doc_id_for(&bytes);
            let pdf = PdfDoc::open(bytes.clone())?;
            let state = self.store.as_ref().map(|s| s.load_doc(&doc_id));
            Ok(Added {
                title: path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                outline: pdf.outline(),
                state: state.unwrap_or_default(),
                thumbs: Thumbs::default(),
                bytes,
                doc_id,
                pdf,
            })
        };
        match (read(), &mut self.arrange) {
            (Ok(new), Some(a)) => {
                let pages = new.pdf.page_count();
                a.before.push(a.items.clone());
                a.added.push(new);
                a.add(a.added.len(), pages);
            }
            (Err(e), _) => {
                self.status = Some((format!("Could not add {}: {e:#}", path.display()), true));
            }
            _ => {}
        }
    }

    fn save_arranged(&mut self) {
        let (Some(a), Some(doc)) = (&self.arrange, &self.doc) else {
            return;
        };
        let mut sources = vec![Source {
            bytes: &doc.bytes,
            state: &doc.state,
            outline: &doc.outline,
            page_sizes: &doc.pdf.page_sizes,
        }];
        let mut ids = vec![doc.doc_id.as_str()];
        for x in &a.added {
            sources.push(Source {
                bytes: &x.bytes,
                state: &x.state,
                outline: &x.outline,
                page_sizes: &x.pdf.page_sizes,
            });
            ids.push(&x.doc_id);
        }
        let parts = a.parts();
        let store = self.store.as_ref();
        let ask = SaveAs {
            title: "Save as a new PDF",
            file_name: format!("{} (arranged).pdf", sanitize_file_name(&doc.title)),
            kind: ("PDF", "pdf"),
        };
        let mut made = Vec::new();
        let saved = files::save(ask, |path| {
            // All of them first, so that a failure leaves nothing half done.
            let built: Vec<_> = parts
                .iter()
                .map(|p| arrange::build(&sources, p))
                .collect::<anyhow::Result<_>>()?;
            let mut number = 1;
            for (bytes, notes) in built {
                let to = if parts.len() == 1 {
                    path.to_path_buf()
                } else {
                    numbered(path, &mut number)
                };
                std::fs::write(&to, &bytes)?;
                if let Some(store) = store {
                    store.adopt(&store::doc_id_for(&bytes), &notes, &ids)?;
                }
                made.push(to);
            }
            Ok(())
        });
        match saved {
            Some(Ok(_)) => {
                self.arrange = None;
                if let [one] = made.as_slice() {
                    self.open_path(one);
                    self.status = Some(("Saved. This is the new PDF.".into(), false));
                } else {
                    self.status = Some((format!("Saved {} PDFs", made.len()), false));
                }
            }
            Some(Err(e)) => self.status = Some((format!("Saving the PDF failed: {e:#}"), true)),
            None => {}
        }
    }

    /// The page arranger, in place of the pages. Returns whether it is open.
    pub(super) fn arrange_view(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(a), Some(doc)) = (&mut self.arrange, &mut self.doc) else {
            return false;
        };
        if a.doc_id != doc.doc_id {
            self.arrange = None;
            return false;
        }
        let (undo, esc, delete) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, Key::Z),
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
            )
        });
        // (Escape doesn't throw your changes away.)
        let mut close = esc && a.before.is_empty();
        let (mut save, mut add) = (false, false);
        let parts = a.parts().len();
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.label(glass::title("Arrange pages", 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(20.0);
                let text = if parts > 1 {
                    format!("Save as {parts} PDFs")
                } else {
                    "Save as new PDF".into()
                };
                let on = !a.items.is_empty();
                save = ui
                    .add_enabled(on, egui::Button::new(RichText::new(text).strong()))
                    .on_hover_text("Your PDF stays as it is")
                    .clicked();
                close |= ui.button("Close").clicked();
            });
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(16.0);
            add = tool(ui, true, icons::FILE_PLUS, "Add a PDF", "At the end");
            let on = !a.selected.is_empty();
            if tool(ui, on, icons::TURN, "Rotate", "A quarter turn clockwise") {
                a.change(|items, chosen| {
                    for i in items.iter_mut().filter(|i| chosen.contains(&i.id)) {
                        i.place.turn = (i.place.turn + 1) % 4;
                    }
                });
            }
            if tool(ui, on, icons::LEFT, "Move left", "You can also drag pages") {
                a.change(|items, chosen| nudge(items, chosen, false));
            }
            if tool(
                ui,
                on,
                icons::RIGHT,
                "Move right",
                "You can also drag pages",
            ) {
                a.change(|items, chosen| nudge(items, chosen, true));
            }
            // (On Android each file needs a picker of its own.)
            if !phone::is_phone()
                && tool(
                    ui,
                    on,
                    icons::SPLIT,
                    "Split after",
                    "Start a new PDF after it",
                )
            {
                a.change(|items, chosen| {
                    let on = items.iter().any(|i| chosen.contains(&i.id) && !i.cut);
                    for i in items.iter_mut().filter(|i| chosen.contains(&i.id)) {
                        i.cut = on;
                    }
                });
            }
            if tool(ui, on, icons::TRASH, "Delete", "Leave these pages out") || on && delete {
                a.change(|items, chosen| items.retain(|i| !chosen.contains(&i.id)));
            }
            let can = !a.before.is_empty();
            if tool(ui, can, icons::BACK, "Undo", "Undo the last change") || undo {
                a.undo();
            }
            ui.add_space(6.0);
            ui.weak(match a.selected.len() {
                0 => "Press a page to select it".into(),
                n => format!("{n} selected"),
            });
        });
        ui.add_space(6.0);
        page_grid(ui, a, doc);
        if save {
            self.save_arranged();
        }
        if add && let Some(path) = files::pick_pdf() {
            self.add_pages_from(&path);
        }
        if close {
            self.arrange = None;
        }
        true
    }
}

fn page_grid(ui: &mut egui::Ui, a: &mut Arrange, doc: &mut OpenDoc) {
    let dark = ui.visuals().dark_mode;
    let blue = glass::accent(dark);
    let parts = a.parts().len();
    let pointer = ui.input(|i| i.pointer.interact_pos());
    // The gap nearest the pointer: its place in the list, and the line to
    // draw there.
    let mut drop: Option<(f32, usize, [Pos2; 2])> = None;
    let mut dropped = false;
    let mut drawn = false;
    ScrollArea::vertical()
        .id_salt("arrange")
        .auto_shrink(false)
        .show(ui, |ui| {
            let (gap, side) = (18.0, 24.0);
            let full = ui.available_width() - 2.0 * side;
            let cols = ((full + gap) / 158.0).floor().max(2.0) as usize;
            let w = ((full + gap) / cols as f32 - gap).min(170.0);
            let tall = w * 1.34;
            let (left, mut y) = (ui.max_rect().left() + side, ui.cursor().top() + 6.0);
            let (mut col, mut part) = (0, 1);
            let title = |ui: &egui::Ui, y: f32, n: usize| {
                ui.painter().text(
                    Pos2::new(left, y + 12.0),
                    Align2::LEFT_CENTER,
                    format!("PDF {n}"),
                    FontId::proportional(15.0),
                    ui.visuals().strong_text_color(),
                );
            };
            if parts > 1 {
                title(ui, y, 1);
                y += 30.0;
            }
            let n = a.items.len();
            for i in 0..n {
                let Item { id, place, cut } = a.items[i].clone();
                let cell = Rect::from_min_size(
                    Pos2::new(left + col as f32 * (w + gap), y),
                    Vec2::new(w, tall),
                );
                let whole = Rect::from_min_max(cell.min, cell.max + Vec2::new(0.0, 24.0));
                if ui.is_rect_visible(whole) {
                    let resp = ui.interact(
                        whole,
                        ui.scope_id().with(("arrange", id)),
                        Sense::click_and_drag(),
                    );
                    let on = a.selected.contains(&id);
                    let mut name = format!("{}", i + 1);
                    if place.src > 0 {
                        name = format!("{name}  {}", a.added[place.src - 1].title);
                    }
                    resp.widget_info(|| {
                        let label = format!("Page {name}");
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, label)
                    });
                    if resp.clicked() && !a.selected.remove(&id) {
                        a.selected.insert(id);
                    }
                    if resp.drag_started() {
                        a.drag = Some(id);
                        if !on {
                            a.selected = HashSet::from([id]);
                        }
                    }
                    dropped |= resp.drag_stopped();
                    let (pdf, thumbs) = match place.src {
                        0 => (&doc.pdf, &mut doc.thumbs),
                        k => {
                            let x = &mut a.added[k - 1];
                            (&x.pdf, &mut x.thumbs)
                        }
                    };
                    let (pw, ph) = pdf.page_sizes[place.page];
                    let size = if place.turn % 2 == 1 {
                        Vec2::new(ph, pw)
                    } else {
                        Vec2::new(pw, ph)
                    };
                    let k = (w / size.x.max(1.0)).min(tall / size.y.max(1.0));
                    let sheet = Rect::from_center_size(cell.center(), size * k);
                    let moving = a.drag.is_some() && a.selected.contains(&id);
                    let fade = if moving { 0.45 } else { 1.0 };
                    let p = ui.painter();
                    p.rect_filled(sheet, 2.0, Color32::WHITE.gamma_multiply(fade));
                    if let Some(t) =
                        page_picture(thumbs, pdf, ui.ctx(), place.page, place.src, &mut drawn)
                    {
                        turned_picture(p, &t, sheet, place.turn, fade);
                    }
                    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
                    p.rect_stroke(sheet, 2.0, edge, egui::StrokeKind::Outside);
                    if on || resp.hovered() || resp.has_focus() {
                        let c = if on { blue } else { blue.gamma_multiply(0.5) };
                        let line = Stroke::new(3.0, c);
                        p.rect_stroke(sheet.expand(3.0), 4.0, line, egui::StrokeKind::Middle);
                    }
                    let ink = ui.visuals().text_color();
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        name,
                        FontId::proportional(13.0),
                        ink,
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(w);
                    let text = ui.painter().layout_job(job);
                    let at = Pos2::new(cell.center().x - text.size().x / 2.0, cell.bottom() + 6.0);
                    ui.painter().galley(at, text, ink);
                }
                if let Some(p) = pointer {
                    for (to, x) in [
                        (i, cell.left() - gap / 2.0),
                        (i + 1, cell.right() + gap / 2.0),
                    ] {
                        let far = (p.x - x).abs()
                            + 4.0 * (cell.top() - p.y).max(p.y - cell.bottom()).max(0.0);
                        if drop.is_none_or(|(d, ..)| far < d) {
                            let line = [Pos2::new(x, cell.top()), Pos2::new(x, cell.bottom())];
                            drop = Some((far, to, line));
                        }
                    }
                }
                col += 1;
                if cut && i + 1 < n {
                    (col, part) = (0, part + 1);
                    y += tall + 36.0;
                    title(ui, y, part);
                    y += 30.0;
                } else if col == cols && i + 1 < n {
                    col = 0;
                    y += tall + 36.0;
                }
            }
            y += tall + 40.0;
            ui.allocate_exact_size(
                Vec2::new(full, (y - ui.cursor().top()).max(0.0)),
                Sense::hover(),
            );
            if a.items.is_empty() {
                ui.label("No pages left. Undo, or add a PDF.");
            }
            if a.drag.is_some() {
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some((_, _, line)) = drop {
                    ui.painter().line_segment(line, Stroke::new(3.0, blue));
                }
                // Near the edge, the list scrolls along.
                if let Some(p) = pointer {
                    let v = ui.clip_rect();
                    let push = (v.top() + 40.0 - p.y).max(0.0) - (p.y - v.bottom() + 40.0).max(0.0);
                    if push != 0.0 {
                        ui.scroll_with_delta(Vec2::new(0.0, push.clamp(-40.0, 40.0) * 0.35));
                        ui.ctx().request_repaint();
                    }
                }
            }
        });
    if dropped || a.drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
        if let Some((_, to, _)) = drop {
            a.change(|items, chosen| move_to(items, chosen, to));
        }
        a.drag = None;
    }
}

/// A page's picture, turned clockwise by quarter turns.
fn turned_picture(p: &egui::Painter, t: &TextureHandle, r: Rect, turn: u8, fade: f32) {
    let uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let to = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    let mut mesh = egui::Mesh::with_texture(t.id());
    for (i, pos) in to.into_iter().enumerate() {
        let (u, v) = uv[(i + 4 - (turn % 4) as usize) % 4];
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: Pos2::new(u, v),
            color: Color32::WHITE.gamma_multiply(fade),
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(n: u64) -> Vec<Item> {
        (0..n)
            .map(|id| Item {
                id,
                place: Place {
                    src: 0,
                    page: id as usize,
                    turn: 0,
                },
                cut: false,
            })
            .collect()
    }

    fn ids(items: &[Item]) -> Vec<u64> {
        items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn pages_move_by_one_or_to_a_gap() {
        let mut l = list(5);
        nudge(&mut l, &HashSet::from([1, 2]), false);
        assert_eq!(ids(&l), [1, 2, 0, 3, 4]);
        // At the end already: nothing moves, not even within the group.
        nudge(&mut l, &HashSet::from([1, 2]), false);
        assert_eq!(ids(&l), [1, 2, 0, 3, 4]);
        nudge(&mut l, &HashSet::from([3, 4]), true);
        assert_eq!(ids(&l), [1, 2, 0, 3, 4]);

        let mut l = list(5);
        move_to(&mut l, &HashSet::from([0, 3]), 2);
        assert_eq!(ids(&l), [1, 0, 3, 2, 4]);
        move_to(&mut l, &HashSet::from([1]), 5);
        assert_eq!(ids(&l), [0, 3, 2, 4, 1]);
    }

    #[test]
    fn split_files_get_free_names() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("Essay.pdf");
        std::fs::write(dir.path().join("Essay 2.pdf"), "x").unwrap();
        let mut n = 1;
        let names: Vec<_> = (0..2)
            .map(|_| numbered(&to, &mut n).file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["Essay 1.pdf", "Essay 3.pdf"]);
    }
}
