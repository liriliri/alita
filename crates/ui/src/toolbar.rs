//! The toolbar along the top of the window.
//!
//! It holds the actions that work on the file itself: opening a model,
//! saving it, and putting the camera where the model can be seen. Every one
//! of them is a command of the engine, so the command line does the same
//! thing and the window changes nothing in the model itself.
//!
//! The shading modes are not here: they sit in the corner of the viewport,
//! where Blender has them as well.

use super::AlitaApp;
use egui::RichText;

/// The file extensions a model file has.
const MODEL_EXTENSIONS: &[&str] = &["glb", "gltf"];

impl AlitaApp {
    /// The toolbar along the top.
    ///
    /// It is drawn before the other panels, so the viewport takes what is
    /// left of the window.
    pub(super) fn top_panel(&mut self, ui: &mut egui::Ui) {
        egui::containers::Panel::top("toolbar")
            .resizable(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Open…").clicked() {
                        self.open_dialog();
                    }

                    // Saving without a file to save into would fail, so the
                    // button says so instead.
                    let has_file = self.session.document.is_some();
                    let save = ui.add_enabled(has_file, egui::Button::new("Save"));
                    if save.clicked() {
                        self.save_model();
                    }

                    if ui.button("Save As…").clicked() {
                        self.save_as_dialog();
                    }

                    ui.separator();

                    if ui.button("Frame").clicked() {
                        self.run("viewport.frame");
                    }

                    ui.separator();

                    // The file the window is working on, so it is clear
                    // what is being looked at.
                    match &self.session.document {
                        Some(path) => {
                            let path = std::path::Path::new(path);
                            let name = path
                                .file_name()
                                .map(|name| name.to_string_lossy().to_string())
                                .unwrap_or_else(|| path.to_string_lossy().to_string());
                            ui.label(RichText::new(name).small().weak())
                                .on_hover_text(path.to_string_lossy().to_string());
                        }
                        None => {
                            ui.label(RichText::new("no file").small().weak());
                        }
                    }
                });
            });
    }

    /// Ask for a model file, and open it.
    fn open_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open model")
            .add_filter("Model", MODEL_EXTENSIONS)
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
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save model")
            .add_filter("Model", MODEL_EXTENSIONS)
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
