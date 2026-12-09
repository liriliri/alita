//! The line along the bottom of the window.
//!
//! It says what the app is working on and how far the history has gone,
//! and it says so quietly, because it is a note and not a heading.

use super::text::fill;
use super::AlitaApp;
use egui::{RichText, Ui};

impl AlitaApp {
    /// The status bar along the bottom.
    pub(super) fn bottom_panel(&mut self, ui: &mut Ui) {
        let text = self.text;
        egui::containers::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let summary = self.session.summary();
                let document = self
                    .session
                    .document
                    .as_deref()
                    .map(|path| {
                        std::path::Path::new(path)
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.to_string())
                    })
                    .unwrap_or_else(|| text.no_file.to_string());

                ui.label(RichText::new(document).small());
                ui.label(
                    RichText::new(fill(
                        text.summary,
                        &[
                            &summary.node_count.to_string(),
                            &summary.selection.len().to_string(),
                            &summary.undo_depth.to_string(),
                            text.palette(self.theme),
                        ],
                    ))
                    .small()
                    .weak(),
                );

                if let Some(error) = &self.last_error {
                    ui.separator();
                    ui.label(
                        RichText::new(error)
                            .small()
                            .color(egui::Color32::from_rgb(255, 120, 120)),
                    );
                }
            });
        });
    }
}
