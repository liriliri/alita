//! Mesh data: the vertices, edges and faces an object is made of.
//!
//! L0 foundation. A Mesh stores positions and normals as flat arrays, and
//! its faces as index loops into those arrays, so a quad is four corners
//! rather than two triangles. That keeps the data editable: the renderer
//! triangulates on the way out, the modeller keeps the quads.
//!
//! A face says which of the node's materials it is drawn with, so one mesh
//! may be made of several pieces, each with its own material. The materials
//! themselves belong to the node and not to the mesh, because that is where
//! a modeller expects to find them.

use std::cell::RefCell;
use std::collections::BTreeMap;

use alita_geom::{Aabb, Vec2, Vec3};
use earcut::Earcut;
use serde::{Deserialize, Serialize};

/// One face of a mesh: a loop of vertex indices, wound counter-clockwise when
/// seen from the front.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    /// Indices into Mesh::positions, in winding order.
    pub indices: Vec<u32>,
    /// Which of the node's materials the face is drawn with.
    ///
    /// It is the slot of the material, counted from the start of the node's
    /// list of materials. None means the first one, so a face that was made
    /// before the node had any materials still has somewhere to go.
    pub material: Option<u32>,
}

impl Face {
    /// A face over the given vertex indices.
    pub fn new(indices: Vec<u32>) -> Self {
        Self {
            indices,
            material: None,
        }
    }

    /// A face over the given vertex indices, drawn with the given material.
    pub fn with_material(indices: Vec<u32>, material: Option<u32>) -> Self {
        Self { indices, material }
    }

    /// How many vertices the face has.
    pub fn len(&self) -> usize {
        self.indices.len()
    }

    /// Whether the face has no vertices.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// A polygonal mesh.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Vertex positions.
    pub positions: Vec<Vec3>,
    /// Per-vertex normals. Empty means "compute them".
    pub normals: Vec<Vec3>,
    /// The texture coordinates of the vertices, if the mesh has any.
    ///
    /// They are either empty, which means the mesh has none, or one per
    /// vertex, in the same order as the positions.
    pub uvs: Vec<Vec2>,
    /// The tangents of the vertices, if the mesh has any.
    ///
    /// A tangent says which way the texture runs across the surface, and
    /// the fourth number says which way the texture turns. They are either
    /// empty, which means the mesh has none, or one per vertex, in the same
    /// order as the positions.
    pub tangents: Vec<[f32; 4]>,
    /// Faces, each a loop of vertex indices.
    pub faces: Vec<Face>,
}

impl Mesh {
    /// An empty mesh.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many vertices the mesh has.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// How many faces the mesh has.
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }

    /// The bounds of the mesh, or an empty box when it has no vertices.
    pub fn bounds(&self) -> Aabb {
        Aabb::from_points(self.positions.iter().copied())
    }

    /// Add a vertex, returning its index.
    pub fn add_vertex(&mut self, position: Vec3) -> u32 {
        self.positions.push(position);
        if !self.uvs.is_empty() {
            // The texture coordinates stay one per vertex.
            self.uvs.push(Vec2::ZERO);
        }
        (self.positions.len() - 1) as u32
    }

    /// Whether the mesh has texture coordinates.
    pub fn has_uvs(&self) -> bool {
        !self.uvs.is_empty()
    }

    /// The texture coordinate of a vertex, or zero when the mesh has none.
    pub fn uv_of(&self, index: u32) -> Vec2 {
        self.uvs.get(index as usize).copied().unwrap_or(Vec2::ZERO)
    }

    /// Set the texture coordinate of a vertex.
    ///
    /// A mesh that had no texture coordinates gets one for every vertex, so
    /// that the coordinates stay one per vertex.
    pub fn set_uv(&mut self, index: u32, uv: Vec2) {
        let index = index as usize;
        if self.uvs.is_empty() {
            self.uvs = vec![Vec2::ZERO; self.positions.len().max(index + 1)];
        }
        if let Some(slot) = self.uvs.get_mut(index) {
            *slot = uv;
        }
    }

    /// Set the texture coordinates of every vertex.
    pub fn set_uvs(&mut self, uvs: Vec<Vec2>) {
        self.uvs = uvs;
    }

    /// Whether the mesh has tangents.
    pub fn has_tangents(&self) -> bool {
        !self.tangents.is_empty()
    }

    /// The tangent of a vertex, or the tangent along the first axis when the
    /// mesh has none.
    pub fn tangent_of(&self, index: u32) -> [f32; 4] {
        self.tangents
            .get(index as usize)
            .copied()
            .unwrap_or([1.0, 0.0, 0.0, 1.0])
    }

    /// Set the tangents of every vertex.
    pub fn set_tangents(&mut self, tangents: Vec<[f32; 4]>) {
        self.tangents = tangents;
    }

    /// Add a face over the given vertex indices.
    pub fn add_face(&mut self, indices: Vec<u32>) -> u32 {
        self.faces.push(Face::new(indices));
        (self.faces.len() - 1) as u32
    }

    /// The vertices of a face, in order.
    pub fn face_vertices(&self, face: usize) -> Option<Vec<Vec3>> {
        let f = self.faces.get(face)?;
        Some(
            f.indices
                .iter()
                .filter_map(|&i| self.positions.get(i as usize).copied())
                .collect(),
        )
    }

    /// The centre of a face.
    pub fn face_center(&self, face: usize) -> Option<Vec3> {
        let verts = self.face_vertices(face)?;
        if verts.is_empty() {
            return None;
        }
        Some(verts.iter().sum::<Vec3>() / verts.len() as f32)
    }

    /// The normal of a face, computed from its winding (Newell's method).
    ///
    /// Returns None for a face with fewer than three vertices.
    pub fn face_normal(&self, face: usize) -> Option<Vec3> {
        let verts = self.face_vertices(face)?;
        if verts.len() < 3 {
            return None;
        }
        Some(polygon_normal(&verts))
    }

    /// The triangles the mesh renders as, each three vertex indices.
    ///
    /// Faces are triangulated with a fan for convex polygons and ear clipping for
    /// concave ones, so a non-convex quad still renders correctly.
    pub fn triangles(&self) -> Vec<[u32; 3]> {
        let mut out = Vec::new();
        for index in 0..self.faces.len() {
            out.extend(self.face_triangles(index));
        }
        out
    }

    /// The faces of the mesh, grouped by the material they are drawn with.
    ///
    /// The groups come back in the order the materials first appear, so the
    /// drawing of a mesh does not change when its faces are put in another
    /// order. A face with no material of its own is drawn with the first
    /// one, because a mesh always has somewhere for it to go.
    pub fn faces_by_material(&self) -> Vec<(u32, Vec<usize>)> {
        let mut groups: Vec<(u32, Vec<usize>)> = Vec::new();
        for (index, face) in self.faces.iter().enumerate() {
            let slot = face.material.unwrap_or(0);
            match groups.iter_mut().find(|(s, _)| *s == slot) {
                Some((_, faces)) => faces.push(index),
                None => groups.push((slot, vec![index])),
            }
        }
        groups
    }

    /// The triangles one face is drawn as.
    ///
    /// A face with fewer than three corners is drawn as nothing.
    pub fn face_triangles(&self, face: usize) -> Vec<[u32; 3]> {
        let Some(face) = self.faces.get(face) else {
            return Vec::new();
        };
        if face.indices.len() < 3 {
            return Vec::new();
        }
        if face.indices.len() == 3 {
            return vec![[face.indices[0], face.indices[1], face.indices[2]]];
        }
        triangulate(&face.indices, &self.positions)
    }

    /// Compute smooth per-vertex normals from the face normals.
    ///
    /// Vertices shared by faces get the sum of their face normals, normalized.
    /// Hard edges are not represented: a vertex shared by a cube's faces gets one
    /// averaged normal. Use Mesh::split_hard_edges first when that matters.
    pub fn compute_normals(&mut self) {
        self.normals = self.computed_normals();
    }

    /// The normals of the mesh, worked out from its faces.
    ///
    /// The mesh is not changed: the normals are worked out into a buffer of
    /// their own, so a caller can have them without touching the model.
    /// That matters for the renderer, which wants the normals of a mesh
    /// that has none without writing them into the document.
    pub fn computed_normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.positions.len()];
        for face in &self.faces {
            let Some(n) = self.face_normal_of(face) else {
                continue;
            };
            for &i in &face.indices {
                if let Some(slot) = normals.get_mut(i as usize) {
                    *slot += n;
                }
            }
        }
        for n in &mut normals {
            *n = n.normalize_or_zero();
        }
        normals
    }

    /// The normal of a face given the face itself.
    fn face_normal_of(&self, face: &Face) -> Option<Vec3> {
        if face.indices.len() < 3 {
            return None;
        }
        let verts: Vec<Vec3> = face
            .indices
            .iter()
            .filter_map(|&i| self.positions.get(i as usize).copied())
            .collect();
        if verts.len() < 3 {
            return None;
        }
        Some(polygon_normal(&verts))
    }

    /// Split vertices so that each face gets its own copy of its corners.
    ///
    /// After this, every face has its own vertices, so smooth normals computed
    /// afterwards give hard edges. This is what a cube needs to look like a cube.
    pub fn split_hard_edges(&mut self) {
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut tangents = Vec::new();
        let keep_uvs = self.uvs.len() == self.positions.len();
        let keep_tangents = self.tangents.len() == self.positions.len();
        let mut faces = Vec::with_capacity(self.faces.len());
        for face in &self.faces {
            let mut indices = Vec::with_capacity(face.indices.len());
            for &i in &face.indices {
                let Some(&p) = self.positions.get(i as usize) else {
                    continue;
                };
                positions.push(p);
                if keep_uvs {
                    uvs.push(self.uv_of(i));
                }
                if keep_tangents {
                    tangents.push(self.tangent_of(i));
                }
                indices.push((positions.len() - 1) as u32);
            }
            faces.push(Face {
                indices,
                material: face.material,
            });
        }
        self.positions = positions;
        if keep_uvs {
            self.uvs = uvs;
        } else {
            self.uvs.clear();
        }
        if keep_tangents {
            self.tangents = tangents;
        } else {
            self.tangents.clear();
        }
        self.faces = faces;
        self.normals.clear();
    }

    /// The edges that draw the outline of the mesh.
    ///
    /// `towards` says, for each face, whether that face faces the eye.
    /// An edge is on the outline when the faces that share it face
    /// different ways: one of them towards the eye and the other away
    /// from it. Those are the edges that separate the shape of the mesh
    /// from what is behind it, which is what an outline is.
    ///
    /// An edge that only one face uses is on the outline as well, when
    /// that face is towards the eye, because the mesh ends there.
    ///
    /// Which way a face faces is a question about the view rather than
    /// about the mesh, so the caller says which way each face points.
    pub fn silhouette_edges(&self, towards: impl Fn(usize) -> bool) -> Vec<(u32, u32)> {
        // The faces beside each edge, matched by where the edge is.
        let mut beside: BTreeMap<EdgeKey, (Vec<usize>, (u32, u32))> = BTreeMap::new();
        for (index, face) in self.faces.iter().enumerate() {
            let n = face.indices.len();
            for i in 0..n {
                let a = face.indices[i];
                let b = face.indices[(i + 1) % n];
                if a == b {
                    continue;
                }
                let (Some(&pa), Some(&pb)) = (
                    self.positions.get(a as usize),
                    self.positions.get(b as usize),
                ) else {
                    continue;
                };
                let entry = beside
                    .entry(edge_key(pa, pb))
                    .or_insert_with(|| (Vec::new(), (a, b)));
                entry.0.push(index);
            }
        }

        // An edge is on the outline when the faces beside it face
        // different ways. An edge with only one face beside it is on the
        // outline when that face is towards the eye.
        let mut out = Vec::new();
        for (faces, edge) in beside.into_values() {
            let front = faces.iter().filter(|&&f| towards(f)).count();
            let back = faces.len() - front;
            let on_outline = (front > 0 && back > 0) || (faces.len() == 1 && front == 1);
            if on_outline {
                out.push(edge);
            }
        }
        out
    }

    /// The edges of the mesh, each as an ordered pair of vertex indices.
    ///
    /// Each edge appears once, even when two faces share it.
    pub fn edges(&self) -> Vec<(u32, u32)> {
        let mut seen = BTreeMap::new();
        let mut out = Vec::new();
        for face in &self.faces {
            for i in 0..face.indices.len() {
                let a = face.indices[i];
                let b = face.indices[(i + 1) % face.indices.len()];
                if a == b {
                    continue;
                }
                // Store the edge under its smaller-first key so it is found from
                // either side.
                let key = if a < b { (a, b) } else { (b, a) };
                if seen.insert(key, ()).is_none() {
                    out.push((a, b));
                }
            }
        }
        out
    }

    /// Move every vertex by offset.
    pub fn translate(&mut self, offset: Vec3) {
        for p in &mut self.positions {
            *p += offset;
        }
    }

    /// Scale every vertex about the origin.
    pub fn scale(&mut self, factor: Vec3) {
        for p in &mut self.positions {
            *p = Vec3::new(p.x * factor.x, p.y * factor.y, p.z * factor.z);
        }
    }

    /// The number of triangles the mesh renders as.
    pub fn triangle_count(&self) -> usize {
        self.triangles().len()
    }
}

/// A key that identifies an edge by where its ends are.
///
/// A mesh with hard edges has its corners split, so two faces that share
/// an edge hold separate vertices at the same place. The key is what
/// finds the neighbour either way.
pub type EdgeKey = ([i32; 3], [i32; 3]);

/// A key identifying an edge by where its ends are, whatever their indices.
///
/// Positions are quantised so that points that are the same to within a
/// fraction of a millimetre hash to the same key.
pub fn edge_key(a: Vec3, b: Vec3) -> EdgeKey {
    let q = |p: Vec3| -> [i32; 3] {
        let p = (p * 100_000.0).round();
        [p.x as i32, p.y as i32, p.z as i32]
    };
    let (ka, kb) = (q(a), q(b));
    // Put the key in a fixed order so the same edge always hashes the same way.
    let ka_is_greater = ka > kb;
    if ka_is_greater { (kb, ka) } else { (ka, kb) }
}

/// The normal of a polygon, by Newell's method.
fn polygon_normal(pts: &[Vec3]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..pts.len() {
        let current = pts[i];
        let next = pts[(i + 1) % pts.len()];
        n.x += (current.y - next.y) * (current.z + next.z);
        n.y += (current.z - next.z) * (current.x + next.x);
        n.z += (current.x - next.x) * (current.y + next.y);
    }
    n.normalize_or_zero()
}

/// Triangulate a polygon given by vertex indices.
///
/// The polygon is flattened onto its own plane and clipped into triangles
/// there, so the result has the same winding as the input.
pub fn triangulate(indices: &[u32], positions: &[Vec3]) -> Vec<[u32; 3]> {
    // The points of the polygon, and the vertex each of them came from.
    let mut points: Vec<Vec3> = Vec::with_capacity(indices.len());
    let mut sources: Vec<u32> = Vec::with_capacity(indices.len());
    for &index in indices {
        let Some(point) = positions.get(index as usize) else {
            continue;
        };
        points.push(*point);
        sources.push(index);
    }
    if points.len() < 3 {
        return Vec::new();
    }
    if points.len() == 3 {
        return vec![[sources[0], sources[1], sources[2]]];
    }

    // The plane the polygon lies in, and two axes in it. The axes come from
    // the polygon's own normal, so its winding is kept: a triangle that
    // turns one way on the plane turns the same way on the polygon.
    let normal = polygon_normal(&points);
    if normal.length_squared() < f32::EPSILON {
        // The polygon has no area, so there is nothing to draw.
        return Vec::new();
    }
    let normal = normal.normalize();
    let tangent = normal.cross(Vec3::Z).normalize_or_zero();
    let tangent = if tangent.length_squared() < f32::EPSILON {
        normal.cross(Vec3::X).normalize()
    } else {
        tangent
    };
    let bitangent = normal.cross(tangent);

    let origin = points[0];
    let flat: Vec<[f64; 2]> = points
        .iter()
        .map(|p| {
            let d = *p - origin;
            [d.dot(tangent) as f64, d.dot(bitangent) as f64]
        })
        .collect();

    // The triangles are clipped out of the flat polygon, and the flat
    // indices are turned back into vertex indices.
    let mut triangles: Vec<u32> = Vec::new();
    CLIPPER.with(|clipper| {
        clipper
            .borrow_mut()
            .earcut_slice(&flat, &[], &mut triangles);
    });

    triangles
        .chunks_exact(3)
        .filter_map(|t| {
            let a = *sources.get(t[0] as usize)?;
            let b = *sources.get(t[1] as usize)?;
            let c = *sources.get(t[2] as usize)?;
            Some([a, b, c])
        })
        .collect()
}

// The ear clipper, kept between calls. The scene is drawn again on
// every frame, and the clipper holds on to its scratch space, so it is kept
// rather than built again each time.
thread_local! {
    static CLIPPER: RefCell<Earcut<f64>> = RefCell::new(Earcut::new());
}

/// A unit cube centred on the origin, with six quad faces.
pub fn cube(size: f32) -> Mesh {
    let h = size * 0.5;
    let mut mesh = Mesh::new();

    let corners = [
        Vec3::new(-h, -h, -h),
        Vec3::new(h, -h, -h),
        Vec3::new(h, h, -h),
        Vec3::new(-h, h, -h),
        Vec3::new(-h, -h, h),
        Vec3::new(h, -h, h),
        Vec3::new(h, h, h),
        Vec3::new(-h, h, h),
    ];
    for c in corners {
        mesh.add_vertex(c);
    }

    // -Z, +Z, -X, +X, -Y, +Y, each wound counter-clockwise seen from outside.
    mesh.add_face(vec![0, 3, 2, 1]);
    mesh.add_face(vec![4, 5, 6, 7]);
    mesh.add_face(vec![0, 1, 5, 4]);
    mesh.add_face(vec![2, 3, 7, 6]);
    mesh.add_face(vec![0, 4, 7, 3]);
    mesh.add_face(vec![1, 2, 6, 5]);

    mesh.split_hard_edges();
    mesh.compute_normals();
    mesh
}

/// A flat square in the XZ plane, facing +Y, with segments subdivisions per side.
pub fn plane(size: f32, segments: u32) -> Mesh {
    let segments = segments.max(1);
    let mut mesh = Mesh::new();
    let half = size * 0.5;
    let step = size / segments as f32;

    for row in 0..=segments {
        for col in 0..=segments {
            let x = -half + col as f32 * step;
            let z = -half + row as f32 * step;
            mesh.add_vertex(Vec3::new(x, 0.0, z));
        }
    }

    let stride = segments + 1;
    for row in 0..segments {
        for col in 0..segments {
            let a = row * stride + col;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            mesh.add_face(vec![a, d, c]);
            mesh.add_face(vec![a, c, b]);
        }
    }
    mesh.compute_normals();
    mesh
}

/// A UV sphere of the given radius.
pub fn sphere(radius: f32, segments: u32, rings: u32) -> Mesh {
    let segments = segments.max(3);
    let rings = rings.max(2);
    let mut mesh = Mesh::new();

    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        let y = phi.cos();
        let radius_ring = phi.sin();
        for seg in 0..=segments {
            let u = seg as f32 / segments as f32;
            let theta = u * std::f32::consts::TAU;
            let x = radius_ring * theta.cos();
            let z = radius_ring * theta.sin();
            mesh.add_vertex(Vec3::new(x * radius, y * radius, z * radius));
        }
    }

    let stride = segments + 1;
    for ring in 0..rings {
        for seg in 0..segments {
            let a = ring * stride + seg;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            if ring != 0 {
                mesh.add_face(vec![a, d, c]);
            }
            if ring != rings - 1 {
                mesh.add_face(vec![a, c, b]);
            }
        }
    }
    mesh.compute_normals();
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_has_six_quads_and_eight_vertices() {
        let m = cube(2.0);
        assert_eq!(m.face_count(), 6);
        // Hard edges split the cube, so every corner is its own vertex.
        assert_eq!(m.vertex_count(), 24);
        assert_eq!(m.triangle_count(), 12);
    }

    #[test]
    fn cube_faces_point_outward() {
        let m = cube(2.0);
        for face in 0..m.face_count() {
            let n = m.face_normal(face).expect("face normal");
            let c = m.face_center(face).expect("face center");
            // The normal of a cube face points away from the centre.
            assert!(
                n.dot(c) > 0.0,
                "face {face} normal {n:?} should point outward from {c:?}"
            );
        }
    }

    #[test]
    fn cube_bounds_are_the_size() {
        let m = cube(3.0);
        let b = m.bounds();
        assert!((b.size() - Vec3::splat(3.0)).length() < 1e-5);
    }

    #[test]
    fn plane_faces_up() {
        let m = plane(2.0, 1);
        let n = m.face_normal(0).expect("normal");
        assert!(n.dot(Vec3::Y) > 0.9);
    }

    #[test]
    fn sphere_radius_is_respected() {
        let m = sphere(2.0, 16, 8);
        let b = m.bounds();
        assert!((b.half_extents().x - 2.0).abs() < 1e-3);
    }

    #[test]
    fn triangulation_of_a_quad_gives_two_triangles() {
        let m = cube(1.0);
        assert_eq!(m.triangles().len(), 12);
    }

    #[test]
    fn concave_polygon_triangulates_without_losing_area() {
        // An L shape, which is concave.
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let tris = triangulate(&[0, 1, 2, 3, 4, 5], &positions);
        assert_eq!(tris.len(), 4);

        // The triangles must cover the polygon's area (3.0).
        let area: f32 = tris
            .iter()
            .map(|t| {
                let a = positions[t[0] as usize];
                let b = positions[t[1] as usize];
                let c = positions[t[2] as usize];
                (b - a).cross(c - a).length() * 0.5
            })
            .sum();
        assert!((area - 3.0).abs() < 1e-4, "area was {area}");
    }

    #[test]
    fn the_texture_coordinates_follow_the_corners_when_the_edges_are_split() {
        let mut mesh = Mesh::new();
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            mesh.add_vertex(Vec3::new(x, y, 0.0));
        }
        mesh.set_uvs(vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ]);
        mesh.add_face(vec![0, 1, 2, 3]);

        mesh.split_hard_edges();

        assert!(mesh.has_uvs(), "the texture coordinates were lost");
        assert_eq!(mesh.uvs.len(), mesh.vertex_count());
        // The corner that was at the bottom left is still at the bottom left
        // of the picture.
        assert!((mesh.uv_of(0) - Vec2::new(0.0, 0.0)).length() < 1e-6);
        assert!((mesh.uv_of(2) - Vec2::new(1.0, 1.0)).length() < 1e-6);
    }

    /// A point, as a key, so that two points at the same place are one.
    fn point_key(p: Vec3) -> [i32; 3] {
        let q = (p * 100_000.0).round();
        [q.x as i32, q.y as i32, q.z as i32]
    }

    /// Which way each face of a cube points, seen from the eye.
    fn facing_cube(m: &Mesh, eye: Vec3) -> impl Fn(usize) -> bool {
        move |face: usize| {
            let (Some(normal), Some(centre)) = (m.face_normal(face), m.face_center(face)) else {
                return false;
            };
            normal.dot(eye - centre) > 0.0
        }
    }

    #[test]
    fn the_outline_of_a_closed_shape_is_a_closed_loop() {
        let m = cube(2.0);
        let outline = m.silhouette_edges(facing_cube(&m, Vec3::new(6.0, 5.0, 7.0)));
        assert!(!outline.is_empty(), "the cube has no outline");

        // The outline goes around the shape, so every point of it is where
        // two of its edges meet.
        let mut uses: BTreeMap<[i32; 3], usize> = BTreeMap::new();
        for (a, b) in &outline {
            for index in [a, b] {
                let p = m.positions[*index as usize];
                *uses.entry(point_key(p)).or_insert(0) += 1;
            }
        }
        for (point, count) in uses {
            assert_eq!(count, 2, "the outline is not closed at {point:?}");
        }
    }

    #[test]
    fn the_outline_is_not_the_whole_wireframe() {
        let m = cube(2.0);
        let outline = m.silhouette_edges(facing_cube(&m, Vec3::new(6.0, 5.0, 7.0)));
        assert!(
            outline.len() < m.edges().len(),
            "the outline is the whole wireframe: {} of {} edges",
            outline.len(),
            m.edges().len()
        );
    }

    #[test]
    fn the_outline_moves_when_the_eye_moves() {
        let m = cube(2.0);
        let front = m.silhouette_edges(facing_cube(&m, Vec3::new(0.0, 0.0, 10.0)));
        let back = m.silhouette_edges(facing_cube(&m, Vec3::new(0.0, 0.0, -10.0)));
        assert!(
            front != back,
            "the outline is the same from both sides of the cube"
        );
    }

    #[test]
    fn the_tangents_survive_a_split_of_hard_edges() {
        let mut m = Mesh::new();
        for position in [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ] {
            m.add_vertex(position);
        }
        // Two faces that share their corners, so the split has
        // something to split.
        m.add_face(vec![0, 1, 2]);
        m.add_face(vec![0, 2, 3]);
        m.set_tangents(vec![[1.0, 0.0, 0.0, 1.0]; 4]);

        m.split_hard_edges();

        // Every face has its own corners now, and the tangent came along
        // with them.
        assert_eq!(m.vertex_count(), 6);
        assert!(m.has_tangents(), "the tangents were lost");
        assert_eq!(m.tangents.len(), m.positions.len());
        for tangent in &m.tangents {
            assert!(
                (tangent[0] - 1.0).abs() < 1e-6,
                "a tangent changed on the way: {tangent:?}"
            );
            assert!(tangent[3] > 0.0, "the texture turned the other way");
        }
    }

    #[test]
    fn edges_are_unique() {
        let m = cube(1.0);
        let edges = m.edges();
        // The cube was split into hard edges, so its faces no longer share
        // vertices: each of the 12 cube edges appears once per adjoining face,
        // and no edge is listed twice.
        assert_eq!(edges.len(), 24);
        let mut sorted = edges.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), edges.len(), "no edge is listed twice");
    }

    #[test]
    fn a_welded_cube_shares_its_edges() {
        let m = cube(1.0);
        // Weld the corners back together, so the faces share vertices again.
        let mut welded = Mesh::new();
        for p in &m.positions {
            let existing = welded
                .positions
                .iter()
                .position(|q| (q - p).length() < 1e-5);
            match existing {
                Some(i) => {
                    welded.add_face(vec![i as u32]);
                }
                None => {
                    welded.add_vertex(*p);
                    welded.add_face(vec![(welded.positions.len() - 1) as u32]);
                }
            }
        }
        // Rebuild the six quads over the eight shared corners.
        welded.faces.clear();
        let corners: Vec<u32> = [
            Vec3::new(-0.5, -0.5, -0.5),
            Vec3::new(0.5, -0.5, -0.5),
            Vec3::new(0.5, 0.5, -0.5),
            Vec3::new(-0.5, 0.5, -0.5),
            Vec3::new(-0.5, -0.5, 0.5),
            Vec3::new(0.5, -0.5, 0.5),
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(-0.5, 0.5, 0.5),
        ]
        .iter()
        .map(|p| {
            welded
                .positions
                .iter()
                .position(|q| (q - p).length() < 1e-5)
                .expect("corner") as u32
        })
        .collect();
        welded.add_face(vec![corners[0], corners[3], corners[2], corners[1]]);
        welded.add_face(vec![corners[4], corners[5], corners[6], corners[7]]);
        welded.add_face(vec![corners[0], corners[1], corners[5], corners[4]]);
        welded.add_face(vec![corners[2], corners[3], corners[7], corners[6]]);
        welded.add_face(vec![corners[0], corners[4], corners[7], corners[3]]);
        welded.add_face(vec![corners[1], corners[2], corners[6], corners[5]]);

        // Now the twelve cube edges are shared and listed once each.
        assert_eq!(welded.edges().len(), 12);
    }

    #[test]
    fn hard_edges_give_each_face_its_own_normal() {
        let m = cube(1.0);
        // Every vertex normal must be parallel to one of the axes.
        for n in &m.normals {
            let abs = n.abs();
            let largest = abs.x.max(abs.y).max(abs.z);
            assert!(
                (largest - 1.0).abs() < 1e-4,
                "normal {n:?} should be axis-aligned"
            );
        }
    }
}
