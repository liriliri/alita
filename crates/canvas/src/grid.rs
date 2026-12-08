//! The floor grid and the world axes.
//!
//! The grid is not part of the scene: it is a drawing aid that stands on the
//! floor plane and fades out with distance, so the horizon does not turn
//! into noise. Its step follows the camera, so the grid always holds a
//! sensible number of lines whether the camera is a metre away or a
//! kilometre away, and the grid follows the camera so there is always grid
//! under the thing being looked at.
//!
//! The fade is radial, from the point under the camera, and the lines are
//! cut into pieces so that the fade can follow them. A line drawn as one
//! long segment would be as bright as its two ends and nowhere else, and
//! both ends of a grid line are far away, so the whole grid would be dark.

use alita_compose::{CanvasLine, Pass, PassGeometry};
use alita_geom::Vec3;

use crate::{CanvasState, Layer};

/// How many pieces a grid line is cut into.
///
/// The fade is worked out per piece, so a line that is cut into more pieces
/// fades more smoothly.
const PIECES: usize = 16;

/// How wide the grid is on the screen, in pixels.
///
/// The grid is a drawing aid, so it is thin: it should be there when it is
/// looked for and gone when it is not.
const WIDTH: f32 = 1.0;

/// How wide the axes are on the screen, in pixels.
///
/// The axes say which way is which, so they are a little bolder than the
/// grid they stand in.
const AXIS_WIDTH: f32 = 1.5;

/// The floor grid: the lines on the ground plane.
pub struct GridLayer {
    geometry: PassGeometry,
}

impl GridLayer {
    /// A grid with nothing in it yet.
    pub fn new() -> Self {
        Self {
            geometry: PassGeometry::default(),
        }
    }
}

impl Default for GridLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Layer for GridLayer {
    fn id(&self) -> &str {
        "grid"
    }

    fn pass(&self) -> Pass {
        Pass::Overlay
    }

    fn enabled(&self, state: &CanvasState<'_>) -> bool {
        state.flags.grid
    }

    fn sync(&mut self, state: &CanvasState<'_>) {
        self.geometry = PassGeometry::default();
        if !state.flags.grid {
            return;
        }

        let step = grid_step(state);
        let extent = step * 20.0;
        let minor = step / 10.0;
        let colour = state.tokens.grid.normalized();
        let ground = ground_point(state.camera.position);
        let centre = snapped(ground, step);

        let mut lines = Vec::new();

        // The lines of the step itself.
        let divisions = (extent / step).round() as i32;
        for i in -divisions..=divisions {
            let at = centre.x + i as f32 * step;
            let across = centre.z + i as f32 * step;
            push_fading_line(
                &mut lines,
                Vec3::new(at, 0.0, centre.z - extent),
                Vec3::new(at, 0.0, centre.z + extent),
                &colour,
                0.85,
                ground,
                extent,
            );
            push_fading_line(
                &mut lines,
                Vec3::new(centre.x - extent, 0.0, across),
                Vec3::new(centre.x + extent, 0.0, across),
                &colour,
                0.85,
                ground,
                extent,
            );
        }

        // The lines between them, a tenth of a step apart. They are fainter,
        // and they fade out first, so the grid does not turn into a mesh.
        let minor_divisions = (extent / minor).round() as i32;
        for i in -minor_divisions..=minor_divisions {
            let offset = i as f32 * minor;
            if (offset / step).fract().abs() < 1e-4 {
                continue;
            }
            let at = centre.x + offset;
            let across = centre.z + offset;
            push_fading_line(
                &mut lines,
                Vec3::new(at, 0.0, centre.z - extent),
                Vec3::new(at, 0.0, centre.z + extent),
                &colour,
                0.3,
                ground,
                extent,
            );
            push_fading_line(
                &mut lines,
                Vec3::new(centre.x - extent, 0.0, across),
                Vec3::new(centre.x + extent, 0.0, across),
                &colour,
                0.3,
                ground,
                extent,
            );
        }

        self.geometry.lines = lines;
    }

    fn geometry(&self) -> &PassGeometry {
        &self.geometry
    }
}

/// The three world axes, through the origin.
pub struct AxesLayer {
    geometry: PassGeometry,
}

impl AxesLayer {
    /// The axes with nothing in them yet.
    pub fn new() -> Self {
        Self {
            geometry: PassGeometry::default(),
        }
    }
}

impl Default for AxesLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Layer for AxesLayer {
    fn id(&self) -> &str {
        "axes"
    }

    fn pass(&self) -> Pass {
        Pass::Overlay
    }

    fn enabled(&self, state: &CanvasState<'_>) -> bool {
        state.flags.axes
    }

    fn sync(&mut self, state: &CanvasState<'_>) {
        self.geometry = PassGeometry::default();
        if !state.flags.axes {
            return;
        }

        let extent = grid_step(state) * 20.0;
        let x = state.tokens.axis_x.normalized();
        let y = state.tokens.axis_y.normalized();
        let z = state.tokens.axis_z.normalized();

        let mut lines = Vec::new();
        push_solid_line(
            &mut lines,
            Vec3::new(-extent, 0.0, 0.0),
            Vec3::new(extent, 0.0, 0.0),
            &x,
        );
        push_solid_line(
            &mut lines,
            Vec3::new(0.0, 0.0, -extent),
            Vec3::new(0.0, 0.0, extent),
            &z,
        );
        push_solid_line(
            &mut lines,
            Vec3::new(0.0, -extent, 0.0),
            Vec3::new(0.0, extent, 0.0),
            &y,
        );

        self.geometry.lines = lines;
    }

    fn geometry(&self) -> &PassGeometry {
        &self.geometry
    }
}

/// The step the grid uses: a number that is one, two or five times a power
/// of ten.
///
/// The step follows the camera, so the grid always holds about the same
/// number of lines, whether the camera is close to the floor or far above
/// it.
pub fn grid_step(state: &CanvasState<'_>) -> f32 {
    let camera = state.camera;
    let distance = camera.position.distance(camera.target).max(0.01);
    let visible = 2.0 * distance * (camera.fov_y * 0.5).tan();
    nice_step(visible / 16.0).clamp(0.01, 1000.0)
}

/// The nearest number that is one, two or five times a power of ten.
fn nice_step(raw: f32) -> f32 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let magnitude = 10f32.powf(raw.log10().floor());
    let scaled = raw / magnitude;
    let multiple = if scaled < 1.5 {
        1.0
    } else if scaled < 3.5 {
        2.0
    } else if scaled < 7.5 {
        5.0
    } else {
        10.0
    };
    multiple * magnitude
}

/// The point on the floor plane under a point in space.
fn ground_point(position: Vec3) -> Vec3 {
    Vec3::new(position.x, 0.0, position.z)
}

/// A point on the floor plane, snapped to the grid's step.
///
/// The grid does not slide under the camera: it jumps a step at a time, so
/// the lines stay where the eye expects them.
fn snapped(point: Vec3, step: f32) -> Vec3 {
    Vec3::new(
        (point.x / step).round() * step,
        0.0,
        (point.z / step).round() * step,
    )
}

/// Push a line that fades with its distance from the point under the
/// camera.
///
/// The line is cut into pieces, because the fade is worked out for each
/// piece and a line drawn as one piece would be as bright as its two ends.
fn push_fading_line(
    lines: &mut Vec<CanvasLine>,
    from: Vec3,
    to: Vec3,
    colour: &[f32; 3],
    alpha: f32,
    ground: Vec3,
    extent: f32,
) {
    for piece in 0..PIECES {
        let start = from.lerp(to, piece as f32 / PIECES as f32);
        let end = from.lerp(to, (piece + 1) as f32 / PIECES as f32);
        // The piece is as bright as the average of its two ends, which is
        // what it would have been had the fade been worked out along the
        // piece rather than for the piece.
        let fade = (fade_at(start, ground, extent) + fade_at(end, ground, extent)) * 0.5;
        lines.push(CanvasLine {
            start: start.to_array(),
            end: end.to_array(),
            color: [colour[0], colour[1], colour[2], alpha * fade],
            width: WIDTH,
        });
    }
}

/// Push a line that does not fade.
fn push_solid_line(
    lines: &mut Vec<CanvasLine>,
    from: Vec3,
    to: Vec3,
    colour: &[f32; 3],
) {
    lines.push(CanvasLine {
        start: from.to_array(),
        end: to.to_array(),
        color: [colour[0], colour[1], colour[2], 1.0],
        width: AXIS_WIDTH,
    });
}

/// How bright a point of the grid is: full near the camera, gone at the
/// edge of the grid.
fn fade_at(point: Vec3, ground: Vec3, extent: f32) -> f32 {
    if !extent.is_finite() || extent <= 0.0 {
        return 1.0;
    }
    let dx = point.x - ground.x;
    let dz = point.z - ground.z;
    let distance = (dx * dx + dz * dz).sqrt() / extent;
    (1.0 - distance * distance).clamp(0.0, 1.0)
}
