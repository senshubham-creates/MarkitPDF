//! Putting things into notes: text and pictures from the Google panel
//! (pressed or dragged), picture files, and what is on the clipboard.

use super::*;
use crate::clip::{self, Clip, Message};
use std::sync::mpsc;

/// Something on its way into a note.
#[derive(Default)]
pub(super) struct Clips {
    /// Dragged out of the Google panel, and where it is now.
    carried: Option<(Clip, Pos2)>,
    /// Waiting for a note to be clicked.
    waiting: Option<Clip>,
    /// Pictures being loaded: the PDF and note each is for.
    loading: Vec<(String, String, Loading)>,
}

type Loading = mpsc::Receiver<anyhow::Result<Picture>>;

/// What the plus on a note offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Insert {
    Files,
    Clipboard,
}

/// The plus on a note, and its menu.
pub(super) fn insert_button(ui: &mut egui::Ui) -> Option<Insert> {
    let resp = icon_button(ui, crate::icons::PLUS, "+", 1).on_hover_text("Insert into this note");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Insert"));
    let mut picked = None;
    egui::Popup::menu(&resp).show(|ui| {
        if ui.button("Picture from a file…").clicked() {
            picked = Some(Insert::Files);
        }
        if ui.button("Paste text or picture").clicked() {
            picked = Some(Insert::Clipboard);
        }
    });
    picked
}

impl MarkitApp {
    /// Takes what came from the Google panel since the last frame.
    pub(super) fn clips_step(&mut self, ctx: &egui::Context) {
        let messages = self.search.as_ref().map(crate::web::Search::messages);
        if messages.is_none() {
            self.clips.carried = None;
        }
        for (m, origin) in messages.unwrap_or_default() {
            let ppp = ctx.pixels_per_point();
            let place = |x: f32, y: f32| origin + Vec2::new(x, y) / ppp;
            match m {
                Message::Copy { text } => {
                    ctx.copy_text(text);
                    self.status = Some(("Copied".into(), false));
                }
                Message::Add { clip } => self.clip_to_active(ctx, clip),
                Message::Drag { clip, x, y } => {
                    self.show_notes();
                    self.clips.carried = Some((clip, place(x, y)));
                }
                Message::Move { x, y } => {
                    if let Some((_, at)) = &mut self.clips.carried {
                        *at = place(x, y);
                    }
                }
                Message::Drop { x, y } => {
                    if let Some((clip, _)) = self.clips.carried.take() {
                        self.drop_clip(ctx, clip, place(x, y));
                    }
                }
                Message::Cancel => self.clips.carried = None,
            }
        }
        if self.clips.waiting.is_some()
            && (self.doc.is_none() || ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            self.clips.waiting = None;
        }
        // A note was clicked for something that had none.
        if self.clips.waiting.is_some()
            && let Some(id) = self.doc.as_ref().and_then(|d| d.active.clone())
            && let Some(clip) = self.clips.waiting.take()
        {
            self.clip_into(ctx, &id, clip);
        }
        self.take_loaded(ctx);
    }

    fn show_notes(&mut self) {
        self.settings.notes_visible = true;
        self.side.tab = side::Tab::Notes;
    }

    fn note_at(&self, at: Pos2) -> Option<(String, Rect)> {
        let doc = self.doc.as_ref()?;
        doc.card_rects.iter().find(|(_, r)| r.contains(at)).cloned()
    }

    fn drop_clip(&mut self, ctx: &egui::Context, clip: Clip, at: Pos2) {
        match self.note_at(at) {
            Some((id, _)) => self.clip_into(ctx, &id, clip),
            None => self.status = Some(("Drop it on a note to add it there".into(), false)),
        }
    }

    /// Into the chosen note, or else the next one clicked.
    fn clip_to_active(&mut self, ctx: &egui::Context, clip: Clip) {
        let Some(doc) = &self.doc else { return };
        if let Some(id) = doc.active.clone() {
            self.show_notes();
            self.clip_into(ctx, &id, clip);
        } else if doc.state.excerpts.is_empty() {
            self.status = Some((
                "Highlight something in the PDF first: text and pictures go in its note".into(),
                false,
            ));
        } else {
            self.show_notes();
            self.clips.waiting = Some(clip);
            self.status = Some(("Click the note it should go in".into(), false));
        }
    }

    fn clip_into(&mut self, ctx: &egui::Context, id: &str, clip: Clip) {
        match clip {
            Clip::Text { text } => self.add_text(id, &text),
            Clip::Picture { src } => {
                self.load_for(ctx, id, move || clip::picture(&src));
            }
        }
    }

    /// Changes a note, as one undo step, and shows it.
    fn change_note(&mut self, id: &str, change: impl FnOnce(&mut model::Excerpt)) -> bool {
        let Some(doc) = &mut self.doc else {
            return false;
        };
        let before = doc.state.clone();
        let Some(ex) = doc.state.find_mut(id) else {
            return false;
        };
        change(ex);
        ex.updated_at = model::now_string();
        push_undo(&mut doc.undo, &mut doc.redo, before);
        doc.active = Some(id.to_string());
        doc.scroll_notes_to_active = true;
        doc.mark_dirty();
        self.show_notes();
        true
    }

    pub(super) fn add_text(&mut self, id: &str, text: &str) {
        let added = self.change_note(id, |ex| {
            let kept = ex.note.trim_end().len();
            ex.note.truncate(kept);
            if kept > 0 {
                ex.note.push_str("\n\n");
            }
            ex.note.push_str(text);
        });
        if added {
            self.status = Some(("Text added to the note".into(), false));
        }
    }

    /// Puts a picture into a note.
    pub(super) fn add_picture(&mut self, id: &str, p: &Picture) {
        let (Some(doc), Some(store)) = (&self.doc, &self.store) else {
            return;
        };
        match store.save_image(&doc.doc_id, &p.rgba, p.width as u32, p.height as u32) {
            Ok(name) => {
                if self.change_note(id, |ex| ex.images.push(name)) {
                    self.status = Some(("Picture added to the note".into(), false));
                }
            }
            Err(e) => self.status = Some((format!("{e:#}"), true)),
        }
    }

    /// Gets a picture away from the UI, for a note.
    fn load_for(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        get: impl FnOnce() -> anyhow::Result<Picture> + Send + 'static,
    ) {
        let Some(doc) = &self.doc else { return };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(get());
            ctx.request_repaint();
        });
        self.clips
            .loading
            .push((doc.doc_id.clone(), id.to_string(), rx));
        self.status = Some(("Adding the picture…".into(), false));
    }

    fn take_loaded(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        self.clips
            .loading
            .retain(|(doc, id, rx)| match rx.try_recv() {
                Ok(got) => {
                    done.push((doc.clone(), id.clone(), got));
                    false
                }
                Err(mpsc::TryRecvError::Empty) => true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let lost = anyhow::anyhow!("that picture can't be read");
                    done.push((doc.clone(), id.clone(), Err(lost)));
                    false
                }
            });
        for (doc, id, got) in done {
            // (Another PDF may have been opened since.)
            if self.doc.as_ref().is_none_or(|d| d.doc_id != doc) {
                continue;
            }
            match got {
                Ok(p) => self.add_picture(&id, &p),
                Err(e) => self.status = Some((format!("Picture not added: {e:#}"), true)),
            }
            ctx.request_repaint();
        }
    }

    /// Picture files for a note.
    pub(super) fn add_picture_files(&mut self, ctx: &egui::Context, id: &str, paths: Vec<PathBuf>) {
        for path in paths {
            self.load_for(ctx, id, move || clip::picture_file(&path));
        }
    }

    pub(super) fn insert(&mut self, ctx: &egui::Context, id: &str, what: Insert) {
        match what {
            Insert::Files => {
                let paths = files::pick_note_pictures(id);
                self.add_picture_files(ctx, id, paths);
            }
            Insert::Clipboard => {
                if let Some(text) = files::clipboard_text() {
                    self.add_text(id, text.trim());
                } else if let Some(p) = files::clipboard_picture() {
                    self.add_picture(id, &p);
                } else {
                    self.status = Some((
                        "Nothing to paste: copy some text or a picture first".into(),
                        false,
                    ));
                }
            }
        }
    }

    /// What is being dragged from the Google panel, at the pointer, with the
    /// note under it outlined.
    pub(super) fn paint_carried(&self, ctx: &egui::Context) {
        // (Or something waiting for a note, at the mouse.)
        let pointer = ctx.pointer_latest_pos();
        let (clip, at) = match (&self.clips.carried, &self.clips.waiting, pointer) {
            (Some((clip, at)), ..) => (clip, *at),
            (None, Some(clip), Some(at)) => (clip, at),
            _ => return,
        };
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("carried-clip"));
        let p = ctx.layer_painter(layer);
        let dark = glass::current().1;
        let over = self.note_at(at);
        if let Some((_, r)) = &over {
            p.rect_stroke(
                *r,
                glass::card_radius() as f32,
                Stroke::new(3.0, glass::accent(dark)),
                egui::StrokeKind::Outside,
            );
        }
        let words = match clip {
            Clip::Text { text } => truncate(&text.replace('\n', " "), 28),
            Clip::Picture { .. } => "Picture".to_string(),
        };
        let words = if over.is_some() {
            format!("+  {words}")
        } else {
            words
        };
        let g = p.layout_no_wrap(words, glass::semibold(13.0), Color32::WHITE);
        let chip =
            Rect::from_min_size(at + Vec2::new(12.0, 10.0), g.size() + Vec2::new(20.0, 12.0));
        // Kept inside the window.
        let past = (chip.right() + 6.0 - ctx.content_rect().right()).max(0.0);
        let chip = chip.translate(Vec2::new(-past, 0.0));
        p.rect_filled(chip, chip.height() / 2.0, Color32::from_gray(26));
        p.galley(chip.min + Vec2::new(10.0, 6.0), g, Color32::WHITE);
    }
}
