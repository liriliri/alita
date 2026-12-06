//! The egui shell: the window, the panels and the viewport.
//!
//! L6. This crate draws the app. It owns no modelling logic of its own: every
//! action it offers is a command from the engine, dispatched by id. The UI is
//! one client of the engine, and the CLI is another.
//!
//! # The panels
//!
//! The window is in three parts: the outliner on the left, the viewport in the
//! middle, and the inspector on the right. A menu bar runs across the top and
//! a status bar along the bottom.

use alita_compose::{Camera, RenderPlan, compose, pick};
use alita_engine::{Registry, Session, dispatch};
use alita_geom::{Vec3, spherical_angles, spherical_position};
use alita_gpu::Renderer;
use alita_scene::NodeId;
use alita_theme::Theme;
use egui::{Context, Key, RichText, Vec2};
use std::sync::{Arc, Mutex};

pub mod theme;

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
    /// Whether the viewport is showing the settings instead of the scene.
    show_settings: bool,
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
    plan: RenderPlan,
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

/// A drag in the viewport.
#[derive(Clone, Copy, Debug)]
struct Drag {
    /// The node being dragged. This holds the sentinel value when the drag
    /// orbits the camera instead of moving an object.
    node: NodeId,
    /// The camera's yaw when the drag began.
    start_yaw: f32,
    /// The camera's pitch when the drag began.
    start_pitch: f32,
    /// How far the pointer has travelled since the drag began, in pixels.
    travel: Vec2,
    /// How many undo steps there were when the drag began.
    undo_depth: usize,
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
            show_settings: false,
            theme: Theme::StudioDark,
            applied_theme: None,
            renderer: Arc::new(Mutex::new(None)),
            viewport: [1280, 720],
            viewport_rect: egui::Rect::NOTHING,
            plan: RenderPlan::default(),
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

    /// Show or hide the settings panel.
    ///
    /// The panel takes the place of the viewport, so it is a view and not a
    /// command: it changes nothing in the model.
    pub fn toggle_settings(&mut self) {
        self.show_settings = !self.show_settings;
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
    pub fn plan(&self, viewport: [u32; 2]) -> RenderPlan {
        compose(
            &self.session.scene,
            self.session.camera,
            viewport,
            &self.session.selection,
            self.theme.tokens().viewport_background.normalized(),
        )
    }

    /// The plan of the last frame.
    pub fn last_plan(&self) -> &RenderPlan {
        &self.plan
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

        self.menu_bar(ui);
        self.bottom_panel(ui);
        self.left_panel(ui);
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
    ///
    /// The styles are only written when the theme changes, because writing
    /// them marks the whole window as needing a repaint.
    fn apply_theme(&mut self, ctx: &Context) {
        if self.applied_theme == Some(self.theme) {
            return;
        }
        theme::apply(ctx, self.theme);
        self.applied_theme = Some(self.theme);
    }

    /// Render the scene into the offscreen texture.
    fn render_scene(&mut self) {
        let Ok(mut guard) = self.renderer.lock() else {
            return;
        };
        let Some(renderer) = guard.as_mut() else {
            return;
        };
        let plan = self.plan(self.viewport);
        renderer.prepare_frame(&plan);
        self.plan = plan;
    }

    /// The menu bar across the top.
    ///
    /// Every entry is a command from the engine. The ids are collected before
    /// the buttons are drawn, so the menu does not borrow the registry while it
    /// runs a command.
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let menus: [(&str, &[&str]); 5] = [
            ("File", &["File"]),
            ("Edit", &["Edit"]),
            ("Object", &["Object"]),
            ("Mesh", &["Mesh"]),
            ("View", &["View"]),
        ];

        egui::containers::Panel::top("menu_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                for (title, path) in menus {
                    let entries: Vec<(&'static str, &'static str, Option<&'static str>, bool)> = self
                        .registry
                        .in_menu(path)
                        .into_iter()
                        .map(|spec| {
                            let enabled =
                                alita_engine::is_enabled(&self.session, &self.registry, spec.id)
                                    .is_ok();
                            (spec.id, spec.label, spec.shortcut, enabled)
                        })
                        .collect();

                    ui.menu_button(title, |ui| {
                        for (id, label, shortcut, enabled) in &entries {
                            let text = menu_label(label, *shortcut);
                            if ui.add_enabled(*enabled, egui::Button::new(text)).clicked() {
                                self.run(id);
                                ui.close();
                            }
                        }

                        // The settings panel is a view, not a modelling
                        // action, so it is not a command.
                        if title == "View" {
                            ui.separator();
                            ui.checkbox(&mut self.show_settings, "Settings");
                            ui.separator();
                            ui.menu_button("Theme", |ui| {
                                for theme in Theme::ALL {
                                    let selected = theme == self.theme;
                                    if ui.selectable_label(selected, theme.label()).clicked() {
                                        self.theme = theme;
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                }
            });
        });
    }

    /// The status bar along the bottom.
    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        egui::containers::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let summary = self.session.summary();
                ui.label(
                    RichText::new(format!(
                        "{} objects · {} selected · undo {}",
                        summary.node_count,
                        summary.selection.len(),
                        summary.undo_depth
                    ))
                    .small()
                    .weak(),
                );

                if let Some(error) = &self.last_error {
                    ui.separator();
                    ui.label(RichText::new(error).small().color(egui::Color32::from_rgb(255, 120, 120)));
                }
            });
        });
    }

    /// The outliner on the left.
    fn left_panel(&mut self, ui: &mut egui::Ui) {
        egui::containers::Panel::left("outliner")
            .default_size(220.0)
            .show(ui, |ui| {
                ui.heading("Outliner");
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let roots = self.session.scene.roots().to_vec();
                    for root in roots {
                        self.outliner_node(ui, root, 0);
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Add Cube").clicked() {
                        self.run_command("object.add", &serde_json::json!({"shape": "cube"}));
                    }
                    if ui.button("Add Sphere").clicked() {
                        self.run_command("object.add", &serde_json::json!({"shape": "sphere"}));
                    }
                });
            });
    }

    /// One row of the outliner.
    fn outliner_node(&mut self, ui: &mut egui::Ui, id: NodeId, depth: usize) {
        // The node's data is copied out before the row is drawn, so the borrow
        // of the scene does not clash with running a command.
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
        egui::Grid::new(format!("outliner_{}", id.0))
            .spacing([4.0, 2.0])
            .show(ui, |ui| {
                let mut label = RichText::new(format!("{indent}{name}"));
                if selected {
                    label = label.color(egui::Color32::from_rgb(120, 180, 255));
                }
                if ui.selectable_label(selected, label).clicked() {
                    self.run_command("selection.set", &serde_json::json!({"node": id.0}));
                }

                if ui
                    .add(egui::Button::new(if visible { "●" } else { "○" }).small())
                    .on_hover_text("Show or hide")
                    .clicked()
                {
                    self.run_command(
                        "object.setVisible",
                        &serde_json::json!({"node": id.0, "visible": !visible}),
                    );
                }
            });

        if has_children {
            let children = self.session.scene.node(id).unwrap().children.clone();
            for child in children {
                self.outliner_node(ui, child, depth + 1);
            }
        }
    }

    /// The inspector on the right.
    fn right_panel(&mut self, ui: &mut egui::Ui) {
        egui::containers::Panel::right("inspector")
            .default_size(260.0)
            .show(ui, |ui| {
                ui.heading("Inspector");
                ui.separator();

                let Some(id) = self.session.selection.first().copied() else {
                    ui.label("Nothing is selected.");
                    return;
                };
                let Some((name, transform, material)) = self
                    .session
                    .scene
                    .node(id)
                    .map(|n| (n.name.clone(), n.transform, n.material))
                else {
                    return;
                };
                ui.label("Name");
                let mut name_edit = name.clone();
                if ui.text_edit_singleline(&mut name_edit).changed() {
                    self.run_command(
                        "object.rename",
                        &serde_json::json!({"node": id.0, "name": name_edit}),
                    );
                }

                ui.add_space(6.0);
                ui.label("Transform");
                let mut translation = transform.translation;
                let (rx, ry, rz) = transform.rotation.to_euler(glam::EulerRot::XYZ);
                let mut rotation = [rx, ry, rz];
                let mut scale = transform.scale;

                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Position");
                    changed |= ui
                        .add(egui::DragValue::new(&mut translation.x).speed(0.05))
                        .changed();
                    changed |= ui
                        .add(egui::DragValue::new(&mut translation.y).speed(0.05))
                        .changed();
                    changed |= ui
                        .add(egui::DragValue::new(&mut translation.z).speed(0.05))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Rotation");
                    changed |= ui
                        .add(egui::DragValue::new(&mut rotation[0]).speed(0.5).suffix("°"))
                        .changed();
                    changed |= ui
                        .add(egui::DragValue::new(&mut rotation[1]).speed(0.5).suffix("°"))
                        .changed();
                    changed |= ui
                        .add(egui::DragValue::new(&mut rotation[2]).speed(0.5).suffix("°"))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Scale");
                    changed |= ui
                        .add(egui::DragValue::new(&mut scale.x).speed(0.01))
                        .changed();
                    changed |= ui
                        .add(egui::DragValue::new(&mut scale.y).speed(0.01))
                        .changed();
                    changed |= ui
                        .add(egui::DragValue::new(&mut scale.z).speed(0.01))
                        .changed();
                });

                if changed {
                    let mut transform = transform;
                    transform.translation = translation;
                    transform.rotation = glam::Quat::from_euler(
                        glam::EulerRot::XYZ,
                        rotation[0],
                        rotation[1],
                        rotation[2],
                    );
                    transform.scale = scale;
                    self.session.scene.set_transform(id, transform);
                }

                ui.add_space(6.0);
                ui.label("Material");
                let mut color = material.base_color;
                let mut roughness = material.roughness;
                let mut metallic = material.metallic;

                let mut material_changed = false;
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    material_changed |= ui
                        .add(egui::Slider::new(&mut color[0], 0.0..=1.0))
                        .changed();
                    material_changed |= ui
                        .add(egui::Slider::new(&mut color[1], 0.0..=1.0))
                        .changed();
                    material_changed |= ui
                        .add(egui::Slider::new(&mut color[2], 0.0..=1.0))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Roughness");
                    material_changed |=
                        ui.add(egui::Slider::new(&mut roughness, 0.0..=1.0)).changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Metallic");
                    material_changed |=
                        ui.add(egui::Slider::new(&mut metallic, 0.0..=1.0)).changed();
                });

                if material_changed {
                    let args = serde_json::json!({
                        "node": id.0,
                        "color": [color[0], color[1], color[2]],
                        "roughness": roughness,
                        "metallic": metallic,
                    });
                    self.run_command("object.setMaterial", &args);
                }

                ui.add_space(10.0);
                ui.separator();
                if ui.button("Delete Object").clicked() {
                    self.run_command("object.delete", &serde_json::json!({"node": id.0}));
                }
            });
    }

    /// The settings panel, shown in place of the viewport.
    ///
    /// It reports what the app knows about the camera, the renderer and the
    /// scene. Nothing here changes the model, so nothing here is a command.
    fn settings_panel(&mut self, ui: &mut egui::Ui) {
        let camera = self.session.camera;
        let summary = self.session.summary();
        let renderer = if self.has_renderer() { "ready" } else { "starting" };

        ui.heading("Settings");
        ui.separator();

        ui.label("Camera");
        egui::Grid::new("settings_camera")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                ui.label("Position");
                ui.label(format!(
                    "{:.2}, {:.2}, {:.2}",
                    camera.position.x, camera.position.y, camera.position.z
                ));
                ui.end_row();

                ui.label("Target");
                ui.label(format!(
                    "{:.2}, {:.2}, {:.2}",
                    camera.target.x, camera.target.y, camera.target.z
                ));
                ui.end_row();

                ui.label("Field of view");
                ui.label(format!("{:.1} degrees", camera.fov_y.to_degrees()));
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.label("Viewport");
        egui::Grid::new("settings_viewport")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                ui.label("Size");
                ui.label(format!("{} x {}", self.viewport[0], self.viewport[1]));
                ui.end_row();

                ui.label("Renderer");
                ui.label(renderer);
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.label("Scene");
        egui::Grid::new("settings_scene")
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                ui.label("Objects");
                ui.label(summary.node_count.to_string());
                ui.end_row();

                ui.label("Selected");
                ui.label(summary.selection.len().to_string());
                ui.end_row();

                ui.label("Undo steps");
                ui.label(summary.undo_depth.to_string());
                ui.end_row();
            });
    }

    /// The viewport in the middle.
    ///
    /// The 3D picture is drawn by the GPU crate into a texture; this panel
    /// shows that texture through a paint callback, so the picture never makes
    /// a round trip through the CPU.
    fn central_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default_margins().show(ui, |ui| {
            if self.show_settings {
                self.settings_panel(ui);
                return;
            }

            let rect = ui.available_rect_before_wrap();

            // The picture is drawn at the size of the viewport in pixels.
            let pixels_per_point = ui.ctx().pixels_per_point();
            let width = (rect.width() * pixels_per_point).round() as u32;
            let height = (rect.height() * pixels_per_point).round() as u32;
            if width > 0 && height > 0 {
                self.viewport = [width, height];
            }
            self.viewport_rect = rect;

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

            // The pointer: drag to orbit, ctrl-drag to move the object, and a
            // click to select what is under it.
            let response = ui.interact(
                rect,
                ui.scope_id().with("viewport"),
                egui::Sense::click_and_drag(),
            );
            self.handle_viewport_input(ui, response, rect);
        });
    }

    /// What the pointer does in the viewport.
    fn handle_viewport_input(&mut self, ui: &mut egui::Ui, response: egui::Response, rect: egui::Rect) {
        let modifiers = ui.input(|i| i.modifiers);

        if response.drag_started() {
            // A ctrl-drag moves the selected object; a plain drag orbits.
            if modifiers.ctrl {
                if let Ok(node) = self.session.primary_selection() {
                    self.drag = Some(Drag {
                        node,
                        start_yaw: 0.0,
                        start_pitch: 0.0,
                        travel: Vec2::ZERO,
                        undo_depth: self.session.undo_depth(),
                    });
                }
            } else {
                // The orbit starts from the camera's current angles, so the
                // camera turns at a steady speed however far it has already
                // turned.
                let camera = self.session.camera;
                let offset = camera.position - camera.target;
                let (yaw, pitch) = spherical_angles(offset);
                self.drag = Some(Drag {
                    node: NodeId(u32::MAX),
                    start_yaw: yaw,
                    start_pitch: pitch,
                    travel: Vec2::ZERO,
                    undo_depth: self.session.undo_depth(),
                });
            }
        }

        if response.dragged() {
            let delta = response.drag_delta();
            // The camera's frame is what an object move is measured in. It is
            // read before the drag state is borrowed, because reading it
            // borrows the whole app.
            let scale = self.pixels_to_world(rect.height().max(1.0));
            let (right, up) = self.screen_axes();

            if let Some(state) = self.drag.as_mut() {
                if state.node.0 == u32::MAX {
                    // Orbiting: turn the camera around the target. The angle
                    // comes from where the drag began, so the camera turns at
                    // the same speed however far it has already turned.
                    state.travel += delta;
                    let target = self.session.camera.target;
                    let radius = self.session.camera.position.distance(target).max(0.01);
                    let yaw = state.start_yaw - state.travel.x * 0.01;
                    let pitch = (state.start_pitch - state.travel.y * 0.01).clamp(-1.5, 1.5);
                    let position = spherical_position(target, radius, yaw, pitch);
                    self.session.camera = Camera::orbit(position, target);
                } else {
                    // Moving the object: the object follows the pointer
                    // across the screen. The command moves an object by an
                    // offset, so every frame sends only the step since the
                    // last one. Sending the whole distance again would push
                    // the object away from the pointer.
                    let step = right * (delta.x * scale) + up * (-delta.y * scale);
                    let args = serde_json::json!({
                        "node": state.node.0,
                        "offset": step.to_array(),
                    });
                    self.run_command("object.translate", &args);
                }
            }
        }

        if response.drag_stopped()
            && let Some(state) = self.drag.take()
        {
            // The drag ran a command on every frame, so the undo stack grew
            // once per frame. Collapsing it leaves the whole drag as a
            // single step.
            self.session.collapse_undo_to(state.undo_depth + 1);
        }

        // A plain click selects whatever is under the pointer.
        if response.clicked() {
            let Some(pointer) = response.interact_pointer_pos() else {
                return;
            };
            let ndc_x = ((pointer.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0;
            let ndc_y = 1.0 - ((pointer.y - rect.top()) / rect.height().max(1.0)) * 2.0;
            let aspect = rect.width() / rect.height().max(1.0);
            let ray = self.session.camera.ray_through(ndc_x, ndc_y, aspect);

            match pick(&self.session.scene, &ray, &self.session.selection) {
                Some((id, _)) => {
                    self.run_command("selection.set", &serde_json::json!({"node": id.0}));
                }
                None => {
                    self.run("selection.clear");
                }
            }
        }
    }

    /// The camera's right and up directions, in world space.
    ///
    /// A drag moves an object across the screen, so the offset is taken
    /// along these two directions rather than along the world axes.
    fn screen_axes(&self) -> (Vec3, Vec3) {
        let camera = &self.session.camera;
        let forward = (camera.target - camera.position).normalize_or_zero();
        let right = forward.cross(Vec3::Y);
        let right = if right.length_squared() > 1e-6 {
            right.normalize()
        } else {
            // The camera looks straight up or down, so it has no screen
            // right; the world x axis stands in for it.
            Vec3::X
        };
        let up = right.cross(forward).normalize_or_zero();
        (right, up)
    }

    /// How far one pixel of the viewport reaches, in world units.
    fn pixels_to_world(&self, height: f32) -> f32 {
        let camera = &self.session.camera;
        let distance = camera.position.distance(camera.target);
        2.0 * distance * (camera.fov_y * 0.5).tan() / height
    }
}

/// A menu entry's label, with its shortcut.
fn menu_label(label: &str, shortcut: Option<&str>) -> String {
    match shortcut {
        Some(s) => format!("{label}    {s}"),
        None => label.to_string(),
    }
}

/// The keyboard shortcuts the window handles.
pub fn handle_keys(app: &mut AlitaApp, ctx: &Context) {
    let undo = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z) && !i.modifiers.shift);
    let redo = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z) && i.modifiers.shift);
    let delete = ctx.input(|i| i.key_pressed(Key::Delete));
    let frame = ctx.input(|i| i.key_pressed(Key::F));
    let settings = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Comma));

    if undo {
        app.run("edit.undo");
    }
    if redo {
        app.run("edit.redo");
    }
    if delete {
        app.run("object.delete");
    }
    if frame {
        app.run("viewport.focus");
    }
    if settings {
        app.toggle_settings();
    }
}

/// The size the viewport should be drawn at, in pixels.
pub fn viewport_size(ui: &egui::Ui) -> Vec2 {
    ui.available_rect_before_wrap().size()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_plan_covers_the_scene() {
        let app = AlitaApp::new();
        let plan = app.plan([800, 600]);
        assert_eq!(plan.item_count(), 1);
        assert!(plan.triangle_count() > 0);
    }

    #[test]
    fn the_pointer_orbits_the_same_way_the_engine_does() {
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
    fn the_panels_can_be_laid_out() {
        // The panels are laid out headlessly, so a mistake in one of them
        // shows up here rather than in a window.
        let ctx = egui::Context::default();
        let mut app = AlitaApp::new();
        app.ui(&ctx);
        app.ui(&ctx);
    }

    #[test]
    fn the_settings_panel_can_be_laid_out() {
        let ctx = egui::Context::default();
        let mut app = AlitaApp::new();
        app.show_settings = true;
        app.ui(&ctx);
    }

    #[test]
    fn the_shortcut_opens_the_settings_panel() {
        let ctx = egui::Context::default();
        let mut app = AlitaApp::new();

        // The shortcut is pressed the way a keyboard sends it.
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        // The command key is held down, and the comma key is pressed.
        raw.events.push(egui::Event::ModifiersChanged(egui::Modifiers {
            command: true,
            ..Default::default()
        }));
        raw.events.push(egui::Event::Key {
            key: Key::Comma,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                ..Default::default()
            },
        });

        let mut output = ctx.run_ui(raw, |ui| {
            handle_keys(&mut app, ui.ctx());
            app.draw_in(ui);
        });
        // The frame's textures are not shown, so the delta is dropped on
        // purpose.
        output.textures_delta.clear();

        assert!(app.show_settings, "the settings panel should be open");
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

    #[test]
    fn the_menu_label_carries_the_shortcut() {
        assert_eq!(menu_label("Undo", Some("Cmd+Z")), "Undo    Cmd+Z");
        assert_eq!(menu_label("Add", None), "Add");
    }
}
