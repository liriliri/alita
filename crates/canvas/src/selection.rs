//! The outline around what is selected.
//!
//! The outline is drawn in the gizmo pass, over everything else, so it can
//! always be seen: a selected object that is behind something else is still
//! outlined, which is how the user knows it is selected.

use alita_compose::{CanvasVertex, Pass, PassGeometry};
use alita_geom::Vec3;

use crate::{CanvasState, Layer};

/// How long the arms of the origin marker are.
const MARKER: f32 = 0.3;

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

            // The edges of the mesh, so the shape of the selection is clear.
            // In edit mode the edit overlay draws them instead, with the
            // elements that are picked out.
            if state.edit.is_none() {
                for (a, b) in mesh.edges() {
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
fn push_line(lines: &mut Vec<CanvasVertex>, from: Vec3, to: Vec3, colour: &[f32; 3]) {
    for point in [from, to] {
        lines.push(CanvasVertex {
            position: point.to_array(),
            color: [colour[0], colour[1], colour[2], 1.0],
        });
    }
}

/// Push the marker that says where the object's origin is.
fn push_marker(lines: &mut Vec<CanvasVertex>, origin: Vec3, colour: &[f32; 3]) {
    push_line(
        lines,
        origin - Vec3::new(MARKER, 0.0, 0.0),
        origin + Vec3::new(MARKER, 0.0, 0.0),
        colour,
    );
    push_line(
        lines,
        origin - Vec3::new(0.0, MARKER, 0.0),
        origin + Vec3::new(0.0, MARKER, 0.0),
        colour,
    );
    push_line(
        lines,
        origin - Vec3::new(0.0, 0.0, MARKER),
        origin + Vec3::new(0.0, 0.0, MARKER),
        colour,
    );
}
