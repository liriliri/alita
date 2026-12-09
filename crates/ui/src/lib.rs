//! The egui shell: the window, the information panel and the viewport.
//!
//! L6. This crate draws the app. It owns no modelling logic of its own: every
//! action it offers is a command from the engine, dispatched by id. The UI is
//! one client of the engine, and the CLI is another.
//!
//! # The window
//!
//! The window is a viewport, a panel of information beside it, and a status
//! bar below it.
//!
//! Nothing in the window changes the scene. The app is driven by an agent,
//! so the window shows what the scene holds and the commands change it.
//! A human can still turn the camera around, because that is a view of the
//! scene and not a change to it; everything that changes the model is
//! reached through a command, which the command line dispatches as well.
//!
//! # The canvas
//!
//! The viewport is the canvas: the scene, drawn by the GPU crate into a
//! texture, and the layers drawn over it, built by the canvas crate. The
//! picture is shown through egui's paint callback, so it never makes a round
//! trip through the CPU.

use alita_canvas::{Canvas, CanvasState};
use alita_compose::{Camera, CanvasPlan, RenderPlan};
use alita_engine::{Registry, Session, dispatch};
use alita_gpu::Renderer;
use alita_theme::{Appearance, Theme};
use egui::{Context, Key, Vec2};
use text::Text;
use std::sync::{Arc, Mutex};

pub mod theme;
mod ellipse;
mod icons;
mod inspector;
mod language;
mod panels;
mod plan;
mod settings;
mod shading;
mod sidebar;
mod status_bar;
mod text;
mod title;
mod toolbar;
mod tree;
mod viewport;

use plan::PlanCache;

pub use language::Language;
pub use title::window_title;
pub use viewport::viewport_size;

/// How often the language of the machine is asked for again.
///
/// The machine may change its language while the window is open, and the
/// question is asked of the system, so it is not asked every frame.
const SYSTEM_LANGUAGE_CHECK: std::time::Duration = std::time::Duration::from_secs(1);

/// The state the UI keeps between frames.
pub struct AlitaApp {
    /// The session the UI works on.
    pub session: Session,
    /// The command registry.
    pub registry: Registry,
    /// The last error a command reported.
    pub last_error: Option<String>,
    /// What the user is dragging in the viewport.
    drag: Option<Drag>,
    /// The canvas: the layers drawn over the scene.
    canvas: Canvas,
    /// How wide the column of sections of the sidebar is.
    ///
    /// It is a thing about the window and not about the model, so it
    /// lives here and not in the session.
    sidebar_width: f32,
    /// The appearance the window is drawn with.
    ///
    /// It is a thing about the window and not about the model, so it
    /// lives here and not in the session.
    appearance: Appearance,
    /// The palette the appearance is right now.
    theme: Theme,
    /// Whether the settings window is open.
    settings_open: bool,
    /// The language the window is drawn in.
    ///
    /// It is a thing about the window and not about the model, so it
    /// lives here and not in the session.
    language: Language,
    /// The language of the machine the window runs on.
    ///
    /// It is asked of the system now and then, because the machine may
    /// change its language while the window is open.
    system_language: Language,
    /// When the language of the machine was last asked for.
    last_language_check: std::time::Instant,
    /// The words the window says.
    ///
    /// The table is a static one, so holding it costs nothing.
    text: &'static Text,
    /// The theme that was last written into the egui context.
    ///
    /// The styles are only written when the theme changes, because writing
    /// them marks the whole window as needing a repaint.
    applied_theme: Option<Theme>,
    /// The title the window was last given.
    ///
    /// The title follows the document, and it is only written when it
    /// changes, because writing it asks for a redraw of the title bar.
    applied_title: Option<String>,
    /// The renderer that draws the scene. It is shared with the paint
    /// callback, which runs while egui's render pass is open.
    renderer: Arc<Mutex<Option<Renderer>>>,
    /// The size of the viewport in pixels, from the last frame.
    viewport: [u32; 2],
    /// The rect the viewport panel occupied, from the last frame.
    viewport_rect: egui::Rect,
    /// The plan of the last frame.
    ///
    /// It is kept while the model, the selection, the shading and the theme
    /// are the same, so that turning the camera does not build the model
    /// all over again.
    plan_cache: PlanCache,
    /// The canvas plan of the last frame.
    canvas_plan: CanvasPlan,
    /// When the document on disk was last changed, as it was when it was
    /// read.
    document_stamp: Option<u128>,
    /// When the document on disk was last looked at.
    last_check: std::time::Instant,
}

impl Default for AlitaApp {
    fn default() -> Self {
        Self::new()
    }
}

impl AlitaApp {
    /// A new app with the default scene.
    pub fn new() -> Self {
        let system_language = Language::system();
        Self {
            session: Session::new(),
            registry: alita_engine::registry(),
            last_error: None,
            drag: None,
            canvas: Canvas::new(),
            sidebar_width: sidebar::COLUMN,
            appearance: Appearance::System,
            theme: Theme::StudioDark,
            settings_open: false,
            language: Language::System,
            system_language,
            last_language_check: std::time::Instant::now(),
            text: Text::for_language(system_language),
            applied_theme: None,
            applied_title: None,
            renderer: Arc::new(Mutex::new(None)),
            viewport: [1280, 720],
            viewport_rect: egui::Rect::NOTHING,
            plan_cache: PlanCache::new(),
            canvas_plan: CanvasPlan::new([1280, 720]),
            document_stamp: None,
            last_check: std::time::Instant::now(),
        }
    }

    /// A new app with a given session.
    pub fn with_session(session: Session) -> Self {
        Self {
            session,
            ..Self::new()
        }
    }

    /// Draw the window in another appearance.
    ///
    /// The change takes effect on the next frame.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
    }

    /// Draw the window in another language.
    ///
    /// The change takes effect on the next frame.
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// Give the app the renderer it should draw the scene with.
    ///
    /// The renderer is shared with the paint callback, so the picture the
    /// viewport shows is the one the renderer produced.
    pub fn set_renderer(&mut self, renderer: Renderer) {
        if let Ok(mut guard) = self.renderer.lock() {
            *guard = Some(renderer);
        }
    }

    /// Whether the app has a renderer and can draw the scene.
    pub fn has_renderer(&self) -> bool {
        self.renderer.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    /// Run a command, and remember any error it reports.
    pub fn run_command(&mut self, id: &str, args: &serde_json::Value) -> bool {
        match dispatch(&mut self.session, &self.registry, id, args) {
            Ok(_) => {
                self.last_error = None;
                // The file on disk is now what the session holds, so the
                // window must not think it has changed underneath.
                if id == "file.open" || id == "file.save" || id == "file.reload" {
                    self.document_stamp = self
                        .session
                        .document
                        .as_deref()
                        .and_then(modified_stamp);
                }
                true
            }
            Err(e) => {
                self.last_error = Some(e.to_string());
                false
            }
        }
    }

    /// Run a command with no arguments.
    pub fn run(&mut self, id: &str) -> bool {
        self.run_command(id, &serde_json::Value::Null)
    }

    /// The camera, as the viewport sees it.
    pub fn camera(&self) -> Camera {
        self.session.camera
    }

    /// The scene, turned into something drawable.
    ///
    /// The background comes from the theme, so the scene sits in the colour
    /// the palette asks for.
    pub fn plan(&mut self, viewport: [u32; 2]) -> &RenderPlan {
        let scene = &self.session.scene;
        let camera = self.session.camera;
        let selection = &self.session.selection;
        let shading = self.session.shading;
        let theme = self.theme;
        self.plan_cache
            .plan(scene, camera, viewport, selection, shading, theme)
    }

    /// The canvas, built for a frame.
    ///
    /// The canvas holds the layers that are drawn over the scene: the grid,
    /// the axes, the cursor and the outline of the selection.
    pub fn build_canvas(&mut self, viewport: [u32; 2]) -> CanvasPlan {
        let tokens = self.theme.tokens();
        let state = CanvasState {
            scene: &self.session.scene,
            camera: &self.session.camera,
            viewport,
            selection: &self.session.selection,
            tokens: &tokens,
            flags: self.session.overlays,
            edit: self.session.edit.as_ref(),
            shading: self.session.shading,
        };
        self.canvas.build(&state)
    }

    /// The plan of the last frame.
    pub fn last_plan(&self) -> &RenderPlan {
        &self.plan_cache.plan
    }

    /// The canvas plan of the last frame.
    pub fn last_canvas_plan(&self) -> &CanvasPlan {
        &self.canvas_plan
    }

    /// Reload the document if the file on disk has changed.
    ///
    /// The app is driven by an agent, and the agent edits the file itself,
    /// so the window watches the file and shows what is in it now. The
    /// check is done now and then, because it touches the disk.
    pub fn reload_if_changed(&mut self) -> bool {
        if self.last_check.elapsed() < std::time::Duration::from_millis(500) {
            return false;
        }
        self.last_check = std::time::Instant::now();

        let Some(path) = self.session.document.clone() else {
            return false;
        };
        let Some(stamp) = modified_stamp(&path) else {
            return false;
        };
        if self.document_stamp == Some(stamp) {
            return false;
        }
        self.document_stamp = Some(stamp);
        // The file is the document, so the model that is on the screen is
        // read again. The history is kept: the change can be undone like
        // any other.
        self.run_command("file.reload", &serde_json::json!({"path": path}))
    }

    /// The egui view of the whole window.
    ///
    /// The root Ui covers the whole window, and the panels are laid out on top
    /// of it. The central panel has to come last, so it takes what is left.
    pub fn ui(&mut self, ctx: &Context) {
        ctx.root_ui(|ui| {
            self.panels(ui);
        });
    }

    /// The panels, drawn into the root Ui.
    pub fn panels(&mut self, ui: &mut egui::Ui) {
        // The words are worked out here, so that every way of drawing the
        // window says the same thing in the same language.
        self.resolve_words();

        // The theme is written here, so every way of drawing the window
        // draws it in the same palette.
        self.apply_theme(ui.ctx());

        // The title of the window follows the document.
        self.update_title(ui.ctx());

        // A model file dropped on the window is opened, which is the same
        // thing the Open button does.
        let dropped = ui.ctx().input(|input| input.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path();
            if toolbar::is_model_file(path) {
                self.open_model(path);
            }
        }

        // The settings are drawn first, so that the window behind them
        // knows that they are open and does not answer a click.
        self.settings(ui.ctx());

        self.top_panel(ui);
        self.bottom_panel(ui);
        self.right_panel(ui);
        self.central_panel(ui);
    }

    /// Draw one frame: render the scene, then draw the UI.
    ///
    /// The scene is rendered before the UI, because the viewport panel shows
    /// the picture the renderer produced. The size of the picture comes from
    /// the last frame, so the first frame is drawn at the default size and
    /// every frame after that at the size of the viewport.
    pub fn draw(&mut self, ctx: &Context) {
        self.resolve_theme(ctx);
        self.render_scene();
        self.ui(ctx);
    }

    /// Draw one frame into a Ui that the caller already has.
    ///
    /// This is the path eframe uses: the root Ui is handed to the app, so the
    /// panels are laid out inside it.
    pub fn draw_in(&mut self, ui: &mut egui::Ui) {
        self.resolve_theme(ui.ctx());
        self.render_scene();
        self.panels(ui);
    }

    /// Work out the words the window is said in, and keep them.
    ///
    /// It is worked out again every frame, so that a language that is
    /// changed in the settings is spoken at once. The language of the
    /// machine is asked for now and then, because the machine may change
    /// its language while the window is open.
    fn resolve_words(&mut self) {
        if self.language == Language::System
            && self.last_language_check.elapsed() >= SYSTEM_LANGUAGE_CHECK
        {
            self.last_language_check = std::time::Instant::now();
            self.system_language = Language::system();
        }
        let language = self.language.resolve(self.system_language);
        self.text = Text::for_language(language);
    }

    /// Work out the palette the appearance is, and keep it.
    ///
    /// It is worked out again every frame, because the appearance of the
    /// machine can change while the window is open.
    fn resolve_theme(&mut self, ctx: &Context) {
        let system_dark = ctx.system_theme() != Some(egui::Theme::Light);
        self.theme = self.appearance.theme(system_dark);
    }

    /// Write the theme into the egui context, if it has changed.
    fn apply_theme(&mut self, ctx: &Context) {
        if self.applied_theme == Some(self.theme) {
            return;
        }
        theme::apply(ctx, self.theme);
        self.applied_theme = Some(self.theme);
    }

    /// Render the scene and the canvas into the offscreen texture.
    fn render_scene(&mut self) {
        // The plans are built before the renderer is locked, because
        // building them needs the whole app and the lock borrows part of it.
        let canvas = self.build_canvas(self.viewport);
        self.canvas_plan = canvas;
        let renderer = self.renderer.clone();

        let scene = &self.session.scene;
        let camera = self.session.camera;
        let selection = &self.session.selection;
        let shading = self.session.shading;
        let theme = self.theme;
        let plan = self
            .plan_cache
            .plan(scene, camera, self.viewport, selection, shading, theme);

        let Ok(mut guard) = renderer.lock() else {
            return;
        };
        let Some(renderer) = guard.as_mut() else {
            return;
        };
        renderer.prepare_frame(plan, &self.canvas_plan);
    }
}

/// A drag in the viewport.
#[derive(Clone, Copy, Debug)]
struct Drag {
    /// The camera's yaw when the drag began.
    start_yaw: f32,
    /// The camera's pitch when the drag began.
    start_pitch: f32,
    /// How far the pointer has travelled since the drag began, in pixels.
    travel: Vec2,
}

/// When a file was last changed, in nanoseconds since the epoch.
fn modified_stamp(path: &str) -> Option<u128> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|since| since.as_nanos())
}

/// The keyboard shortcuts the window handles.
pub fn handle_keys(app: &mut AlitaApp, ctx: &Context) {
    let frame = ctx.input(|i| i.key_pressed(Key::F));

    // Framing the selection moves the camera, which is a view of the scene
    // and not a change to it.
    if frame {
        app.run("viewport.focus");
    }
}
