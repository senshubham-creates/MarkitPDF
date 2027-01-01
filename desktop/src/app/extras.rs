//! Reading aloud, citations, flashcards, and the small buttons in the footer.

use super::selbar::BarAt;
use super::side::small_button;
use super::*;
use crate::cards;
use crate::cite::{self, Reference};
use crate::icons;
use crate::pdf::LinkTo;
use crate::speech::{self, Manner, Voice};

const SPEEDS: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];

// ----- reading aloud -------------------------------------------------------

fn manner(s: &Settings) -> Manner {
    Manner {
        speed: s.read_speed,
        voice: s.read_voice,
    }
}

/// Reading the PDF aloud, a sentence at a time.
pub(super) struct Reader {
    voice: Voice,
    doc_id: String,
    page: usize,
    sentences: Vec<(usize, usize)>,
    at: usize,
    playing: bool,
}

impl MarkitApp {
    /// Starts reading at the selected text, or at the top of what is on
    /// screen; stops if it is reading.
    pub(super) fn toggle_reading(&mut self) {
        if self.stop_reading() {
            return;
        }
        let Some(doc) = &mut self.doc else { return };
        doc.finish_editing();
        let page = doc.selection.map_or(doc.current_page, |s| s.page);
        let sentences = speech::sentences(doc.pdf.chars(page));
        let at = match doc.selection {
            Some(sel) => {
                let s = sel.range().0;
                sentences.iter().position(|(_, e)| *e > s)
            }
            None => {
                let top = doc
                    .page_rects
                    .iter()
                    .find(|(p, _)| *p == page)
                    .map_or(0.0, |(_, r)| {
                        (doc.view.top() - r.top()) * doc.pdf.page_sizes[page].0 / r.width()
                    });
                let chars = doc.pdf.chars(page);
                sentences.iter().position(|(s, e)| {
                    chars[*s..*e]
                        .iter()
                        .find_map(|c| c.rect)
                        .is_some_and(|r| r.y >= top - 2.0)
                })
            }
        };
        doc.selection = None;
        doc.popup_at = None;
        let mut reader = Reader {
            voice: Voice::default(),
            doc_id: doc.doc_id.clone(),
            page,
            sentences,
            at: at.unwrap_or(0),
            playing: true,
        };
        if reader.sentences.is_empty() && !reader.turn(doc, true) {
            self.status = Some(("There is no text to read from here on".into(), false));
            return;
        }
        reader.say(doc, manner(&self.settings), &mut self.status);
        self.reader = Some(reader);
    }

    /// Returns whether it was reading.
    pub(super) fn stop_reading(&mut self) -> bool {
        if let Some(doc) = &mut self.doc {
            doc.reading = None;
        }
        self.reader.take().is_some()
    }

    /// Goes on to the next sentence, and draws the player.
    pub(super) fn reading(&mut self, ctx: &egui::Context) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        let same = |d: &&mut OpenDoc| d.doc_id == reader.doc_id;
        let Some(doc) = self.doc.as_mut().filter(same) else {
            self.reader = None;
            return;
        };
        let typing = ctx.text_edit_focused();
        let mut close = !typing && ctx.input(|i| i.key_pressed(Key::Escape));
        let mut play =
            !typing && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Space));
        let (mut step, mut changed) = (0, false);
        if reader.playing {
            match reader.voice.finished() {
                Ok(true) => step = 1,
                Ok(false) => {}
                Err(e) => {
                    reader.playing = false;
                    self.status = Some((format!("{e:#}"), true));
                }
            }
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        let dark = ctx.global_style().visuals.dark_mode;
        egui::Area::new(Id::unique("reader"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(Pos2::new(doc.view.center().x, doc.view.bottom() - 16.0))
            .constrain_to(ctx.content_rect())
            .show(ctx, |ui| {
                glass::bar_frame(dark, 15).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let blue = icons::colour(1, dark);
                        let icon = |ui: &mut egui::Ui, svg, size, tip: &str| {
                            side::tinted_button(ui, svg, size, blue, tip).clicked()
                        };
                        if icon(ui, icons::PREVIOUS, 19.0, "Sentence before") {
                            step = -1;
                        }
                        let (svg, tip) = if reader.playing {
                            (icons::PAUSE, "Pause (Space)")
                        } else {
                            (icons::PLAY, "Play (Space)")
                        };
                        play |= icon(ui, svg, 24.0, tip);
                        if icon(ui, icons::NEXT, 19.0, "Next sentence") {
                            step = 1;
                        }
                        ui.add_space(4.0);
                        if reader.playing && reader.voice.preparing() {
                            ui.label("Getting the voice ready…");
                        } else {
                            ui.label(format!(
                                "Page {}, sentence {} of {}",
                                reader.page + 1,
                                reader.at + 1,
                                reader.sentences.len()
                            ));
                        }
                        ui.add_space(4.0);
                        if Voice::has_natural() {
                            let voice = &mut self.settings.read_voice;
                            let name = speech::VOICES.get(*voice).unwrap_or(&speech::VOICES[0]);
                            egui::ComboBox::from_id_salt("read-voice")
                                .width(92.0)
                                .selected_text(*name)
                                .show_ui(ui, |ui| {
                                    for (i, name) in speech::VOICES.iter().enumerate() {
                                        changed |= ui.selectable_value(voice, i, *name).changed();
                                    }
                                })
                                .response
                                .on_hover_text("Voice");
                        }
                        let speed = &mut self.settings.read_speed;
                        egui::ComboBox::from_id_salt("read-speed")
                            .width(66.0)
                            .selected_text(format!("{speed}×"))
                            .show_ui(ui, |ui| {
                                for s in SPEEDS {
                                    changed |=
                                        ui.selectable_value(speed, s, format!("{s}×")).changed();
                                }
                            })
                            .response
                            .on_hover_text("Speed");
                        close |= small_button(ui, icons::CLOSE, 14.0, false, "Close read aloud")
                            .clicked();
                    });
                });
            });
        if close {
            self.stop_reading();
            return;
        }
        if play {
            reader.playing = !reader.playing;
            if reader.playing {
                changed = true;
            } else {
                reader.voice.stop();
            }
        }
        if step != 0 {
            if reader.step(doc, step > 0) {
                changed = true;
            } else if step > 0 {
                // The end of the PDF.
                reader.playing = false;
                reader.voice.stop();
            }
        }
        if changed {
            reader.say(doc, manner(&self.settings), &mut self.status);
            self.save_settings();
        }
    }
}

impl Reader {
    fn step(&mut self, doc: &mut OpenDoc, forward: bool) -> bool {
        if forward && self.at + 1 < self.sentences.len() {
            self.at += 1;
        } else if !forward && self.at > 0 {
            self.at -= 1;
        } else {
            return self.turn(doc, forward);
        }
        true
    }

    /// To the next (or last) page with text on it.
    fn turn(&mut self, doc: &mut OpenDoc, forward: bool) -> bool {
        let mut p = self.page;
        loop {
            p = match forward {
                true if p + 1 < doc.pdf.page_count() => p + 1,
                false if p > 0 => p - 1,
                _ => return false,
            };
            let list = speech::sentences(doc.pdf.chars(p));
            if !list.is_empty() {
                self.at = if forward { 0 } else { list.len() - 1 };
                (self.page, self.sentences) = (p, list);
                return true;
            }
        }
    }

    /// The next sentences to be said, on this page and the one after it.
    fn following(&self, doc: &mut OpenDoc, n: usize) -> Vec<String> {
        let chars = doc.pdf.chars(self.page);
        let text = |chars: &[_], (s, e): (usize, usize)| {
            speech::spoken(&selection::text_for_range(chars, s, e))
        };
        let here = self.sentences.iter().skip(self.at + 1).take(n);
        let mut out: Vec<String> = here.map(|r| text(chars, *r)).collect();
        if out.len() < n && self.page + 1 < doc.pdf.page_count() {
            let chars = doc.pdf.chars(self.page + 1);
            let more = speech::sentences(chars).into_iter().take(n - out.len());
            out.extend(more.map(|r| text(chars, r)));
        }
        out
    }

    /// Marks the sentence, brings it into view, and says it.
    fn say(&mut self, doc: &mut OpenDoc, how: Manner, status: &mut Option<(String, bool)>) {
        let Some(&(s, e)) = self.sentences.get(self.at) else {
            return;
        };
        doc.reading = Some((self.page, s, e));
        let chars = doc.pdf.chars(self.page);
        let text = speech::spoken(&selection::text_for_range(chars, s, e));
        let next = self.following(doc, 2);
        let chars = doc.pdf.chars(self.page);
        if let Some(r) = selection::rects_for_range(chars, s, e).first() {
            let y = doc
                .page_rects
                .iter()
                .find(|(p, _)| *p == self.page)
                .map(|(p, rect)| rect.top() + r.y * rect.width() / doc.pdf.page_sizes[*p].0);
            let v = doc.view;
            if !y.is_some_and(|y| y > v.top() + 30.0 && y < v.bottom() - 110.0) {
                doc.go_to(self.page, Some(r.y), 0.25);
            }
        }
        if self.playing
            && let Err(e) = self.voice.say(&text, &next, how)
        {
            self.playing = false;
            *status = Some((format!("{e:#}"), true));
        }
    }
}

// ----- citations and links -------------------------------------------------

/// The reference shown for a citation that was clicked.
pub(super) struct CiteOpen {
    at: BarAt,
    reference: Reference,
    /// The frame it opened in.
    frame: u64,
}

impl OpenDoc {
    /// The character under a point, when that is on a citation.
    fn cited_at(&mut self, page: usize, at: [f32; 2]) -> Option<cite::Cited> {
        let chars = self.pdf.chars(page);
        let c = selection::hit_char(chars, at[0], at[1], 1.5)?;
        cite::cited(chars, c)
    }

    fn link_at(&mut self, page: usize, at: [f32; 2]) -> Option<LinkTo> {
        self.pdf
            .links(page)
            .iter()
            .find(|(r, _)| r.contains(at[0], at[1]))
            .map(|(_, to)| to.clone())
    }

    /// Whether a click here follows a link or a citation.
    pub(super) fn is_link(&mut self, page: usize, at: [f32; 2]) -> bool {
        self.link_at(page, at).is_some()
            || (self.cited_at(page, at).is_some()
                && self.references.as_ref().is_none_or(|r| !r.is_empty()))
    }

    /// Follows a citation or a link. Returns whether there was one.
    pub(super) fn follow(&mut self, ctx: &egui::Context, page: usize, at: [f32; 2]) -> bool {
        if let Some(c) = self.cited_at(page, at) {
            if self.references.is_none() {
                self.references = Some(cite::references(&mut self.pdf));
            }
            let found = self
                .references
                .as_ref()
                .and_then(|l| cite::find(l, &c))
                // Not from inside that very entry.
                .filter(|r| r.page != page || !(r.y - 4.0..r.y + 40.0).contains(&at[1]));
            if let Some(r) = found {
                self.cite = Some(CiteOpen {
                    at: BarAt {
                        page: Some(page),
                        at,
                    },
                    reference: r.clone(),
                    frame: ctx.cumulative_frame_nr(),
                });
                return true;
            }
        }
        match self.link_at(page, at) {
            Some(LinkTo::Page(p, y)) => {
                self.jump(p, y);
                true
            }
            Some(LinkTo::Web(u)) => {
                ctx.open_url(egui::OpenUrl::new_tab(u));
                true
            }
            None => false,
        }
    }

    /// Goes somewhere, and remembers the way back.
    fn jump(&mut self, page: usize, y: Option<f32>) {
        let top = self.view.top();
        self.back = self
            .page_rects
            .iter()
            .find(|(_, r)| r.bottom() > top + 1.0)
            .map(|(p, r)| (*p, (top - r.top()) * self.pdf.page_sizes[*p].0 / r.width()));
        self.cite = None;
        self.go_to(page, y, 0.25);
    }
}

impl MarkitApp {
    /// The reference for a citation, and the way back after going there.
    pub(super) fn citations(&mut self, ctx: &egui::Context) {
        let reading = self.reader.is_some();
        let Some(doc) = &mut self.doc else { return };
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go, mut google) = (false, false, false);
        let spot = doc.cite.as_ref().map(|c| c.at);
        if let (Some(open), Some((x, _, bottom))) =
            (&doc.cite, spot.and_then(|at| doc_spot(doc, at)))
        {
            let area = egui::Area::new(Id::unique("citation"))
                .order(egui::Order::Foreground)
                .pivot(Align2::CENTER_TOP)
                .fixed_pos(Pos2::new(x, bottom + 12.0))
                .constrain_to(doc.view.intersect(ctx.content_rect()).shrink(6.0))
                .show(ctx, |ui| {
                    glass::bar_frame(dark, 14)
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(330.0);
                            ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&open.reference.text)
                                            .color(ui.visuals().strong_text_color()),
                                    )
                                    .wrap(),
                                );
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                go = ui.button("Go to reference").clicked();
                                google = ui.button("Google").clicked();
                                close = ui.button("Close").clicked();
                            });
                        });
                });
            let outside = ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !area.response.rect.contains(p))
            });
            // (A quick click can press and release within the frame it opens in.)
            let outside = outside && ctx.cumulative_frame_nr() > open.frame;
            close |= outside || ctx.input(|i| i.key_pressed(Key::Escape));
        }
        if google && let Some(c) = &doc.cite {
            self.search_request = Some(crate::web::query(&c.reference.text));
            close = true;
        }
        if go && let Some(c) = doc.cite.take() {
            doc.jump(c.reference.page, Some(c.reference.y));
        } else if close {
            doc.cite = None;
        }

        // The way back.
        let Some((page, y)) = doc.back else { return };
        let up = if reading { 76.0 } else { 16.0 };
        let (mut back, mut forget) = (false, false);
        egui::Area::new(Id::unique("way-back"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(Pos2::new(doc.view.center().x, doc.view.bottom() - up))
            .constrain_to(ctx.content_rect())
            .show(ctx, |ui| {
                glass::bar_frame(dark, 15).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let blue = icons::colour(1, dark);
                        let tip = "Back to where you were";
                        back = side::tinted_button(ui, icons::BACK, 20.0, blue, tip).clicked();
                        back |= ui.button(format!("Back to page {}", page + 1)).clicked();
                        forget = small_button(ui, icons::CLOSE, 13.0, false, "Stay here").clicked();
                    });
                });
            });
        if back {
            doc.go_to(page, Some(y), 0.0);
        }
        if back || forget {
            doc.back = None;
        }
    }
}

/// Where a spot on a page is in the window: x, and the line above and below.
fn doc_spot(doc: &OpenDoc, at: BarAt) -> Option<(f32, f32, f32)> {
    let page = at.page?;
    let (_, r) = doc.page_rects.iter().find(|(p, _)| *p == page)?;
    let k = r.width() / doc.pdf.page_sizes[page].0;
    let p = r.min + Vec2::from(at.at) * k;
    Some((p.x, p.y - 6.0, p.y + 6.0))
}

// ----- flashcards ----------------------------------------------------------

/// Going through the highlights as flashcards.
pub(super) struct Study {
    doc_id: String,
    /// The notes still to go through, in order.
    deck: Vec<String>,
    at: usize,
    shown: bool,
    /// Choosing the words the card hides.
    choosing: bool,
}

impl MarkitApp {
    pub(super) fn start_study(&mut self) {
        self.stop_reading();
        let Some(doc) = &mut self.doc else { return };
        doc.finish_editing();
        doc.popup_at = None;
        self.study = Some(Study {
            doc_id: doc.doc_id.clone(),
            deck: deck_of(&doc.state),
            at: 0,
            shown: false,
            choosing: false,
        });
    }

    fn export_cards(&mut self) {
        let Some(doc) = &self.doc else { return };
        let ids = doc.state.sorted_ids();
        let notes = ids.iter().filter_map(|id| doc.state.find(id));
        let (text, n) = cards::anki(&doc.title, notes);
        let ask = SaveAs {
            title: "Export flashcards for Anki",
            file_name: format!("{} cards.txt", sanitize_file_name(&doc.title)),
            kind: ("Text", "txt"),
        };
        let saved = files::save(ask, |path| Ok(std::fs::write(path, &text)?));
        if let Some(result) = saved {
            let s = if n == 1 { "" } else { "s" };
            self.status = Some(match result {
                Ok(_) => (
                    format!("{n} card{s} saved. In Anki, choose File > Import."),
                    false,
                ),
                Err(e) => (format!("Export failed: {e}"), true),
            });
        }
    }

    /// The flashcards, in place of the pages. Returns whether they are open.
    pub(super) fn study_view(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(study), Some(doc)) = (&mut self.study, &mut self.doc) else {
            return false;
        };
        if study.doc_id != doc.doc_id {
            self.study = None;
            return false;
        }
        study.deck.retain(|id| doc.state.find(id).is_some());
        let card = study
            .deck
            .get(study.at)
            .and_then(|id| doc.state.find(id))
            .cloned();
        let typing = ui.ctx().text_edit_focused();
        let (space, esc) = ui.input_mut(|i| {
            (
                !typing && i.consume_key(egui::Modifiers::NONE, Key::Space),
                !typing && i.key_pressed(Key::Escape),
            )
        });
        let (mut close, mut export) = (esc, false);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.label(glass::title("Flashcards", 18.0));
            if card.is_some() {
                ui.weak(format!("{} of {}", study.at + 1, study.deck.len()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(20.0);
                close |= ui.button("Close").clicked();
                export = ui
                    .add_enabled(
                        !deck_of(&doc.state).is_empty(),
                        egui::Button::new("Export to Anki"),
                    )
                    .clicked();
                if card.is_some() {
                    let text = if study.choosing {
                        "Done choosing"
                    } else {
                        "Choose hidden words"
                    };
                    if ui.button(text).clicked() {
                        study.choosing = !study.choosing;
                        study.shown = false;
                    }
                }
            });
        });
        let wide = (ui.available_width() - 60.0).min(620.0);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.14).min(110.0));
            let Some(card) = card else {
                let none = deck_of(&doc.state).is_empty();
                ui.label(
                    RichText::new(if none {
                        "Highlight something in the PDF to make your first card."
                    } else {
                        "That was the last card."
                    })
                    .size(18.0),
                );
                ui.add_space(12.0);
                if !none && (ui.button("Start again").clicked() || space) {
                    study.deck = deck_of(&doc.state);
                    study.at = 0;
                }
                return;
            };
            let dark = ui.visuals().dark_mode;
            let hidden = cards::hidden(&card);
            let mut toggled = None;
            ui.allocate_ui(Vec2::new(wide, 0.0), |ui| {
                glass::bar_frame(dark, 16)
                    .inner_margin(Margin::symmetric(28, 24))
                    .show(ui, |ui| {
                        ui.set_width(wide - 56.0);
                        let tall = (ui.ctx().content_rect().height() * 0.5).max(160.0);
                        ScrollArea::vertical()
                            .max_height(tall)
                            .min_scrolled_height(tall)
                            .show(ui, |ui| {
                                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                    toggled = card_words(ui, &card.merged_text(), &hidden, study);
                                    let note = rich::plain(&card.note);
                                    if study.shown && !note.trim().is_empty() {
                                        ui.add_space(14.0);
                                        ui.separator();
                                        ui.add_space(6.0);
                                        ui.label(RichText::new(note.trim()).size(15.0));
                                    }
                                });
                            });
                    });
            });
            if let Some(w) = toggled
                && let Some(x) = doc.state.find_mut(&card.id)
            {
                let mut hide = hidden;
                match hide.iter().position(|i| *i == w) {
                    Some(i) => drop(hide.remove(i)),
                    None => hide.push(w),
                }
                hide.sort();
                x.hide = Some(hide);
                x.updated_at = model::now_string();
                doc.mark_dirty();
            }
            ui.add_space(18.0);
            if study.choosing {
                ui.label("Press the words this card should hide.");
                return;
            }
            let big = |t: &str| egui::Button::new(RichText::new(t).size(16.0));
            let size = Vec2::new(150.0, 38.0);
            if !study.shown {
                if ui.add_sized(size, big("Show answer")).clicked() || space {
                    study.shown = true;
                }
                return;
            }
            let (mut again, mut got) = (false, space);
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - 2.0 * size.x - 8.0) / 2.0).max(0.0));
                again = ui
                    .add_sized(size, big("Again"))
                    .on_hover_text("Ask this one again at the end")
                    .clicked();
                got |= ui
                    .add_sized(size, big("Got it"))
                    .on_hover_text("Next card (Space)")
                    .clicked();
            });
            if again {
                let id = study.deck.remove(study.at);
                study.deck.push(id);
                study.shown = false;
            } else if got {
                study.at += 1;
                study.shown = false;
            }
        });
        if export {
            self.export_cards();
        }
        if close {
            self.study = None;
        }
        true
    }
}

fn deck_of(state: &DocState) -> Vec<String> {
    state
        .sorted_ids()
        .into_iter()
        .filter(|id| state.find(id).is_some_and(cards::usable))
        .collect()
}

/// The words of a card, hidden ones covered. Returns one that was pressed
/// while choosing.
fn card_words(ui: &mut egui::Ui, text: &str, hidden: &[usize], study: &Study) -> Option<usize> {
    let mut pressed = None;
    let dark = ui.visuals().dark_mode;
    let (blue, strong) = (glass::accent(dark), ui.visuals().strong_text_color());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for (i, w) in cards::words(text).into_iter().enumerate() {
            let hide = hidden.contains(&i);
            let colour = if hide { blue } else { strong };
            let g = ui
                .painter()
                .layout_no_wrap(w.into(), FontId::proportional(20.0), colour);
            let sense = if study.choosing {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (r, resp) = ui.allocate_exact_size(g.size() + Vec2::new(0.0, 4.0), sense);
            let back = r.expand2(Vec2::new(2.0, 0.0));
            let covered = hide && !study.shown && !study.choosing;
            resp.widget_info(|| {
                let word = if covered { "hidden word" } else { w };
                if study.choosing {
                    egui::WidgetInfo::selected(egui::Role::Button, true, hide, word)
                } else {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, word)
                }
            });
            if covered {
                ui.painter()
                    .rect_filled(back, 5.0, blue.gamma_multiply(0.35));
                ui.painter()
                    .hline(back.x_range(), back.bottom() - 1.0, Stroke::new(2.0, blue));
                continue;
            }
            if hide {
                ui.painter()
                    .rect_filled(back, 5.0, blue.gamma_multiply(0.16));
            }
            if study.choosing && (resp.hovered() || resp.has_focus()) {
                let line = Stroke::new(1.5, blue);
                ui.painter()
                    .rect_stroke(back, 5.0, line, egui::StrokeKind::Inside);
            }
            ui.painter().galley(r.min + Vec2::new(0.0, 2.0), g, colour);
            if resp.clicked() {
                pressed = Some(i);
            }
        }
    });
    pressed
}

// ----- footer --------------------------------------------------------------

impl MarkitApp {
    /// The small buttons at the right of the footer.
    pub(super) fn footer_buttons(&mut self, ui: &mut egui::Ui) {
        if self.doc.is_none() {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if !phone::is_phone() {
                self.sync_button(ui);
            }
            let on = self.settings.dark_pages;
            if small_button(ui, icons::MOON, 19.0, on, "Dark pages").clicked() {
                self.settings.dark_pages = !on;
                self.save_settings();
            }
            if !phone::is_phone() {
                let on = self.pane.is_some();
                let tip = "Two PDFs side by side";
                if small_button(ui, icons::COLUMNS, 19.0, on, tip).clicked() {
                    self.toggle_split();
                }
            }
            if speech::AVAILABLE {
                let on = self.reader.is_some();
                if small_button(ui, icons::SPEAKER, 19.0, on, "Read aloud").clicked() {
                    self.toggle_reading();
                }
            }
        });
    }
}
