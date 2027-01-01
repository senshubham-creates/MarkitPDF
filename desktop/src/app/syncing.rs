//! Syncing notes through your own cloud folder: when it runs, its window
//! and its button in the footer. The work itself is in [`crate::sync`].

use std::sync::mpsc::{Receiver, channel};

use super::side::small_button;
use super::*;
use crate::{icons, sync};

/// After a change here, and to look for changes from elsewhere.
const AFTER_SAVE: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct SyncState {
    pub(super) open: bool,
    running: Option<Receiver<anyhow::Result<sync::Report>>>,
    /// When to sync next; `None` for right away.
    due: Option<Instant>,
    devices: Vec<sync::Device>,
    error: Option<String>,
    /// Cloud folders found on this computer, looked up when the window opens.
    clouds: Option<Vec<(String, PathBuf)>>,
}

impl MarkitApp {
    /// Something was saved: it goes to the other devices soon.
    pub(super) fn sync_soon(&mut self) {
        let soon = Instant::now() + AFTER_SAVE;
        self.sync.due = self.sync.due.map(|d| d.min(soon));
    }

    /// Starts a sync when it is time, and puts in place what one brought.
    pub(super) fn sync_step(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.sync.running {
            match rx.try_recv() {
                Ok(result) => {
                    self.sync.running = None;
                    self.synced(ctx, result);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.sync.running = None;
                    self.sync.error = Some("The sync stopped early".into());
                }
            }
            return;
        }
        if self.settings.sync_folder.is_none() {
            return;
        }
        let now = Instant::now();
        match self.sync.due {
            Some(due) if due > now => ctx.request_repaint_after(due - now),
            _ => self.start_sync(ctx),
        }
    }

    fn start_sync(&mut self, ctx: &egui::Context) {
        let (Some(folder), Some(store)) = (self.settings.sync_folder.clone(), &self.store) else {
            return;
        };
        let root = store.root().to_path_buf();
        let (known, pdfs) = (self.recent.clone(), self.settings.sync_pdfs);
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let report = Store::at(&root).and_then(|s| sync::run(&s, &folder, &known, pdfs));
            let _ = tx.send(report);
            ctx.request_repaint();
        });
        self.sync.running = Some(rx);
        self.sync.due = Some(Instant::now() + LOOK_AGAIN);
    }

    fn synced(&mut self, ctx: &egui::Context, result: anyhow::Result<sync::Report>) {
        // (It may have been turned off meanwhile.)
        if self.settings.sync_folder.is_none() {
            return;
        }
        let report = match result {
            Ok(r) => r,
            Err(e) => {
                self.sync.error = Some(format!("{e:#}"));
                return;
            }
        };
        self.sync.error = None;
        self.sync.devices = report.devices;
        let typing = ctx.text_edit_focused();
        let mut news = false;
        for update in &report.updates {
            match self.put_update(update, typing) {
                Ok(true) => news |= update.is_news(),
                // Changed here meanwhile: compare it again.
                Ok(false) => self.sync_soon(),
                Err(e) => self.sync.error = Some(format!("{e:#}")),
            }
        }
        if let Some(store) = &self.store {
            match store.offer_recent(report.pdfs) {
                Ok(Some(list)) => {
                    self.recent = list;
                    news = true;
                }
                Ok(None) => {}
                Err(e) => self.sync.error = Some(format!("{e:#}")),
            }
        }
        if news {
            // The start screen shows the latest notes and PDFs.
            self.home = None;
        }
    }

    /// Puts one PDF's news in place, unless its notes have changed since.
    fn put_update(&mut self, update: &sync::Update, typing: bool) -> anyhow::Result<bool> {
        let Some(store) = &self.store else {
            return Ok(false);
        };
        let mut open: Vec<&mut OpenDoc> = self
            .doc
            .iter_mut()
            .chain(self.pane.as_mut().and_then(|p| p.doc.as_mut()))
            .filter(|d| d.doc_id == update.doc_id)
            .collect();
        if let Some(doc) = open.first_mut() {
            let busy = doc.dirty_since.is_some()
                || doc.editing.is_some()
                || doc.stroke.is_some()
                || doc.moving.is_some()
                || doc.resizing.is_some()
                || typing && update.is_news();
            if busy || doc.state != update.before {
                return Ok(false);
            }
            if update.is_news() {
                let mut state = doc.state.clone();
                update.apply(&mut state);
                store.save_doc(&update.doc_id, &state)?;
                doc.state = state;
                // Undo takes back what was done here, not what came in.
                for old in doc.undo.iter_mut().chain(&mut doc.redo) {
                    update.apply(old);
                }
                doc.pictures.retain(|_, p| p.is_some());
            }
        } else {
            let mut state = store.load_doc(&update.doc_id);
            if state != update.before {
                return Ok(false);
            }
            if update.is_news() {
                update.apply(&mut state);
                store.save_doc(&update.doc_id, &state)?;
            }
        }
        update.done(store)?;
        Ok(true)
    }

    /// Sends the last changes before the app closes, if that is quick.
    pub(super) fn sync_last(&mut self, ctx: &egui::Context) {
        if self.sync.running.is_none() {
            self.start_sync(ctx);
        }
        if let Some(rx) = self.sync.running.take()
            && let Ok(result) = rx.recv_timeout(Duration::from_secs(3))
        {
            self.synced(ctx, result);
        }
    }

    pub(super) fn sync_button(&mut self, ui: &mut egui::Ui) {
        let on = self.settings.sync_folder.is_some();
        let (text, tip) = match (on, &self.sync.error) {
            (false, _) => ("", "Sync notes between your computers"),
            (true, Some(e)) => ("Not synced", e.as_str()),
            (true, None) if self.sync.devices.is_empty() => ("Syncing…", "Sync notes"),
            (true, None) => ("Synced", "Sync notes"),
        };
        let tip = tip.to_string();
        if !text.is_empty() {
            let text = RichText::new(text).size(13.0);
            let text = if self.sync.error.is_some() {
                text.color(Color32::from_rgb(0xdc, 0x26, 0x26))
            } else {
                text.weak()
            };
            ui.label(text).on_hover_text(&tip);
        }
        if small_button(ui, icons::CLOUD, 19.0, on, &tip).clicked() {
            self.sync.open = !self.sync.open;
        }
    }

    /// Starts syncing through the folder that was picked.
    #[cfg(target_os = "ios")]
    pub(super) fn sync_through(&mut self, folder: PathBuf) {
        self.settings.sync_folder = Some(folder);
        self.save_settings();
        self.sync.devices.clear();
        self.sync.error = None;
        self.save_now();
        self.sync.due = None;
    }

    pub(super) fn sync_window(&mut self, ctx: &egui::Context) {
        if !self.sync.open {
            self.sync.clouds = None;
            return;
        }
        let clouds = self.sync.clouds.get_or_insert_with(sync::clouds).clone();
        let was = self.settings.sync_folder.clone();
        let mut folder = was.clone();
        let (mut open, mut now, mut pdfs) = (true, false, self.settings.sync_pdfs);
        egui::Window::new("Sync notes")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label("Notes, highlights and bookmarks stay the same on all your computers.");
                ui.add_space(8.0);
                ui.label("Keep them in");
                let name = |p: &PathBuf| {
                    clouds.iter().find(|(_, c)| c == p).map_or_else(
                        || {
                            p.file_name()
                                .map_or(p.display().to_string(), |n| n.to_string_lossy().into())
                        },
                        |(n, _)| n.clone(),
                    )
                };
                let shown = folder.as_ref().map_or("Not syncing".into(), name);
                let mut pick = false;
                egui::ComboBox::from_id_salt("sync-folder")
                    .width(340.0)
                    .selected_text(truncate(&shown, 44))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut folder, None, "Not syncing");
                        for (n, path) in &clouds {
                            ui.selectable_value(&mut folder, Some(path.clone()), n)
                                .on_hover_text(path.display().to_string());
                        }
                        pick = ui.selectable_label(false, "Choose a folder…").clicked();
                    });
                if pick && let Some(p) = files::pick_sync_folder() {
                    folder = Some(p);
                }
                if let Some(p) = &folder {
                    ui.weak(truncate(&p.display().to_string(), 60));
                } else {
                    ui.weak("Pick the same folder on each device. Its own app does the copying.");
                }
                ui.add_space(6.0);
                if folder.is_some() {
                    let clock = time::OffsetDateTime::now_utc();
                    for (i, d) in self.sync.devices.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(&d.name);
                            ui.weak(if i == 0 {
                                "This device".to_string()
                            } else {
                                crate::home::ago(&d.synced_at, clock)
                            });
                        });
                    }
                    if let Some(e) = &self.sync.error {
                        ui.colored_label(Color32::from_rgb(220, 70, 60), e);
                    }
                    ui.add_space(6.0);
                }
                ui.checkbox(&mut pdfs, "Copy the PDFs too");
                ui.add_space(8.0);
                let running = self.sync.running.is_some();
                let label = if running { "Syncing…" } else { "Sync now" };
                let label = RichText::new(label).strong();
                now = ui
                    .add_enabled(folder.is_some() && !running, egui::Button::new(label))
                    .clicked();
                ui.add_space(4.0);
                ui.weak("Your settings and your Notion connection stay on this device.");
            });
        self.sync.open = open && !ctx.input(|i| i.key_pressed(Key::Escape));
        let changed = folder != was;
        if changed || pdfs != self.settings.sync_pdfs {
            self.settings.sync_folder = folder;
            self.settings.sync_pdfs = pdfs;
            self.save_settings();
            now = true;
        }
        if changed {
            self.sync.devices.clear();
            self.sync.error = None;
        }
        if now {
            self.save_now();
            self.sync.due = None;
        }
    }
}
