//! The overlay of the edit mode.
//!
//! The mesh being edited is drawn as a wireframe, so the shape being worked
//! on is clear, and the elements that are selected are drawn over it: the
//! edges in the selection colour, and the vertices as crosses.
//!
//! The crosses are sized by how far the camera is, so they stay the same
//! size on the screen whether the camera is close to the mesh or far above
//! it.

use alita_compose::{CanvasLine, Pass, PassGeometry};
use alita_geom::Vec3;

use crate::{CanvasState, Layer};

/// How wide the wire of the mesh being edited is, in pixels.
///
/// It is a drawing of the shape, so it is thin, but a little over a pixel,
/// so that it does not break up where it runs diagonally.
const WIRE_WIDTH: f32 = 1.5;

/// How wide the parts of the mesh that are picked out are, in pixels.
///
/// They are the subject of the work, so they are bolder.
const PICKED_WIDTH: f32 = 2.0;

/// The overlay of the edit mode.
pub struct EditLayer {
    geometry: PassGeometry,
}

impl EditLayer {
    /// An overlay with nothing in it yet.
    pub fn new() -> Self {
        Self {
            geometry: PassGeometry::default(),
        }
    }
}

impl Default for EditLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Layer for EditLayer {
    fn id(&self) -> &str {
        "edit"
    }

    fn pass(&self) -> Pass {
        Pass::Gizmo
    }

    fn enabled(&self, state: &CanvasState<'_>) -> bool {
        state.flags.edit && state.edit.is_some()
    }

    fn sync(&mut self, state: &CanvasState<'_>) {
        self.geometry = PassGeometry::default();
        let Some(edit) = state.edit else {
            return;
        };
        if !state.flags.edit {
            return;
        }
        let Some(node) = state.scene.node(edit.node) else {
            return;
        };
        let Some(mesh) = node.mesh.as_ref() else {
            return;
        };
        let world = state.scene.world_transform(edit.node);

        let dim = state.tokens.grid.normalized();
        let bright = state.tokens.selection.normalized();
        let size = vertex_size(state);

        let mut lines = Vec::new();

        // Every edge of the mesh, so the shape being worked on is clear.
        for (a, b) in mesh.edges() {
            let (Some(&pa), Some(&pb)) = (
                mesh.positions.get(a as usize),
                mesh.positions.get(b as usize),
            ) else {
                continue;
            };
            push_line(
                &mut lines,
                world.transform_point(pa),
                world.transform_point(pb),
                &dim,
                0.35,
                WIRE_WIDTH,
            );
        }

        // The edges the selection covers.
        for (a, b) in edit.selection.edges_covered(mesh) {
            let (Some(&pa), Some(&pb)) = (
                mesh.positions.get(a as usize),
                mesh.positions.get(b as usize),
            ) else {
                continue;
            };
            push_line(
                &mut lines,
                world.transform_point(pa),
                world.transform_point(pb),
                &bright,
                1.0,
                PICKED_WIDTH,
            );
        }

        // The vertices the selection covers, as crosses.
        for v in edit.selection.vertices_to_move(mesh) {
            let Some(&p) = mesh.positions.get(v as usize) else {
                continue;
            };
            push_cross(&mut lines, world.transform_point(p), size, &bright);
        }

        self.geometry.lines = lines;
    }

    fn geometry(&self) -> &PassGeometry {
        &self.geometry
    }
}

/// How long the arms of a vertex cross are.
///
/// The size follows the camera, so a cross stays the same size on the screen
/// whether the camera is a metre from the mesh or a kilometre above it.
fn vertex_size(state: &CanvasState<'_>) -> f32 {
    let distance = state
        .camera
        .position
        .distance(state.camera.target)
        .max(0.01);
    (distance * 0.012).clamp(0.005, 10.0)
}

/// Push a line.
fn push_line(
    lines: &mut Vec<CanvasLine>,
    from: Vec3,
    to: Vec3,
    colour: &[f32; 3],
    alpha: f32,
    width: f32,
) {
    lines.push(CanvasLine {
        start: from.to_array(),
        end: to.to_array(),
        color: [colour[0], colour[1], colour[2], alpha],
        width,
    });
}

/// Push the cross that marks a vertex.
fn push_cross(lines: &mut Vec<CanvasLine>, at: Vec3, size: f32, colour: &[f32; 3]) {
    push_line(
        lines,
        at - Vec3::new(size, 0.0, 0.0),
        at + Vec3::new(size, 0.0, 0.0),
        colour,
        1.0,
        PICKED_WIDTH,
    );
    push_line(
        lines,
        at - Vec3::new(0.0, size, 0.0),
        at + Vec3::new(0.0, size, 0.0),
        colour,
        1.0,
        PICKED_WIDTH,
    );
}
