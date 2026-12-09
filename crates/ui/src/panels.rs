//! The panels of the window: the tree and the inspector on the right.
//!
//! The panel is a stack of sections, and each section can be folded away,
//! so that a long report can be made short.

use super::theme::color;
use super::AlitaApp;
use egui::{CollapsingHeader, RichText, Ui};

impl AlitaApp {
    /// The panel on the right: the tree of objects above, and what is
    /// known about the scene below it.
    ///
    /// The panel has no rounded corners: it stands against the edge of the
    /// window, and a corner that is cut out of it would show the window
    /// behind it through the cut.
    ///
    /// Nothing in it changes the model, so nothing in it is a command.
    pub(super) fn right_panel(&mut self, ui: &mut Ui) {
        let tokens = self.theme.tokens();
        egui::containers::Panel::right("info_panel")
            .default_size(280.0)
            .frame(
                egui::Frame::new()
                    .fill(color(tokens.surface))
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    section(ui, "Scene", true, |ui| self.scene_tree(ui));
                    section(ui, "Selection", true, |ui| self.selection_details(ui));
                    section(ui, "View", true, |ui| self.view_details(ui));
                    section(ui, "Editing", false, |ui| self.edit_details(ui));
                    section(ui, "Overlays", false, |ui| self.overlay_details(ui));
                });
            });
    }
}

/// A section of the panel: a title, and what is under it.
///
/// The title folds the section away, so that a long panel can be made
/// short when only one part of it is of interest.
fn section(ui: &mut Ui, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    CollapsingHeader::new(RichText::new(title).strong().size(12.0))
        .default_open(open)
        .show_unindented(ui, add);
}
