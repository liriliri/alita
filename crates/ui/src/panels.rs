//! The panels around the viewport: the status bar below it and the
//! information panel beside it.
//!
//! Nothing in them changes the model. They report what the app knows: the
//! scene, what is selected, where the camera is and which overlays are on.

use super::AlitaApp;
use alita_scene::{EditMode, NodeId};
use egui::RichText;

impl AlitaApp {
    /// The status bar along the bottom.
    pub(super) fn bottom_panel(&mut self, ui: &mut egui::Ui) {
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
    pub(super) fn right_panel(&mut self, ui: &mut egui::Ui) {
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
