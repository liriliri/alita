//! The viewport in the middle of the window.
//!
//! It shows the picture the GPU crate rendered, and it is where the pointer
//! turns the camera, slides it, zooms it and picks what is under it.

use super::shading;
use super::{AlitaApp, Drag};
use alita_compose::Camera;
use alita_geom::{Vec3, spherical_angles};
use alita_gpu::Renderer;
use egui::{Context, Vec2};
use std::sync::{Arc, Mutex};

/// How much one notch of the wheel changes the size of the model.
///
/// Blender makes the model a fifth bigger for every notch of the wheel, and
/// a sixth smaller for every notch the other way, which is the same step
/// seen from the other side.
const WHEEL_ZOOM_STEP: f32 = 1.2;

/// How far a trackpad has to move to count as one notch of a wheel.
const POINTS_PER_NOTCH: f32 = 100.0;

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

impl AlitaApp {
    /// The viewport in the middle.
    ///
    /// The 3D picture is drawn by the GPU crate into a texture; this panel
    /// shows that texture through a paint callback, so the picture never makes
    /// a round trip through the CPU.
    ///
    /// The panel has no frame, so the picture comes right up to the edges of
    /// the area the other panels leave: there is no padding around it.
    pub(super) fn central_panel(&mut self, ui: &mut egui::Ui) {
        let text = self.text;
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
                    text.starting_renderer,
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

/// The size the viewport should be drawn at, in pixels.
pub fn viewport_size(ui: &egui::Ui) -> Vec2 {
    ui.available_rect_before_wrap().size()
}
