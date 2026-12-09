//! The panels of the window: the sidebar on the right.
//!
//! The sidebar is a column of sections, and every one of them is shown.
//! Nothing in it changes the model, so nothing in it is a command.

use super::sidebar::{self, Section};
use super::text::Text;
use super::AlitaApp;
use egui::Ui;

/// The sections of the sidebar, in the order they stand in.
///
/// The names of them are the words of the language the window is drawn in,
/// so the sections are built for every frame and not once and for all.
fn sections(text: &Text) -> [Section<AlitaApp>; 5] {
    [
        Section {
            title: text.section_scene,
            body: AlitaApp::scene_tree,
        },
        Section {
            title: text.section_selection,
            body: AlitaApp::selection_details,
        },
        Section {
            title: text.section_view,
            body: AlitaApp::view_details,
        },
        Section {
            title: text.section_editing,
            body: AlitaApp::edit_details,
        },
        Section {
            title: text.section_overlays,
            body: AlitaApp::overlay_details,
        },
    ]
}

impl AlitaApp {
    /// The sidebar on the right: the column of sections.
    ///
    /// The panel has no rounded corners: it stands against the edge of the
    /// window, and a corner that is cut out of it would show the window
    /// behind it through the cut.
    ///
    /// Nothing in it changes the model, so nothing in it is a command.
    pub(super) fn right_panel(&mut self, ui: &mut Ui) {
        let tokens = self.theme.tokens();
        let width = self.sidebar_width;
        let text = self.text;
        let sections = sections(text);
        // The width comes back from the sidebar, because the edge of the
        // column can be pulled.
        let width = sidebar::sidebar(ui, width, &sections, &tokens, self);
        self.sidebar_width = width;
    }
}
