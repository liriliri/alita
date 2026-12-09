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
use alita_theme::Theme;
use alita_ui::AlitaApp;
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

/// The theme to start with, read from the command line.
///
/// The window is drawn in the dark theme unless "--theme" says otherwise, as
/// in "--theme studio-light" or "--theme=studio-light". A name that is not a
/// theme is reported and the dark theme is used.
/// What the command line asks for.
struct Options {
    /// The palette the window is drawn with.
    theme: Theme,
    /// The model file to open.
    model: Option<String>,
}

/// Read the options from the command line.
///
/// The theme is read as before, and anything that is not an option is taken
/// to be the model file to open.
fn options_from_args() -> Options {
    let mut options = Options {
        theme: Theme::StudioDark,
        model: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let name = if let Some(name) = arg.strip_prefix("--theme=") {
            Some(name.to_string())
        } else if arg == "--theme" {
            args.next()
        } else {
            None
        };
        if let Some(name) = name {
            match Theme::from_name(&name) {
                Some(found) => options.theme = found,
                None => eprintln!(
                    "unknown theme '{name}', using {}",
                    options.theme.label()
                ),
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
            app.ui.set_theme(settings.theme);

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
