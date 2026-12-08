//! The cursor: the mark that says where the scene's origin is.
//!
//! Blender calls it the 3D cursor. It is drawn in the overlay pass, so the
//! geometry of the scene hides it when it is behind something.

use alita_compose::{CanvasLine, Pass, PassGeometry};
use alita_geom::Vec3;

use crate::{CanvasState, Layer};

/// How long the arms of the cursor are.
const ARM: f32 = 0.6;

/// How wide the cursor is on the screen, in pixels.
///
/// The cursor is a mark that has to be found among the things of the
/// scene, so it is drawn boldly.
const WIDTH: f32 = 2.0;

/// The cursor at the origin.
pub struct CursorLayer {
    geometry: PassGeometry,
}

impl CursorLayer {
    /// A cursor with nothing in it yet.
    pub fn new() -> Self {
        Self {
            geometry: PassGeometry::default(),
        }
    }
}

impl Default for CursorLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Layer for CursorLayer {
    fn id(&self) -> &str {
        "cursor"
    }

    fn pass(&self) -> Pass {
        Pass::Overlay
    }

    fn enabled(&self, state: &CanvasState<'_>) -> bool {
        state.flags.cursor
    }

    fn sync(&mut self, state: &CanvasState<'_>) {
        self.geometry = PassGeometry::default();
        if !state.flags.cursor {
            return;
        }

        let x = state.tokens.axis_x.normalized();
        let y = state.tokens.axis_y.normalized();
        let z = state.tokens.axis_z.normalized();

        let mut lines = Vec::new();
        push_arm(&mut lines, Vec3::new(-ARM, 0.0, 0.0), Vec3::new(ARM, 0.0, 0.0), &x);
        push_arm(&mut lines, Vec3::new(0.0, -ARM, 0.0), Vec3::new(0.0, ARM, 0.0), &y);
        push_arm(&mut lines, Vec3::new(0.0, 0.0, -ARM), Vec3::new(0.0, 0.0, ARM), &z);

        self.geometry.lines = lines;
    }

    fn geometry(&self) -> &PassGeometry {
        &self.geometry
    }
}

/// Push one arm of the cursor.
fn push_arm(lines: &mut Vec<CanvasLine>, from: Vec3, to: Vec3, colour: &[f32; 3]) {
    lines.push(CanvasLine {
        start: from.to_array(),
        end: to.to_array(),
        color: [colour[0], colour[1], colour[2], 1.0],
        width: WIDTH,
    });
}
