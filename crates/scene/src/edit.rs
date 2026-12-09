//! Editing the elements of one object: its vertices, its edges and its faces.
//!
//! L1. The mesh holds the data; this holds what is selected of it. The
//! selection is part of the document rather than part of the mesh, because it
//! is not the shape: it is what the modeller is working on.

use std::collections::BTreeSet;

use alita_mesh::Mesh;
use serde::{Deserialize, Serialize};

use crate::NodeId;

/// Which elements of a mesh are selected.
///
/// The three kinds are kept apart, the way a modeller thinks of them: a
/// vertex, an edge and a face are different things to grab. Selecting one
/// kind clears the others, because a mesh is worked on one way at a time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ElementSelection {
    /// The selected vertices, by index.
    pub vertices: Vec<u32>,
    /// The selected edges, by index into the mesh's edges.
    pub edges: Vec<u32>,
    /// The selected faces, by index.
    pub faces: Vec<u32>,
}

impl ElementSelection {
    /// Nothing selected.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether nothing at all is selected.
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() && self.edges.is_empty() && self.faces.is_empty()
    }

    /// How many elements are selected.
    pub fn count(&self) -> usize {
        self.vertices.len() + self.edges.len() + self.faces.len()
    }

    /// Select some vertices, and nothing else.
    pub fn select_vertices(&mut self, vertices: &[u32]) {
        self.vertices = vertices.to_vec();
        self.edges.clear();
        self.faces.clear();
    }

    /// Select some edges, and nothing else.
    pub fn select_edges(&mut self, edges: &[u32]) {
        self.vertices.clear();
        self.edges = edges.to_vec();
        self.faces.clear();
    }

    /// Select some faces, and nothing else.
    pub fn select_faces(&mut self, faces: &[u32]) {
        self.vertices.clear();
        self.edges.clear();
        self.faces = faces.to_vec();
    }

    /// Select nothing.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.edges.clear();
        self.faces.clear();
    }

    /// The vertices a move would carry: the ones selected, and the ones that
    /// belong to a selected edge or face.
    ///
    /// Moving a face moves the vertices around it, so the vertices are
    /// worked out from the selection rather than taken from it.
    pub fn vertices_to_move(&self, mesh: &Mesh) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        let mut seen: BTreeSet<u32> = BTreeSet::new();
        for &v in &self.vertices {
            if seen.insert(v) {
                out.push(v);
            }
        }

        let edges = mesh.edges();
        for &e in &self.edges {
            let Some((a, b)) = edges.get(e as usize) else {
                continue;
            };
            if seen.insert(*a) {
                out.push(*a);
            }
            if seen.insert(*b) {
                out.push(*b);
            }
        }

        for &f in &self.faces {
            let Some(face) = mesh.faces.get(f as usize) else {
                continue;
            };
            for &v in &face.indices {
                if seen.insert(v) {
                    out.push(v);
                }
            }
        }

        out
    }

    /// The edges of the mesh that the selection covers.
    ///
    /// A selected face covers its own edges, so moving a face moves the
    /// edges around it.
    pub fn edges_covered(&self, mesh: &Mesh) -> Vec<(u32, u32)> {
        let edges = mesh.edges();
        let mut out: Vec<(u32, u32)> = Vec::new();
        let mut seen: BTreeSet<(u32, u32)> = BTreeSet::new();

        let push = |edge: (u32, u32), out: &mut Vec<(u32, u32)>, seen: &mut BTreeSet<(u32, u32)>| {
            let key = if edge.0 <= edge.1 { edge } else { (edge.1, edge.0) };
            if seen.insert(key) {
                out.push(edge);
            }
        };

        for &e in &self.edges {
            if let Some(edge) = edges.get(e as usize) {
                push(*edge, &mut out, &mut seen);
            }
        }

        for &f in &self.faces {
            let Some(face) = mesh.faces.get(f as usize) else {
                continue;
            };
            let count = face.indices.len();
            for i in 0..count {
                let a = face.indices[i];
                let b = face.indices[(i + 1) % count];
                push((a, b), &mut out, &mut seen);
            }
        }

        out
    }
}

/// Whether the work is on the objects or on the elements of one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditMode {
    /// Working with objects: the whole object is the thing being moved.
    #[default]
    Object,
    /// Working with the vertices, the edges and the faces of one object.
    Edit,
}

/// The object being edited, and what of it is selected.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditState {
    /// The object being edited.
    pub node: NodeId,
    /// Which of its elements are selected.
    pub selection: ElementSelection,
}

impl EditState {
    /// An object being edited, with nothing of it selected.
    pub fn new(node: NodeId) -> Self {
        Self {
            node,
            selection: ElementSelection::new(),
        }
    }
}
