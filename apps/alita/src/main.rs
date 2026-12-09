//! The Alita desktop app.
//!
//! This binary owns the window and the GPU device. The scene is rendered by
//! the GPU crate into an offscreen texture, and egui draws that texture into
//! the viewport panel through a paint callback, so the picture never makes a
//! round trip through the CPU.
//!
//! Everything the app can do, it does through the engine's commands, so the
//! same actions are available from the command line.

use alita_gpu::Renderer;
use alita_theme::Appearance;
use alita_ui::{AlitaApp, Language};
use eframe::egui;

/// The app: the UI and the session it works on.
struct App {
    /// The UI and the session it works on.
    ui: AlitaApp,
}

impl App {
    /// A new app with no renderer yet: the device arrives with the creation
    /// context.
    fn new() -> Self {
        Self {
            ui: AlitaApp::new(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        alita_ui::handle_keys(&mut self.ui, &ctx);

        // The agent edits the file, so the window watches it and shows what
        // is in it now.
        self.ui.reload_if_changed();

        // The scene is rendered first, then the UI is drawn on top of it.
        self.ui.draw_in(ui);

        // The viewport keeps asking for frames, because the camera can be
        // moved at any time.
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

/// The appearance to start with, read from the command line.
///
/// The window follows the appearance of the system unless "--theme" says
/// otherwise, as in "--theme light" or "--theme=light". A name that is not
/// an appearance is reported and the appearance of the system is used.
/// The language is read the same way, with "--lang", so that the window
/// can be opened in Chinese from a script.
/// What the command line asks for.
struct Options {
    /// The appearance the window is drawn with.
    appearance: Appearance,
    /// The language the window is drawn in.
    language: Language,
    /// The model file to open.
    model: Option<String>,
}

/// The appearance a name stands for.
///
/// The names of the palettes are read as well, so that a command written
/// for the old names still works: the dark palette is the dark appearance
/// and the light one is the light appearance.
fn appearance_from_name(name: &str) -> Option<Appearance> {
    match name.to_ascii_lowercase().as_str() {
        "studio-dark" => Some(Appearance::Dark),
        "studio-light" => Some(Appearance::Light),
        _ => Appearance::from_name(name),
    }
}

/// Read the options from the command line.
///
/// The appearance and the language are read, and anything that is not an
/// option is taken to be the model file to open.
fn options_from_args() -> Options {
    let mut options = Options {
        appearance: Appearance::System,
        language: Language::System,
        model: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(name) = arg.strip_prefix("--theme=") {
            set_appearance(&mut options, name);
            continue;
        }
        if arg == "--theme" {
            if let Some(name) = args.next() {
                set_appearance(&mut options, &name);
            }
            continue;
        }
        if let Some(name) = arg.strip_prefix("--lang=") {
            set_language(&mut options, name);
            continue;
        }
        if arg == "--lang" {
            if let Some(name) = args.next() {
                set_language(&mut options, &name);
            }
            continue;
        }
        if arg.starts_with("--") {
            continue;
        }
        options.model = Some(arg);
    }
    options
}

/// Set the appearance from a name, and say so when the name is unknown.
fn set_appearance(options: &mut Options, name: &str) {
    match appearance_from_name(name) {
        Some(found) => options.appearance = found,
        None => eprintln!(
            "unknown appearance '{name}', using {}",
            options.appearance.name()
        ),
    }
}

/// Set the language from a name, and say so when the name is unknown.
fn set_language(options: &mut Options, name: &str) {
    match Language::from_name(name) {
        Some(found) => options.language = found,
        None => eprintln!(
            "unknown language '{name}', using {}",
            options.language.name()
        ),
    }
}

/// The window options.
///
/// The title of the window is the title of the document the command line
/// names, so that the window says what it is working on from the start.
fn native_options(settings: &Options) -> eframe::NativeOptions {
    let viewport = egui::ViewportBuilder::default()
        .with_title(alita_ui::window_title(settings.model.as_deref()))
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([900.0, 600.0]);
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

fn main() -> eframe::Result {
    env_logger::init();

    let settings = options_from_args();
    let options = native_options(&settings);
    eframe::run_native(
        "Alita",
        options,
        Box::new(|cc| {
            let mut app = App::new();
            app.ui.set_appearance(settings.appearance);
            app.ui.set_language(settings.language);

            // The model file the command line names is opened, so the window
            // shows the model the agent is working on.
            if let Some(path) = &settings.model {
                if !app
                    .ui
                    .run_command("file.open", &serde_json::json!({"path": path}))
                    && let Some(error) = &app.ui.last_error
                {
                    eprintln!("could not open {path}: {error}");
                } else {
                    // The camera is put where the model is, so it can be
                    // seen without hunting for it.
                    app.ui.run("viewport.frame");
                }
            }

            // egui owns the device, so the renderer uses it rather than
            // creating one of its own.
            if let Some(render_state) = cc.wgpu_render_state.as_ref() {
                let renderer = Renderer::with_device(
                    render_state.device.clone(),
                    render_state.queue.clone(),
                    render_state.target_format,
                    1280,
                    720,
                );
                app.ui.set_renderer(renderer);
            } else {
                log::warn!("no wgpu device: the viewport will stay empty");
            }

            Ok(Box::new(app))
        }),
    )
}
