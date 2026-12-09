//! What is selected, and what the app knows about the view.
//!
//! Nothing in here changes the model: it is a report of what the session
//! holds, laid out in the sidebar on the right.

use super::text::{Text, fill};
use super::AlitaApp;
use alita_scene::EditMode;
use egui::{Align, Layout, RichText, Ui, WidgetText};

impl AlitaApp {
    /// What is selected, and where it is.
    pub(super) fn selection_details(&mut self, ui: &mut Ui) {
        let text = self.text;
        let Some(id) = self.session.selection.first().copied() else {
            ui.label(RichText::new(text.nothing_selected).weak());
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

        rows(ui, |ui| {
            field(
                ui,
                text.position,
                format!(
                    "{:.2}, {:.2}, {:.2}",
                    transform.translation.x, transform.translation.y, transform.translation.z
                ),
            );
            field(
                ui,
                text.rotation,
                format!(
                    "{:.0}\u{b0}, {:.0}\u{b0}, {:.0}\u{b0}",
                    degrees(rx),
                    degrees(ry),
                    degrees(rz)
                ),
            );
            field(
                ui,
                text.scale,
                format!(
                    "{:.2}, {:.2}, {:.2}",
                    transform.scale.x, transform.scale.y, transform.scale.z
                ),
            );
            field(
                ui,
                text.colour,
                format!(
                    "{:.2}, {:.2}, {:.2}",
                    material.base_color[0], material.base_color[1], material.base_color[2]
                ),
            );
            field(ui, text.picture, picture_of(&material.base_color_texture, text));
            field(
                ui,
                text.roughness_picture,
                picture_of(&material.metallic_roughness_texture, text),
            );
            field(ui, text.normal_picture, picture_of(&material.normal_texture, text));
        });
    }

    /// Where the camera is, and how the scene is drawn.
    pub(super) fn view_details(&mut self, ui: &mut Ui) {
        let text = self.text;
        rows(ui, |ui| {
            let camera = self.session.camera;
            field(
                ui,
                text.camera,
                format!(
                    "{:.1}, {:.1}, {:.1}",
                    camera.position.x, camera.position.y, camera.position.z
                ),
            );
            field(
                ui,
                text.viewport,
                format!("{} x {}", self.viewport[0], self.viewport[1]),
            );
            field(
                ui,
                text.renderer,
                if self.has_renderer() { text.ready } else { text.starting },
            );
            field(ui, text.shading, text.shading(self.session.shading));
        });
    }

    /// What is being edited.
    pub(super) fn edit_details(&mut self, ui: &mut Ui) {
        let text = self.text;
        rows(ui, |ui| {
            field(
                ui,
                text.mode,
                match self.session.mode {
                    EditMode::Object => text.mode_object,
                    EditMode::Edit => text.mode_edit,
                },
            );

            if let Some(edit) = &self.session.edit {
                let name = self
                    .session
                    .scene
                    .node(edit.node)
                    .map(|n| n.name.clone())
                    .unwrap_or_else(|| text.gone.to_string());
                field(ui, text.object, name);
                field(
                    ui,
                    text.selected,
                    fill(
                        text.selected_counts,
                        &[
                            &edit.selection.vertices.len().to_string(),
                            &edit.selection.edges.len().to_string(),
                            &edit.selection.faces.len().to_string(),
                        ],
                    ),
                );
            }
        });
    }

    /// Which overlays the canvas draws.
    pub(super) fn overlay_details(&mut self, ui: &mut Ui) {
        let text = self.text;
        rows(ui, |ui| {
            let overlays = self.session.overlays;
            for (name, on) in [
                (text.overlay_grid, overlays.grid),
                (text.overlay_axes, overlays.axes),
                (text.overlay_cursor, overlays.cursor),
                (text.overlay_selection, overlays.selection),
                (text.overlay_edit, overlays.edit),
            ] {
                field(ui, name, if on { text.on } else { text.off });
            }
        });
    }
}

/// The rows of a card: the name of a thing and what it says.
///
/// The rows stand close together, the way the lines of a report do.
fn rows(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        add(ui);
    });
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
///
/// The name stands at the left of the row and the value at the right of
/// it, so that the values of a card stand in one column and the eye can
/// go down it.
fn field(ui: &mut Ui, name: &str, value: impl Into<WidgetText>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).weak());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(value);
        });
    });
}

/// How a picture of a material is described in the window.
fn picture_of(picture: &Option<std::sync::Arc<alita_scene::MaterialTexture>>, text: &Text) -> String {
    match picture {
        Some(picture) => match &picture.decoded {
            Some(image) => fill(
                text.picture_size,
                &[
                    &picture.name,
                    &image.width.to_string(),
                    &image.height.to_string(),
                ],
            ),
            None => fill(text.picture_not_decoded, &[&picture.name]),
        },
        None => text.picture_none.to_string(),
    }
}
