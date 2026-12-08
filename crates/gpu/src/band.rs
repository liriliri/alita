//! Turning a line into a band on the screen.
//!
//! A line on the screen is not a hairline: it is a band of a fixed number
//! of pixels, with soft edges, however near or far the thing it draws is.
//! That is how Blender draws its lines, and it is the difference between a
//! line and a row of stairs.
//!
//! The band is worked out here, on the computer, because that is where the
//! camera is: the two ends of the line are put through the same matrix the
//! scene is drawn with, and the band is the rectangle between them, in
//! pixels.

use alita_compose::CanvasLine;
use alita_geom::{Mat4, Vec4};
use bytemuck::{Pod, Zeroable};

/// A line shorter than this on the screen is a point, and a point has no
/// width to speak of.
const SHORTEST: f32 = 1e-4;

/// The band of a line: the four corners of it, and the line it was made
/// from.
///
/// The corners are in clip space, because that is the space the picture is
/// drawn in. The two ends of the line are in pixels, because that is where
/// the softness of its edges is worked out.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Band {
    /// The four corners of the band, in clip space.
    ///
    /// They are in the order the band is drawn in: the two ends of the
    /// line, each of them on either side of it.
    pub corners: [[f32; 4]; 4],
    /// Where the line starts, in pixels.
    pub start: [f32; 2],
    /// Where the line ends, in pixels.
    pub end: [f32; 2],
    /// The colour of the line.
    pub color: [f32; 4],
    /// How far the band reaches from the middle of the line, in pixels.
    pub half_width: f32,
}

/// The band of a line, if the line can be seen.
///
/// The line is cut at the near plane of the camera, so a line that goes
/// behind the eye is drawn as far as it can be seen and no further.
pub fn band_of(
    line: &CanvasLine,
    view_projection: &Mat4,
    viewport: [f32; 2],
    near: f32,
) -> Option<Band> {
    let start = view_projection * Vec4::new(line.start[0], line.start[1], line.start[2], 1.0);
    let end = view_projection * Vec4::new(line.end[0], line.end[1], line.end[2], 1.0);

    // A line that is behind the eye is cut at the near plane, so that the
    // part of it that can be seen is drawn and the rest is left out.
    let (start, end) = match (start.w < near, end.w < near) {
        (true, true) => return None,
        (true, false) => {
            let t = (near - start.w) / (end.w - start.w);
            (between(start, end, t), end)
        }
        (false, true) => {
            let t = (near - start.w) / (end.w - start.w);
            (start, between(start, end, t))
        }
        (false, false) => (start, end),
    };

    // Where the two ends of the line are on the screen.
    let from = pixels_of(start, viewport);
    let to = pixels_of(end, viewport);

    // The band runs across the line, so it is as wide as the line says it
    // is, however far away the line is.
    let along = [to[0] - from[0], to[1] - from[1]];
    let length = (along[0] * along[0] + along[1] * along[1]).sqrt();
    if length < SHORTEST {
        return None;
    }
    let half_width = (line.width * 0.5).max(0.0);
    let across = [
        -along[1] / length * half_width,
        along[0] / length * half_width,
    ];

    // The picture counts two units across the whole of it, and its y axis
    // points the other way, so the offset across the line is turned back
    // into the units of the picture.
    let offset = [
        across[0] * 2.0 / viewport[0].max(1.0),
        -across[1] * 2.0 / viewport[1].max(1.0),
    ];

    Some(Band {
        corners: [
            shifted(start, offset, -1.0),
            shifted(start, offset, 1.0),
            shifted(end, offset, -1.0),
            shifted(end, offset, 1.0),
        ],
        start: from,
        end: to,
        color: line.color,
        half_width,
    })
}

/// Where a point of the picture is on the screen, in pixels.
fn pixels_of(clip: Vec4, viewport: [f32; 2]) -> [f32; 2] {
    let ndc = clip.truncate() / clip.w;
    [
        (ndc.x * 0.5 + 0.5) * viewport[0],
        (0.5 - ndc.y * 0.5) * viewport[1],
    ]
}

/// A corner of the band: the end of a line, moved to one side of it.
fn shifted(clip: Vec4, offset: [f32; 2], side: f32) -> [f32; 4] {
    [
        clip.x + offset[0] * side * clip.w,
        clip.y + offset[1] * side * clip.w,
        clip.z,
        clip.w,
    ]
}

/// A point between two others.
fn between(a: Vec4, b: Vec4, t: f32) -> Vec4 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use alita_compose::Camera;
    use alita_geom::Vec3;

    /// A picture of so many pixels.
    const VIEWPORT: [f32; 2] = [800.0, 600.0];

    /// A line of a given width.
    fn a_line(start: [f32; 3], end: [f32; 3], width: f32) -> CanvasLine {
        CanvasLine {
            start,
            end,
            color: [1.0, 1.0, 1.0, 1.0],
            width,
        }
    }

    /// Where a corner of a band is on the screen, in pixels.
    fn corner_at(band: &Band, corner: usize) -> [f32; 2] {
        pixels_of(Vec4::from_array(band.corners[corner]), VIEWPORT)
    }

    /// How wide a band is on the screen, in pixels.
    fn width_of(band: &Band) -> f32 {
        let a = corner_at(band, 0);
        let b = corner_at(band, 1);
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    /// The camera looking at the origin from in front of it.
    fn camera() -> Camera {
        Camera::orbit(Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO)
    }

    #[test]
    fn a_line_is_the_width_it_says() {
        let camera = camera();
        let matrix = camera.view_projection(VIEWPORT[0] / VIEWPORT[1]);
        let line = a_line([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 3.0);

        let band = band_of(&line, &matrix, VIEWPORT, camera.near).expect("the line is in front");

        assert!(
            (width_of(&band) - 3.0).abs() < 1e-3,
            "the band is {} pixels wide",
            width_of(&band)
        );
    }

    #[test]
    fn a_line_is_the_same_width_whether_it_is_near_or_far() {
        let line = a_line([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 2.0);

        let close = camera();
        let far = Camera::orbit(Vec3::new(0.0, 0.0, 100.0), Vec3::ZERO);
        let aspect = VIEWPORT[0] / VIEWPORT[1];
        let close = band_of(&line, &close.view_projection(aspect), VIEWPORT, close.near)
            .expect("the line is in front");
        let far =
            band_of(&line, &far.view_projection(aspect), VIEWPORT, far.near).expect("the line is in front");

        assert!(
            (width_of(&close) - width_of(&far)).abs() < 1e-3,
            "the line was {} pixels wide up close and {} pixels wide far away",
            width_of(&close),
            width_of(&far)
        );
    }

    #[test]
    fn the_band_runs_across_the_line() {
        let camera = camera();
        let matrix = camera.view_projection(VIEWPORT[0] / VIEWPORT[1]);
        let line = a_line([-1.0, -1.0, 0.0], [1.0, 1.0, 0.0], 3.0);

        let band = band_of(&line, &matrix, VIEWPORT, camera.near).expect("the line is in front");

        let a = corner_at(&band, 0);
        let b = corner_at(&band, 1);
        let across = [b[0] - a[0], b[1] - a[1]];
        let along = [band.end[0] - band.start[0], band.end[1] - band.start[1]];
        let dot = across[0] * along[0] + across[1] * along[1];
        let lengths = (across[0] * across[0] + across[1] * across[1]).sqrt()
            * (along[0] * along[0] + along[1] * along[1]).sqrt();
        assert!(
            dot.abs() < lengths * 1e-3,
            "the band runs along the line and not across it"
        );
    }

    #[test]
    fn a_line_behind_the_eye_is_not_drawn() {
        let camera = camera();
        let matrix = camera.view_projection(VIEWPORT[0] / VIEWPORT[1]);
        // The camera looks at the origin, so what is behind it is out of
        // the picture.
        let line = a_line([0.0, 0.0, 20.0], [0.0, 0.0, 30.0], 3.0);

        assert!(
            band_of(&line, &matrix, VIEWPORT, camera.near).is_none(),
            "a line behind the eye was drawn"
        );
    }

    #[test]
    fn a_line_that_passes_the_eye_is_cut_at_the_near_plane() {
        let camera = camera();
        let matrix = camera.view_projection(VIEWPORT[0] / VIEWPORT[1]);
        // The far end of this line is behind the eye. It stands to one
        // side, so that it is still a line on the screen and not a point.
        let line = a_line([1.0, 0.0, -10.0], [1.0, 0.0, 20.0], 3.0);

        let band =
            band_of(&line, &matrix, VIEWPORT, camera.near).expect("part of the line can be seen");

        let cut = band.corners[2][3];
        assert!(
            (cut - camera.near).abs() < 1e-3,
            "the line was cut at {cut} and not at the near plane"
        );
    }
}
