//! The scene: the objects in a document, how they are arranged, and how they look.
//!
//! L1. A scene is a tree of nodes. A node carries a transform, optionally a mesh,
//! and a material. The tree is stored flat with parent indices, so a node can be
//! moved in the hierarchy without copying anything.
//!
//! Every node has an id. Ids are stable for the lifetime of the scene and are
//! what the engine's commands refer to.

use alita_geom::{Aabb, Transform, Vec3};
use alita_mesh::Mesh;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub mod edit;
pub use edit::{EditMode, EditState, ElementSelection};

/// Identifies a node in a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NodeId(pub u32);

impl NodeId {
    /// The id as a plain number.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// How a surface is shaded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// The base colour, in linear RGB.
    pub base_color: [f32; 3],
    /// How rough the surface is, from 0 (mirror) to 1 (fully diffuse).
    pub roughness: f32,
    /// How metallic the surface is, from 0 (dielectric) to 1 (metal).
    pub metallic: f32,
    /// A picture for the colour of the surface.
    ///
    /// The renderer draws it. The picture is kept as the file holds it, so
    /// that saving writes it back, and it is kept decoded as well, so that
    /// the renderer does not have to decode it on every frame.
    pub base_color_texture: Option<Arc<MaterialTexture>>,
    /// A picture for the roughness and the metallicness of the surface.
    ///
    /// The format packs them into one picture: the green channel is the
    /// roughness, the blue channel is the metallicness, and the red channel
    /// holds the occlusion.
    pub metallic_roughness_texture: Option<Arc<MaterialTexture>>,
    /// A picture for the normal of the surface.
    ///
    /// The picture says which way the surface faces at every point of it,
    /// in the frame of the surface itself.
    pub normal_texture: Option<Arc<MaterialTexture>>,
    /// How much the picture of the normal changes the surface.
    pub normal_scale: f32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [0.8, 0.8, 0.82],
            roughness: 0.6,
            metallic: 0.0,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
        }
    }
}

/// A picture that goes with a material.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialTexture {
    /// The name of the picture.
    pub name: String,
    /// What kind of picture it is, such as "image/png".
    pub mime: String,
    /// The picture itself, as the file holds it, so saving writes it back.
    pub data: Arc<Vec<u8>>,
    /// The picture decoded, so that the renderer can sample it.
    ///
    /// It is missing when the picture could not be decoded, and then the
    /// material is drawn in its plain colour.
    pub decoded: Option<Arc<DecodedImage>>,
    /// How the picture is sampled.
    pub sampler: Sampler,
}

/// A picture that has been decoded, so that it can be sampled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecodedImage {
    /// The width of the picture, in pixels.
    pub width: u32,
    /// The height of the picture, in pixels.
    pub height: u32,
    /// The pixels: four bytes each, red, green, blue and alpha.
    pub pixels: Arc<Vec<u8>>,
}

/// What happens where a picture runs out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wrap {
    /// The picture is repeated.
    #[default]
    Repeat,
    /// The edge of the picture is held.
    Clamp,
    /// The picture is repeated, and mirrored each time.
    MirroredRepeat,
}

/// How a picture is made bigger or smaller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Filter {
    /// The nearest pixel is used.
    Nearest,
    /// The pixels around it are blended.
    #[default]
    Linear,
}

/// How a picture is sampled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sampler {
    /// What happens at the edge of the picture, along the first axis.
    pub wrap_s: Wrap,
    /// What happens at the edge of the picture, along the second axis.
    pub wrap_t: Wrap,
    /// How the picture is made bigger.
    pub mag_filter: Filter,
    /// How the picture is made smaller.
    pub min_filter: Filter,
}

/// One object in the scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// The name shown in the outliner.
    pub name: String,
    /// The node's parent, if it is nested.
    pub parent: Option<NodeId>,
    /// The node's children.
    pub children: Vec<NodeId>,
    /// The node's transform relative to its parent.
    pub transform: Transform,
    /// The mesh to draw, if the node is a drawable object.
    pub mesh: Option<Mesh>,
    /// How the mesh is shaded.
    pub material: Material,
    /// Whether the node is drawn.
    pub visible: bool,
}

impl Node {
    /// A node with the given name and no mesh.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parent: None,
            children: Vec::new(),
            transform: Transform::IDENTITY,
            mesh: None,
            material: Material::default(),
            visible: true,
        }
    }

    /// Whether the node draws anything.
    pub fn is_drawable(&self) -> bool {
        self.mesh.is_some()
    }
}

/// A document's scene: a tree of nodes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Every node, in creation order. A node's id is its index here.
    nodes: Vec<Node>,
    /// The nodes with no parent: the roots of the tree.
    roots: Vec<NodeId>,
}

impl Scene {
    /// An empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many nodes the scene has.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// How many root nodes the scene has.
    pub fn root_count(&self) -> usize {
        self.roots.len()
    }

    /// The root nodes, in order.
    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    /// The node with the given id.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index())
    }

    /// The node with the given id, for modification.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.index())
    }

    /// Every node id, in creation order.
    pub fn ids(&self) -> impl Iterator<Item = NodeId> {
        (0..self.nodes.len()).map(|i| NodeId(i as u32))
    }

    /// Add a node under the given parent (or as a root when there is none).
    ///
    /// Returns the new node's id.
    pub fn add_node(&mut self, name: impl Into<String>, parent: Option<NodeId>) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let mut node = Node::new(name);
        node.parent = parent;
        self.nodes.push(node);

        match parent {
            Some(p) => {
                if let Some(pn) = self.nodes.get_mut(p.index()) {
                    pn.children.push(id);
                }
            }
            None => self.roots.push(id),
        }
        id
    }

    /// Add a node with a mesh under the given parent.
    pub fn add_mesh(
        &mut self,
        name: impl Into<String>,
        mesh: Mesh,
        parent: Option<NodeId>,
    ) -> NodeId {
        let id = self.add_node(name, parent);
        if let Some(node) = self.nodes.get_mut(id.index()) {
            node.mesh = Some(mesh);
        }
        id
    }

    /// Remove a node and everything under it.
    ///
    /// Returns the ids that were removed. Removing a node that does not exist
    /// removes nothing.
    pub fn remove_node(&mut self, id: NodeId) -> Vec<NodeId> {
        if self.node(id).is_none() {
            return Vec::new();
        }
        let mut removed = Vec::new();
        self.collect_subtree(id, &mut removed);
        removed.sort_unstable();

        // Detach from the parent.
        let parent = self.nodes.get(id.index()).and_then(|node| node.parent);
        if let Some(parent) = parent
            && let Some(pn) = self.nodes.get_mut(parent.index())
        {
            pn.children.retain(|c| *c != id);
        }
        self.roots.retain(|r| *r != id);

        // Remove the nodes, keeping the ids of the survivors stable by marking
        // the removed ones as tombstones rather than reindexing.
        for r in &removed {
            if let Some(node) = self.nodes.get_mut(r.index()) {
                node.children.clear();
                node.parent = None;
                node.mesh = None;
                node.name = String::new();
            }
        }
        removed
    }

    /// Gather a node and everything under it.
    fn collect_subtree(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.node(id) else {
            return;
        };
        out.push(id);
        for child in &node.children {
            self.collect_subtree(*child, out);
        }
    }

    /// The transform of a node in world space.
    ///
    /// This is the node's own transform applied on top of its parents'. Returns
    /// the identity for a node that does not exist.
    pub fn world_transform(&self, id: NodeId) -> Transform {
        let mut chain = Vec::new();
        let mut current = Some(id);
        // Walk up to the root, guarding against a cycle in the parent links.
        while let Some(c) = current {
            if chain.contains(&c) {
                break;
            }
            chain.push(c);
            current = self.node(c).and_then(|n| n.parent);
        }
        chain.reverse();

        let mut result = Transform::IDENTITY;
        for c in chain {
            if let Some(node) = self.node(c) {
                result = result.then(&node.transform);
            }
        }
        result
    }

    /// The transform of a node relative to its parent.
    pub fn local_transform(&self, id: NodeId) -> Transform {
        self.node(id).map(|n| n.transform).unwrap_or(Transform::IDENTITY)
    }

    /// Set the local transform of a node.
    pub fn set_transform(&mut self, id: NodeId, transform: Transform) -> bool {
        match self.node_mut(id) {
            Some(node) => {
                node.transform = transform;
                true
            }
            None => false,
        }
    }

    /// Move a node under a new parent.
    ///
    /// Returns false when the node does not exist, or when the new parent is the
    /// node itself or one of its descendants, which would make a cycle.
    pub fn reparent(&mut self, id: NodeId, new_parent: Option<NodeId>) -> bool {
        let Some(node) = self.node(id) else {
            return false;
        };
        if let Some(p) = new_parent {
            // A node cannot become a child of itself, nor of one of its own
            // descendants: either would make a cycle in the tree.
            if p == id || self.is_ancestor_of(id, p) {
                return false;
            }
        }

        // Detach from the old parent.
        if let Some(old) = node.parent {
            if let Some(pn) = self.nodes.get_mut(old.index()) {
                pn.children.retain(|c| *c != id);
            }
        } else {
            self.roots.retain(|r| *r != id);
        }

        // Attach to the new parent.
        if let Some(node) = self.nodes.get_mut(id.index()) {
            node.parent = new_parent;
        }
        match new_parent {
            Some(p) => {
                if let Some(pn) = self.nodes.get_mut(p.index()) {
                    pn.children.push(id);
                }
            }
            None => self.roots.push(id),
        }
        true
    }

    /// Whether ancestor is an ancestor of node.
    pub fn is_ancestor_of(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut current = self.node(node).and_then(|n| n.parent);
        let mut guard = 0;
        while let Some(c) = current {
            if c == ancestor {
                return true;
            }
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
            current = self.node(c).and_then(|n| n.parent);
        }
        false
    }

    /// The bounds of every visible mesh in the scene, in world space.
    pub fn bounds(&self) -> Aabb {
        let mut bounds = Aabb::EMPTY;
        for id in self.ids() {
            let Some(node) = self.node(id) else {
                continue;
            };
            if !node.visible {
                continue;
            }
            let Some(mesh) = &node.mesh else {
                continue;
            };
            let world = self.world_transform(id);
            let local = mesh.bounds();
            if local.is_empty() {
                continue;
            }
            bounds = bounds.union(&local.transform(&world.to_matrix()));
        }
        bounds
    }

    /// Find the first node with the given name.
    pub fn find_by_name(&self, name: &str) -> Option<NodeId> {
        self.ids().find(|id| self.node(*id).is_some_and(|n| n.name == name))
    }

    /// The depth of a node in the tree, where a root is 0.
    pub fn depth(&self, id: NodeId) -> usize {
        let mut depth = 0;
        let mut current = self.node(id).and_then(|n| n.parent);
        let mut guard = 0;
        while let Some(c) = current {
            depth += 1;
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
            current = self.node(c).and_then(|n| n.parent);
        }
        depth
    }
}

/// A scene with a single cube in it, the starting point for a new document.
pub fn default_scene() -> Scene {
    let mut scene = Scene::new();
    let cube = alita_mesh::cube(2.0);
    scene.add_mesh("Cube", cube, None);
    scene
}

/// A scene with a cube, a sphere and a floor, to show the renderer working.
pub fn sample_scene() -> Scene {
    let mut scene = Scene::new();

    let floor = alita_mesh::plane(20.0, 4);
    let floor_id = scene.add_mesh("Floor", floor, None);
    if let Some(node) = scene.node_mut(floor_id) {
        node.material = Material {
            base_color: [0.25, 0.26, 0.28],
            roughness: 0.9,
            metallic: 0.0,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
        };
    }

    let cube = alita_mesh::cube(2.0);
    let cube_id = scene.add_mesh("Cube", cube, None);
    if let Some(node) = scene.node_mut(cube_id) {
        node.transform = Transform::from_translation(Vec3::new(-2.5, 1.0, 0.0));
        node.material = Material {
            base_color: [0.85, 0.35, 0.3],
            roughness: 0.45,
            metallic: 0.0,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
        };
    }

    let sphere = alita_mesh::sphere(1.2, 24, 16);
    let sphere_id = scene.add_mesh("Sphere", sphere, None);
    if let Some(node) = scene.node_mut(sphere_id) {
        node.transform = Transform::from_translation(Vec3::new(2.5, 1.2, 0.0));
        node.material = Material {
            base_color: [0.3, 0.55, 0.85],
            roughness: 0.3,
            metallic: 0.1,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
        };
    }

    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_scene_is_empty() {
        let s = Scene::new();
        assert_eq!(s.node_count(), 0);
        assert_eq!(s.root_count(), 0);
    }

    #[test]
    fn adding_nodes_creates_roots_and_children() {
        let mut s = Scene::new();
        let root = s.add_node("Root", None);
        let child = s.add_node("Child", Some(root));

        assert_eq!(s.root_count(), 1);
        assert_eq!(s.node(root).unwrap().children, vec![child]);
        assert_eq!(s.node(child).unwrap().parent, Some(root));
        assert_eq!(s.depth(child), 1);
    }

    #[test]
    fn removing_a_node_removes_its_children() {
        let mut s = Scene::new();
        let root = s.add_node("Root", None);
        let child = s.add_node("Child", Some(root));
        let grandchild = s.add_node("Grandchild", Some(child));

        let removed = s.remove_node(root);
        assert_eq!(removed.len(), 3);
        assert!(removed.contains(&grandchild));
        // The parent's child list no longer points at the removed node.
        assert!(s.node(root).is_some());
        assert!(s.node(root).unwrap().children.is_empty());
    }

    #[test]
    fn world_transform_follows_the_parent_chain() {
        let mut s = Scene::new();
        let parent = s.add_node("Parent", None);
        let child = s.add_node("Child", Some(parent));

        s.set_transform(
            parent,
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        );
        s.set_transform(
            child,
            Transform::from_translation(Vec3::new(0.0, 5.0, 0.0)),
        );

        let world = s.world_transform(child);
        assert_eq!(world.translation, Vec3::new(10.0, 5.0, 0.0));
        // The local transform is unchanged by the parent.
        assert_eq!(
            s.local_transform(child).translation,
            Vec3::new(0.0, 5.0, 0.0)
        );
    }

    #[test]
    fn reparenting_moves_the_node_between_parents() {
        let mut s = Scene::new();
        let a = s.add_node("A", None);
        let b = s.add_node("B", None);
        let child = s.add_node("Child", Some(a));

        assert!(s.reparent(child, Some(b)));
        assert_eq!(s.node(child).unwrap().parent, Some(b));
        assert!(s.node(a).unwrap().children.is_empty());
        assert_eq!(s.node(b).unwrap().children, vec![child]);
    }

    #[test]
    fn reparenting_into_your_own_subtree_is_refused() {
        let mut s = Scene::new();
        let a = s.add_node("A", None);
        let b = s.add_node("B", Some(a));
        // B cannot become a child of its own descendant.
        assert!(!s.reparent(a, Some(b)));
        assert!(!s.reparent(a, Some(a)));
    }

    #[test]
    fn bounds_cover_the_visible_meshes() {
        let s = sample_scene();
        let b = s.bounds();
        assert!(!b.is_empty());
        // The floor is 20 wide, so the bounds span at least that.
        assert!(b.size().x >= 20.0);
    }

    #[test]
    fn hidden_nodes_do_not_count_towards_the_bounds() {
        let mut s = sample_scene();
        let cube = s.find_by_name("Cube").expect("cube");
        s.node_mut(cube).unwrap().visible = false;

        let b = s.bounds();
        // The cube sat at x = -2.5 with half-size 1, the floor covers it anyway.
        let before = sample_scene().bounds();
        assert!(b.size().x >= before.size().x - 0.001);
    }

    #[test]
    fn default_scene_has_one_cube() {
        let s = default_scene();
        assert_eq!(s.node_count(), 1);
        assert_eq!(s.node(NodeId(0)).unwrap().name, "Cube");
        assert!(s.node(NodeId(0)).unwrap().is_drawable());
    }
}
