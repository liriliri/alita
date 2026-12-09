//! The points of an ellipse.
//!
//! An ellipse is drawn as a polygon of so many points, and the more there
//! are the rounder it looks. The icons of the toolbar and the balls of the
//! shading modes are both drawn this way.

/// The points of an ellipse, round and about.
///
/// The centre is where the ellipse is, and the two radii say how wide it
/// is and how tall it is.
pub fn points(centre: (f32, f32), across: f32, up: f32, steps: usize) -> Vec<(f32, f32)> {
    (0..steps)
        .map(|step| {
            let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
            (
                centre.0 + angle.cos() * across,
                centre.1 + angle.sin() * up,
            )
        })
        .collect()
}
