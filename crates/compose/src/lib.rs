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

use std::sync::Arc;

use alita_geom::{Mat4, Vec3, Vec4};
use alita_mesh::Mesh;
use alita_scene::{DecodedImage, Material, NodeId, Sampler, Scene};
use bytemuck::{Pod, Zeroable};

pub mod canvas;
pub use canvas::{CanvasLine, CanvasPlan, CanvasVertex, OverlayFlags, Pass, PassGeometry};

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
    /// Where the corner sits on the picture of the material.
    pub uv: [f32; 2],
    /// How rough the surface is.
    pub roughness: f32,
    /// How metallic the surface is.
    pub metallic: f32,
    /// How much the picture of the normal changes the surface.
    pub normal_scale: f32,
    /// Which way the texture runs across the surface.
    ///
    /// The first three numbers are the tangent, and the fourth says which
    /// way the texture turns.
    pub tangent: [f32; 4],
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
        // The inverse of a projection is a projective transform, so the
        // points have to be put back through the perspective divide. A
        // plain point transform leaves the w in and puts every ray on the
        // axis of the camera, which is how a click on the corner of the
        // picture ends up hitting the model in the middle of it.
        let near = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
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
    /// The pictures of the material.
    pub textures: MaterialTextures,
    /// Whether the node is selected, so the renderer can draw it differently.
    pub selected: bool,
    /// The edges of the mesh, as lines, for the wireframe shading.
    ///
    /// They are the lines of the canvas: a segment in the world, with the
    /// colour and the width of the line, because a wireframe is a set of
    /// lines and not a set of surfaces.
    pub edges: Vec<CanvasLine>,
}

/// The pictures of a material, as places in the plan's pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaterialTextures {
    /// The picture of the colour of the surface.
    ///
    /// It is None when the material has no picture, and then the material is
    /// drawn in its plain colour.
    pub base_color: Option<usize>,
    /// The picture of the roughness and the metallicness.
    pub metallic_roughness: Option<usize>,
    /// The picture of the normal of the surface.
    pub normal: Option<usize>,
}

/// What a picture holds.
///
/// A colour picture is gamma encoded, and the GPU turns it into light as it
/// is read. A picture of numbers is read as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureKind {
    /// Colour.
    Colour,
    /// Numbers, such as the roughness and the metallicness of a surface.
    Numbers,
}

/// A picture the frame samples.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanTexture {
    /// The picture, decoded.
    pub image: Arc<DecodedImage>,
    /// How the picture is sampled.
    pub sampler: Sampler,
    /// What the picture holds.
    pub kind: PictureKind,
}

/// How the scene is shaded in the viewport.
///
/// The three ways are the ones Blender has: the edges of the meshes, the
/// surfaces in the colour of their materials, and the surfaces with the
/// pictures of their materials.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadingMode {
    /// The edges of the meshes, and nothing else.
    Wireframe,
    /// The surfaces in the colour of their materials, without the pictures.
    Solid,
    /// The surfaces with the pictures of their materials.
    #[default]
    Material,
}

impl ShadingMode {
    /// Every mode, in the order they are shown.
    pub const ALL: [ShadingMode; 3] = [
        ShadingMode::Wireframe,
        ShadingMode::Solid,
        ShadingMode::Material,
    ];

    /// The name of the mode, as the command line writes it.
    pub fn name(self) -> &'static str {
        match self {
            ShadingMode::Wireframe => "wireframe",
            ShadingMode::Solid => "solid",
            ShadingMode::Material => "material",
        }
    }

    /// The mode with that name, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        ShadingMode::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// The name shown on the button that picks the mode.
    pub fn label(self) -> &'static str {
        match self {
            ShadingMode::Wireframe => "Wireframe",
            ShadingMode::Solid => "Solid",
            ShadingMode::Material => "Material",
        }
    }
}

/// How the scene is to be drawn.
///
/// The mode says how the surfaces are drawn, and the colours are the ones
/// around them: the colour behind the scene and the colour of the
/// wireframe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    /// The mode the surfaces are drawn in.
    pub mode: ShadingMode,
    /// The colour behind everything.
    pub background: [f32; 3],
    /// The colour the wireframe is drawn in.
    ///
    /// It is the colour of a line on the screen, so it is in the space the
    /// theme writes.
    pub wireframe: [f32; 3],
    /// The colour the wireframe of a selected object is drawn in.
    ///
    /// It is the colour of a line on the screen, so it is in the space
    /// the theme writes.
    pub selected: [f32; 3],
}

impl Default for Shading {
    fn default() -> Self {
        Self {
            mode: ShadingMode::default(),
            background: [0.0; 3],
            wireframe: [1.0; 3],
            selected: [1.0; 3],
        }
    }
}

/// A whole frame's worth of drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderPlan {
    /// The things to draw, in order.
    pub items: Vec<DrawItem>,
    /// The pictures the materials sample.
    pub textures: Vec<PlanTexture>,
    /// The camera the plan was built for.
    pub camera: Camera,
    /// The viewport the plan was built for, in pixels.
    pub viewport: [u32; 2],
    /// The colour behind everything, as linear RGB.
    pub background: [f32; 3],
    /// The mode the scene was drawn in.
    pub shading: ShadingMode,
    /// A number that says what the plan holds.
    ///
    /// The renderer uses it to know when the geometry has changed and the
    /// buffers have to be filled again. The plan is built from the scene,
    /// the selection and the way the scene is shaded, so those are what
    /// the number is worked out from.
    pub generation: u64,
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

/// A number that says what the plan holds.
///
/// The renderer uses it to know when the geometry has changed and the
/// buffers have to be filled again. The plan is built from the scene, the
/// selection and the way the scene is shaded, so those are what the number
/// is worked out from.
fn generation(scene: &Scene, selection: &[NodeId], shading: ShadingMode) -> u64 {
    let mut hash = scene.revision();
    hash = hash.wrapping_mul(31).wrapping_add(shading as u64);
    for id in selection {
        hash = hash.wrapping_mul(31).wrapping_add(id.0 as u64);
    }
    hash
}

/// Build a render plan from a scene.
///
/// Nodes that are hidden, that have no mesh, or that are not drawable are
/// skipped. Selected nodes are flagged so the renderer can outline them.
///
/// The shading says how the scene is to be drawn: the mode, and the
/// colours around it. They are given rather than decided here, because they
/// are a matter of the theme and not of the scene.
pub fn compose(
    scene: &Scene,
    camera: Camera,
    viewport: [u32; 2],
    selection: &[NodeId],
    shading: Shading,
) -> RenderPlan {
    let mut plan = RenderPlan {
        items: Vec::new(),
        textures: Vec::new(),
        camera,
        viewport,
        background: shading.background,
        shading: shading.mode,
        generation: generation(scene, selection, shading.mode),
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

        // The wireframe is the edges of the mesh, and there are no
        // surfaces to draw.
        if shading.mode == ShadingMode::Wireframe {
            let material = MaterialParams {
                base_color: node.material().base_color,
                roughness: node.material().roughness,
                metallic: node.material().metallic,
                model: model.to_cols_array_2d(),
            };
            // The wire of a selected object is in the selection colour,
            // so that it is clear which object is selected. This is what
            // Blender does in its wireframe shading.
            let colour = if selection.contains(&id) {
                shading.selected
            } else {
                shading.wireframe
            };
            let edges = wireframe_edges(mesh, &model, colour);
            if edges.is_empty() {
                continue;
            }
            plan.items.push(DrawItem {
                name: node.name.clone(),
                node: id,
                vertices: Vec::new(),
                indices: Vec::new(),
                material,
                textures: MaterialTextures::default(),
                selected: selection.contains(&id),
                edges,
            });
            continue;
        }

        // The mesh may have no normals yet, so they are worked out here,
        // into a buffer of their own: the mesh in the scene is not touched.
        let worked = if mesh.normals.len() == mesh.positions.len() {
            None
        } else {
            Some(mesh.computed_normals())
        };
        let normals = worked.as_deref().unwrap_or(&mesh.normals);

        // The faces are grouped by the material they are drawn with: a mesh
        // may be made of several pieces, each with its own material, and
        // each piece is drawn on its own.
        for (slot, faces) in mesh.faces_by_material() {
            let paint = node.material_at(slot).unwrap_or_else(|| node.material());

            let triangles: Vec<[u32; 3]> = faces
                .iter()
                .flat_map(|&face| mesh.face_triangles(face))
                .collect();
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

                // The tangent says which way the texture runs across the
                // surface, and is the same for the whole triangle.
                let tangent = tangent_of(mesh, tri);
                let tangent_world =
                    normal_matrix.transform_vector3(Vec3::new(tangent[0], tangent[1], tangent[2]));
                for (k, &vi) in tri.iter().enumerate() {
                    let p = mesh.positions[vi as usize];
                    corners[k] = p;
                    face_normal += normal_matrix
                        .transform_vector3(normals[vi as usize]);
                }
                face_normal = face_normal.normalize_or_zero();

                for k in 0..3 {
                    let vi = tri[k];
                    let normal = if normals[vi as usize].length_squared() > 0.0 {
                        normal_matrix
                            .transform_vector3(normals[vi as usize])
                            .normalize_or_zero()
                    } else {
                        face_normal
                    };
                    vertices.push(Vertex {
                        position: model.transform_point3(corners[k]).to_array(),
                        normal: normal.to_array(),
                        color: [
                            paint.base_color[0],
                            paint.base_color[1],
                            paint.base_color[2],
                            1.0,
                        ],
                        uv: mesh.uv_of(vi).to_array(),
                        roughness: paint.roughness,
                        metallic: paint.metallic,
                        normal_scale: paint.normal_scale,
                        tangent: [
                            tangent_world.x,
                            tangent_world.y,
                            tangent_world.z,
                            tangent[3],
                        ],
                    });
                    indices.push(base);
                    base += 1;
                }
            }

            // The pictures of the material are put in the plan, and the item
            // says which ones are its own. The solid shading leaves them out:
            // a solid surface is the colour of its material and nothing else.
            let textures = if shading.mode == ShadingMode::Material {
                material_textures(&mut plan, paint)
            } else {
                MaterialTextures::default()
            };

            plan.items.push(DrawItem {
                name: node.name.clone(),
                node: id,
                vertices,
                indices,
                material: MaterialParams {
                    base_color: paint.base_color,
                    roughness: paint.roughness,
                    metallic: paint.metallic,
                    model: model.to_cols_array_2d(),
                },
                textures,
                selected: selection.contains(&id),
                edges: Vec::new(),
            });
        }
    }

    plan
}



/// How wide the wireframe is on the screen, in pixels.
///
/// The wire is thin: it is a drawing of the shape, not a highlight of it.
/// It is a little over a pixel, so that it does not break up where it runs
/// diagonally.
const WIREFRAME_WIDTH: f32 = 1.5;

/// The edges of a mesh, as lines in world space.
///
/// They are the lines of the wireframe, and they carry the colour of the
/// wireframe rather than the colour of the material, because a wireframe
/// is a set of lines and not a set of surfaces.
fn wireframe_edges(mesh: &Mesh, model: &Mat4, colour: [f32; 3]) -> Vec<CanvasLine> {
    let mut out = Vec::new();
    for (a, b) in mesh.edges() {
        let (Some(&start), Some(&end)) = (
            mesh.positions.get(a as usize),
            mesh.positions.get(b as usize),
        ) else {
            continue;
        };
        let start = model.transform_point3(start);
        let end = model.transform_point3(end);
        out.push(CanvasLine {
            start: start.to_array(),
            end: end.to_array(),
            color: [colour[0], colour[1], colour[2], 1.0],
            width: WIREFRAME_WIDTH,
        });
    }
    out
}

/// The tangent of a triangle, and which way the texture turns.
///
/// A mesh that has tangents of its own is believed. The rest are worked out
/// from the texture coordinates of the triangle: the tangent points along
/// the direction in which they grow, and the sign says which way the
/// texture turns.
fn tangent_of(mesh: &Mesh, tri: [u32; 3]) -> [f32; 4] {
    if mesh.has_tangents() {
        return mesh.tangent_of(tri[0]);
    }
    if !mesh.has_uvs() {
        return [1.0, 0.0, 0.0, 1.0];
    }
    let (p0, p1, p2) = (
        mesh.positions[tri[0] as usize],
        mesh.positions[tri[1] as usize],
        mesh.positions[tri[2] as usize],
    );
    let (uv0, uv1, uv2) = (
        mesh.uv_of(tri[0]),
        mesh.uv_of(tri[1]),
        mesh.uv_of(tri[2]),
    );
    let edge1 = p1 - p0;
    let edge2 = p2 - p0;
    let du1 = uv1.x - uv0.x;
    let dv1 = uv1.y - uv0.y;
    let du2 = uv2.x - uv0.x;
    let dv2 = uv2.y - uv0.y;
    let det = du1 * dv2 - du2 * dv1;
    if det.abs() < f32::EPSILON {
        // The texture coordinates say nothing about the shape, so any
        // direction will do.
        return [1.0, 0.0, 0.0, 1.0];
    }
    let tangent = (edge1 * dv2 - edge2 * dv1) / det;
    let sign = if det > 0.0 { 1.0 } else { -1.0 };
    [tangent.x, tangent.y, tangent.z, sign]
}

/// Where the pictures of a material sit in the plan.
fn material_textures(plan: &mut RenderPlan, material: &Material) -> MaterialTextures {
    MaterialTextures {
        base_color: texture_index(plan, material, PictureKind::Colour),
        metallic_roughness: texture_index(plan, material, PictureKind::Numbers),
        normal: normal_index(plan, material),
    }
}

/// Where one picture of a material sits in the plan.
///
/// The same picture is only put in the plan once, however many materials
/// use it. A material without a picture, or with one that could not be
/// decoded, has no place in the plan and is drawn in its plain colour.
fn texture_index(
    plan: &mut RenderPlan,
    material: &Material,
    kind: PictureKind,
) -> Option<usize> {
    let picture = match kind {
        PictureKind::Colour => material.base_color_texture.as_ref()?,
        PictureKind::Numbers => material.metallic_roughness_texture.as_ref()?,
    };
    picture_index(plan, picture, kind)
}

/// Where the picture of the normal of a material sits in the plan.
///
/// The picture holds numbers, the same as the picture of the roughness, so
/// it is read the same way.
fn normal_index(plan: &mut RenderPlan, material: &Material) -> Option<usize> {
    let picture = material.normal_texture.as_ref()?;
    picture_index(plan, picture, PictureKind::Numbers)
}

/// Where one picture sits in the plan.
fn picture_index(
    plan: &mut RenderPlan,
    picture: &alita_scene::MaterialTexture,
    kind: PictureKind,
) -> Option<usize> {
    let image = picture.decoded.as_ref()?;
    let existing = plan
        .textures
        .iter()
        .position(|t| Arc::ptr_eq(&t.image, image) && t.kind == kind);
    Some(match existing {
        Some(index) => index,
        None => {
            plan.textures.push(PlanTexture {
                image: image.clone(),
                sampler: picture.sampler,
                kind,
            });
            plan.textures.len() - 1
        }
    })
}

/// The colour a surface ends up as, given its material and the light on it.
///
/// This is the reference shading the GPU backend must match, so a frame drawn
/// on the CPU and one drawn on the GPU look the same. The pictures of the
/// material are multiplied into the colour before the shading, and the
/// occlusion of the surface scales the ambient light, and this function
/// does not know about either of them.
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
                // The distance along the ray is in the mesh's own space,
                // and the meshes are not all the same size, so the hit is
                // put back into the world before the distances are
                // compared. Otherwise a small mesh looks nearer than a big
                // one that is really in front of it.
                let point = world.transform_point(hit.point);
                let distance = point.distance(ray.origin);
                if best.as_ref().is_none_or(|(_, _, d)| distance < *d) {
                    best = Some((id, point, distance));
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

    /// How the tests draw the scene.
    ///
    /// The colours are the ones the default theme asks for, so the colour
    /// the app shows and the colour the tests draw are the same colour.
    fn shading(mode: ShadingMode) -> Shading {
        let tokens = alita_theme::Theme::StudioDark.tokens();
        Shading {
            mode,
            background: tokens.viewport_background.normalized(),
            wireframe: tokens.wireframe.normalized(),
            selected: tokens.selection.normalized(),
        }
    }
    use alita_geom::Transform;
    use alita_scene::{default_scene, sample_scene};

    #[test]
    fn composing_draws_every_visible_mesh() {
        let scene = sample_scene();
        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert_eq!(plan.item_count(), 3);
        assert!(plan.triangle_count() > 0);
    }

    /// A picture of two by two pixels, decoded.
    fn a_picture() -> std::sync::Arc<alita_scene::MaterialTexture> {
        std::sync::Arc::new(alita_scene::MaterialTexture {
            name: "tex".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(vec![1, 2, 3, 4]),
            decoded: Some(std::sync::Arc::new(alita_scene::DecodedImage {
                width: 2,
                height: 2,
                pixels: std::sync::Arc::new(vec![0; 16]),
            })),
            sampler: Default::default(),
        })
    }


    #[test]
    fn a_material_with_a_picture_puts_the_picture_in_the_plan() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        scene.node_mut(cube).unwrap().material_mut().base_color_texture = Some(a_picture());

        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert_eq!(plan.textures.len(), 1, "the picture is not in the plan");
        let item = plan
            .items
            .iter()
            .find(|i| i.node == cube)
            .expect("the cube is not drawn");
        assert_eq!(item.textures.base_color, Some(0));
        assert_eq!(item.textures.metallic_roughness, None);
    }

    #[test]
    fn a_material_with_a_picture_of_the_roughness_puts_it_in_the_plan() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        scene.node_mut(cube).unwrap().material_mut().metallic_roughness_texture =
            Some(a_picture());

        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert_eq!(plan.textures.len(), 1, "the picture is not in the plan");
        let item = plan
            .items
            .iter()
            .find(|i| i.node == cube)
            .expect("the cube is not drawn");
        assert_eq!(item.textures.metallic_roughness, Some(0));
        assert_eq!(item.textures.base_color, None);
        // The picture holds numbers, not colour.
        assert_eq!(plan.textures[0].kind, PictureKind::Numbers);
    }

    #[test]
    fn a_pick_takes_the_object_that_is_nearest_in_the_world() {
        let mut scene = Scene::new();

        // A small cube in front and a big one behind it.
        let near = scene.add_mesh("Near", alita_mesh::cube(2.0), None);
        scene.set_transform(
            near,
            Transform {
                translation: Vec3::ZERO,
                rotation: alita_geom::Quat::IDENTITY,
                scale: Vec3::splat(0.01),
            },
        );
        let far = scene.add_mesh("Far", alita_mesh::cube(2.0), None);
        scene.set_transform(
            far,
            Transform {
                translation: Vec3::new(0.0, 0.0, -5.0),
                rotation: alita_geom::Quat::IDENTITY,
                scale: Vec3::splat(1.0),
            },
        );

        // A ray from in front of them, straight down the middle.
        let ray = alita_geom::Ray::new(Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 0.0, -1.0));
        let (id, _) = pick(&scene, &ray, &[]).expect("should hit something");

        // The small one is in front, so it is the one that is picked.
        assert_eq!(id, near, "the object behind was picked");
    }

    #[test]
    fn the_wireframe_is_the_edges_of_the_meshes() {
        let scene = sample_scene();
        let plan = compose(
            &scene,
            Camera::default(),
            [800, 600],
            &[],
            shading(ShadingMode::Wireframe),
        );

        // A wireframe has no surfaces.
        assert_eq!(plan.triangle_count(), 0);

        // It has the edges of the meshes, one line for each edge.
        let lines: usize = plan.items.iter().map(|item| item.edges.len()).sum();
        assert!(lines > 0, "the wireframe is empty");
        let edges: usize = scene
            .ids()
            .filter_map(|id| scene.node(id))
            .filter_map(|node| node.mesh.as_ref())
            .map(|mesh| mesh.edges().len())
            .sum();
        assert_eq!(lines, edges, "the wireframe is not the edges of the meshes");
    }

    #[test]
    fn the_solid_shading_leaves_the_pictures_out() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        scene.node_mut(cube).unwrap().material_mut().base_color_texture = Some(a_picture());

        let solid = compose(
            &scene,
            Camera::default(),
            [800, 600],
            &[],
            shading(ShadingMode::Solid),
        );
        let material = compose(
            &scene,
            Camera::default(),
            [800, 600],
            &[],
            shading(ShadingMode::Material),
        );

        assert!(solid.textures.is_empty(), "the solid shading has pictures");
        assert_eq!(material.textures.len(), 1, "the picture is not in the plan");
        // The surfaces are still there in both.
        assert_eq!(solid.triangle_count(), material.triangle_count());
    }

    #[test]
    fn a_shading_mode_is_found_by_its_name() {
        for mode in ShadingMode::ALL {
            assert_eq!(ShadingMode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(ShadingMode::from_name("nonsense"), None);
    }

    /// A quad in the plane of the screen, with the texture running along x.
    fn a_quad() -> Mesh {
        let mut mesh = Mesh::new();
        for position in [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ] {
            mesh.add_vertex(position);
        }
        mesh.set_uvs(vec![
            alita_geom::Vec2::new(0.0, 0.0),
            alita_geom::Vec2::new(1.0, 0.0),
            alita_geom::Vec2::new(1.0, 1.0),
            alita_geom::Vec2::new(0.0, 1.0),
        ]);
        mesh.add_face(vec![0, 1, 2, 3]);
        mesh
    }

    #[test]
    fn a_material_with_a_picture_of_the_normal_puts_it_in_the_plan() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        scene.node_mut(cube).unwrap().material_mut().normal_texture = Some(a_picture());

        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert_eq!(plan.textures.len(), 1, "the picture is not in the plan");
        let item = plan
            .items
            .iter()
            .find(|i| i.node == cube)
            .expect("the cube is not drawn");
        assert_eq!(item.textures.normal, Some(0));
        assert_eq!(item.textures.base_color, None);
        // The picture of the normal holds numbers, not colour, so it is
        // read the way it is written.
        assert_eq!(plan.textures[0].kind, PictureKind::Numbers);
    }

    #[test]
    fn the_tangent_follows_the_texture_coordinates() {
        let mut scene = Scene::new();
        scene.add_mesh("Quad", a_quad(), None);

        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        let item = plan.items.first().expect("nothing was drawn");
        let tangent = item.vertices[0].tangent;
        // The texture runs along x, so the tangent points along x as well.
        assert!(
            tangent[0] > 0.9,
            "the tangent points the wrong way: {tangent:?}"
        );
        assert!(
            tangent[1].abs() < 1e-4 && tangent[2].abs() < 1e-4,
            "the tangent runs off the surface: {tangent:?}"
        );
        // The texture turns the same way over the whole face.
        assert!(tangent[3] > 0.0, "the texture turned the other way");
    }

    #[test]
    fn the_tangent_of_the_mesh_is_believed() {
        let mut mesh = a_quad();
        mesh.set_tangents(vec![[0.0, 1.0, 0.0, -1.0]; 4]);
        let mut scene = Scene::new();
        scene.add_mesh("Quad", mesh, None);

        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        let item = plan.items.first().expect("nothing was drawn");
        let tangent = item.vertices[0].tangent;
        // The mesh says the texture runs along y and turns the other way,
        // and that is what the plan has to say.
        assert!(
            tangent[1] > 0.9 && tangent[0].abs() < 1e-4,
            "the tangent of the mesh was not used: {tangent:?}"
        );
        assert!(tangent[3] < 0.0, "the texture turned the other way");
    }

    #[test]
    fn a_picture_used_twice_is_only_in_the_plan_once() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        let sphere = scene.find_by_name("Sphere").expect("sphere");
        let picture = a_picture();
        scene.node_mut(cube).unwrap().material_mut().base_color_texture = Some(picture.clone());
        scene.node_mut(sphere).unwrap().material_mut().base_color_texture = Some(picture);

        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert_eq!(plan.textures.len(), 1, "the picture is in the plan twice");
    }

    #[test]
    fn a_material_without_a_picture_has_none_in_the_plan() {
        let scene = sample_scene();
        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert!(plan.textures.is_empty());
        assert!(plan.items.iter().all(|i| i.textures.base_color.is_none()));
    }

    #[test]
    fn hidden_nodes_are_not_composed() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        scene.node_mut(cube).unwrap().visible = false;
        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));
        assert_eq!(plan.item_count(), 2);
    }

    #[test]
    fn composed_vertices_are_in_world_space() {
        let mut scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        // The cube sits at x = -2.5.
        scene
            .set_transform(cube, alita_geom::Transform::from_translation(Vec3::new(-2.5, 1.0, 0.0)));
        let plan = compose(&scene, Camera::default(), [800, 600], &[], shading(ShadingMode::Material));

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
    fn the_wire_of_a_selected_object_is_in_the_selection_colour() {
        let scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        let shading = shading(ShadingMode::Wireframe);
        let plan = compose(&scene, Camera::default(), [800, 600], &[cube], shading);

        let item = plan
            .items
            .iter()
            .find(|i| i.node == cube)
            .expect("the cube is drawn");
        assert!(!item.edges.is_empty(), "the cube has no wire");
        for line in &item.edges {
            assert_eq!(
                line.color[..3],
                shading.selected,
                "the wire of the selected object is not in the selection colour"
            );
        }

        // An object that is not selected keeps the colour of the wireframe.
        let other = plan
            .items
            .iter()
            .find(|i| i.node != cube)
            .expect("another object is drawn");
        for line in &other.edges {
            assert_eq!(
                line.color[..3],
                shading.wireframe,
                "the wire of an object that is not selected was changed"
            );
        }
    }

    #[test]
    fn the_selected_node_is_flagged() {
        let scene = sample_scene();
        let cube = scene.find_by_name("Cube").expect("cube");
        let plan = compose(&scene, Camera::default(), [800, 600], &[cube], shading(ShadingMode::Material));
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
    fn the_ray_through_the_middle_of_the_picture_points_at_the_target() {
        let camera = Camera::default();
        let ray = camera.ray_through(0.0, 0.0, 1.5);
        let forward = (camera.target - camera.position).normalize();
        assert!(
            (ray.direction - forward).length() < 1e-4,
            "the ray points at {:?} instead of at the target",
            ray.direction
        );
    }

    #[test]
    fn a_ray_through_the_corner_of_the_picture_misses_the_model() {
        let mut scene = Scene::new();
        scene.add_mesh("Cube", alita_mesh::cube(2.0), None);

        // The camera looks at the model in the middle of the picture, and
        // the corner of the picture is well to the side of it.
        let camera = Camera::default();
        let ray = camera.ray_through(-0.99, 0.99, 1.5);
        assert!(
            pick(&scene, &ray, &[]).is_none(),
            "the ray through the corner of the picture hit the model"
        );
    }

    #[test]
    fn picking_a_ray_that_misses_everything_finds_nothing() {
        let scene = default_scene();
        let ray = alita_geom::Ray::new(Vec3::new(100.0, 100.0, 10.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(pick(&scene, &ray, &[]).is_none());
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
