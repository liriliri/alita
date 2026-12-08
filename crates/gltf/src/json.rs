//! The JSON of a glTF document.
//!
//! These are the parts of the specification Alita reads and writes. Almost
//! every field is optional, because the specification allows almost every
//! field to be missing, and a file that leaves one out is still a good file.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The mode of a primitive: triangles.
pub const MODE_TRIANGLES: u32 = 4;

/// A whole glTF document.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    /// What made the file, and what version of the format it uses.
    #[serde(default)]
    pub asset: Asset,
    /// The scene the file shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<usize>,
    /// The scenes in the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Scene>,
    /// The nodes of the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<Node>,
    /// The meshes of the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meshes: Vec<Mesh>,
    /// The materials of the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<Material>,
    /// The textures of the file: the pictures and how to sample them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<Texture>,
    /// The pictures of the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Image>,
    /// How the textures of the file are sampled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samplers: Vec<Sampler>,
    /// The accessors: how to read the numbers out of the buffers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accessors: Vec<Accessor>,
    /// The views into the buffers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buffer_views: Vec<BufferView>,
    /// The buffers: where the numbers live.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buffers: Vec<Buffer>,
    /// The extensions the file cannot be read without.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions_required: Vec<String>,
}

/// What made the file.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    /// The version of the format, such as "2.0".
    #[serde(default)]
    pub version: String,
    /// The name of the tool that made the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
}

/// One of the scenes in the file.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    /// The name of the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The roots of the scene.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<usize>,
}

/// One node of the file: an object in the scene.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    /// The name of the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The nodes below this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<usize>,
    /// The mesh this node draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<usize>,
    /// Where the node is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<[f32; 3]>,
    /// Which way the node is turned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,
    /// How big the node is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 3]>,
    /// The whole transform at once, as a column-major matrix.
    ///
    /// A file that uses this instead of the three parts is rare, but it is
    /// allowed, so it is read and turned into the three parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix: Option<[f32; 16]>,
}

/// A mesh: the shape of an object.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mesh {
    /// The name of the mesh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The pieces of the mesh.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub primitives: Vec<Primitive>,
}

/// One piece of a mesh.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Primitive {
    /// The attributes of the piece, by name: POSITION, NORMAL, and so on.
    #[serde(default)]
    pub attributes: BTreeMap<String, usize>,
    /// The accessor holding the indices of the triangles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indices: Option<usize>,
    /// The material of the piece.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<usize>,
    /// How the piece is drawn. Triangles, unless it says otherwise.
    #[serde(default = "default_mode")]
    pub mode: u32,
}

fn default_mode() -> u32 {
    MODE_TRIANGLES
}

/// A material: how a surface looks.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    /// The name of the material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The metal and rough part of the material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbr_metallic_roughness: Option<Pbr>,
    /// The picture of the normal of the surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_texture: Option<NormalTextureRef>,
    /// The extensions the material uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<MaterialExtensions>,
}

/// The extensions a material may use.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct MaterialExtensions {
    /// The old specular-glossiness workflow.
    ///
    /// It is the workflow glTF had before metallic-roughness: a diffuse
    /// colour and a shine with a glossiness. It is turned into the
    /// metallic-roughness workflow when the file is read.
    #[serde(
        rename = "KHR_materials_pbrSpecularGlossiness",
        skip_serializing_if = "Option::is_none"
    )]
    pub specular_glossiness: Option<SpecularGlossiness>,
}

/// The old specular-glossiness material.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecularGlossiness {
    /// The colour of the surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diffuse_factor: Option<[f32; 4]>,
    /// The picture of the colour of the surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diffuse_texture: Option<TextureRef>,
    /// The colour of the shine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specular_factor: Option<[f32; 3]>,
    /// How sharp the shine is, from nothing to a mirror.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glossiness_factor: Option<f32>,
    /// The picture of the shine.
    ///
    /// Its colour channels hold the colour of the shine and its alpha
    /// channel holds the glossiness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specular_glossiness_texture: Option<TextureRef>,
}

/// A reference to the picture of the normal of a surface.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalTextureRef {
    /// The texture that is used.
    pub index: usize,
    /// Which set of texture coordinates it uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tex_coord: Option<u32>,
    /// How much the picture changes the surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
}

/// The metal and rough part of a material.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pbr {
    /// The colour of the surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_color_factor: Option<[f32; 4]>,
    /// The picture of the colour, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_color_texture: Option<TextureRef>,
    /// The picture of the roughness and the metallicness, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metallic_roughness_texture: Option<TextureRef>,
    /// How metallic the surface is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metallic_factor: Option<f32>,
    /// How rough the surface is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness_factor: Option<f32>,
}

/// A texture: a picture and how to sample it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Texture {
    /// The picture of the texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<usize>,
    /// How the picture is sampled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampler: Option<usize>,
    /// The name of the texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A reference to a texture, from a material.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureRef {
    /// The texture that is used.
    pub index: usize,
    /// Which set of texture coordinates it uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tex_coord: Option<u32>,
}

/// A picture.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    /// Where the picture is, when it is not in the file itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// The view the picture is in, when it is in the file itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer_view: Option<usize>,
    /// What kind of picture it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The name of the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// How a texture is sampled.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sampler {
    /// How the picture is made bigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mag_filter: Option<u32>,
    /// How the picture is made smaller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_filter: Option<u32>,
    /// What happens at the edge of the picture, along the first axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_s: Option<u32>,
    /// What happens at the edge of the picture, along the second axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_t: Option<u32>,
}

/// How to read a run of numbers out of a buffer.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Accessor {
    /// The view the numbers are in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer_view: Option<usize>,
    /// Where the numbers start in the view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_offset: Option<usize>,
    /// The type of each number.
    pub component_type: u32,
    /// How many elements there are.
    pub count: usize,
    /// The shape of an element: SCALAR, VEC2, VEC3 or VEC4.
    #[serde(rename = "type")]
    pub kind: String,
    /// Whether the numbers are scaled into the range -1 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized: Option<bool>,
}

/// A run of bytes inside a buffer.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BufferView {
    /// The buffer the bytes are in.
    pub buffer: usize,
    /// Where the run starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_offset: Option<usize>,
    /// How long the run is.
    pub byte_length: usize,
    /// How far apart the elements are.
    ///
    /// A file that interleaves its attributes says so here. When it does not,
    /// the elements follow each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_stride: Option<usize>,
}

/// Where the numbers live.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Buffer {
    /// How long the buffer is.
    pub byte_length: usize,
    /// Where the buffer is, when it is not in the file itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
}

/// How many numbers make up one element of an accessor.
pub fn component_count(kind: &str) -> usize {
    match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        _ => 0,
    }
}

/// How many bytes one number of this type takes.
pub fn component_size(component_type: u32) -> usize {
    match component_type {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => 0,
    }
}
