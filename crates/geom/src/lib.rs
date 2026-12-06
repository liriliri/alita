//! Linear algebra and spatial primitives for Alita.
//!
//! L0 foundation: this crate depends on no other workspace crate, so every layer
//! above can rely on it. It re-exports the core vector and matrix types and adds
//! the 3D-specific helpers the rest of the app needs: axis-aligned bounds, rays,
//! planes, and a transform that can move a point, a direction, or a whole basis.

pub use glam::{Affine3A, Mat3, Mat4, Quat, Vec2, Vec3, Vec3A, Vec4};
pub use glam::camera;

use serde::{Deserialize, Serialize};

/// An axis-aligned bounding box, stored as its min and max corner.
///
/// A default box is empty (min greater than max on every axis);
/// [Aabb::from_points] and [Aabb::expand] grow it into a real one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Aabb {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Aabb {
    /// The empty box: every point is outside it.
    pub const EMPTY: Aabb = Aabb {
        min: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        max: Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    /// A box spanning the two corners, in any order.
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    /// The smallest box containing every point.
    pub fn from_points(points: impl IntoIterator<Item = Vec3>) -> Self {
        let mut b = Aabb::EMPTY;
        for p in points {
            b.expand(p);
        }
        b
    }

    /// Grow the box to contain p. An empty box becomes a degenerate one at p.
    pub fn expand(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    /// The union of two boxes.
    pub fn union(&self, other: &Aabb) -> Aabb {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        Aabb {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Whether the box contains no points at all.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    /// The middle of the box.
    pub fn center(&self) -> Vec3 {
        if self.is_empty() {
            Vec3::ZERO
        } else {
            (self.min + self.max) * 0.5
        }
    }

    /// The size of the box along each axis.
    pub fn size(&self) -> Vec3 {
        if self.is_empty() {
            Vec3::ZERO
        } else {
            self.max - self.min
        }
    }

    /// The half-size of the box along each axis.
    pub fn half_extents(&self) -> Vec3 {
        self.size() * 0.5
    }

    /// The length of the box diagonal.
    pub fn diagonal(&self) -> f32 {
        self.size().length()
    }

    /// A sphere containing the whole box.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        (self.center(), self.half_extents().length())
    }

    /// Whether p is inside the box (inclusive of the faces).
    pub fn contains(&self, p: Vec3) -> bool {
        !self.is_empty()
            && p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
            && p.z >= self.min.z
            && p.z <= self.max.z
    }

    /// The eight corners, in a stable order.
    pub fn corners(&self) -> [Vec3; 8] {
        [
            Vec3::new(self.min.x, self.min.y, self.min.z),
            Vec3::new(self.max.x, self.min.y, self.min.z),
            Vec3::new(self.max.x, self.max.y, self.min.z),
            Vec3::new(self.min.x, self.max.y, self.min.z),
            Vec3::new(self.min.x, self.min.y, self.max.z),
            Vec3::new(self.max.x, self.min.y, self.max.z),
            Vec3::new(self.max.x, self.max.y, self.max.z),
            Vec3::new(self.min.x, self.max.y, self.max.z),
        ]
    }

    /// The box that contains this one after m is applied to it.
    ///
    /// This is the axis-aligned bound of the transformed corners, so it can be
    /// larger than the box itself when the transform rotates it.
    pub fn transform(&self, m: &Mat4) -> Aabb {
        if self.is_empty() {
            return *self;
        }
        Aabb::from_points(self.corners().map(|c| m.transform_point3(c)))
    }
}

/// A ray: an origin and a unit direction.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    /// A ray from origin along direction, normalized.
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalize_or_zero(),
        }
    }

    /// The point at distance t along the ray.
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }
}

/// The result of intersecting a ray with a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Where the ray met the triangle.
    pub point: Vec3,
    /// The distance along the ray.
    pub distance: f32,
    /// The barycentric coordinates of the hit in the triangle.
    pub barycentric: Vec2,
}

/// Intersect a ray with a triangle given by its three vertices.
///
/// Uses the Moller-Trumbore method. Returns None when the ray misses the
/// triangle or hits it behind the origin.
pub fn ray_triangle(ray: &Ray, a: Vec3, b: Vec3, c: Vec3) -> Option<RayHit> {
    const EPSILON: f32 = 1e-8;

    let edge1 = b - a;
    let edge2 = c - a;
    let pvec = ray.direction.cross(edge2);
    let det = edge1.dot(pvec);
    if det.abs() < EPSILON {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = ray.origin - a;
    let u = tvec.dot(pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qvec = tvec.cross(edge1);
    let v = ray.direction.dot(qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = edge2.dot(qvec) * inv_det;
    if distance < 0.0 {
        return None;
    }
    Some(RayHit {
        point: ray.at(distance),
        distance,
        barycentric: Vec2::new(u, v),
    })
}

/// Intersect a ray with a box, returning the near and far hit distances.
///
/// Returns None when the ray misses the box entirely.
pub fn ray_aabb(ray: &Ray, bounds: &Aabb) -> Option<(f32, f32)> {
    if bounds.is_empty() {
        return None;
    }
    let mut t_min = f32::NEG_INFINITY;
    let mut t_max = f32::INFINITY;

    for axis in 0..3 {
        let origin = ray.origin[axis];
        let dir = ray.direction[axis];
        let min = bounds.min[axis];
        let max = bounds.max[axis];

        if dir.abs() < f32::EPSILON {
            // The ray runs parallel to this slab: it can only hit if the origin
            // is inside it.
            if origin < min || origin > max {
                return None;
            }
            continue;
        }
        let inv = 1.0 / dir;
        let mut t0 = (min - origin) * inv;
        let mut t1 = (max - origin) * inv;
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        t_min = t_min.max(t0);
        t_max = t_max.min(t1);
        if t_min > t_max {
            return None;
        }
    }

    if t_max < 0.0 {
        return None;
    }
    Some((t_min.max(0.0), t_max))
}

/// The angles of a point around a target: the yaw around the vertical axis
/// and the pitch above the horizon.
///
/// The yaw is measured so that the point sits at x = r cos(yaw) and
/// z = r sin(yaw). This is the convention the camera uses everywhere, so the
/// pointer and the orbit command turn it the same way.
pub fn spherical_angles(offset: Vec3) -> (f32, f32) {
    let radius = offset.length().max(1e-6);
    let yaw = offset.z.atan2(offset.x);
    let pitch = (offset.y / radius).clamp(-1.0, 1.0).asin();
    (yaw, pitch)
}

/// A point on the sphere around a target, from its angles.
///
/// The angles are the ones [spherical_angles] gives.
pub fn spherical_position(target: Vec3, radius: f32, yaw: f32, pitch: f32) -> Vec3 {
    target
        + Vec3::new(
            radius * yaw.cos() * pitch.cos(),
            radius * pitch.sin(),
            radius * yaw.sin() * pitch.cos(),
        )
}

/// Intersect a ray with an infinite plane, returning the distance along the ray.
///
/// Returns None when the ray runs parallel to the plane.
pub fn ray_plane(ray: &Ray, normal: Vec3, point_on_plane: Vec3) -> Option<f32> {
    let denom = ray.direction.dot(normal);
    if denom.abs() < 1e-8 {
        return None;
    }
    let t = (point_on_plane - ray.origin).dot(normal) / denom;
    if t < 0.0 { None } else { Some(t) }
}

/// A rigid transform with separate translation, rotation and scale.
///
/// Kept separate from Mat4 so a scene can store an editable TRS and rebuild the
/// matrix on demand, rather than storing an opaque matrix that cannot be animated.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    /// The transform that changes nothing.
    pub const IDENTITY: Transform = Transform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// A transform with only a translation.
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::IDENTITY
        }
    }

    /// A transform with only a rotation.
    pub fn from_rotation(rotation: Quat) -> Self {
        Self {
            rotation,
            ..Self::IDENTITY
        }
    }

    /// A transform with only a scale.
    pub fn from_scale(scale: Vec3) -> Self {
        Self {
            scale,
            ..Self::IDENTITY
        }
    }

    /// The equivalent 4x4 matrix.
    pub fn to_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// Move a point by the transform.
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.to_matrix().transform_point3(p)
    }

    /// Move a direction by the transform, ignoring the translation.
    pub fn transform_direction(&self, d: Vec3) -> Vec3 {
        self.to_matrix().transform_vector3(d)
    }

    /// The transform that applies self and then other.
    ///
    /// This is the composition of two rigid transforms with scale. The result is
    /// exact when both scales are uniform. With a non-uniform scale the result
    /// is the usual TRS approximation, because a scaled rotation cannot in
    /// general be written back as one translation, one rotation and one scale.
    pub fn then(&self, other: &Transform) -> Transform {
        Transform {
            translation: other.rotation * (other.scale * self.translation) + other.translation,
            rotation: other.rotation * self.rotation,
            scale: other.scale * self.scale,
        }
    }

    /// The inverse transform.
    ///
    /// Exact for a uniform scale, where the transform is a similarity and its
    /// inverse is the same kind of transform. With a non-uniform scale the
    /// result is an approximation, for the reason given on [Transform::then].
    /// Use [Transform::inverse_matrix] when the exact inverse is needed.
    ///
    /// A scale of zero on any axis has no inverse; the result falls back to
    /// identity on that axis rather than producing infinities.
    pub fn inverse(&self) -> Transform {
        let safe = Vec3::new(
            if self.scale.x.abs() < 1e-12 {
                1.0
            } else {
                1.0 / self.scale.x
            },
            if self.scale.y.abs() < 1e-12 {
                1.0
            } else {
                1.0 / self.scale.y
            },
            if self.scale.z.abs() < 1e-12 {
                1.0
            } else {
                1.0 / self.scale.z
            },
        );
        let rotation = self.rotation.inverse();
        Transform {
            translation: rotation * (-(self.translation * safe)),
            rotation,
            scale: safe,
        }
    }

    /// The exact inverse, as a matrix.
    ///
    /// Unlike [Transform::inverse] this never loses anything to the limits of
    /// the translation-rotation-scale form.
    pub fn inverse_matrix(&self) -> Mat4 {
        self.to_matrix().inverse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orbit_angles_round_trip() {
        for (yaw, pitch) in [(0.0, 0.0), (0.9, 0.4), (-1.3, -0.6), (2.5, 1.2)] {
            let target = Vec3::new(1.0, 2.0, 3.0);
            let point = spherical_position(target, 5.0, yaw, pitch);
            let (back_yaw, back_pitch) = spherical_angles(point - target);
            assert!(
                (back_yaw - yaw).abs() < 1e-4,
                "yaw {yaw} came back as {back_yaw}"
            );
            assert!(
                (back_pitch - pitch).abs() < 1e-4,
                "pitch {pitch} came back as {back_pitch}"
            );
        }
    }

    #[test]
    fn the_orbit_keeps_the_distance_to_the_target() {
        let target = Vec3::new(4.0, -1.0, 2.0);
        let point = spherical_position(target, 7.5, 1.2, -0.4);
        assert!((point.distance(target) - 7.5).abs() < 1e-3);
    }

    #[test]
    fn empty_box_is_empty_and_grows() {
        let mut b = Aabb::EMPTY;
        assert!(b.is_empty());
        b.expand(Vec3::new(1.0, 2.0, 3.0));
        b.expand(Vec3::new(-1.0, 0.0, 3.0));
        assert!(!b.is_empty());
        assert_eq!(b.min, Vec3::new(-1.0, 0.0, 3.0));
        assert_eq!(b.max, Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn box_contains_its_corners() {
        let b = Aabb::new(Vec3::ZERO, Vec3::new(2.0, 4.0, 6.0));
        for c in b.corners() {
            assert!(b.contains(c), "{c:?} should be inside {b:?}");
        }
        assert!(!b.contains(Vec3::new(1.0, 1.0, 7.0)));
    }

    #[test]
    fn transformed_box_bounds_the_rotated_corners() {
        let b = Aabb::new(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
        let m = Mat4::from_rotation_y(std::f32::consts::FRAC_PI_4);
        let t = b.transform(&m);
        // A 45 degree rotation grows the X and Z extent by sqrt(2).
        assert!((t.half_extents().x - 2f32.sqrt()).abs() < 1e-5);
        assert!((t.half_extents().z - 2f32.sqrt()).abs() < 1e-5);
        assert!((t.half_extents().y - 1.0).abs() < 1e-5);
    }

    #[test]
    fn ray_hits_the_triangle_it_points_at() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = ray_triangle(
            &ray,
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        )
        .expect("ray should hit");
        assert!((hit.distance - 5.0).abs() < 1e-5);
        assert!(hit.point.x.abs() < 1e-5);
    }

    #[test]
    fn ray_misses_a_triangle_beside_it() {
        let ray = Ray::new(Vec3::new(5.0, 5.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(
            ray_triangle(
                &ray,
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            )
            .is_none()
        );
    }

    #[test]
    fn ray_hits_a_box_and_reports_both_distances() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, -5.0), Vec3::new(0.0, 0.0, 1.0));
        let b = Aabb::new(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
        let (near, far) = ray_aabb(&ray, &b).expect("ray should hit the box");
        assert!((near - 4.0).abs() < 1e-5);
        assert!((far - 6.0).abs() < 1e-5);
    }

    #[test]
    fn transform_inverse_restores_the_point() {
        // A uniform scale makes the transform a similarity, so its inverse is
        // exactly representable as a transform again.
        let t = Transform {
            translation: Vec3::new(3.0, -2.0, 5.0),
            rotation: Quat::from_rotation_y(0.7),
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        let p = Vec3::new(1.0, 2.0, 3.0);
        let back = t.inverse().transform_point(t.transform_point(p));
        assert!((back - p).length() < 1e-4);
    }

    #[test]
    fn inverse_matrix_is_exact_even_for_a_non_uniform_scale() {
        let t = Transform {
            translation: Vec3::new(3.0, -2.0, 5.0),
            rotation: Quat::from_rotation_y(0.7),
            scale: Vec3::new(2.0, 0.5, 1.5),
        };
        let p = Vec3::new(1.0, 2.0, 3.0);
        let back = t
            .inverse_matrix()
            .transform_point3(t.to_matrix().transform_point3(p));
        assert!((back - p).length() < 1e-4);
    }

    #[test]
    fn transform_then_applies_in_order() {
        let move_x = Transform::from_translation(Vec3::new(1.0, 0.0, 0.0));
        let scale = Transform::from_scale(Vec3::new(2.0, 2.0, 2.0));
        // move_x then scale: the translation is scaled too.
        let combined = move_x.then(&scale);
        assert_eq!(combined.transform_point(Vec3::ZERO), Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn zero_scale_inverse_stays_finite() {
        let t = Transform {
            translation: Vec3::new(1.0, 1.0, 1.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(0.0, 1.0, 1.0),
        };
        let inv = t.inverse();
        assert!(inv.scale.x.is_finite());
        assert_eq!(inv.scale.x, 1.0);
    }
}
