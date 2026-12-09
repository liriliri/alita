//! Writing a scene into a glTF file.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use alita_geom::{Quat, Vec2, Vec3};
use alita_mesh::Mesh;
use alita_scene::{Filter, Material, Scene, Wrap};

use base64::Engine as _;
use crate::json::{
    Accessor, Asset, Buffer, BufferView, Document, Image, Material as GltfMaterial, Mesh as GltfMesh,
    Node, NormalTextureRef, Pbr, Primitive, Sampler, Scene as GltfScene, Texture, TextureRef,
    MODE_TRIANGLES,
};
use crate::Result;

/// The component type of a float.
const FLOAT: u32 = 5126;
/// The component type of an unsigned integer.
const UNSIGNED_INT: u32 = 5125;
/// The chunk type of the JSON in a GLB file.
const CHUNK_JSON: u32 = 0x4E4F_534A;
/// The chunk type of the binary data in a GLB file.
const CHUNK_BIN: u32 = 0x004E_4942;
/// The wrap mode that repeats the picture.
const WRAP_REPEAT: u32 = 10497;
/// The wrap mode that holds the edge of the picture.
const WRAP_CLAMP: u32 = 33071;
/// The wrap mode that repeats the picture, mirrored each time.
const WRAP_MIRRORED: u32 = 33648;
/// The filter that takes the nearest pixel.
const FILTER_NEAREST: u32 = 9728;
/// The filter that blends the pixels around it.
const FILTER_LINEAR: u32 = 9729;

/// Write a scene to a file.
///
/// The format is worked out from the extension of the path: ".glb" is a GLB,
/// and anything else is a glTF file with its buffer inside it, so that one
/// file holds the whole model.
pub fn write(scene: &Scene, path: &Path) -> Result<()> {
    let bytes = if crate::is_glb(path) {
        write_glb(scene)?
    } else {
        write_gltf(scene)?
    };
    std::fs::write(path, bytes)?;
    Ok(())
}

/// The document and the buffer that go with it.
struct Built {
    document: Document,
    buffer: Vec<u8>,
}

/// The pictures of a document, and where they are in it.
///
/// The same picture may be used by more than one material, and it is only
/// written into the file once.
#[derive(Default)]
struct Pictures {
    /// Where each picture is, by where its bytes are in memory.
    entries: HashMap<usize, Picture>,
}

/// Where one picture ended up in the document.
struct Picture {
    /// The picture itself.
    image: usize,
    /// The texture that points at it.
    texture: usize,
    /// The sampler that texture was made with.
    sampler: Sampler,
}

/// Turn the scene into a document and a buffer.
///
/// Each node with a mesh becomes a mesh of its own, with one piece in it.
/// A glTF file may have two nodes pointing at one mesh, and that is lost
/// here: the nodes each get their own copy.
fn build(scene: &Scene) -> Built {
    let mut document = Document {
        asset: Asset {
            version: "2.0".into(),
            generator: Some("Alita".into()),
        },
        scene: Some(0),
        scenes: vec![GltfScene {
            name: Some("Scene".into()),
            nodes: scene.roots().iter().map(|id| id.index()).collect(),
        }],
        ..Default::default()
    };
    let mut buffer: Vec<u8> = Vec::new();
    let mut pictures = Pictures::default();

    for id in scene.ids() {
        let Some(node) = scene.node(id) else {
            continue;
        };
        let mut gltf_node = Node {
            name: Some(node.name.clone()),
            children: node.children.iter().map(|c| c.index()).collect(),
            ..Default::default()
        };

        let transform = node.transform;
        if transform.translation != Vec3::ZERO {
            gltf_node.translation = Some(transform.translation.to_array());
        }
        if transform.rotation != Quat::IDENTITY {
            let q = transform.rotation;
            gltf_node.rotation = Some([q.x, q.y, q.z, q.w]);
        }
        if transform.scale != Vec3::ONE {
            gltf_node.scale = Some(transform.scale.to_array());
        }

        if let Some(mesh) = node.mesh.as_ref() {
            // The materials of the node are the slots of the file, and each
            // piece of the mesh is drawn with one of them.
            let material_indices: Vec<usize> = node
                .materials
                .iter()
                .map(|material| {
                    write_material(&mut document, &mut buffer, &mut pictures, material)
                })
                .collect();
            let mesh_index = write_mesh(&mut document, &mut buffer, mesh, &material_indices);
            gltf_node.mesh = Some(mesh_index);
        }

        document.nodes.push(gltf_node);
    }

    Built { document, buffer }
}

/// A material, as the format keeps it.
///
/// The picture of the material goes into the file as well, so that saving
/// does not lose it.
fn write_material(
    document: &mut Document,
    buffer: &mut Vec<u8>,
    pictures: &mut Pictures,
    material: &Material,
) -> usize {
    let mut pbr = Pbr {
        base_color_factor: Some([
            material.base_color[0],
            material.base_color[1],
            material.base_color[2],
            1.0,
        ]),
        base_color_texture: None,
        metallic_roughness_texture: None,
        metallic_factor: Some(material.metallic),
        roughness_factor: Some(material.roughness),
    };

    if let Some(picture) = &material.base_color_texture {
        pbr.base_color_texture = Some(TextureRef {
            index: write_picture(document, buffer, pictures, picture),
            tex_coord: None,
        });
    }
    if let Some(picture) = &material.metallic_roughness_texture {
        pbr.metallic_roughness_texture = Some(TextureRef {
            index: write_picture(document, buffer, pictures, picture),
            tex_coord: None,
        });
    }

    let normal_texture = material.normal_texture.as_ref().map(|picture| NormalTextureRef {
        index: write_picture(document, buffer, pictures, picture),
        tex_coord: None,
        scale: Some(material.normal_scale),
    });

    document.materials.push(GltfMaterial {
        name: None,
        pbr_metallic_roughness: Some(pbr),
        normal_texture,
        // The old specular-glossiness workflow is not written: a file we
        // write holds the metallic-roughness one, which is what the model
        // holds.
        extensions: None,
    });
    document.materials.len() - 1
}

/// Put a picture into the file, and say where it is.
///
/// The same picture is only put in once, however many materials use it.
fn write_picture(
    document: &mut Document,
    buffer: &mut Vec<u8>,
    pictures: &mut Pictures,
    picture: &alita_scene::MaterialTexture,
) -> usize {
    let sampler = Sampler {
        mag_filter: Some(filter_of(picture.sampler.mag_filter)),
        min_filter: Some(filter_of(picture.sampler.min_filter)),
        wrap_s: Some(wrap_of(picture.sampler.wrap_s)),
        wrap_t: Some(wrap_of(picture.sampler.wrap_t)),
    };
    let key = Arc::as_ptr(&picture.data) as usize;

    if let Some(known) = pictures.entries.get(&key) {
        if known.sampler == sampler {
            return known.texture;
        }
        // The same picture, sampled another way, is another texture.
        document.samplers.push(sampler.clone());
        let sampler_index = document.samplers.len() - 1;
        document.textures.push(Texture {
            source: Some(known.image),
            sampler: Some(sampler_index),
            name: Some(picture.name.clone()),
        });
        let texture = document.textures.len() - 1;
        pictures.entries.insert(
            key,
            Picture {
                image: known.image,
                texture,
                sampler,
            },
        );
        return texture;
    }

    let offset = align_to(buffer.len(), 4);
    buffer.resize(offset, 0);
    buffer.extend_from_slice(&picture.data);
    let length = buffer.len() - offset;

    document.buffer_views.push(BufferView {
        buffer: 0,
        byte_offset: Some(offset),
        byte_length: length,
        byte_stride: None,
    });
    let view = document.buffer_views.len() - 1;

    document.images.push(Image {
        uri: None,
        buffer_view: Some(view),
        mime_type: Some(picture.mime.clone()),
        name: Some(picture.name.clone()),
    });
    let image = document.images.len() - 1;

    document.samplers.push(sampler.clone());
    let sampler_index = document.samplers.len() - 1;

    document.textures.push(Texture {
        source: Some(image),
        sampler: Some(sampler_index),
        name: Some(picture.name.clone()),
    });
    let texture = document.textures.len() - 1;

    pictures.entries.insert(
        key,
        Picture {
            image,
            texture,
            sampler,
        },
    );
    texture
}

/// Write one mesh, and return its index.
///
/// The mesh is written as one piece per material: the faces of the mesh
/// say which material they are drawn with, and each group of faces becomes
/// a piece of the file, which is how the format keeps a mesh that is made
/// of several materials.
fn write_mesh(
    document: &mut Document,
    buffer: &mut Vec<u8>,
    mesh: &Mesh,
    material_indices: &[usize],
) -> usize {
    let normals = normals_of(mesh);

    let mut primitives = Vec::new();
    for (slot, faces) in mesh.faces_by_material() {
        // The format keeps the vertices of each piece apart, so a piece
        // has vertices of its own: the ones its faces use.
        let (used, remap) = vertices_of(mesh, &faces);
        let mut indices = Vec::new();
        for &face in &faces {
            for triangle in mesh.face_triangles(face) {
                for vertex in triangle {
                    indices.push(remap[&vertex]);
                }
            }
        }

        let positions = push_floats(
            document,
            buffer,
            &used
                .iter()
                .map(|&v| mesh.positions[v as usize])
                .collect::<Vec<_>>(),
        );
        let piece_normals = push_floats(
            document,
            buffer,
            &used
                .iter()
                .map(|&v| normals[v as usize])
                .collect::<Vec<_>>(),
        );

        let mut attributes = BTreeMap::new();
        attributes.insert("POSITION".to_string(), positions);
        attributes.insert("NORMAL".to_string(), piece_normals);
        if mesh.has_uvs() {
            attributes.insert(
                "TEXCOORD_0".to_string(),
                push_uvs(
                    document,
                    buffer,
                    &used
                        .iter()
                        .map(|&v| mesh.uv_of(v))
                        .collect::<Vec<_>>(),
                ),
            );
        }
        if mesh.has_tangents() {
            attributes.insert(
                "TANGENT".to_string(),
                push_tangents(
                    document,
                    buffer,
                    &used
                        .iter()
                        .map(|&v| mesh.tangent_of(v))
                        .collect::<Vec<_>>(),
                ),
            );
        }

        let indices = push_indices(document, buffer, &indices);
        primitives.push(Primitive {
            attributes,
            indices: Some(indices),
            material: material_indices.get(slot as usize).copied(),
            mode: MODE_TRIANGLES,
        });
    }

    // The format wants every mesh to have at least one piece, so a mesh
    // with no faces is written as an empty one.
    if primitives.is_empty() {
        let mut attributes = BTreeMap::new();
        attributes.insert("POSITION".to_string(), push_floats(document, buffer, &[]));
        attributes.insert("NORMAL".to_string(), push_floats(document, buffer, &[]));
        let indices = push_indices(document, buffer, &[]);
        primitives.push(Primitive {
            attributes,
            indices: Some(indices),
            material: material_indices.first().copied(),
            mode: MODE_TRIANGLES,
        });
    }

    document.meshes.push(GltfMesh {
        name: None,
        primitives,
    });
    document.meshes.len() - 1
}

/// The vertices the faces of a piece use, and which of them is which.
///
/// The map says which of the used vertices each corner of the piece is:
/// the first one that is met is 0, the next is 1, and so on.
fn vertices_of(mesh: &Mesh, faces: &[usize]) -> (Vec<u32>, HashMap<u32, u32>) {
    let mut used: Vec<u32> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    for &face in faces {
        for triangle in mesh.face_triangles(face) {
            for vertex in triangle {
                if seen.insert(vertex) {
                    used.push(vertex);
                }
            }
        }
    }
    // The vertices keep the order they have in the mesh, so that opening a
    // file and saving it again does not shuffle the corners of the model.
    used.sort_unstable();
    let remap = used
        .iter()
        .enumerate()
        .map(|(index, &vertex)| (vertex, index as u32))
        .collect();
    (used, remap)
}

/// The normals of a mesh, worked out if it has none.
fn normals_of(mesh: &Mesh) -> Vec<Vec3> {
    if mesh.normals.len() == mesh.positions.len() {
        return mesh.normals.clone();
    }
    let mut copy = mesh.clone();
    copy.compute_normals();
    copy.normals
}

/// Put a run of positions into the buffer, and say how to read them.
fn push_floats(document: &mut Document, buffer: &mut Vec<u8>, values: &[Vec3]) -> usize {
    let offset = align_to(buffer.len(), 4);
    buffer.resize(offset, 0);
    for value in values {
        buffer.extend_from_slice(&value.x.to_le_bytes());
        buffer.extend_from_slice(&value.y.to_le_bytes());
        buffer.extend_from_slice(&value.z.to_le_bytes());
    }
    let length = buffer.len() - offset;

    document.buffer_views.push(BufferView {
        buffer: 0,
        byte_offset: Some(offset),
        byte_length: length,
        byte_stride: None,
    });
    let view = document.buffer_views.len() - 1;

    document.accessors.push(Accessor {
        buffer_view: Some(view),
        byte_offset: None,
        component_type: FLOAT,
        count: values.len(),
        kind: "VEC3".into(),
        normalized: None,
    });
    document.accessors.len() - 1
}

/// Put a run of texture coordinates into the buffer, and say how to read
/// them.
fn push_uvs(document: &mut Document, buffer: &mut Vec<u8>, values: &[Vec2]) -> usize {
    let offset = align_to(buffer.len(), 4);
    buffer.resize(offset, 0);
    for value in values {
        buffer.extend_from_slice(&value.x.to_le_bytes());
        buffer.extend_from_slice(&value.y.to_le_bytes());
    }
    let length = buffer.len() - offset;

    document.buffer_views.push(BufferView {
        buffer: 0,
        byte_offset: Some(offset),
        byte_length: length,
        byte_stride: None,
    });
    let view = document.buffer_views.len() - 1;

    document.accessors.push(Accessor {
        buffer_view: Some(view),
        byte_offset: None,
        component_type: FLOAT,
        count: values.len(),
        kind: "VEC2".into(),
        normalized: None,
    });
    document.accessors.len() - 1
}

/// Put a run of tangents into the buffer, and say how to read them.
fn push_tangents(document: &mut Document, buffer: &mut Vec<u8>, values: &[[f32; 4]]) -> usize {
    let offset = align_to(buffer.len(), 4);
    buffer.resize(offset, 0);
    for value in values {
        for number in value {
            buffer.extend_from_slice(&number.to_le_bytes());
        }
    }
    let length = buffer.len() - offset;

    document.buffer_views.push(BufferView {
        buffer: 0,
        byte_offset: Some(offset),
        byte_length: length,
        byte_stride: None,
    });
    let view = document.buffer_views.len() - 1;

    document.accessors.push(Accessor {
        buffer_view: Some(view),
        byte_offset: None,
        component_type: FLOAT,
        count: values.len(),
        kind: "VEC4".into(),
        normalized: None,
    });
    document.accessors.len() - 1
}

/// The way a picture is held at its edge.
fn wrap_of(wrap: Wrap) -> u32 {
    match wrap {
        Wrap::Repeat => WRAP_REPEAT,
        Wrap::Clamp => WRAP_CLAMP,
        Wrap::MirroredRepeat => WRAP_MIRRORED,
    }
}

/// The way a picture is made bigger or smaller.
fn filter_of(filter: Filter) -> u32 {
    match filter {
        Filter::Nearest => FILTER_NEAREST,
        Filter::Linear => FILTER_LINEAR,
    }
}

/// Put a run of indices into the buffer, and say how to read them.
fn push_indices(document: &mut Document, buffer: &mut Vec<u8>, values: &[u32]) -> usize {
    let offset = align_to(buffer.len(), 4);
    buffer.resize(offset, 0);
    for value in values {
        buffer.extend_from_slice(&value.to_le_bytes());
    }
    let length = buffer.len() - offset;

    document.buffer_views.push(BufferView {
        buffer: 0,
        byte_offset: Some(offset),
        byte_length: length,
        byte_stride: None,
    });
    let view = document.buffer_views.len() - 1;

    document.accessors.push(Accessor {
        buffer_view: Some(view),
        byte_offset: None,
        component_type: UNSIGNED_INT,
        count: values.len(),
        kind: "SCALAR".into(),
        normalized: None,
    });
    document.accessors.len() - 1
}

/// Round a number up to the next multiple of four.
fn align_to(offset: usize, alignment: usize) -> usize {
    offset.div_ceil(alignment) * alignment
}

/// Write a GLB file: the JSON and the buffer, in one file.
fn write_glb(scene: &Scene) -> Result<Vec<u8>> {
    let mut built = build(scene);
    // The buffer of a glb file has no address: it is the binary chunk.
    built.document.buffers = vec![Buffer {
        byte_length: built.buffer.len(),
        uri: None,
    }];
    let json = serde_json::to_vec(&built.document)?;
    let json = pad(json, b' ');
    let binary = pad(built.buffer, 0);

    let total = 12 + 8 + json.len() + if binary.is_empty() { 0 } else { 8 + binary.len() };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());

    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json);

    if !binary.is_empty() {
        out.extend_from_slice(&(binary.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&binary);
    }

    Ok(out)
}

/// Write a glTF file: the JSON, with the buffer inside it.
///
/// The buffer goes in as a data uri, so that the file holds the whole model
/// and nothing has to be found beside it.
fn write_gltf(scene: &Scene) -> Result<Vec<u8>> {
    let mut built = build(scene);
    let uri = format!(
        "data:application/octet-stream;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&built.buffer)
    );
    built.document.buffers = vec![Buffer {
        byte_length: built.buffer.len(),
        uri: Some(uri),
    }];
    Ok(serde_json::to_vec_pretty(&built.document)?)
}

/// Round a run of bytes up to a multiple of four.
fn pad(mut bytes: Vec<u8>, filler: u8) -> Vec<u8> {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(filler);
    }
    bytes
}
