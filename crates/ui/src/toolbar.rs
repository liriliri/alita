//! The toolbar along the top of the window.
//!
//! It holds the actions that work on the file itself: opening a model,
//! saving it, and putting the camera where the model can be seen. Every one
//! of them is a command of the engine, so the command line does the same
//! thing and the window changes nothing in the model itself.
//!
//! The buttons are pictures rather than words, the way they are in most
//! programs, and the picture says what the button does when the pointer is
//! held over it.
//!
//! The name of the file is not here: it is in the title of the window.
//!
//! The shading modes are not here: they sit in the corner of the viewport,
//! where Blender has them as well.

use super::icons::{self, Icon};
use super::AlitaApp;
use egui::{Rect, Ui, pos2, vec2};

/// The file extensions a model file has.
const MODEL_EXTENSIONS: &[&str] = &["glb", "gltf"];

impl AlitaApp {
    /// The toolbar along the top.
    ///
    /// It is drawn before the other panels, so the viewport takes what is
    /// left of the window.
    pub(super) fn top_panel(&mut self, ui: &mut Ui) {
        let tokens = self.theme.tokens();
        let text = self.text;
        egui::containers::Panel::top("toolbar")
            .resizable(false)
            .exact_size(38.0)
            .show(ui, |ui| {
                // The row is centred in the panel, so that the buttons are
                // not stuck to the top of it.
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(6.0);

                    let open = icons::button(ui, Icon::Open, true, &tokens)
                        .on_hover_text(text.open_model);
                    if open.clicked() {
                        self.open_dialog();
                    }

                    // Saving without a file to save into would fail, so the
                    // button says so instead.
                    let has_file = self.session.document.is_some();
                    let save = icons::button(ui, Icon::Save, has_file, &tokens)
                        .on_hover_text(text.save_model);
                    if save.clicked() {
                        self.save_model();
                    }

                    let save_as = icons::button(ui, Icon::SaveAs, true, &tokens)
                        .on_hover_text(text.save_model_as);
                    if save_as.clicked() {
                        self.save_as_dialog();
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    let frame = icons::button(ui, Icon::Frame, true, &tokens)
                        .on_hover_text(text.frame_model);
                    if frame.clicked() {
                        self.run("viewport.frame");
                    }
                });

                // The settings button stands at the right of the toolbar.
                let rect = ui.max_rect();
                let button = Rect::from_center_size(
                    pos2(rect.right() - 13.0, rect.center().y),
                    vec2(26.0, 26.0),
                );
                let id = ui.make_persistent_id("toolbar_settings");
                let settings = icons::button_at(ui, button, id, Icon::Gear, true, &tokens)
                    .on_hover_text(text.settings);
                if settings.clicked() {
                    self.settings_open = true;
                }
            });
    }

    /// Ask for a model file, and open it.
    fn open_dialog(&mut self) {
        let text = self.text;
        let Some(path) = rfd::FileDialog::new()
            .set_title(text.dialog_open)
            .add_filter(text.filter_model, MODEL_EXTENSIONS)
            .pick_file()
        else {
            // The dialog was closed, which is not an error.
            return;
        };
        self.open_model(&path);
    }

    /// Open a model file, and put the camera where it can be seen.
    ///
    /// A file that is not a model is refused by the command, and the reason
    /// is shown in the status bar.
    pub(crate) fn open_model(&mut self, path: &std::path::Path) -> bool {
        let path = path.to_string_lossy().to_string();
        if !self.run_command("file.open", &serde_json::json!({ "path": path })) {
            return false;
        }
        // The camera keeps the direction it had, but it moves back far
        // enough for the whole model to fit in the view.
        self.run("viewport.frame");
        true
    }

    /// Save the model back to the file it was opened from.
    fn save_model(&mut self) {
        self.run("file.save");
    }

    /// Ask where to save the model, and save it there.
    fn save_as_dialog(&mut self) {
        let text = self.text;
        let Some(path) = rfd::FileDialog::new()
            .set_title(text.dialog_save)
            .add_filter(text.filter_model, MODEL_EXTENSIONS)
            .set_file_name("model.glb")
            .save_file()
        else {
            return;
        };
        let path = path.to_string_lossy().to_string();
        self.run_command("file.save", &serde_json::json!({ "path": path }));
    }
}

/// Whether a path names a model file.
///
/// The window only opens model files, so a file of another kind dropped on
/// it is left alone.
pub(crate) fn is_model_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .is_some_and(|extension| MODEL_EXTENSIONS.contains(&extension.as_str()))
}
