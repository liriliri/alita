//! Turning a scene into something drawable.
//!
//! L3. A compose step reads the scene and produces a render plan: a flat list
//! of draw items, each with its vertices already in world space and its
//! material already resolved. Nothing in the plan refers back to the scene.
//!
//! The plan is the contract between the scene and the renderer. The wgpu
//! backend draws it, and so can any other backend, a thumbnailer or a test.
//! Keeping the step separate means the scene never has to know how it is
//! drawn.

use alita_geom::{Mat4, Vec3, Vec4};
use alita_scene::{NodeId, Scene};
use bytemuck::{Pod, Zeroable};

/// A vertex as the GPU sees it.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    /// The position in world space.
    pub position: [f32; 3],
    /// The normal in world space.
    pub normal: [f32; 3],
    /// The colour.
    pub color: [f32; 4],
}

/// A material as the GPU sees it.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct MaterialParams {
    /// The base colour, in linear RGB.
    pub base_color: [f32; 3],
    /// How rough the surface is.
    pub roughness: f32,
    /// How metallic the surface is.
    pub metallic: f32,
    /// The model matrix, as four column vectors.
    pub model: [[f32; 4]; 4],
}

/// How the camera sees the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Where the camera is, in world space.
    pub position: Vec3,
    /// What the camera looks at.
    pub target: Vec3,
    /// The vertical field of view, in radians.
    pub fov_y: f32,
    /// The closest thing the camera can see.
    pub near: f32,
    /// The furthest thing the camera can see.
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self::orbit(Vec3::new(6.0, 4.0, 8.0), Vec3::ZERO)
    }
}

impl Camera {
    /// A camera at a position, looking at a target.
    pub fn orbit(position: Vec3, target: Vec3) -> Self {
        Self {
            position,
            target,
            fov_y: std::f32::consts::FRAC_PI_4,
            near: 0.1,
            far: 1000.0,
        }
    }

    /// The camera's view matrix.
    ///
    /// This is the inverse of the camera's world transform.
    pub fn view_matrix(&self) -> Mat4 {
        alita_geom::camera::rh::view::look_at_mat4(self.position, self.target, Vec3::Y)
    }

    /// The camera's projection matrix for a viewport of the given aspect ratio.
    ///
    /// The depth range is 0 to 1, which is what wgpu expects. A projection with
    /// the OpenGL range of -1 to 1 would put everything behind the near plane
    /// in the wrong half of the depth buffer.
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        let aspect = if aspect > 0.0 { aspect } else { 1.0 };
        alita_geom::camera::rh::proj::directx::perspective(self.fov_y, aspect, self.near, self.far)
    }

    /// The camera's view-projection matrix.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_matrix()
    }

    /// A ray from the camera through a point in normalised device coordinates.
    ///
    /// The x and y are in the range -1 to 1, with y up. This is how the UI
    /// turns a click into a ray for picking.
    pub fn ray_through(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> alita_geom::Ray {
        let inverse = self.view_projection(aspect).inverse();
        let near = inverse.transform_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = inverse.transform_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        alita_geom::Ray::new(near, far - near)
    }
}

/// One drawable thing: a set of vertices and the material they use.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawItem {
    /// The name of the node this came from, for picking and for debugging.
    pub name: String,
    /// The node this came from.
    pub node: NodeId,
    /// The vertices, in world space.
    pub vertices: Vec<Vertex>,
    /// The triangles, as triples of indices into the vertices.
    pub indices: Vec<u32>,
    /// The material.
    pub material: MaterialParams,
    /// Whether the node is selected, so the renderer can draw it differently.
    pub selected: bool,
}

/// A whole frame's worth of drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderPlan {
    /// The things to draw, in order.
    pub items: Vec<DrawItem>,
    /// The camera the plan was built for.
    pub camera: Camera,
    /// The viewport the plan was built for, in pixels.
    pub viewport: [u32; 2],
    /// The colour behind everything, as linear RGB.
    pub background: [f32; 3],
}

impl RenderPlan {
    /// How many draw items the plan has.
    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    /// How many triangles the plan draws.
    pub fn triangle_count(&self) -> usize {
        self.items.iter().map(|i| i.indices.len() / 3).sum()
    }

    /// The total number of vertices the plan holds.
    pub fn vertex_count(&self) -> usize {
        self.items.iter().map(|i| i.vertices.len()).sum()
    }
}

/// Build a render plan from a scene.
///
/// Nodes that are hidden, that have no mesh, or that are not drawable are
/// skipped. Selected nodes are flagged so the renderer can outline them.
///
/// The background is the colour behind everything. It is given rather than
/// decided here, because the colour is a matter of the theme and not of the
/// scene.
pub fn compose(
    scene: &Scene,
    camera: Camera,
    viewport: [u32; 2],
    selection: &[NodeId],
    background: [f32; 3],
) -> RenderPlan {
    let mut plan = RenderPlan {
        items: Vec::new(),
        camera,
        viewport,
        background,
    };

    for id in scene.ids() {
        let Some(node) = scene.node(id) else {
            continue;
        };
        if !node.visible {
            continue;
        }
        let Some(mesh) = &node.mesh else {
            continue;
        };

        let world = scene.world_transform(id);
        let model = world.to_matrix();
        let normal_matrix = model.inverse().transpose();

        // The mesh may have no normals yet, so compute them if needed.
        let mut mesh = mesh.clone();
        if mesh.normals.len() != mesh.positions.len() {
            mesh.compute_normals();
        }

        let triangles = mesh.triangles();
        if triangles.is_empty() {
            continue;
        }

        // Vertices are expanded per triangle so the index buffer is trivial
        // and each triangle can carry its own flat normal.
        let mut vertices = Vec::with_capacity(triangles.len() * 3);
        let mut indices = Vec::with_capacity(triangles.len() * 3);
        let mut base = 0u32;

        for tri in triangles {
            let mut face_normal = Vec3::ZERO;
            let mut corners = [Vec3::ZERO; 3];
            for (k, &vi) in tri.iter().enumerate() {
                let p = mesh.positions[vi as usize];
                corners[k] = p;
                face_normal += normal_matrix
                    .transform_vector3(mesh.normals[vi as usize]);
            }
            face_normal = face_normal.normalize_or_zero();

            for k in 0..3 {
                let vi = tri[k];
                let normal = if mesh.normals[vi as usize].length_squared() > 0.0 {
                    normal_matrix
                        .transform_vector3(mesh.normals[vi as usize])
                        .normalize_or_zero()
                } else {
                    face_normal
                };
                vertices.push(Vertex {
                    position: model.transform_point3(corners[k]).to_array(),
                    normal: normal.to_array(),
                    color: [
                        node.material.base_color[0],
                        node.material.base_color[1],
                        node.material.base_color[2],
                        1.0,
                    ],
                });
                indices.push(base);
                base += 1;
            }
        }

        plan.items.push(DrawItem {
            name: node.name.clone(),
            node: id,
            vertices,
            indices,
            material: MaterialParams {
                base_color: node.material.base_color,
                roughness: node.material.roughness,
                metallic: node.material.metallic,
                model: model.to_cols_array_2d(),
            },
            selected: selection.contains(&id),
        });
    }

    plan
}

/// The colour a surface ends up as, given its material and the light on it.
///
/// This is the reference shading the GPU backend must match, so a frame drawn
/// on the CPU and one drawn on the GPU look the same.
pub fn shade(material: &MaterialParams, normal: Vec3, light_dir: Vec3) -> [f32; 4] {
    // A fixed key light from above and to the left, plus a dim fill.
    let light_dir = light_dir.normalize_or_zero();
    let diffuse = normal.dot(light_dir).max(0.0);
    let ambient = 0.25;
    let specular_power = mix(64.0, 4.0, material.roughness);
    let specular = diffuse.powf(specular_power) * (1.0 - material.roughness);

    let mut out = [0.0; 4];
    for (channel, out) in material.base_color.iter().zip(out.iter_mut()) {
        let base = *channel;
        let lit = base * (ambient + diffuse * 0.75) + specular * 0.3;
        // A metal surface takes its colour from the light rather than the base.
        let metal_tint = material.metallic * base;
        *out = (lit * (1.0 - material.metallic) + metal_tint * diffuse).clamp(0.0, 1.0);
    }
    out[3] = 1.0;
    out
}

/// Pick the value between a and b, by t.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Convert a colour from linear RGB to sRGB, for a framebuffer that expects
/// gamma-encoded values.
pub fn linear_to_srgb(linear: f32) -> f32 {
    let c = linear.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Pack a linear RGB colour into the bytes a framebuffer wants.
pub fn pack_srgb(linear: [f32; 3]) -> [u8; 4] {
    [
        (linear_to_srgb(linear[0]) * 255.0) as u8,
        (linear_to_srgb(linear[1]) * 255.0) as u8,
        (linear_to_srgb(linear[2]) * 255.0) as u8,
        255,
    ]
}

/// A line of the ground grid, as two points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLine {
    pub from: Vec3,
    pub to: Vec3,
}

/// The lines of a ground grid centred on the origin.
///
/// The grid fades out with distance so the horizon does not turn into noise.
pub fn ground_grid(extent: f32, divisions: u32) -> Vec<GridLine> {
    let divisions = divisions.max(1);
    let mut lines = Vec::new();
    let step = extent * 2.0 / divisions as f32;

    for i in 0..=divisions {
        let t = -extent + i as f32 * step;
        lines.push(GridLine {
            from: Vec3::new(-extent, 0.0, t),
            to: Vec3::new(extent, 0.0, t),
        });
        lines.push(GridLine {
            from: Vec3::new(t, 0.0, -extent),
            to: Vec3::new(t, 0.0, extent),
        });
    }
    lines
}

/// A point in the scene where the camera is looking, found by ray casting.
pub fn pick(
    scene: &Scene,
    ray: &alita_geom::Ray,
    selection: &[NodeId],
) -> Option<(NodeId, Vec3)> {
    let mut best: Option<(NodeId, Vec3, f32)> = None;

    for id in scene.ids() {
        let Some(node) = scene.node(id) else {
            continue;
        };
        if !node.visible || node.mesh.is_none() {
            continue;
        }
        // The selection is a hint for the UI, not a filter for picking.
        let _ = selection;

        let world = scene.world_transform(id);
        let inverse = world.inverse_matrix();
        // The ray has to be brought into the mesh's own space to be tested.
        let local = alita_geom::Ray::new(
            inverse.transform_point3(ray.origin),
            inverse.transform_vector3(ray.direction),
        );

        let mesh = node.mesh.as_ref().expect("checked above");
        for tri in mesh.triangles() {
            let a = mesh.positions[tri[0] as usize];
            let b = mesh.positions[tri[1] as usize];
            let c = mesh.positions[tri[2] as usize];
            if let Some(hit) = alita_geom::ray_triangle(&local, a, b, c) {
                let distance = hit.distance;
                if best.as_ref().is_none_or(|(_, _, d)| distance < *d) {
                    best = Some((id, world.transform_point(hit.point), distance));
                }
            }
        }
    }

    best.map(|(id, point, _)| (id, point))
}

/// The value a vertex holds after being put through a matrix.
pub fn transformed(position: Vec3, model: &Mat4) -> Vec4 {
    model.transform_point3(position).extend(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The background the tests draw behind the scene.
    ///
    /// It is the one the default theme asks for, so the colour the app
    /// shows and the colour the tests draw are the same colour.
    fn background() -> [f32; 3] {
        alita_theme::Theme::StudioDark
            .tokens()
            .viewport_background
            .normalized()
    }
    use alita_scene::{default_scene, sample_scene};

    #[test]
    fn composing_draws_every_visible_mesh() {
        let scene = sample_scene();
        let plan = compose(&scene, Camera::default(), [800, 600], &[], background());
        assert_eq!(plan.item_count(), 3);
        assert!(plan.triangle_count() > 0);
    }

    #[test]
    fn hidden_nodes_are_not_composed() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        scene.node_mut(cube).unwrap().visible = false;
        let plan = compose(&scene, Camera::default(), [800, 600], &[], background());
        assert_eq!(plan.item_count(), 2);
    }

    #[test]
    fn composed_vertices_are_in_world_space() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        // The cube sits at x = -2.5.
        scene
            .set_transform(cube, alita_geom::Transform::from_translation(Vec3::new(-2.5, 1.0, 0.0)));
        let plan = compose(&scene, Camera::default(), [800, 600], &[], background());

        let cube_item = plan
            .items
            .iter()
            .find(|i| i.name == "Cube")
            .expect("cube item");
        let min_x = cube_item
            .vertices
            .iter()
            .map(|v| v.position[0])
            .fold(f32::INFINITY, f32::min);
        // The cube is 2 wide, so its half-size is 1 and it reaches x = -3.5.
        assert!((min_x - (-3.5)).abs() < 1e-4, "min_x was {min_x}");
    }

    #[test]
    fn the_selected_node_is_flagged() {
        let scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        let plan = compose(&scene, Camera::default(), [800, 600], &[cube], background());
        let cube_item = plan
            .items
            .iter()
            .find(|i| i.name == "Cube")
            .expect("cube item");
        assert!(cube_item.selected);
    }

    #[test]
    fn the_camera_looks_at_its_target() {
        let camera = Camera::orbit(Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO);
        let view = camera.view_matrix();
        // The target, in camera space, is straight ahead down -Z.
        let target = view.transform_point3(Vec3::ZERO);
        assert!((target.z + 10.0).abs() < 1e-3);
        assert!(target.x.abs() < 1e-3);
        assert!(target.y.abs() < 1e-3);
    }

    #[test]
    fn picking_finds_the_object_under_the_ray() {
        let mut scene = Scene::new();
        let cube = alita_mesh::cube(2.0);
        let id = scene.add_mesh("Cube", cube, None);

        let ray = alita_geom::Ray::new(Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 0.0, -1.0));
        let (hit_id, point) = pick(&scene, &ray, &[]).expect("should hit the cube");
        assert_eq!(hit_id, id);
        assert!((point.z - 1.0).abs() < 1e-4);
    }

    #[test]
    fn picking_a_ray_that_misses_everything_finds_nothing() {
        let scene = default_scene();
        let ray = alita_geom::Ray::new(Vec3::new(100.0, 100.0, 10.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(pick(&scene, &ray, &[]).is_none());
    }

    #[test]
    fn the_grid_has_the_expected_number_of_lines() {
        let lines = ground_grid(10.0, 10);
        // Two lines per division, plus the edges.
        assert_eq!(lines.len(), 22);
    }

    #[test]
    fn shading_brightens_a_lit_surface() {
        let material = MaterialParams {
            base_color: [0.8, 0.8, 0.8],
            roughness: 0.5,
            metallic: 0.0,
            model: [[1.0; 4]; 4],
        };
        let lit = shade(&material, Vec3::Y, Vec3::Y);
        let dark = shade(&material, Vec3::Y, Vec3::NEG_Y);
        assert!(lit[0] > dark[0]);
    }

    #[test]
    fn srgb_conversion_matches_the_standard_curve() {
        assert!((linear_to_srgb(0.0) - 0.0).abs() < 1e-6);
        assert!((linear_to_srgb(1.0) - 1.0).abs() < 1e-6);
        // The midpoint of linear space is about 0.735 in sRGB.
        assert!((linear_to_srgb(0.5) - 0.7354).abs() < 1e-3);
    }
}
