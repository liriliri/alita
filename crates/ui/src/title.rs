//! The title of the window.
//!
//! The title follows the document: a window that is working on a file
//! says which file, and a window that is working on nothing says the name
//! of the program.
//!
//! The title belongs to the window and not to the engine: it says how the
//! work is being looked at, and not what the work is.

use super::AlitaApp;
use egui::Context;

/// The name the program is called.
const PROGRAM: &str = "Alita";

/// The title a window shows for a document.
///
/// The document is named by the name of its file and not by its whole
/// path: a title bar is not a place for a path.
pub fn window_title(document: Option<&str>) -> String {
    match document {
        Some(path) => {
            let name = std::path::Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string());
            format!("{name} \u{2014} {PROGRAM}")
        }
        None => PROGRAM.to_string(),
    }
}

impl AlitaApp {
    /// The title the window should have now.
    fn title(&self) -> String {
        window_title(self.session.document.as_deref())
    }

    /// Put the title of the window right, if it has gone wrong.
    ///
    /// The title is only written when it changes, because writing it asks
    /// the window system to redraw the title bar.
    pub(super) fn update_title(&mut self, ctx: &Context) {
        let title = self.title();
        if self.applied_title.as_deref() == Some(title.as_str()) {
            return;
        }
        self.applied_title = Some(title.clone());
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
}
