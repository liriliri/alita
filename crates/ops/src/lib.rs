//! Modeling operations: the things you can do to a mesh or a scene.
//!
//! L2. Every operation here is a pure function over its inputs: it takes the
//! current state and returns the new state, or reports why it cannot be done.
//! Nothing here touches the undo stack, the command registry or the UI; the
//! engine layers that on top.
//!
//! Operations are written to be reversible in the sense that the engine can
//! undo them by restoring the previous state.

use alita_geom::{Transform, Vec3};
use alita_mesh::{Face, Mesh};

/// Why an operation could not be carried out.
#[derive(Clone, Debug, PartialEq)]
pub enum OpError {
    /// The operation needs a face and the mesh has none.
    NoFaces,
    /// The operation needs a face index that the mesh does not have.
    FaceOutOfRange {
        /// The face that was asked for.
        requested: usize,
        /// How many faces the mesh actually has.
        available: usize,
    },
    /// The operation needs a vertex index that the mesh does not have.
    VertexOutOfRange {
        /// The vertex that was asked for.
        requested: u32,
        /// How many vertices the mesh actually has.
        available: usize,
    },
    /// The operation needs at least one face selected.
    NothingSelected,
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpError::NoFaces => write!(f, "the mesh has no faces"),
            OpError::FaceOutOfRange {
                requested,
                available,
            } => write!(f, "face {requested} is out of range (the mesh has {available})"),
            OpError::VertexOutOfRange {
                requested,
                available,
            } => write!(f, "vertex {requested} is out of range (the mesh has {available})"),
            OpError::NothingSelected => write!(f, "nothing is selected"),
        }
    }
}

impl std::error::Error for OpError {}

/// Extrude a face along its normal, leaving a new face and a ring of side walls.
///
/// The face keeps its winding, so the result stays a valid solid.
pub fn extrude_face(mesh: &Mesh, face_index: usize, distance: f32) -> Result<Mesh, OpError> {
    if mesh.faces.is_empty() {
        return Err(OpError::NoFaces);
    }
    if face_index >= mesh.faces.len() {
        return Err(OpError::FaceOutOfRange {
            requested: face_index,
            available: mesh.faces.len(),
        });
    }

    let source = &mesh.faces[face_index];
    let vertices = mesh.face_vertices(face_index).ok_or(OpError::NoFaces)?;
    let normal = mesh.face_normal(face_index).unwrap_or(Vec3::Y);

    let mut out = mesh.clone();
    // New vertices, one per corner of the face, offset along the normal.
    let mut ring = Vec::with_capacity(vertices.len());
    for (i, v) in vertices.iter().enumerate() {
        let index = out.add_vertex(*v + normal * distance);
        // The new corner sits over the old one, so it keeps its place on
        // the picture.
        if mesh.has_uvs() {
            out.set_uv(index, mesh.uv_of(source.indices[i]));
        }
        ring.push(index);
    }

    // Side walls: one quad per edge of the original face.
    for i in 0..vertices.len() {
        let a = source.indices[i];
        let b = source.indices[(i + 1) % vertices.len()];
        let a2 = ring[i];
        let b2 = ring[(i + 1) % vertices.len()];
        out.add_face(vec![a, b, b2, a2]);
    }

    // The new top face, wound like the original.
    out.faces[face_index] = Face::new(ring);
    out.compute_normals();
    Ok(out)
}

/// Extrude a set of faces along their shared direction.
///
/// The faces are extruded as one piece: the new top is made of the same number
/// of faces, and the walls are added around the outside of the selection.
pub fn extrude_faces(
    mesh: &Mesh,
    face_indices: &[usize],
    distance: f32,
) -> Result<Mesh, OpError> {
    if mesh.faces.is_empty() {
        return Err(OpError::NoFaces);
    }
    if face_indices.is_empty() {
        return Err(OpError::NothingSelected);
    }
    for &i in face_indices {
        if i >= mesh.faces.len() {
            return Err(OpError::FaceOutOfRange {
                requested: i,
                available: mesh.faces.len(),
            });
        }
    }

    // Extrude each face on its own normal, then merge the result into one mesh.
    // Faces are extruded in turn so that the wall between two selected faces
    // is not doubled: a face whose neighbour is also selected gets no wall.
    let mut out = mesh.clone();
    let mut offset_map: Vec<(usize, Vec<u32>)> = Vec::new();

    for &fi in face_indices {
        let vertices = mesh.face_vertices(fi).ok_or(OpError::NoFaces)?;
        let normal = mesh.face_normal(fi).unwrap_or(Vec3::Y);

        let mut ring = Vec::with_capacity(vertices.len());
        for (i, v) in vertices.iter().enumerate() {
            let index = out.add_vertex(*v + normal * distance);
            // The new corner sits over the old one, so it keeps its place
            // on the picture.
            if mesh.has_uvs() {
                out.set_uv(index, mesh.uv_of(mesh.faces[fi].indices[i]));
            }
            ring.push(index);
        }
        offset_map.push((fi, ring));
    }

    // Find the edges that lie on the boundary of the selection: an edge of a
    // selected face whose other face is not selected.
    for (fi, ring) in &offset_map {
        let source = &mesh.faces[*fi];
        let count = source.indices.len();
        for i in 0..count {
            let a = source.indices[i];
            let b = source.indices[(i + 1) % count];

            // An edge is on the boundary of the selection when at least one
            // of the faces that share it is not selected.
            let neighbours = faces_using_edge(mesh, a, b);
            let interior = !neighbours.is_empty()
                && neighbours.iter().all(|n| face_indices.contains(n));
            if interior {
                continue;
            }
            let a2 = ring[i];
            let b2 = ring[(i + 1) % count];
            out.add_face(vec![a, b, b2, a2]);
        }
    }

    // Replace the selected faces with their extruded copies.
    for (fi, ring) in offset_map {
        out.faces[fi] = Face::new(ring);
    }
    out.compute_normals();
    Ok(out)
}

/// The faces that share an edge, matched by position rather than by index.
///
/// A mesh with hard edges has its corners split, so two neighbouring faces
/// hold separate vertices at the same position. Matching on the positions
/// finds the neighbour either way.
fn faces_using_edge(mesh: &Mesh, a: u32, b: u32) -> Vec<usize> {
    let (Some(pa), Some(pb)) = (
        mesh.positions.get(a as usize).copied(),
        mesh.positions.get(b as usize).copied(),
    ) else {
        return Vec::new();
    };
    let key = edge_key(pa, pb);

    let mut out = Vec::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        let n = face.indices.len();
        for j in 0..n {
            let x = face.indices[j];
            let y = face.indices[(j + 1) % n];
            let (Some(px), Some(py)) = (
                mesh.positions.get(x as usize).copied(),
                mesh.positions.get(y as usize).copied(),
            ) else {
                continue;
            };
            if edge_key(px, py) == key {
                out.push(i);
                break;
            }
        }
    }
    out
}

/// A key identifying an edge by where its ends are, whatever their indices.
///
/// Positions are quantised so that points that are the same to within a
/// fraction of a millimetre hash to the same key.
fn edge_key(a: Vec3, b: Vec3) -> (glam::IVec3, glam::IVec3) {
    let q = |p: Vec3| -> glam::IVec3 {
        (p * 100_000.0).round().as_ivec3()
    };
    let (ka, kb) = (q(a), q(b));
    // Put the key in a fixed order so the same edge always hashes the same way.
    let ka_is_greater = ka.x > kb.x || (ka.x == kb.x && (ka.y > kb.y || (ka.y == kb.y && ka.z > kb.z)));
    if ka_is_greater { (kb, ka) } else { (ka, kb) }
}

/// Subdivide every face of a mesh once.
///
/// Each face is split into four by joining the midpoints of its edges. The
/// result has more faces but the same shape.
pub fn subdivide(mesh: &Mesh) -> Result<Mesh, OpError> {
    if mesh.faces.is_empty() {
        return Err(OpError::NoFaces);
    }

    let mut out = Mesh::new();
    out.material_slots = mesh.material_slots.clone();

    // Midpoints are shared between neighbouring faces, so they are keyed by the
    // edge they sit on.
    let mut midpoints: Vec<(u32, u32, u32)> = Vec::new();

    for face in &mesh.faces {
        let n = face.indices.len();
        if n < 3 {
            continue;
        }
        let mut edge_mids = Vec::with_capacity(n);
        for i in 0..n {
            let a = face.indices[i];
            let b = face.indices[(i + 1) % n];
            let key = if a < b { (a, b) } else { (b, a) };
            let existing = midpoints.iter().find(|(x, y, _)| (*x, *y) == key);
            let mid = match existing {
                Some((_, _, index)) => *index,
                None => {
                    let pa = mesh.positions[a as usize];
                    let pb = mesh.positions[b as usize];
                    let index = out.add_vertex((pa + pb) * 0.5);
                    if mesh.has_uvs() {
                        // The middle of an edge sits halfway along the
                        // picture as well.
                        let uv = (mesh.uv_of(a) + mesh.uv_of(b)) * 0.5;
                        out.set_uv(index, uv);
                    }
                    midpoints.push((key.0, key.1, index));
                    index
                }
            };
            edge_mids.push(mid);
        }

        // The corner vertices are copied so the mesh keeps its own indexing
        // rather than referring back to the original.
        let mut corners = Vec::with_capacity(n);
        for &i in &face.indices {
            let corner = out.add_vertex(mesh.positions[i as usize]);
            if mesh.has_uvs() {
                out.set_uv(corner, mesh.uv_of(i));
            }
            corners.push(corner);
        }

        // One quad per corner of the original face.
        for i in 0..n {
            let next = (i + 1) % n;
            let c0 = corners[i];
            let m0 = edge_mids[i];
            let m1 = edge_mids[next];
            let c1 = corners[next];
            let material = face.material;
            let new_face = out.add_face(vec![c0, m0, m1, c1]);
            if let Some(f) = out.faces.get_mut(new_face as usize) {
                f.material = material;
            }
        }
    }

    out.compute_normals();
    Ok(out)
}

/// Split a face into four by joining the midpoints of its edges.
pub fn subdivide_face(mesh: &Mesh, face_index: usize) -> Result<Mesh, OpError> {
    if mesh.faces.is_empty() {
        return Err(OpError::NoFaces);
    }
    if face_index >= mesh.faces.len() {
        return Err(OpError::FaceOutOfRange {
            requested: face_index,
            available: mesh.faces.len(),
        });
    }

    let face = &mesh.faces[face_index];
    let n = face.indices.len();
    if n < 3 {
        return Err(OpError::NoFaces);
    }

    let vertices = mesh.face_vertices(face_index).ok_or(OpError::NoFaces)?;

    let mut out = mesh.clone();
    // Four new corners per original corner, laid out around it.
    let mut new_indices: Vec<Vec<u32>> = Vec::with_capacity(n);
    for i in 0..n {
        let prev = vertices[(i + n - 1) % n];
        let curr = vertices[i];
        let next = vertices[(i + 1) % n];
        let a = out.add_vertex((prev + curr) * 0.5);
        let b = out.add_vertex((curr + next) * 0.5);
        if mesh.has_uvs() {
            // The middle of an edge sits halfway along the picture as well.
            out.set_uv(a, (mesh.uv_of(face.indices[(i + n - 1) % n]) + mesh.uv_of(face.indices[i])) * 0.5);
            out.set_uv(b, (mesh.uv_of(face.indices[i]) + mesh.uv_of(face.indices[(i + 1) % n])) * 0.5);
        }
        new_indices.push(vec![a, b]);
    }

    // The old face becomes the middle quad, and the corners become triangles.
    let mut ring = Vec::with_capacity(n * 2);
    ring.extend(new_indices.iter().map(|pair| pair[0]));
    ring.extend(new_indices.iter().rev().map(|pair| pair[1]));
    out.faces[face_index] = Face::new(ring);

    // Four corner faces around the original.
    for i in 0..n {
        let prev = (i + n - 1) % n;
        let corner = out.add_vertex(vertices[i]);
        if mesh.has_uvs() {
            out.set_uv(corner, mesh.uv_of(face.indices[i]));
        }
        let a = new_indices[prev][1];
        let b = new_indices[i][0];
        let c = new_indices[i][1];
        let _ = corner;
        out.add_face(vec![a, b, c]);
    }

    out.compute_normals();
    Ok(out)
}

/// Move the vertices a selection covers by an offset.
///
/// The selection is a list of vertex indices. Vertices not in it stay put.
pub fn translate_vertices(mesh: &Mesh, selection: &[u32], offset: Vec3) -> Result<Mesh, OpError> {
    if selection.is_empty() {
        return Err(OpError::NothingSelected);
    }
    for &v in selection {
        if v as usize >= mesh.positions.len() {
            return Err(OpError::VertexOutOfRange {
                requested: v,
                available: mesh.positions.len(),
            });
        }
    }
    let mut out = mesh.clone();
    for &v in selection {
        out.positions[v as usize] += offset;
    }
    out.compute_normals();
    Ok(out)
}

/// Merge two meshes into one, putting the second one's vertices after the first.
///
/// The second mesh's positions are offset by the given translation.
pub fn merge(primary: &Mesh, secondary: &Mesh, offset: Vec3) -> Mesh {
    let mut out = primary.clone();
    let base = out.positions.len() as u32;
    let keep_uvs = out.has_uvs() && secondary.has_uvs();
    for p in &secondary.positions {
        out.add_vertex(*p + offset);
    }
    if keep_uvs {
        // The second mesh's vertices follow the first mesh's, so its
        // coordinates follow them too.
        out.uvs[base as usize..].copy_from_slice(&secondary.uvs);
    } else {
        out.uvs.clear();
    }
    out.normals.extend_from_slice(&secondary.normals);
    for face in &secondary.faces {
        out.faces.push(Face {
            indices: face.indices.iter().map(|i| i + base).collect(),
            material: face.material,
        });
    }
    out
}

/// Scale a mesh about a point, keeping it in place.
pub fn scale_about(mesh: &Mesh, pivot: Vec3, factor: Vec3) -> Mesh {
    let mut out = mesh.clone();
    for p in &mut out.positions {
        *p = pivot + Vec3::new(
            (p.x - pivot.x) * factor.x,
            (p.y - pivot.y) * factor.y,
            (p.z - pivot.z) * factor.z,
        );
    }
    out.compute_normals();
    out
}

/// The transform a node's local transform should get from a world-space move.
///
/// The node may be nested, so the move has to be taken into the parent's
/// frame first.
pub fn local_delta_for_world_move(
    parent_world: Transform,
    world_delta: Vec3,
) -> Vec3 {
    let inverse = parent_world.inverse_matrix();
    inverse.transform_vector3(world_delta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extruding_a_face_adds_walls_and_raises_the_top() {
        let cube = alita_mesh::cube(2.0);
        let out = extrude_face(&cube, 0, 1.0).expect("extrude");

        // One more face for the new top, plus four walls.
        assert_eq!(out.face_count(), cube.face_count() + 4);

        // The extruded face moved up along its normal.
        let before = cube.face_center(0).expect("center");
        let after = out.face_center(0).expect("center");
        assert!(after.distance(before) > 0.9);
    }

    #[test]
    fn extruding_a_missing_face_is_an_error() {
        let cube = alita_mesh::cube(2.0);
        let err = extrude_face(&cube, 99, 1.0).expect_err("should fail");
        assert!(matches!(err, OpError::FaceOutOfRange { .. }));
    }

    #[test]
    fn extruding_nothing_is_an_error() {
        let cube = alita_mesh::cube(2.0);
        let err = extrude_faces(&cube, &[], 1.0).expect_err("should fail");
        assert_eq!(err, OpError::NothingSelected);
    }

    #[test]
    fn extruding_two_adjacent_faces_of_a_cube_grows_it() {
        let cube = alita_mesh::cube(2.0);
        // Faces 0 and 2 are the -Z and -X faces, which share an edge.
        let out = extrude_faces(&cube, &[0, 2], 1.0).expect("extrude");

        // Both faces grew.
        let a = cube.face_center(0).expect("center");
        let b = out.face_center(0).expect("center");
        assert!(b.distance(a) > 0.9);

        // Each of the two faces has four edges, and the edge they share gets
        // no wall, so six walls are added rather than eight.
        assert_eq!(out.face_count(), cube.face_count() + 6);
    }

    #[test]
    fn extruding_two_opposite_faces_of_a_cube_grows_it() {
        let cube = alita_mesh::cube(2.0);
        // Faces 0 and 1 are the -Z and +Z faces, which share no edge.
        let out = extrude_faces(&cube, &[0, 1], 1.0).expect("extrude");
        // All eight edges are on the boundary, so eight walls are added.
        assert_eq!(out.face_count(), cube.face_count() + 8);
    }

    #[test]
    fn subdividing_quadruples_the_faces() {
        let cube = alita_mesh::cube(2.0);
        let out = subdivide(&cube).expect("subdivide");
        assert_eq!(out.face_count(), cube.face_count() * 4);
    }

    #[test]
    fn subdividing_keeps_the_shape_and_grows_the_vertex_count() {
        let cube = alita_mesh::cube(2.0);
        let out = subdivide(&cube).expect("subdivide");

        // The shape is the same, so the bounds barely move.
        let before = cube.bounds();
        let after = out.bounds();
        assert!((before.size() - after.size()).length() < 1e-3);

        // Each original face became four, with new midpoint vertices.
        assert!(out.vertex_count() > cube.vertex_count());
    }

    #[test]
    fn subdividing_a_single_face_adds_four_faces() {
        let cube = alita_mesh::cube(2.0);
        let out = subdivide_face(&cube, 0).expect("subdivide");
        // The original face is replaced by a middle quad and four corners.
        assert_eq!(out.face_count(), cube.face_count() + 4);
    }

    #[test]
    fn translating_selected_vertices_moves_only_them() {
        let m = alita_mesh::cube(1.0);
        let before = m.positions[0];
        let out = translate_vertices(&m, &[0], Vec3::new(5.0, 0.0, 0.0)).expect("move");
        assert_eq!(out.positions[0], before + Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(out.positions[1], m.positions[1]);
    }

    #[test]
    fn translating_an_empty_selection_is_an_error() {
        let m = alita_mesh::cube(1.0);
        assert_eq!(
            translate_vertices(&m, &[], Vec3::ZERO).expect_err("should fail"),
            OpError::NothingSelected
        );
    }

    #[test]
    fn translating_a_missing_vertex_is_an_error() {
        let m = alita_mesh::cube(1.0);
        let err = translate_vertices(&m, &[999], Vec3::ZERO).expect_err("should fail");
        assert!(matches!(err, OpError::VertexOutOfRange { .. }));
    }

    #[test]
    fn merging_keeps_both_meshes() {
        let a = alita_mesh::cube(1.0);
        let b = alita_mesh::cube(1.0);
        let out = merge(&a, &b, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(out.vertex_count(), a.vertex_count() + b.vertex_count());
        assert_eq!(out.face_count(), a.face_count() + b.face_count());
    }

    #[test]
    fn scaling_about_a_point_keeps_that_point_fixed() {
        let m = alita_mesh::cube(2.0);
        let pivot = Vec3::new(1.0, 1.0, 1.0);
        let out = scale_about(&m, pivot, Vec3::splat(2.0));
        // The corner that sits on the pivot does not move.
        let fixed = out
            .positions
            .iter()
            .find(|p| (*p - pivot).length() < 1e-5);
        assert!(fixed.is_some());
    }

    #[test]
    fn a_world_move_becomes_a_local_move_under_a_rotated_parent() {
        let parent = Transform::from_rotation(alita_geom::Quat::from_rotation_y(
            std::f32::consts::FRAC_PI_2,
        ));
        let world = Vec3::new(1.0, 0.0, 0.0);
        let local = local_delta_for_world_move(parent, world);

        // The parent is turned 90 degrees about Y, so the world move has to be
        // turned back by the inverse rotation to become a local move.
        assert!((local.x).abs() < 1e-5);
        assert!((local.z - 1.0).abs() < 1e-5);

        // Turning the local move back through the parent gives the world move.
        let back = parent.to_matrix().transform_vector3(local);
        assert!((back - world).length() < 1e-5);
    }
}
