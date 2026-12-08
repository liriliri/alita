//! The outline around what is selected.
//!
//! The outline is drawn in the gizmo pass, over everything else, so it can
//! always be seen: a selected object that is behind something else is still
//! outlined, which is how the user knows it is selected.

use alita_compose::{CanvasLine, Pass, PassGeometry, ShadingMode};
use alita_geom::Vec3;

use crate::{CanvasState, Layer};

/// How long the arms of the origin marker are.
const MARKER: f32 = 0.3;

/// How wide the outline is on the screen, in pixels.
///
/// The outline is a highlight: it has to be seen at a glance against the
/// scene, so it is bolder than the lines around it.
const OUTLINE_WIDTH: f32 = 3.0;

/// How wide the marker at the origin is, in pixels.
const MARKER_WIDTH: f32 = 2.0;

/// The outline of the selection.
pub struct SelectionLayer {
    geometry: PassGeometry,
}

impl SelectionLayer {
    /// An outline with nothing in it yet.
    pub fn new() -> Self {
        Self {
            geometry: PassGeometry::default(),
        }
    }
}

impl Default for SelectionLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Layer for SelectionLayer {
    fn id(&self) -> &str {
        "selection"
    }

    fn pass(&self) -> Pass {
        Pass::Gizmo
    }

    fn enabled(&self, state: &CanvasState<'_>) -> bool {
        state.flags.selection && !state.selection.is_empty()
    }

    fn sync(&mut self, state: &CanvasState<'_>) {
        self.geometry = PassGeometry::default();
        if !state.flags.selection {
            return;
        }

        let colour = state.tokens.selection.normalized();
        let mut lines = Vec::new();

        for id in state.selection {
            let Some(node) = state.scene.node(*id) else {
                continue;
            };
            let Some(mesh) = node.mesh.as_ref() else {
                continue;
            };
            let world = state.scene.world_transform(*id);

            // The outline of the object: the edges where the shape turns
            // away from the camera. That is what an outline is, and it is
            // what Blender draws around a selected object.
            //
            // In the wireframe the wire of the selected object is already
            // in the selection colour, so the outline is not drawn again.
            //
            // In edit mode the edit overlay draws the mesh instead, with
            // the elements that are picked out.
            if state.edit.is_none() && state.shading != ShadingMode::Wireframe {
                let model = world.to_matrix();
                let normals = model.inverse().transpose();
                let eye = state.camera.position;

                // Which way each face points is a question about the
                // view, so it is worked out here rather than in the mesh.
                // The faces are looked at in the world, so an object that
                // is turned round or squashed is judged by the shape it
                // really has on the screen.
                let facing: Vec<bool> = (0..mesh.face_count())
                    .map(|face| {
                        let (Some(normal), Some(centre)) =
                            (mesh.face_normal(face), mesh.face_center(face))
                        else {
                            return false;
                        };
                        let normal = normals.transform_vector3(normal).normalize_or_zero();
                        let centre = model.transform_point3(centre);
                        normal.dot(eye - centre) > 0.0
                    })
                    .collect();

                for (a, b) in mesh.silhouette_edges(|face| facing[face]) {
                    let (Some(&pa), Some(&pb)) =
                        (mesh.positions.get(a as usize), mesh.positions.get(b as usize))
                    else {
                        continue;
                    };
                    push_line(
                        &mut lines,
                        world.transform_point(pa),
                        world.transform_point(pb),
                        &colour,
                    );
                }
            }

            // The origin of the object, so its place is clear.
            push_marker(&mut lines, world.translation, &colour);
        }

        self.geometry.lines = lines;
    }

    fn geometry(&self) -> &PassGeometry {
        &self.geometry
    }
}

/// Push a line of the outline.
fn push_line(lines: &mut Vec<CanvasLine>, from: Vec3, to: Vec3, colour: &[f32; 3]) {
    lines.push(CanvasLine {
        start: from.to_array(),
        end: to.to_array(),
        color: [colour[0], colour[1], colour[2], 1.0],
        width: OUTLINE_WIDTH,
    });
}

/// Push the marker that says where the object's origin is.
fn push_marker(lines: &mut Vec<CanvasLine>, origin: Vec3, colour: &[f32; 3]) {
    for (from, to) in [
        (
            origin - Vec3::new(MARKER, 0.0, 0.0),
            origin + Vec3::new(MARKER, 0.0, 0.0),
        ),
        (
            origin - Vec3::new(0.0, MARKER, 0.0),
            origin + Vec3::new(0.0, MARKER, 0.0),
        ),
        (
            origin - Vec3::new(0.0, 0.0, MARKER),
            origin + Vec3::new(0.0, 0.0, MARKER),
        ),
    ] {
        lines.push(CanvasLine {
            start: from.to_array(),
            end: to.to_array(),
            color: [colour[0], colour[1], colour[2], 1.0],
            width: MARKER_WIDTH,
        });
    }
}
