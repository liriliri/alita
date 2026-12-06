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

        // The scene is rendered first, then the UI is drawn on top of it.
        self.ui.draw_in(ui);

        // The viewport keeps asking for frames, because the camera can be
        // moved at any time.
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

/// The window options.
fn native_options() -> eframe::NativeOptions {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Alita")
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([900.0, 600.0]);
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

fn main() -> eframe::Result {
    env_logger::init();

    let options = native_options();
    eframe::run_native(
        "Alita",
        options,
        Box::new(|cc| {
            let mut app = App::new();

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
