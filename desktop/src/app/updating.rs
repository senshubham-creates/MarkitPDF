//! The small notice that a newer version is out. What it asks is in
//! [`crate::update`].

use super::*;
use crate::update;

#[derive(Default)]
pub(super) struct UpdateState {
    looking: Option<std::sync::mpsc::Receiver<anyhow::Result<Option<String>>>>,
    /// The newer version's tag.
    found: Option<String>,
}

impl MarkitApp {
    /// Looks once a day, and shows what was found. (Not on Android, whose app
    /// isn't among the releases.)
    pub(super) fn update_step(&mut self, ctx: &egui::Context) {
        if cfg!(target_os = "android") || cfg!(debug_assertions) && self.update.found.is_none() {
            return;
        }
        if let Some(rx) = &self.update.looking {
            match rx.try_recv() {
                // (Offline: again tomorrow.)
                Ok(result) => {
                    let found = result.ok().flatten();
                    self.update.found = found.filter(|t| *t != self.settings.update_skipped);
                    self.update.looking = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => self.update.looking = None,
            }
        } else if self.settings.update_looked != update::today() {
            self.settings.update_looked = update::today();
            self.save_settings();
            self.update.looking = Some(update::look(ctx.clone()));
        }
        let Some(tag) = self.update.found.clone() else {
            return;
        };
        egui::Window::new("New version")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -56.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("MarkitPDF {} is out", tag.trim_start_matches('v')));
                    if ui.button("Download").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(update::page(&tag)));
                        self.update.found = None;
                    }
                    if ui.button("Skip").clicked() {
                        self.settings.update_skipped = tag.clone();
                        self.save_settings();
                        self.update.found = None;
                    }
                });
            });
    }
}
