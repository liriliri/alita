//! What is selected, and what the app knows about the view.
//!
//! Nothing in here changes the model: it is a report of what the session
//! holds, laid out in the panel on the right.

use super::AlitaApp;
use alita_scene::EditMode;
use egui::{RichText, Ui, WidgetText};

impl AlitaApp {
    /// What is selected, and where it is.
    pub(super) fn selection_details(&mut self, ui: &mut Ui) {
        let Some(id) = self.session.selection.first().copied() else {
            ui.label(RichText::new("Nothing is selected.").weak());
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

        ui.label(RichText::new(name.as_str()).strong());
        ui.add_space(4.0);

        egui::Grid::new("selection_transform")
            .spacing([8.0, 3.0])
            .num_columns(2)
            .show(ui, |ui| {
                field(
                    ui,
                    "Position",
                    format!(
                        "{:.2}, {:.2}, {:.2}",
                        transform.translation.x, transform.translation.y, transform.translation.z
                    ),
                );
                field(
                    ui,
                    "Rotation",
                    format!(
                        "{:.0}\u{b0}, {:.0}\u{b0}, {:.0}\u{b0}",
                        degrees(rx),
                        degrees(ry),
                        degrees(rz)
                    ),
                );
                field(
                    ui,
                    "Scale",
                    format!(
                        "{:.2}, {:.2}, {:.2}",
                        transform.scale.x, transform.scale.y, transform.scale.z
                    ),
                );
                field(
                    ui,
                    "Colour",
                    format!(
                        "{:.2}, {:.2}, {:.2}",
                        material.base_color[0], material.base_color[1], material.base_color[2]
                    ),
                );
                field(ui, "Picture", picture_of(&material.base_color_texture));
                field(
                    ui,
                    "Roughness picture",
                    picture_of(&material.metallic_roughness_texture),
                );
                field(ui, "Normal picture", picture_of(&material.normal_texture));
            });
    }

    /// Where the camera is, and how the scene is drawn.
    pub(super) fn view_details(&mut self, ui: &mut Ui) {
        egui::Grid::new("view_info")
            .spacing([8.0, 3.0])
            .num_columns(2)
            .show(ui, |ui| {
                let camera = self.session.camera;
                field(
                    ui,
                    "Camera",
                    format!(
                        "{:.1}, {:.1}, {:.1}",
                        camera.position.x, camera.position.y, camera.position.z
                    ),
                );
                field(ui, "Viewport", format!("{} x {}", self.viewport[0], self.viewport[1]));
                field(
                    ui,
                    "Renderer",
                    if self.has_renderer() { "ready" } else { "starting" },
                );
                field(ui, "Shading", self.session.shading.label());
            });
    }

    /// What is being edited.
    pub(super) fn edit_details(&mut self, ui: &mut Ui) {
        egui::Grid::new("edit_info")
            .spacing([8.0, 3.0])
            .num_columns(2)
            .show(ui, |ui| {
                field(
                    ui,
                    "Mode",
                    match self.session.mode {
                        EditMode::Object => "object",
                        EditMode::Edit => "edit",
                    },
                );

                if let Some(edit) = &self.session.edit {
                    let name = self
                        .session
                        .scene
                        .node(edit.node)
                        .map(|n| n.name.clone())
                        .unwrap_or_else(|| "gone".to_string());
                    field(ui, "Object", name);
                    field(
                        ui,
                        "Selected",
                        format!(
                            "{} vertices, {} edges, {} faces",
                            edit.selection.vertices.len(),
                            edit.selection.edges.len(),
                            edit.selection.faces.len()
                        ),
                    );
                }
            });
    }

    /// Which overlays the canvas draws.
    pub(super) fn overlay_details(&mut self, ui: &mut Ui) {
        let overlays = self.session.overlays;
        egui::Grid::new("overlay_flags")
            .spacing([8.0, 3.0])
            .num_columns(2)
            .show(ui, |ui| {
                for (name, on) in [
                    ("grid", overlays.grid),
                    ("axes", overlays.axes),
                    ("cursor", overlays.cursor),
                    ("selection", overlays.selection),
                    ("edit", overlays.edit),
                ] {
                    field(ui, name, if on { "on" } else { "off" });
                }
            });
    }
}

/// An angle in degrees.
///
/// A turn of nothing is written without the minus sign: the angle comes
/// out of the maths as a negative zero, and "-0" reads like a mistake.
fn degrees(radians: f32) -> f32 {
    let degrees = radians.to_degrees();
    if degrees == 0.0 { 0.0 } else { degrees }
}

/// A row of the inspector: the name of a thing and what it says.
fn field(ui: &mut Ui, name: &str, value: impl Into<WidgetText>) {
    ui.label(RichText::new(name).weak());
    ui.label(value);
    ui.end_row();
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
