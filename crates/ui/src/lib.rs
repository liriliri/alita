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
use alita_compose::{Camera, CanvasPlan, RenderPlan, Shading, ShadingMode, compose};
use alita_engine::{Registry, Session, dispatch};
use alita_geom::{Vec3, spherical_angles};
use alita_gpu::Renderer;
use alita_scene::{EditMode, NodeId};
use alita_theme::Theme;
use egui::{Context, Key, RichText, Vec2};
use std::sync::{Arc, Mutex};

/// How much one notch of the wheel changes the size of the model.
///
/// Blender makes the model a fifth bigger for every notch of the wheel, and
/// a sixth smaller for every notch the other way, which is the same step
/// seen from the other side.
const WHEEL_ZOOM_STEP: f32 = 1.2;

/// How far a trackpad has to move to count as one notch of a wheel.
const POINTS_PER_NOTCH: f32 = 100.0;

pub mod theme;
mod shading;
mod toolbar;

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
    /// The palette the window is drawn with.
    theme: Theme,
    /// The theme that was last written into the egui context.
    ///
    /// The styles are only written when the theme changes, because writing
    /// them marks the whole window as needing a repaint.
    applied_theme: Option<Theme>,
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

/// Draws the rendered scene into egui's render pass.
struct ViewportCallback {
    /// The renderer holding the finished picture.
    renderer: Arc<Mutex<Option<Renderer>>>,
}

impl egui_wgpu::CallbackTrait for ViewportCallback {
    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        let Ok(mut guard) = self.renderer.lock() else {
            return;
        };
        if let Some(renderer) = guard.as_mut() {
            renderer.blit(pass);
        }
    }
}

/// What the picture of the last frame was built from.
///
/// The picture is built again when one of these changes, and not when the
/// camera moves: the camera is in the picture, but the model is not.
#[derive(Clone, PartialEq)]
struct PlanKey {
    revision: u64,
    selection: Vec<NodeId>,
    shading: ShadingMode,
    theme: Theme,
    viewport: [u32; 2],
}

/// The picture of the last frame, and what it was built from.
///
/// The picture is kept while the model, the selection, the shading and the
/// theme are the same, so that turning the camera does not build the model
/// all over again.
struct PlanCache {
    key: Option<PlanKey>,
    plan: RenderPlan,
}

impl PlanCache {
    /// An empty cache.
    fn new() -> Self {
        Self {
            key: None,
            plan: RenderPlan::default(),
        }
    }

    /// The plan for the scene, built again only when it has to be.
    fn plan(
        &mut self,
        scene: &alita_scene::Scene,
        camera: alita_compose::Camera,
        viewport: [u32; 2],
        selection: &[NodeId],
        shading: ShadingMode,
        theme: Theme,
    ) -> &RenderPlan {
        let key = PlanKey {
            revision: scene.revision(),
            selection: selection.to_vec(),
            shading,
            theme,
            viewport,
        };
        if self.key.as_ref() == Some(&key) {
            // The camera may have moved: the model has not.
            self.plan.camera = camera;
            return &self.plan;
        }

        let tokens = theme.tokens();
        self.plan = compose(
            scene,
            camera,
            viewport,
            selection,
            Shading {
                mode: shading,
                background: tokens.viewport_background.normalized(),
                wireframe: tokens.wireframe.normalized(),
                selected: tokens.selection.normalized(),
            },
        );
        self.key = Some(key);
        &self.plan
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

impl Default for AlitaApp {
    fn default() -> Self {
        Self::new()
    }
}

impl AlitaApp {
    /// A new app with the default scene.
    pub fn new() -> Self {
        Self {
            session: Session::new(),
            registry: alita_engine::registry(),
            last_error: None,
            drag: None,
            canvas: Canvas::new(),
            theme: Theme::StudioDark,
            applied_theme: None,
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

    /// The palette the window is drawn with.
    pub fn theme(&self) -> Theme {
        self.theme
    }

    /// Draw the window in another palette.
    ///
    /// The change takes effect on the next frame.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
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
        // The theme is written here, so every way of drawing the window
        // draws it in the same palette.
        self.apply_theme(ui.ctx());

        // A model file dropped on the window is opened, which is the same
        // thing the Open button does.
        let dropped = ui.ctx().input(|input| input.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path();
            if toolbar::is_model_file(path) {
                self.open_model(path);
            }
        }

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
        self.render_scene();
        self.ui(ctx);
    }

    /// Draw one frame into a Ui that the caller already has.
    ///
    /// This is the path eframe uses: the root Ui is handed to the app, so the
    /// panels are laid out inside it.
    pub fn draw_in(&mut self, ui: &mut egui::Ui) {
        self.render_scene();
        self.panels(ui);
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

    /// The status bar along the bottom.
    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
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
                    .unwrap_or_else(|| "no file".to_string());
                ui.label(
                    RichText::new(format!(
                        "{document} · {} objects · {} selected · undo {} · {}",
                        summary.node_count,
                        summary.selection.len(),
                        summary.undo_depth,
                        self.theme.label()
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

    /// The information panel on the right.
    ///
    /// It reports what the app knows: the scene, what is selected, where the
    /// camera is and which overlays are on. Nothing in it changes the model,
    /// so nothing in it is a command.
    fn right_panel(&mut self, ui: &mut egui::Ui) {
        egui::containers::Panel::right("info_panel")
            .default_size(260.0)
            .show(ui, |ui| {
                ui.heading("Scene");
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let roots = self.session.scene.roots().to_vec();
                    for root in roots {
                        self.scene_node(ui, root, 0);
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.heading("Selection");
                    ui.separator();
                    self.selection_details(ui);
                });
            });
    }

    /// One row of the scene list.
    fn scene_node(&mut self, ui: &mut egui::Ui, id: NodeId, depth: usize) {
        // The node's data is copied out before the row is drawn, so the borrow
        // of the scene does not clash with anything else.
        let Some((name, has_children, visible)) = self
            .session
            .scene
            .node(id)
            .map(|n| (n.name.clone(), !n.children.is_empty(), n.visible))
        else {
            return;
        };
        let selected = self.session.selection.contains(&id);

        // The depth is shown by indenting the label itself. A grid has no
        // space to add, so the indent goes into the label's text.
        let indent = "    ".repeat(depth);
        let mut label = RichText::new(format!("{indent}{name}"));
        if selected {
            label = label.color(egui::Color32::from_rgb(120, 180, 255));
        }
        if !visible {
            label = label.weak();
        }
        ui.label(label);

        if has_children {
            let children = self.session.scene.node(id).unwrap().children.clone();
            for child in children {
                self.scene_node(ui, child, depth + 1);
            }
        }
    }

    /// What is selected, and where it is.
    fn selection_details(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.session.selection.first().copied() else {
            ui.label("Nothing is selected.");
            return;
        };
        let Some((name, transform, material)) = self
            .session
            .scene
            .node(id)
            .map(|n| (n.name.clone(), n.transform, n.material().clone()))
        else {
            return;
        };
        let (rx, ry, rz) = transform.rotation.to_euler(glam::EulerRot::XYZ);

        ui.label(RichText::new(name).strong());
        ui.add_space(4.0);

        egui::Grid::new("selection_transform")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                ui.label("Position");
                ui.label(format!(
                    "{:.2}, {:.2}, {:.2}",
                    transform.translation.x, transform.translation.y, transform.translation.z
                ));
                ui.end_row();

                ui.label("Rotation");
                ui.label(format!(
                    "{:.0}°, {:.0}°, {:.0}°",
                    rx.to_degrees(),
                    ry.to_degrees(),
                    rz.to_degrees()
                ));
                ui.end_row();

                ui.label("Scale");
                ui.label(format!(
                    "{:.2}, {:.2}, {:.2}",
                    transform.scale.x, transform.scale.y, transform.scale.z
                ));
                ui.end_row();

                ui.label("Colour");
                ui.label(format!(
                    "{:.2}, {:.2}, {:.2}",
                    material.base_color[0], material.base_color[1], material.base_color[2]
                ));
                ui.end_row();

                ui.label("Picture");
                ui.label(picture_of(&material.base_color_texture));
                ui.end_row();

                ui.label("Roughness picture");
                ui.label(picture_of(&material.metallic_roughness_texture));
                ui.end_row();

                ui.label("Normal picture");
                ui.label(picture_of(&material.normal_texture));
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("View").strong());
        egui::Grid::new("view_info")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                let camera = self.session.camera;
                ui.label("Camera");
                ui.label(format!(
                    "{:.1}, {:.1}, {:.1}",
                    camera.position.x, camera.position.y, camera.position.z
                ));
                ui.end_row();

                ui.label("Viewport");
                ui.label(format!("{} x {}", self.viewport[0], self.viewport[1]));
                ui.end_row();

                ui.label("Renderer");
                ui.label(if self.has_renderer() {
                    "ready"
                } else {
                    "starting"
                });
                ui.end_row();

                ui.label("Shading");
                ui.label(self.session.shading.label());
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("Editing").strong());
        egui::Grid::new("edit_info")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                ui.label("Mode");
                ui.label(match self.session.mode {
                    EditMode::Object => "object",
                    EditMode::Edit => "edit",
                });
                ui.end_row();

                if let Some(edit) = &self.session.edit {
                    let name = self
                        .session
                        .scene
                        .node(edit.node)
                        .map(|n| n.name.clone())
                        .unwrap_or_else(|| "gone".to_string());
                    ui.label("Object");
                    ui.label(name);
                    ui.end_row();

                    ui.label("Selected");
                    ui.label(format!(
                        "{} vertices, {} edges, {} faces",
                        edit.selection.vertices.len(),
                        edit.selection.edges.len(),
                        edit.selection.faces.len()
                    ));
                    ui.end_row();
                }
            });

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("Overlays").strong());
        let overlays = self.session.overlays;
        egui::Grid::new("overlay_flags")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                for (name, on) in [
                    ("grid", overlays.grid),
                    ("axes", overlays.axes),
                    ("cursor", overlays.cursor),
                    ("selection", overlays.selection),
                    ("edit", overlays.edit),
                ] {
                    ui.label(name);
                    ui.label(if on { "on" } else { "off" });
                    ui.end_row();
                }
            });
    }

    /// The viewport in the middle.
    ///
    /// The 3D picture is drawn by the GPU crate into a texture; this panel
    /// shows that texture through a paint callback, so the picture never makes
    /// a round trip through the CPU.
    ///
    /// The panel has no frame, so the picture comes right up to the edges of
    /// the area the other panels leave: there is no padding around it.
    fn central_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();

            // The picture is drawn at the size of the viewport in pixels.
            let pixels_per_point = ui.ctx().pixels_per_point();
            let width = (rect.width() * pixels_per_point).round() as u32;
            let height = (rect.height() * pixels_per_point).round() as u32;
            if width > 0 && height > 0 {
                self.viewport = [width, height];
            }
            self.viewport_rect = rect;

            // The area behind the picture is painted in the colour of the
            // panels, so the window does not show through it.
            ui.painter()
                .rect_filled(rect, 0.0, ui.visuals().panel_fill);

            if self.has_renderer() {
                // The callback draws the finished picture into egui's pass.
                let callback = egui_wgpu::Callback::new_paint_callback(
                    rect,
                    ViewportCallback {
                        renderer: Arc::clone(&self.renderer),
                    },
                );
                ui.painter().add(egui::Shape::Callback(callback));
            } else {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Starting the renderer…",
                    egui::FontId::proportional(16.0),
                    ui.visuals().weak_text_color(),
                );
            }

            // The pointer turns the camera around. That is a view of the
            // scene, not a change to it.
            let response = ui.interact(
                rect,
                ui.scope_id().with("viewport"),
                egui::Sense::click_and_drag(),
            );
            self.handle_viewport_input(response, ui.ctx());

            // The shading buttons, in the corner of the viewport, the way
            // Blender has them in the corner of its viewport.
            let tokens = self.theme.tokens();
            if let Some(mode) = shading::buttons(ui, rect, self.session.shading, &tokens) {
                self.set_shading(mode);
            }

            // The wheel zooms the view in, towards the point under the
            // pointer.
            self.handle_scroll(ui.ctx());
        });
    }

    /// What the pointer does in the viewport.
    fn handle_viewport_input(&mut self, response: egui::Response, ctx: &egui::Context) {
        // The right button drags the canvas. The pointer has to be over
        // the viewport for that, because the button is held down wherever
        // the pointer goes.
        let panning = ctx.input(|input| {
            input.pointer.button_down(egui::PointerButton::Secondary)
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| response.rect.contains(pos))
        });
        if panning {
            // A drag that begins on the shading buttons is not a slide of
            // the canvas.
            if self.over_shading_buttons(ctx) {
                return;
            }
            let delta = ctx.input(|input| input.pointer.delta());
            self.pan(delta);
            return;
        }

        if response.drag_started() {
            // A drag that begins on the shading buttons is not a turn of
            // the model.
            if self.over_shading_buttons(ctx) {
                return;
            }

            // The orbit starts from the camera's current angles, so the
            // camera turns at a steady speed however far it has already
            // turned.
            let camera = self.session.camera;
            let offset = camera.position - camera.target;
            let (yaw, pitch) = spherical_angles(offset);
            self.drag = Some(Drag {
                start_yaw: yaw,
                start_pitch: pitch,
                travel: Vec2::ZERO,
            });
        }

        let mut orbit: Option<(f32, f32)> = None;
        if response.dragged()
            && let Some(state) = self.drag.as_mut()
        {
            // The angle comes from where the drag began, so the camera turns
            // at the same speed however far it has already turned.
            state.travel += response.drag_delta();
            orbit = Some(orbit_angles(state.start_yaw, state.start_pitch, state.travel));
        }
        if let Some((yaw, pitch)) = orbit {
            // The drag is a command, so the command line turns the view the
            // same way the pointer does.
            self.run_command(
                "viewport.orbit",
                &serde_json::json!({
                    "yaw": yaw.to_degrees(),
                    "pitch": pitch.to_degrees(),
                }),
            );
        }

        if response.drag_stopped() {
            self.drag = None;
        }

        // A click picks what is under the pointer. A drag is not a click,
        // so turning the model does not select anything.
        if response.clicked() {
            self.pick_at(ctx);
        }
    }

    /// Select what is under the pointer.
    ///
    /// A click on an object selects it, and a click on nothing clears the
    /// selection. Ctrl turns the object on and off, and Shift adds to the
    /// selection, the way Blender does it.
    fn pick_at(&mut self, ctx: &Context) {
        // The shading buttons sit in the corner of the viewport, and a
        // click on one of them is not a click on the scene.
        if self.over_shading_buttons(ctx) {
            return;
        }
        let Some(pointer) = ctx.input(|input| input.pointer.interact_pos()) else {
            return;
        };
        let Some(ray) = self.ray_through(pointer) else {
            return;
        };

        let (ctrl, shift) = ctx.input(|input| (input.modifiers.ctrl, input.modifiers.shift));
        let mode = if ctrl {
            "toggle"
        } else if shift {
            "add"
        } else {
            "replace"
        };
        self.run_command(
            "selection.pick",
            &serde_json::json!({
                "ray": {
                    "origin": ray.origin.to_array(),
                    "direction": ray.direction.to_array(),
                },
                "mode": mode,
            }),
        );
    }

    /// The ray from the camera through a point of the viewport.
    fn ray_through(&self, pointer: egui::Pos2) -> Option<alita_geom::Ray> {
        let rect = self.viewport_rect;
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let centre = rect.center();
        let across = (pointer.x - centre.x) / (rect.width() * 0.5);
        let up_down = -(pointer.y - centre.y) / (rect.height() * 0.5);
        let aspect = rect.width() / rect.height();
        Some(self.session.camera.ray_through(across, up_down, aspect))
    }

    /// Whether the pointer is over the shading buttons.
    fn over_shading_buttons(&self, ctx: &Context) -> bool {
        ctx.input(|input| input.pointer.interact_pos())
            .is_some_and(|pos| shading::corner(self.viewport_rect).contains(pos))
    }

    /// What the wheel does in the viewport.
    ///
    /// It zooms the view in, towards the point under the pointer, so that
    /// point stays where it is on the screen.
    fn handle_scroll(&mut self, ctx: &egui::Context) {
        let notches = wheel_notches(ctx);
        if notches == 0.0 {
            return;
        }
        let Some(pointer) = ctx.input(|input| input.pointer.interact_pos()) else {
            return;
        };
        if !self.viewport_rect.contains(pointer) {
            return;
        }
        // The wheel up makes the model bigger, and the wheel down makes it
        // smaller by the same step.
        let factor = if notches > 0.0 {
            WHEEL_ZOOM_STEP.powf(notches)
        } else {
            (1.0 / WHEEL_ZOOM_STEP).powf(-notches)
        };
        let pivot = self.point_under_pointer(pointer);
        self.run_command(
            "viewport.zoom",
            &serde_json::json!({ "factor": factor, "pivot": pivot.to_array() }),
        );
    }

    /// The point of the scene under the pointer.
    ///
    /// It lies on the plane through the point the camera looks at, so it is
    /// the point of the model the pointer is on.
    fn point_under_pointer(&self, pointer: egui::Pos2) -> Vec3 {
        let camera = self.session.camera;
        let rect = self.viewport_rect;
        let distance = camera.position.distance(camera.target);
        let (forward, right, up) = camera_basis(&camera);

        // How far the pointer is from the middle of the view, as a number
        // that grows to the right and upwards.
        let centre = rect.center();
        let across = (pointer.x - centre.x) / (rect.width() * 0.5).max(1.0);
        let up_down = -(pointer.y - centre.y) / (rect.height() * 0.5).max(1.0);

        // How much of the world one point of the screen covers, at the
        // distance the camera stands at.
        let half = (camera.fov_y * 0.5).tan() * distance;
        let aspect = rect.width() / rect.height().max(1.0);

        camera.position
            + forward * distance
            + right * (across * half * aspect)
            + up * (up_down * half)
    }

    /// Slide the canvas under the pointer.
    ///
    /// The camera and the point it looks at move together, so the scene
    /// slides sideways over the view without the view turning.
    fn pan(&mut self, delta: egui::Vec2) {
        if delta.x == 0.0 && delta.y == 0.0 {
            return;
        }
        let camera = self.session.camera;
        let distance = camera.position.distance(camera.target);
        let height = self.viewport_rect.height().max(1.0);
        // How much of the world one point of the mouse covers, at the
        // distance the camera stands at.
        let units = 2.0 * distance * (camera.fov_y * 0.5).tan() / height;

        let (_, right, up) = camera_basis(&camera);

        // The canvas follows the mouse: dragging to the right moves the
        // scene to the right, so the camera moves to the left.
        let offset = right * (-delta.x * units) + up * (delta.y * units);
        self.run_command("viewport.pan", &serde_json::json!({ "offset": offset.to_array() }));
    }
}

/// The directions the camera looks in: into the screen, to the right of it
/// and up it.
fn camera_basis(camera: &Camera) -> (Vec3, Vec3, Vec3) {
    let forward = (camera.target - camera.position).normalize_or_zero();
    let right = forward.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(forward);
    (forward, right, up)
}

/// How many notches of the wheel the user turned this frame.
///
/// A mouse wheel sends one event for every notch it turned, and that is what
/// Blender counts, so a notch is a notch however many lines the mouse says
/// it scrolls. A trackpad sends the distance it moved instead, and that is
/// turned into notches here.
fn wheel_notches(ctx: &egui::Context) -> f32 {
    ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                    // A mouse wheel: one event is one notch.
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y.signum(),
                    // A trackpad: how far it moved.
                    egui::MouseWheelUnit::Point => delta.y / POINTS_PER_NOTCH,
                }),
                _ => None,
            })
            .sum()
    })
}

/// The angles the camera turns to, given where the drag began and how far
/// it has gone.
///
/// The model follows the mouse: dragging to the right turns it to the
/// right, and dragging down tips it towards the viewer. The camera turns
/// the other way round, because the model is what is being turned.
fn orbit_angles(start_yaw: f32, start_pitch: f32, travel: egui::Vec2) -> (f32, f32) {
    let yaw = start_yaw + travel.x * 0.01;
    let pitch = (start_pitch + travel.y * 0.01).clamp(-1.5, 1.5);
    (yaw, pitch)
}

/// How a picture of a material is described in the window.
fn picture_of(picture: &Option<std::sync::Arc<alita_scene::MaterialTexture>>) -> String {
    match picture {
        Some(picture) => match &picture.decoded {
            Some(image) => format!("{} ({} x {})", picture.name, image.width, image.height),
            None => format!("{} (not decoded)", picture.name),
        },
        None => "none".to_string(),
    }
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

/// The size the viewport should be drawn at, in pixels.
pub fn viewport_size(ui: &egui::Ui) -> Vec2 {
    ui.available_rect_before_wrap().size()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alita_geom::spherical_position;

    #[test]
    fn a_new_app_has_a_scene() {
        let app = AlitaApp::new();
        assert_eq!(app.session.scene.node_count(), 1);
        assert!(app.last_error.is_none());
    }

    #[test]
    fn running_a_command_reports_no_error() {
        let mut app = AlitaApp::new();
        assert!(app.run_command("object.add", &serde_json::json!({"shape": "cube"})));
        assert!(app.last_error.is_none());
        assert_eq!(app.session.scene.node_count(), 2);
    }

    #[test]
    fn a_failing_command_is_reported() {
        let mut app = AlitaApp::new();
        app.session.selection.clear();
        assert!(!app.run("object.delete"));
        assert!(app.last_error.is_some());
    }

    #[test]
    fn opening_a_model_through_the_toolbar_shows_it() {
        // A model on disk, with an object that is not at the origin.
        let mut writer = AlitaApp::new();
        assert!(writer.run_command("selection.set", &serde_json::json!({"node": 0})));
        assert!(writer.run_command(
            "object.translate",
            &serde_json::json!({"offset": [50.0, 0.0, 0.0]}),
        ));
        let path = std::env::temp_dir().join(format!("alita-ui-{}.glb", std::process::id()));
        let path = path.to_string_lossy().to_string();
        assert!(writer.run_command("file.save", &serde_json::json!({ "path": path })));

        let mut app = AlitaApp::new();
        assert!(
            app.open_model(std::path::Path::new(&path)),
            "the model was not opened"
        );
        assert_eq!(app.session.document.as_deref(), Some(path.as_str()));
        // The camera was put where the model is, so it can be seen.
        assert!(
            (app.session.camera.target.x - 50.0).abs() < 1.0,
            "the camera looks at {:?}",
            app.session.camera.target
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn only_model_files_are_opened() {
        assert!(toolbar::is_model_file(std::path::Path::new("/tmp/model.glb")));
        assert!(toolbar::is_model_file(std::path::Path::new("/tmp/model.GLTF")));
        assert!(!toolbar::is_model_file(std::path::Path::new("/tmp/notes.txt")));
    }

    #[test]
    fn the_plan_covers_the_scene() {
        let mut app = AlitaApp::new();
        let plan = app.plan([800, 600]);
        assert_eq!(plan.item_count(), 1);
        assert!(plan.triangle_count() > 0);
    }

    #[test]
    fn the_canvas_draws_the_grid_over_the_scene() {
        let mut app = AlitaApp::new();
        let canvas = app.build_canvas([800, 600]);
        assert!(canvas.line_count() > 0, "the canvas is empty");
        assert!(
            !canvas.pass(alita_compose::Pass::Overlay).lines.is_empty(),
            "the grid is not in the overlay pass"
        );
    }

    #[test]
    fn an_overlay_can_be_switched_off() {
        let mut app = AlitaApp::new();
        assert!(app.run_command(
            "canvas.setOverlay",
            &serde_json::json!({"layer": "grid", "visible": false})
        ));
        let canvas = app.build_canvas([800, 600]);
        assert!(
            !canvas
                .pass(alita_compose::Pass::Overlay)
                .lines
                .is_empty(),
            "the axes should still be drawn"
        );
        let grid_lines = app
            .build_canvas([800, 600])
            .pass(alita_compose::Pass::Overlay)
            .lines
            .len();
        assert!(grid_lines > 0);
    }

    #[test]
    fn an_unknown_overlay_is_an_error() {
        let mut app = AlitaApp::new();
        assert!(!app.run_command(
            "canvas.setOverlay",
            &serde_json::json!({"layer": "nonsense"})
        ));
        assert!(app.last_error.is_some());
    }

    #[test]
    fn the_orbit_command_puts_the_camera_where_it_is_told() {
        let mut app = AlitaApp::new();
        app.run_command(
            "viewport.orbit",
            &serde_json::json!({"yaw": 30.0, "pitch": 20.0, "distance": 8.0}),
        );

        let camera = app.session.camera;
        let expected = spherical_position(
            camera.target,
            8.0,
            30f32.to_radians(),
            20f32.to_radians(),
        );
        assert!(
            (camera.position - expected).length() < 1e-3,
            "the camera sits at {:?} instead of {expected:?}",
            camera.position
        );
    }

    #[test]
    fn the_orbit_command_keeps_the_distance_from_the_point_it_looks_at() {
        // The distance is how far the camera stands from the point it looks
        // at, and not how far it stands from the world.
        let mut app = AlitaApp::new();
        app.session.camera = Camera::orbit(
            alita_geom::Vec3::new(10.0, 5.0, 0.0),
            alita_geom::Vec3::new(10.0, 0.0, 0.0),
        );
        app.run_command("viewport.orbit", &serde_json::json!({"yaw": 45.0, "pitch": 0.0}));

        let camera = app.session.camera;
        let distance = camera.position.distance(camera.target);
        assert!(
            (distance - 5.0).abs() < 1e-3,
            "the camera stands {distance} from what it looks at instead of 5"
        );
    }

    #[test]
    fn the_pointer_orbits_the_same_way_the_engine_does() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();

        // A frame, so that the app knows where the viewport is.
        frame(&ctx, &mut app, &input);

        let start = app.viewport_rect.center();
        let end = egui::Pos2::new(start.x + 60.0, start.y + 20.0);

        // The pointer is pressed in the viewport.
        input.events.push(egui::Event::PointerMoved(start));
        input.events.push(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        // And dragged.
        input.events.clear();
        input.events.push(egui::Event::PointerMoved(end));
        frame(&ctx, &mut app, &input);

        // Where the pointer left the camera.
        let dragged = app.session.camera;
        let (yaw, pitch) = spherical_angles(dragged.position - dragged.target);

        // The command is given the same angles, from the same camera.
        app.session.camera = Camera::default();
        app.run_command(
            "viewport.orbit",
            &serde_json::json!({
                "yaw": yaw.to_degrees(),
                "pitch": pitch.to_degrees(),
            }),
        );
        let commanded = app.session.camera;

        assert!(
            (dragged.position - commanded.position).length() < 1e-3,
            "the pointer and the command put the camera in different places: {:?} against {:?}",
            dragged.position,
            commanded.position
        );
    }

    /// A window of a size to draw the viewport in.
    fn window() -> (egui::Context, egui::RawInput) {
        let ctx = egui::Context::default();
        // The window is a size, so the viewport is one too.
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1280.0, 720.0),
            )),
            ..Default::default()
        };
        (ctx, input)
    }

    /// Draw one frame of the window.
    ///
    /// The pictures egui makes are of no use in a test, and they have to be
    /// let go of before they are dropped.
    fn frame(ctx: &egui::Context, app: &mut AlitaApp, input: &egui::RawInput) {
        ctx.begin_pass(input.clone());
        app.ui(ctx);
        ctx.end_pass().textures_delta.clear();
    }

    /// Where a point of the scene sits on the screen, as a number that
    /// grows to the right.
    fn screen_x(camera: &Camera, point: alita_geom::Vec3) -> f32 {
        let forward = (camera.target - camera.position).normalize();
        let right = forward.cross(alita_geom::Vec3::Y).normalize();
        let offset = point - camera.position;
        offset.dot(right) / offset.dot(forward)
    }

    /// Where a point of the scene sits on the screen, as a number that
    /// grows upwards.
    fn screen_y(camera: &Camera, point: alita_geom::Vec3) -> f32 {
        let forward = (camera.target - camera.position).normalize();
        let right = forward.cross(alita_geom::Vec3::Y).normalize();
        let up = right.cross(forward);
        let offset = point - camera.position;
        offset.dot(up) / offset.dot(forward)
    }

    #[test]
    fn dragging_turns_the_model_the_way_the_mouse_goes() {
        let camera = Camera::default();
        let target = camera.target;
        let radius = camera.position.distance(target);
        let (start_yaw, start_pitch) = spherical_angles(camera.position - target);

        // The point of the model under the cursor, on the line from the
        // camera through the middle of the view.
        let forward = (target - camera.position).normalize();
        let grabbed = target - forward * 0.8;

        // Dragging to the right turns the model to the right.
        let (yaw, pitch) = orbit_angles(start_yaw, start_pitch, egui::Vec2::new(100.0, 0.0));
        let turned = Camera::orbit(spherical_position(target, radius, yaw, pitch), target);
        assert!(
            screen_x(&turned, grabbed) > screen_x(&camera, grabbed),
            "dragging to the right turned the model the other way"
        );

        // Dragging down tips the model towards the viewer.
        let (yaw, pitch) = orbit_angles(start_yaw, start_pitch, egui::Vec2::new(0.0, 100.0));
        let turned = Camera::orbit(spherical_position(target, radius, yaw, pitch), target);
        assert!(
            screen_y(&turned, grabbed) < screen_y(&camera, grabbed),
            "dragging down turned the model the other way"
        );
    }

    #[test]
    fn dragging_in_the_viewport_turns_the_model_the_way_the_mouse_goes() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();

        // A frame, so that the app knows where the viewport is.
        frame(&ctx, &mut app, &input);

        let start = app.viewport_rect.center();
        let end = egui::Pos2::new(start.x + 60.0, start.y);

        // The pointer is pressed in the viewport.
        input.events.push(egui::Event::PointerMoved(start));
        input.events.push(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        // And dragged to the right.
        input.events.clear();
        input.events.push(egui::Event::PointerMoved(end));
        frame(&ctx, &mut app, &input);

        // The camera has turned one way round the model, because the model
        // follows the mouse.
        let (yaw, _) = spherical_angles(
            app.session.camera.position - app.session.camera.target,
        );
        let (start_yaw, _) =
            spherical_angles(Camera::default().position - Camera::default().target);
        assert!(
            yaw > start_yaw,
            "dragging to the right turned the model the other way: {yaw} against {start_yaw}"
        );
    }

    #[test]
    fn the_right_button_drags_the_canvas() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        let start = app.viewport_rect.center();
        let end = egui::Pos2::new(start.x + 60.0, start.y);

        // The right button is pressed in the viewport.
        input.events.push(egui::Event::PointerMoved(start));
        input.events.push(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        // And dragged to the right.
        input.events.clear();
        input.events.push(egui::Event::PointerMoved(end));
        frame(&ctx, &mut app, &input);

        // The canvas slid sideways: the point the camera looks at moved...
        let target = app.session.camera.target;
        assert!(
            target.x.abs() > 0.01 || target.z.abs() > 0.01,
            "the canvas did not move: {target:?}"
        );
        // ...and it moved with the camera, so the view did not turn.
        let before = Camera::default();
        let direction = app.session.camera.position - app.session.camera.target;
        assert!(
            (direction - (before.position - before.target)).length() < 1e-3,
            "the view turned while it panned"
        );
    }

    #[test]
    fn one_notch_of_the_wheel_zooms_the_blender_way() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        // The pointer is over the viewport.
        input.events.push(egui::Event::PointerMoved(app.viewport_rect.center()));
        let before = app
            .session
            .camera
            .position
            .distance(app.session.camera.target);

        // The wheel is turned upwards. The mouse says it scrolls fourteen
        // lines at a time, but it is still one notch of the wheel.
        input.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::Vec2::new(0.0, 14.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        // The model is twenty percent bigger, the step Blender takes.
        let after = app
            .session
            .camera
            .position
            .distance(app.session.camera.target);
        assert!(
            (after / before - 1.0 / 1.2).abs() < 1e-3,
            "one notch of the wheel did not zoom the Blender way: {before} against {after}"
        );
    }

    #[test]
    fn a_trackpad_is_counted_in_notches() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        // The pointer is over the viewport.
        input.events.push(egui::Event::PointerMoved(app.viewport_rect.center()));
        let before = app
            .session
            .camera
            .position
            .distance(app.session.camera.target);

        // A trackpad says how far it moved rather than how many notches it
        // turned, so a move of one notch's worth is one notch.
        input.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::Vec2::new(0.0, 100.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        let after = app
            .session
            .camera
            .position
            .distance(app.session.camera.target);
        assert!(
            (after / before - 1.0 / 1.2).abs() < 1e-3,
            "a trackpad did not zoom the Blender way: {before} against {after}"
        );
    }

    #[test]
    fn the_point_under_the_pointer_stays_under_the_pointer() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        // The pointer is off to one side of the middle of the viewport.
        let centre = app.viewport_rect.center();
        let pointer = egui::Pos2::new(centre.x + 120.0, centre.y);
        input.events.push(egui::Event::PointerMoved(pointer));
        frame(&ctx, &mut app, &input);

        // The point of the model under the pointer, and where it sits on
        // the screen.
        let grabbed = app.point_under_pointer(pointer);
        let before_x = screen_x(&app.session.camera, grabbed);
        let before_y = screen_y(&app.session.camera, grabbed);

        // The wheel is turned upwards.
        input.events.clear();
        input.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::Vec2::new(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        // The point is still under the pointer: the view grew around it.
        let after_x = screen_x(&app.session.camera, grabbed);
        let after_y = screen_y(&app.session.camera, grabbed);
        assert!(
            (after_x - before_x).abs() < 1e-3 && (after_y - before_y).abs() < 1e-3,
            "the point under the pointer moved: ({before_x}, {before_y}) to ({after_x}, {after_y})"
        );
    }

    #[test]
    fn the_picture_has_no_padding_around_it() {
        // The picture comes right up to the edges of the area the other
        // panels leave, so there is no padding around the viewport.
        let (ctx, input) = window();
        let mut app = AlitaApp::new();

        let mut middle = egui::Rect::NOTHING;
        ctx.begin_pass(input);
        ctx.root_ui(|ui| {
            app.top_panel(ui);
            app.bottom_panel(ui);
            app.right_panel(ui);

            // What is left is where the picture goes.
            middle = ui.available_rect_before_wrap();
            app.central_panel(ui);
        });
        ctx.end_pass().textures_delta.clear();

        let drawn = app.viewport_rect;
        let fills_it = (drawn.min - middle.min).length() < 0.01
            && (drawn.max - middle.max).length() < 0.01;
        assert!(
            fills_it,
            "the picture does not fill the area the panels left: {drawn:?} against {middle:?}"
        );
    }

    /// Press the pointer at a place and let it go again.
    fn click(
        ctx: &egui::Context,
        app: &mut AlitaApp,
        input: &mut egui::RawInput,
        at: egui::Pos2,
    ) {
        input.events.push(egui::Event::PointerMoved(at));
        input.events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        frame(ctx, app, input);

        // And it is let go without moving.
        input.events.clear();
        input.events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        frame(ctx, app, input);
    }

    /// Where a point of the scene is drawn on the screen.
    fn screen_position(camera: &Camera, point: alita_geom::Vec3, rect: egui::Rect) -> egui::Pos2 {
        let aspect = rect.width() / rect.height();
        let clip = camera.view_projection(aspect)
            * alita_geom::Vec4::new(point.x, point.y, point.z, 1.0);
        let ndc = clip.truncate() / clip.w;
        egui::Pos2::new(
            rect.center().x + ndc.x * rect.width() * 0.5,
            rect.center().y - ndc.y * rect.height() * 0.5,
        )
    }

    #[test]
    fn a_click_in_the_viewport_selects_what_is_under_the_pointer() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        // The pointer is over the cube in the middle of the viewport.
        let centre = app.viewport_rect.center();
        click(&ctx, &mut app, &mut input, centre);

        assert_eq!(
            app.session.selection,
            vec![alita_scene::NodeId(0)],
            "the cube under the pointer was not selected"
        );
    }

    #[test]
    fn a_click_where_the_model_is_drawn_selects_it() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        // A point on the front of the cube, well to the side of the middle
        // of the picture, and where the cube is really drawn.
        let point = alita_geom::Vec3::new(0.6, 0.6, 1.0);
        let spot = screen_position(&app.session.camera, point, app.viewport_rect);
        click(&ctx, &mut app, &mut input, spot);

        assert_eq!(
            app.session.selection,
            vec![alita_scene::NodeId(0)],
            "the cube was not selected where it is drawn"
        );
    }

    #[test]
    fn a_click_on_nothing_clears_the_selection() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        assert!(app.run_command("selection.set", &serde_json::json!({"node": 0})));
        frame(&ctx, &mut app, &input);

        // A click in the corner of the viewport, where there is nothing.
        let rect = app.viewport_rect;
        let corner = egui::Pos2::new(rect.left() + 4.0, rect.top() + 4.0);
        click(&ctx, &mut app, &mut input, corner);

        assert!(
            app.session.selection.is_empty(),
            "the selection was not cleared"
        );
    }

    #[test]
    fn a_drag_in_the_viewport_does_not_select() {
        let (ctx, mut input) = window();
        let mut app = AlitaApp::new();
        frame(&ctx, &mut app, &input);

        let start = app.viewport_rect.center();
        let end = egui::Pos2::new(start.x + 60.0, start.y);

        input.events.push(egui::Event::PointerMoved(start));
        input.events.push(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        // The pointer is dragged away and let go: that is a turn of the
        // model, not a click.
        input.events.clear();
        input.events.push(egui::Event::PointerMoved(end));
        input.events.push(egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        frame(&ctx, &mut app, &input);

        assert!(
            app.session.selection.is_empty(),
            "the drag selected something"
        );
    }

    #[test]
    fn the_picture_follows_the_shading_mode() {
        let mut app = AlitaApp::new();

        // The material shading draws the surfaces.
        let material = app.plan([800, 600]);
        assert!(material.triangle_count() > 0);

        // The wireframe draws the edges and no surfaces.
        assert!(app.set_shading(alita_compose::ShadingMode::Wireframe));
        let wireframe = app.plan([800, 600]);
        assert_eq!(wireframe.triangle_count(), 0, "the wireframe has surfaces");
        assert!(
            wireframe.items.iter().any(|item| !item.edges.is_empty()),
            "the wireframe has no edges"
        );
    }

    #[test]
    fn the_panels_can_be_laid_out() {
        // The panels are laid out headlessly, so a mistake in one of them
        // shows up here rather than in a window.
        let ctx = egui::Context::default();
        let mut app = AlitaApp::new();
        app.ui(&ctx);
        app.ui(&ctx);
    }

    #[test]
    fn the_picture_is_built_again_only_when_the_model_changes() {
        let mut app = AlitaApp::new();
        let generation = app.plan([800, 600]).generation;

        // The camera moves: the model is the same, so the picture is the
        // same and the buffers of the card are kept.
        app.session.camera = Camera::orbit(
            alita_geom::Vec3::new(1.0, 2.0, 3.0),
            alita_geom::Vec3::ZERO,
        );
        let camera = app.session.camera;
        let after = app.plan([800, 600]);
        assert_eq!(
            after.generation, generation,
            "the model was built again although nothing changed"
        );
        assert_eq!(
            after.camera.position, camera.position,
            "the camera of the picture is not up to date"
        );

        // The model changes: the picture is built again.
        app.run_command("object.add", &serde_json::json!({"shape": "cube"}));
        let changed = app.plan([800, 600]);
        assert_ne!(
            changed.generation, generation,
            "the model was not built again although it changed"
        );
    }

    #[test]
    fn the_window_does_not_change_the_scene() {
        // The window is a view: laying it out may not touch the model.
        let ctx = egui::Context::default();
        let mut app = AlitaApp::new();
        let before = app.session.scene.node_count();
        app.ui(&ctx);
        app.ui(&ctx);
        assert_eq!(app.session.scene.node_count(), before);
    }

    #[test]
    fn the_window_keeps_the_history_when_the_file_changes_under_it() {
        let mut app = AlitaApp::new();
        let path = std::env::temp_dir()
            .join(format!("alita-ui-reload-{}.gltf", std::process::id()));

        // A document on disk, and then the window looking at it.
        app.run_command(
            "file.save",
            &serde_json::json!({"path": path.to_string_lossy()}),
        );
        app.run_command(
            "file.open",
            &serde_json::json!({"path": path.to_string_lossy()}),
        );
        app.run_command("object.add", &serde_json::json!({"shape": "cube"}));
        let depth = app.session.undo_depth();

        // Another program writes to the file.
        let mut other = AlitaApp::new();
        other.run_command("object.add", &serde_json::json!({"shape": "sphere"}));
        std::thread::sleep(std::time::Duration::from_millis(20));
        other.run_command(
            "file.save",
            &serde_json::json!({"path": path.to_string_lossy()}),
        );

        // The window notices, and keeps the history: the change is undone
        // like any other.
        app.last_check = std::time::Instant::now() - std::time::Duration::from_secs(1);
        assert!(
            app.reload_if_changed(),
            "the window did not notice that the file had changed"
        );
        assert_eq!(app.session.scene.node_count(), 2, "the file was not read");
        assert!(
            app.session.undo_depth() > depth,
            "the reload threw the history away"
        );

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_theme_can_be_changed() {
        let mut app = AlitaApp::new();
        assert_eq!(app.theme(), Theme::StudioDark);
        app.set_theme(Theme::Midnight);
        assert_eq!(app.theme(), Theme::Midnight);
    }

    #[test]
    fn the_scene_sits_in_the_colour_the_theme_asks_for() {
        let mut app = AlitaApp::new();
        let dark = app.plan([800, 600]).background;
        app.set_theme(Theme::StudioLight);
        let light = app.plan([800, 600]).background;

        assert_ne!(dark, light, "the theme does not reach the scene");
        assert_eq!(
            light,
            Theme::StudioLight.tokens().viewport_background.normalized()
        );
    }

    #[test]
    fn the_theme_reaches_the_window() {
        let ctx = egui::Context::default();
        let mut app = AlitaApp::new();
        app.set_theme(Theme::StudioLight);
        app.ui(&ctx);

        let surface = Theme::StudioLight.tokens().surface;
        let visuals = &ctx.style_of(egui::Theme::Dark).visuals;
        assert_eq!(
            visuals.panel_fill,
            egui::Color32::from_rgb(surface.r, surface.g, surface.b)
        );
    }
}
