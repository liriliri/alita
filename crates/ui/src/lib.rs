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
