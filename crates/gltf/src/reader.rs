//! Reading a glTF file into a scene.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use alita_geom::{Mat4, Quat, Transform, Vec2, Vec3};
use alita_mesh::{Face, Mesh};
use alita_scene::{DecodedImage, Filter, Material, MaterialTexture, NodeId, Sampler, Scene, Wrap};

use base64::Engine as _;
use crate::json::{self, Document, MODE_TRIANGLES, Primitive, SpecularGlossiness};
use crate::{GltfError, Result};

/// The magic at the start of a GLB file.
const GLB_MAGIC: [u8; 4] = *b"glTF";
/// The chunk type of the JSON in a GLB file.
const CHUNK_JSON: u32 = 0x4E4F_534A;
/// The chunk type of the binary data in a GLB file.
const CHUNK_BIN: u32 = 0x004E_4942;
/// The parts of a material that the drawing uses.
///
/// They are the colour of the surface, how rough it is, how metallic it is,
/// the picture of the colour and the picture of the numbers.
type MaterialParts = (
    [f32; 3],
    f32,
    f32,
    Option<Arc<MaterialTexture>>,
    Option<Arc<MaterialTexture>>,
);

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

/// Read a glTF or GLB file into a scene.
pub fn read(path: &Path) -> Result<Scene> {
    let data = std::fs::read(path)?;
    let (document, binary) = parse(&data)?;
    check_extensions(&document)?;
    let buffers = gather_buffers(&document, binary, path)?;
    build_scene(&document, &buffers, path)
}

/// Read the document out of the file's bytes.
fn parse(data: &[u8]) -> Result<(Document, Option<Vec<u8>>)> {
    if data.len() >= 4 && data[0..4] == GLB_MAGIC {
        parse_glb(data)
    } else {
        let document: Document = serde_json::from_slice(data)?;
        Ok((document, None))
    }
}

/// Read the chunks of a GLB file.
fn parse_glb(data: &[u8]) -> Result<(Document, Option<Vec<u8>>)> {
    if data.len() < 12 {
        return Err(GltfError::Format(
            "the file is too short to be a glb file".into(),
        ));
    }
    let version = read_u32(data, 4);
    if version != 2 {
        return Err(GltfError::Format(format!(
            "the glb file is version {version}, and this crate reads version 2"
        )));
    }

    let mut json_bytes = None;
    let mut binary = None;
    let mut offset = 12;
    while offset + 8 <= data.len() {
        let length = read_u32(data, offset) as usize;
        let kind = read_u32(data, offset + 4);
        let start = offset + 8;
        let end = start + length;
        if end > data.len() {
            return Err(GltfError::Format(
                "a chunk of the glb file runs past the end of the file".into(),
            ));
        }
        match kind {
            CHUNK_JSON => json_bytes = Some(&data[start..end]),
            CHUNK_BIN => binary = Some(data[start..end].to_vec()),
            _ => {}
        }
        offset = end;
    }

    let Some(json_bytes) = json_bytes else {
        return Err(GltfError::Format("the glb file has no json in it".into()));
    };
    let document: Document = serde_json::from_slice(json_bytes)?;
    Ok((document, binary))
}

/// A four byte number, little endian, as the format keeps them.
fn read_u32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// Refuse a file that cannot be read without an extension.
///
/// The old specular-glossiness materials are understood: they are turned
/// into the metallic-roughness ones when the file is read.
fn check_extensions(document: &Document) -> Result<()> {
    for required in &document.extensions_required {
        if required == "KHR_materials_pbrSpecularGlossiness" {
            continue;
        }
        if required == "KHR_draco_mesh_compression" {
            return Err(GltfError::Format(
                "the meshes in this file are compressed with Draco, which is not supported"
                    .into(),
            ));
        }
        return Err(GltfError::Format(format!(
            "the file needs the '{required}' extension, which is not supported"
        )));
    }
    Ok(())
}

/// Gather the buffers the accessors read from.
fn gather_buffers(
    document: &Document,
    binary: Option<Vec<u8>>,
    path: &Path,
) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::with_capacity(document.buffers.len());
    for buffer in &document.buffers {
        match &buffer.uri {
            // A buffer with no address is the binary chunk of a glb file.
            None => out.push(binary.clone().unwrap_or_default()),
            Some(uri) => out.push(read_uri(uri, path)?),
        }
    }
    Ok(out)
}

/// Read one buffer, which is either inside the file or beside it.
fn read_uri(uri: &str, path: &Path) -> Result<Vec<u8>> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let Some((header, data)) = rest.split_once(',') else {
            return Err(GltfError::Format("the data uri is malformed".into()));
        };
        if !header.contains("base64") {
            return Err(GltfError::Format(
                "only base64 data uris are read, and this one is not".into(),
            ));
        }
        return decode_base64(data).map_err(GltfError::Format);
    }
    let folder = path.parent().unwrap_or(Path::new("."));
    Ok(std::fs::read(folder.join(uri))?)
}

/// Decode the base64 of a data uri.
///
/// The padding may be left off, because files in the wild leave it off, and
/// white space is ignored, because a long picture may be written across
/// several lines.
fn decode_base64(text: &str) -> std::result::Result<Vec<u8>, String> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD_PAD_INDIFFERENT
        .decode(compact.as_bytes())
        .map_err(|e| e.to_string())
}

/// Build the scene the document describes.
fn build_scene(document: &Document, buffers: &[Vec<u8>], path: &Path) -> Result<Scene> {
    let mut scene = Scene::new();
    let mut pictures = Pictures::default();
    let roots = roots_of(document);
    for root in roots {
        build_node(document, buffers, path, root, None, &mut scene, &mut pictures)?;
    }
    Ok(scene)
}

/// The pictures of a file, read once each.
///
/// A picture may be used by several materials, and reading it twice would
/// mean holding two copies of it.
#[derive(Default)]
struct Pictures {
    images: HashMap<usize, Option<Arc<MaterialTexture>>>,
}

/// The picture of an image, read if it has not been read yet.
fn picture_of(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    index: usize,
    pictures: &mut Pictures,
) -> Option<Arc<MaterialTexture>> {
    if let Some(cached) = pictures.images.get(&index) {
        return cached.clone();
    }
    let picture = read_picture(document, buffers, path, index);
    pictures.images.insert(index, picture.clone());
    picture
}

/// Read the bytes of a picture.
fn read_picture(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    index: usize,
) -> Option<Arc<MaterialTexture>> {
    let image = document.images.get(index)?;
    let (data, mime) = if let Some(view_index) = image.buffer_view {
        // The picture is in the file itself, in a view of a buffer.
        let view = document.buffer_views.get(view_index)?;
        let buffer = buffers.get(view.buffer)?;
        let start = view.byte_offset.unwrap_or(0);
        let end = start + view.byte_length;
        let data = buffer.get(start..end)?.to_vec();
        (data, image.mime_type.clone()?)
    } else {
        // The picture is somewhere else: inside the file as a data uri, or
        // beside it.
        let uri = image.uri.as_ref()?;
        if let Some(rest) = uri.strip_prefix("data:") {
            let (header, data) = rest.split_once(',')?;
            let data = decode_base64(data).ok()?;
            let mime = header.trim_end_matches(";base64").to_string();
            (data, mime)
        } else {
            let folder = path.parent().unwrap_or(Path::new("."));
            let data = std::fs::read(folder.join(uri)).ok()?;
            (data, mime_from_name(uri))
        }
    };

    let decoded = decode_picture(&data);
    Some(Arc::new(MaterialTexture {
        name: image.name.clone().unwrap_or_default(),
        mime,
        data: Arc::new(data),
        decoded,
        sampler: Sampler::default(),
    }))
}

/// Decode a picture, so that the renderer can sample it.
///
/// A picture that cannot be decoded is left alone rather than stopping the
/// file from opening: the material is then drawn in its plain colour.
fn decode_picture(data: &[u8]) -> Option<Arc<DecodedImage>> {
    let picture = image::load_from_memory(data).ok()?;
    let pixels = picture.to_rgba8();
    Some(Arc::new(DecodedImage {
        width: pixels.width(),
        height: pixels.height(),
        pixels: Arc::new(pixels.into_raw()),
    }))
}

/// How a texture is sampled, as the file describes it.
fn sampler_of(document: &Document, index: Option<usize>) -> Sampler {
    let mut out = Sampler::default();
    let Some(sampler) = index.and_then(|i| document.samplers.get(i)) else {
        return out;
    };
    out.wrap_s = wrap_of(sampler.wrap_s.unwrap_or(WRAP_REPEAT));
    out.wrap_t = wrap_of(sampler.wrap_t.unwrap_or(WRAP_REPEAT));
    out.mag_filter = filter_of(sampler.mag_filter.unwrap_or(FILTER_LINEAR));
    out.min_filter = filter_of(sampler.min_filter.unwrap_or(FILTER_LINEAR));
    out
}

/// The way a picture is held at its edge.
fn wrap_of(value: u32) -> Wrap {
    match value {
        WRAP_CLAMP => Wrap::Clamp,
        WRAP_MIRRORED => Wrap::MirroredRepeat,
        _ => Wrap::Repeat,
    }
}

/// The way a picture is made bigger or smaller.
fn filter_of(value: u32) -> Filter {
    match value {
        FILTER_NEAREST => Filter::Nearest,
        _ => Filter::Linear,
    }
}

/// What kind of picture a name says it is.
fn mime_from_name(name: &str) -> String {
    let extension = name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg".to_string(),
        "webp" => "image/webp".to_string(),
        "ktx2" => "image/ktx2".to_string(),
        _ => "image/png".to_string(),
    }
}

/// The nodes the scene is made of.
fn roots_of(document: &Document) -> Vec<usize> {
    if let Some(scene) = document.scene.and_then(|i| document.scenes.get(i))
        && !scene.nodes.is_empty()
    {
        return scene.nodes.clone();
    }
    // A file with no scene of its own is read as the nodes that are not
    // below another node.
    let mut below = vec![false; document.nodes.len()];
    for node in &document.nodes {
        for &child in &node.children {
            if let Some(slot) = below.get_mut(child) {
                *slot = true;
            }
        }
    }
    (0..document.nodes.len()).filter(|i| !below[*i]).collect()
}

/// Build one node, and the nodes below it.
fn build_node(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    index: usize,
    parent: Option<NodeId>,
    scene: &mut Scene,
    pictures: &mut Pictures,
) -> Result<NodeId> {
    let node = document.nodes.get(index).ok_or_else(|| {
        GltfError::Format(format!("the file has no node with the index {index}"))
    })?;
    let name = node.name.clone().unwrap_or_else(|| format!("node {index}"));

    let id = match node.mesh {
        Some(mesh) => {
            // A mesh may be made of several pieces, each with its own
            // material. Every piece is read, and the faces of the mesh
            // say which piece they came from.
            let (mesh, materials) = build_mesh(document, buffers, path, mesh, pictures)?;
            let id = scene.add_mesh(name, mesh, parent);
            if let Some(target) = scene.node_mut(id) {
                target.materials = materials;
            }
            id
        }
        None => scene.add_node(name, parent),
    };

    if let Some(target) = scene.node_mut(id) {
        target.transform = transform_of(node);
    }

    for &child in &node.children {
        build_node(document, buffers, path, child, Some(id), scene, pictures)?;
    }
    Ok(id)
}

/// Where a node is, and how it is turned.
fn transform_of(node: &json::Node) -> Transform {
    if let Some(matrix) = node.matrix {
        // The matrix is column major, which is how the format keeps it.
        let matrix = Mat4::from_cols_array(&matrix);
        let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
        return Transform {
            translation,
            rotation,
            scale,
        };
    }
    Transform {
        translation: node
            .translation
            .map(|t| Vec3::new(t[0], t[1], t[2]))
            .unwrap_or(Vec3::ZERO),
        rotation: node
            .rotation
            .map(|r| Quat::from_xyzw(r[0], r[1], r[2], r[3]))
            .unwrap_or(Quat::IDENTITY),
        scale: node
            .scale
            .map(|s| Vec3::new(s[0], s[1], s[2]))
            .unwrap_or(Vec3::ONE),
    }
}

/// The material of a piece of a mesh.
///
/// The picture of the material is read as well, even though nothing draws it
/// yet: a file saved without it has lost something the user had.
fn material_of(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    primitive: &Primitive,
    pictures: &mut Pictures,
) -> Option<Material> {
    let material = document.materials.get(primitive.material?)?;

    // The picture of the normal is the same in both workflows.
    let normal_texture = material
        .normal_texture
        .as_ref()
        .and_then(|reference| texture_of(document, buffers, path, reference.index, pictures));
    let normal_scale = material
        .normal_texture
        .as_ref()
        .and_then(|reference| reference.scale)
        .unwrap_or(1.0);

    // A material may use the old specular-glossiness workflow instead of
    // the metallic-roughness one. It is turned into the one we draw with.
    let old = material
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.specular_glossiness.as_ref());
    let (colour, roughness, metallic, base_color_texture, metallic_roughness_texture) =
        match old {
            Some(old) => specular_glossiness_material(document, buffers, path, old, pictures),
            None => {
                let pbr = material.pbr_metallic_roughness.as_ref()?;
                let colour = pbr.base_color_factor.unwrap_or([1.0, 1.0, 1.0, 1.0]);
                let base_color_texture = pbr.base_color_texture.as_ref().and_then(|reference| {
                    texture_of(document, buffers, path, reference.index, pictures)
                });
                let metallic_roughness_texture =
                    pbr.metallic_roughness_texture.as_ref().and_then(|reference| {
                        texture_of(document, buffers, path, reference.index, pictures)
                    });
                (
                    [colour[0], colour[1], colour[2]],
                    pbr.roughness_factor.unwrap_or(1.0),
                    pbr.metallic_factor.unwrap_or(1.0),
                    base_color_texture,
                    metallic_roughness_texture,
                )
            }
        };

    Some(Material {
        base_color: colour,
        roughness,
        metallic,
        base_color_texture,
        metallic_roughness_texture,
        normal_texture,
        normal_scale,
    })
}

/// Turn the old specular-glossiness material into the one we draw with.
///
/// The diffuse colour is the colour of the surface and the glossiness says
/// how rough it is. The surface is not a metal: the old workflow has no
/// metals in it. The colour of the shine is the one thing that is left
/// behind, because the metallic-roughness workflow has no place for it.
/// A white shine, which is the usual one, is the shine of an ordinary
/// surface anyway.
fn specular_glossiness_material(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    old: &SpecularGlossiness,
    pictures: &mut Pictures,
) -> MaterialParts {
    let diffuse = old.diffuse_factor.unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let base_color_texture = old.diffuse_texture.as_ref().and_then(|reference| {
        texture_of(document, buffers, path, reference.index, pictures)
    });
    let glossiness = old.glossiness_factor.unwrap_or(1.0).clamp(0.0, 1.0);

    // The picture of the shine holds the glossiness in its alpha channel,
    // so it has to be turned into a picture of numbers before it can be
    // drawn with. When it is there, it carries the whole of the roughness.
    let shine = old
        .specular_glossiness_texture
        .as_ref()
        .and_then(|reference| texture_of(document, buffers, path, reference.index, pictures));
    let (roughness, metallic_roughness_texture) = match shine {
        Some(shine) => match pack_roughness(&shine, glossiness) {
            Some(packed) => (1.0, Some(packed)),
            // The picture could not be read, so the glossiness of the
            // material is all that is left of it.
            None => (1.0 - glossiness, None),
        },
        None => (1.0 - glossiness, None),
    };

    (
        [diffuse[0], diffuse[1], diffuse[2]],
        roughness,
        0.0,
        base_color_texture,
        metallic_roughness_texture,
    )
}

/// Turn the picture of a shine into a picture of numbers.
///
/// The picture of a shine holds the colour of the shine in its colour
/// channels and the glossiness in its alpha channel. A picture of numbers
/// holds the occlusion in its red channel, the roughness in its green one
/// and the metallicness in its blue one, so the channels are moved and the
/// picture is written again.
fn pack_roughness(picture: &MaterialTexture, glossiness: f32) -> Option<Arc<MaterialTexture>> {
    let image = picture.decoded.as_ref()?;
    let mut pixels = image.pixels.as_ref().clone();
    for pixel in pixels.chunks_exact_mut(4) {
        // The glossiness of the material is a factor on the glossiness of
        // the picture.
        let gloss = glossiness * (pixel[3] as f32 / 255.0);
        pixel[0] = 255;
        pixel[1] = (255.0 * (1.0 - gloss)).round().clamp(0.0, 255.0) as u8;
        pixel[2] = 0;
        pixel[3] = 255;
    }
    let encoded = encode_png(&pixels, image.width, image.height)?;
    Some(Arc::new(MaterialTexture {
        name: picture.name.clone(),
        mime: "image/png".into(),
        data: Arc::new(encoded),
        decoded: Some(Arc::new(DecodedImage {
            width: image.width,
            height: image.height,
            pixels: Arc::new(pixels),
        })),
        sampler: picture.sampler,
    }))
}

/// Write pixels out as a PNG file.
fn encode_png(pixels: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let picture = image::RgbaImage::from_raw(width, height, pixels.to_vec())?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The picture a texture of a material points at.
fn texture_of(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    texture_index: usize,
    pictures: &mut Pictures,
) -> Option<Arc<MaterialTexture>> {
    let texture = document.textures.get(texture_index)?;
    let source = texture.source?;
    let picture = picture_of(document, buffers, path, source, pictures)?;
    // The picture is kept as the file has it, and the sampler says how it
    // is to be read.
    Some(Arc::new(MaterialTexture {
        sampler: sampler_of(document, texture.sampler),
        ..(*picture).clone()
    }))
}

/// Build one mesh, and the materials its pieces are drawn with.
///
/// A mesh may be made of several pieces, each with its own material. Every
/// piece is read: the faces of the mesh say which piece they came from, by
/// the slot of the material, so nothing of the file is left behind.
fn build_mesh(
    document: &Document,
    buffers: &[Vec<u8>],
    path: &Path,
    index: usize,
    pictures: &mut Pictures,
) -> Result<(Mesh, Vec<Material>)> {
    let mesh = document.meshes.get(index).ok_or_else(|| {
        GltfError::Format(format!("the file has no mesh with the index {index}"))
    })?;
    if mesh.primitives.is_empty() {
        return Err(GltfError::Format(format!(
            "the mesh with the index {index} has no pieces in it"
        )));
    }

    // The mesh has one set of normals, coordinates and tangents, so a
    // piece that has none of them is given the neutral ones when another
    // piece has some.
    let has_normals = mesh.primitives.iter().any(|p| p.attributes.contains_key("NORMAL"));
    let has_uvs = mesh.primitives.iter().any(|p| p.attributes.contains_key("TEXCOORD_0"));
    let has_tangents = mesh
        .primitives
        .iter()
        .any(|p| p.attributes.contains_key("TANGENT"));

    let mut out = Mesh::new();
    let mut materials: Vec<Material> = Vec::new();

    for primitive in &mesh.primitives {
        if primitive.mode != MODE_TRIANGLES {
            return Err(GltfError::Format(format!(
                "the mesh with the index {index} is not made of triangles, which is the only thing this crate reads"
            )));
        }

        // The material of the piece is a slot of the node.
        let slot = materials.len() as u32;
        materials.push(
            material_of(document, buffers, path, primitive, pictures).unwrap_or_default(),
        );

        let positions_index = primitive.attributes.get("POSITION").ok_or_else(|| {
            GltfError::Format(format!("the mesh with the index {index} has no positions"))
        })?;
        let positions = decode(document, buffers, *positions_index)?;

        // The vertices of the piece are put after the ones that are already
        // there, and the faces of the piece point at them.
        let first = out.vertex_count() as u32;
        for point in positions.values.chunks(3) {
            out.add_vertex(Vec3::new(point[0], point[1], point[2]));
        }
        let count = out.vertex_count() as u32 - first;

        if has_normals {
            let mut piece = vec![Vec3::ZERO; count as usize];
            if let Some(&normals_index) = primitive.attributes.get("NORMAL") {
                let normals = decode(document, buffers, normals_index)?;
                for (normal, slot) in normals.values.chunks(3).zip(piece.iter_mut()) {
                    *slot = Vec3::new(normal[0], normal[1], normal[2]);
                }
            }
            out.normals.extend(piece);
        }

        // The texture coordinates say where each corner of the mesh sits on
        // the picture of its material.
        if has_uvs {
            let mut piece = vec![Vec2::ZERO; count as usize];
            if let Some(&uvs_index) = primitive.attributes.get("TEXCOORD_0") {
                let uvs = decode(document, buffers, uvs_index)?;
                for (uv, slot) in uvs.values.chunks(2).zip(piece.iter_mut()) {
                    *slot = Vec2::new(uv[0], uv[1]);
                }
            }
            out.uvs.extend(piece);
        }

        // The tangents say which way the texture runs across the surface. A
        // file that has none leaves them to be worked out while it is drawn.
        if has_tangents {
            let mut piece = vec![[1.0, 0.0, 0.0, 1.0]; count as usize];
            if let Some(&tangents_index) = primitive.attributes.get("TANGENT") {
                let tangents = decode(document, buffers, tangents_index)?;
                for (tangent, slot) in tangents.values.chunks(4).zip(piece.iter_mut()) {
                    *slot = [tangent[0], tangent[1], tangent[2], tangent[3]];
                }
            }
            out.tangents.extend(piece);
        }

        match primitive.indices {
            Some(indices_index) => {
                let indices = decode(document, buffers, indices_index)?;
                for triangle in indices.values.chunks(3) {
                    out.faces.push(Face::with_material(
                        vec![
                            first + triangle[0] as u32,
                            first + triangle[1] as u32,
                            first + triangle[2] as u32,
                        ],
                        Some(slot),
                    ));
                }
            }
            None => {
                // A mesh with no indices is a list of triangles, one after
                // the other.
                for triangle in 0..count / 3 {
                    out.faces.push(Face::with_material(
                        vec![
                            first + triangle * 3,
                            first + triangle * 3 + 1,
                            first + triangle * 3 + 2,
                        ],
                        Some(slot),
                    ));
                }
            }
        }
    }

    Ok((out, materials))
}

/// A run of numbers, read out of an accessor.
struct Decoded {
    /// The numbers, one after the other.
    values: Vec<f32>,
}

/// Read an accessor.
fn decode(document: &Document, buffers: &[Vec<u8>], index: usize) -> Result<Decoded> {
    let accessor = document.accessors.get(index).ok_or_else(|| {
        GltfError::Format(format!("the file has no accessor with the index {index}"))
    })?;
    let components = json::component_count(&accessor.kind);
    if components == 0 {
        return Err(GltfError::Format(format!(
            "the accessor with the index {index} holds a type this crate does not know"
        )));
    }
    let size = json::component_size(accessor.component_type);
    if size == 0 {
        return Err(GltfError::Format(format!(
            "the accessor with the index {index} holds numbers of a type this crate does not know"
        )));
    }

    let Some(view_index) = accessor.buffer_view else {
        // An accessor with no view reads as zeroes, which the format allows.
        return Ok(Decoded {
            values: vec![0.0; accessor.count * components],
        });
    };
    let view = document.buffer_views.get(view_index).ok_or_else(|| {
        GltfError::Format(format!("the file has no view with the index {view_index}"))
    })?;
    let buffer = buffers.get(view.buffer).ok_or_else(|| {
        GltfError::Format(format!("the file has no buffer with the index {}", view.buffer))
    })?;

    let base = view.byte_offset.unwrap_or(0) + accessor.byte_offset.unwrap_or(0);
    let element = size * components;
    let stride = view.byte_stride.unwrap_or(element);
    let normalized = accessor.normalized.unwrap_or(false);

    let mut values = Vec::with_capacity(accessor.count * components);
    for index in 0..accessor.count {
        let start = base + index * stride;
        for component in 0..components {
            let at = start + component * size;
            values.push(read_component(buffer, at, accessor.component_type, normalized)?);
        }
    }

    Ok(Decoded { values })
}

/// Read one number out of a buffer.
fn read_component(buffer: &[u8], at: usize, component_type: u32, normalized: bool) -> Result<f32> {
    let bytes = buffer
        .get(at..at + json::component_size(component_type))
        .ok_or_else(|| {
            GltfError::Format("the file ends in the middle of a number".into())
        })?;
    let value = match component_type {
        5120 => bytes[0] as i8 as f32,
        5121 => bytes[0] as f32,
        5122 => i16::from_le_bytes([bytes[0], bytes[1]]) as f32,
        5123 => u16::from_le_bytes([bytes[0], bytes[1]]) as f32,
        5125 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32,
        5126 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        _ => {
            return Err(GltfError::Format(
                "the file holds numbers of a type this crate does not know".into(),
            ));
        }
    };
    if !normalized {
        return Ok(value);
    }
    // A normalised number stands for a fraction of the range it was kept in.
    Ok(match component_type {
        5120 => value / 127.0,
        5121 => value / 255.0,
        5122 => value / 32767.0,
        5123 => value / 65535.0,
        _ => value,
    })
}
