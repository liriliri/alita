//! Reading and writing glTF files.
//!
//! L2. A glTF file is a scene in a box: the JSON says what is in it, and the
//! buffers hold the numbers. This crate reads that into a [Scene] and writes
//! a scene back out.
//!
//! What is read and written is the plain glTF 2.0 format. A file that needs
//! an extension to be read at all, such as one whose meshes are compressed
//! with Draco, is refused with a clear reason rather than half-read.
//!
//! Two things do not survive the trip, and they are said so here rather than
//! found out later:
//!
//! - Textures. A material keeps its colour, its roughness and its
//!   metallicness, and the pictures that went with them are left behind.
//! - Shared meshes. A glTF file may have two nodes pointing at one mesh, and
//!   each node gets its own copy here, so editing one of them does not
//!   change the other.

use std::path::Path;

use alita_scene::Scene;

pub mod json;
mod reader;
mod writer;

/// Why a file could not be read or written.
#[derive(Debug)]
pub enum GltfError {
    /// The file could not be read from the disk.
    Io(std::io::Error),
    /// The file is not JSON, or its JSON is not what it should be.
    Json(serde_json::Error),
    /// The file is not a glTF file, or is one this crate cannot read.
    Format(String),
}

impl std::fmt::Display for GltfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GltfError::Io(e) => write!(f, "could not read the file: {e}"),
            GltfError::Json(e) => write!(f, "the file is not valid JSON: {e}"),
            GltfError::Format(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for GltfError {}

impl From<std::io::Error> for GltfError {
    fn from(e: std::io::Error) -> Self {
        GltfError::Io(e)
    }
}

impl From<serde_json::Error> for GltfError {
    fn from(e: serde_json::Error) -> Self {
        GltfError::Json(e)
    }
}

/// The result of reading or writing a file.
pub type Result<T> = std::result::Result<T, GltfError>;

/// Read a glTF or GLB file into a scene.
///
/// The format is worked out from the file itself: a file that starts with
/// the glTF magic is a GLB, and anything else is read as the JSON of a glTF
/// file.
pub fn load(path: &Path) -> Result<Scene> {
    reader::read(path)
}

/// Write a scene to a glTF or GLB file.
///
/// The format is worked out from the extension of the path: ".glb" is a GLB,
/// and anything else is a glTF file with its buffer inside it, so that one
/// file holds the whole model.
pub fn save(scene: &Scene, path: &Path) -> Result<()> {
    writer::write(scene, path)
}

/// Whether a path names a file this crate can write.
///
/// The GLB format is the binary one, and it is the one a model file is
/// usually kept in.
pub fn is_glb(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("glb"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    use base64::Engine as _;
    use alita_geom::Vec3;
    use alita_scene::Scene;
    use std::path::PathBuf;

    /// A file name of our own, so two tests do not fight over one file.
    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("alita-gltf-{}-{name}", std::process::id()))
    }

    /// A cube that has been moved and turned.
    fn a_scene() -> Scene {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        scene.add_node("Child", Some(id));
        scene
    }

    #[test]
    fn a_glb_file_starts_with_the_magic() {
        let path = temp_path("magic.glb");
        save(&a_scene(), &path).expect("save");
        let bytes = std::fs::read(&path).expect("read");
        assert_eq!(&bytes[0..4], b"glTF");
        assert_eq!(
            u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            2,
            "the file is not version 2"
        );
        // The length in the header is the length of the file.
        let length =
            u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        assert_eq!(length, bytes.len(), "the header lies about the length");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_glb_file_comes_back_as_the_same_shape() {
        let scene = alita_scene::default_scene();
        let path = temp_path("round-trip.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");

        let before = scene.node(scene.roots()[0]).unwrap().mesh.as_ref().unwrap();
        let after = back.node(back.roots()[0]).unwrap().mesh.as_ref().unwrap();

        assert_eq!(before.vertex_count(), after.vertex_count());
        assert_eq!(
            before.triangles().len(),
            after.triangles().len(),
            "the number of triangles changed"
        );
        for (a, b) in before.positions.iter().zip(after.positions.iter()) {
            assert!(
                (*a - *b).length() < 1e-5,
                "a vertex moved on the way: {a:?} became {b:?}"
            );
        }
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_gltf_file_holds_its_buffer_inside_it() {
        let scene = alita_scene::default_scene();
        let path = temp_path("round-trip.gltf");
        save(&scene, &path).expect("save");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(
            text.contains("data:application/octet-stream;base64,"),
            "the buffer is not inside the file"
        );

        // The file holds the whole model, so it loads with nothing beside it.
        let back = load(&path).expect("load");
        let before = scene.node(scene.roots()[0]).unwrap().mesh.as_ref().unwrap();
        let after = back.node(back.roots()[0]).unwrap().mesh.as_ref().unwrap();
        assert_eq!(before.vertex_count(), after.vertex_count());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_transform_survives_the_trip() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let mut transform = scene.node(id).unwrap().transform;
        transform.translation = Vec3::new(1.5, -2.0, 3.25);
        scene.set_transform(id, transform);

        let path = temp_path("transform.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let translation = back.node(back.roots()[0]).unwrap().transform.translation;
        assert!(
            (translation - Vec3::new(1.5, -2.0, 3.25)).length() < 1e-5,
            "the object ended up at {translation:?}"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_material_survives_the_trip() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().base_color = [0.25, 0.5, 0.75];
            node.material_mut().roughness = 0.25;
            node.material_mut().metallic = 0.75;
        }

        let path = temp_path("material.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let material = &back.node(back.roots()[0]).unwrap().material();
        assert!((material.base_color[1] - 0.5).abs() < 1e-5, "{material:?}");
        assert!((material.roughness - 0.25).abs() < 1e-5, "{material:?}");
        assert!((material.metallic - 0.75).abs() < 1e-5, "{material:?}");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_file_that_is_not_a_model_is_refused() {
        let path = temp_path("rubbish.glb");
        std::fs::write(&path, b"this is not a glb file at all").expect("write");
        assert!(load(&path).is_err(), "the rubbish was read as a model");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_file_that_needs_an_extension_says_so() {
        let path = temp_path("draco.gltf");
        let document = br#"{"asset":{"version":"2.0"},"extensionsRequired":["KHR_draco_mesh_compression"]}"#;
        std::fs::write(&path, document).expect("write");
        let error = load(&path).expect_err("should fail");
        assert!(
            error.to_string().contains("Draco"),
            "the reason was not clear: {error}"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_picture_survives_the_trip() {
        // The file has to keep the picture: a file saved without it has lost
        // something the user had.
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "alita-tex".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(b"not really a picture".to_vec()),
            decoded: None,
            sampler: Default::default(),
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().base_color_texture = Some(picture.into());
        }

        let path = temp_path("picture.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let texture = back.node(back.roots()[0]).unwrap().material().base_color_texture.clone();
        let texture = texture.expect("the picture was lost");
        assert_eq!(texture.mime, "image/png");
        assert_eq!(&*texture.data, b"not really a picture");
        std::fs::remove_file(&path).ok();
    }

    /// A small picture, as a PNG file.
    fn a_picture() -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut out = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("the picture should be written");
        out
    }

    /// A quad, with a texture coordinate on each of its corners.
    fn a_quad_with_uvs() -> alita_mesh::Mesh {
        let mut mesh = alita_mesh::Mesh::new();
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            mesh.add_vertex(alita_geom::Vec3::new(x, y, 0.0));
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
    fn a_picture_is_decoded_when_the_file_is_read() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "tex".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(a_picture()),
            decoded: None,
            sampler: Default::default(),
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().base_color_texture = Some(picture.into());
        }

        let path = temp_path("decoded.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let texture = back.node(back.roots()[0])
            .unwrap()
            .material()
            .base_color_texture
            .clone()
            .expect("the picture was lost");
        let decoded = texture
            .decoded
            .clone()
            .expect("the picture was not decoded");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(&decoded.pixels[0..4], &[10, 20, 30, 255]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_texture_coordinates_survive_the_trip() {
        let mut scene = Scene::new();
        scene.add_mesh("Quad", a_quad_with_uvs(), None);

        let path = temp_path("uvs.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let mesh = back.node(back.roots()[0])
            .unwrap()
            .mesh
            .clone()
            .expect("the mesh was lost");

        assert!(mesh.has_uvs(), "the texture coordinates were lost");
        assert_eq!(mesh.uvs.len(), mesh.vertex_count());
        // The corner that was at the bottom left is still there.
        assert!(
            (mesh.uv_of(0) - alita_geom::Vec2::new(0.0, 0.0)).length() < 1e-5,
            "{:?}",
            mesh.uv_of(0)
        );
        assert!(
            (mesh.uv_of(2) - alita_geom::Vec2::new(1.0, 1.0)).length() < 1e-5,
            "{:?}",
            mesh.uv_of(2)
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_sampler_survives_the_trip() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "tex".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(a_picture()),
            decoded: None,
            sampler: alita_scene::Sampler {
                wrap_s: alita_scene::Wrap::Clamp,
                wrap_t: alita_scene::Wrap::MirroredRepeat,
                mag_filter: alita_scene::Filter::Nearest,
                min_filter: alita_scene::Filter::Linear,
            },
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().base_color_texture = Some(picture.into());
        }

        let path = temp_path("sampler.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let texture = back.node(back.roots()[0])
            .unwrap()
            .material()
            .base_color_texture
            .clone()
            .expect("the picture was lost");
        assert_eq!(texture.sampler.wrap_s, alita_scene::Wrap::Clamp);
        assert_eq!(texture.sampler.wrap_t, alita_scene::Wrap::MirroredRepeat);
        assert_eq!(texture.sampler.mag_filter, alita_scene::Filter::Nearest);
        assert_eq!(texture.sampler.min_filter, alita_scene::Filter::Linear);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_picture_of_the_roughness_survives_the_trip() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "orm".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(a_picture()),
            decoded: None,
            sampler: Default::default(),
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().metallic_roughness_texture = Some(picture.into());
        }

        let path = temp_path("roughness.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let texture = back
            .node(back.roots()[0])
            .unwrap()
            .material()
            .metallic_roughness_texture
            .clone()
            .expect("the picture was lost");
        assert_eq!(texture.name, "orm");
        assert_eq!(texture.mime, "image/png");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_picture_of_the_normal_survives_the_trip() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "normal".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(a_picture()),
            decoded: None,
            sampler: Default::default(),
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().normal_texture = Some(picture.into());
            node.material_mut().normal_scale = 0.5;
        }

        let path = temp_path("normal.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let node = back.node(back.roots()[0]).unwrap();
        let texture = node
            .material()
            .normal_texture
            .clone()
            .expect("the picture was lost");
        assert_eq!(texture.name, "normal");
        assert_eq!(texture.mime, "image/png");
        // How much the picture changes the surface survives as well.
        assert!(
            (node.material().normal_scale - 0.5).abs() < 1e-6,
            "the scale of the normal was lost: {}",
            node.material().normal_scale
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_tangents_survive_the_trip() {
        let mut mesh = alita_mesh::Mesh::new();
        for position in [
            alita_geom::Vec3::new(0.0, 0.0, 0.0),
            alita_geom::Vec3::new(2.0, 0.0, 0.0),
            alita_geom::Vec3::new(2.0, 2.0, 0.0),
        ] {
            mesh.add_vertex(position);
        }
        mesh.add_face(vec![0, 1, 2]);
        mesh.set_tangents(vec![
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, -1.0],
            [1.0, 0.0, 0.0, 1.0],
        ]);
        let tangents = mesh.tangents.clone();

        let mut scene = Scene::new();
        scene.add_mesh("Tri", mesh, None);

        let path = temp_path("tangents.glb");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let mesh = back
            .node(back.roots()[0])
            .unwrap()
            .mesh
            .clone()
            .expect("the mesh was lost");
        assert!(mesh.has_tangents(), "the tangents were lost");
        assert_eq!(mesh.tangents.len(), mesh.positions.len());
        // The tangents are the ones that went in, one for every vertex.
        for (before, after) in tangents.iter().zip(mesh.tangents.iter()) {
            for (a, b) in before.iter().zip(after.iter()) {
                assert!((a - b).abs() < 1e-6, "a tangent changed on the way");
            }
        }
        std::fs::remove_file(&path).ok();
    }

    /// A small picture, as a PNG file.
    fn a_picture_png() -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut out = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("the picture should be written");
        out
    }

    /// A picture of a shine: the colour of the shine in the colour
    /// channels and the glossiness in the alpha channel.
    fn a_shine_png() -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 100, 50, 128]));
        let mut out = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("the picture should be written");
        out
    }

    /// A picture as a data uri, which is how a file may hold it.
    fn a_data_uri(bytes: &[u8]) -> String {
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    /// A file that uses the old specular-glossiness materials.
    ///
    /// The picture of the shine is left out when there is none, which is
    /// how a material that is smooth all over says so.
    ///
    /// The name of the file is the caller's, because the tests run at the
    /// same time: two of them sharing one file would take it away from
    /// each other.
    fn an_old_material_file(name: &str, with_picture: bool) -> std::path::PathBuf {
        let mut positions = Vec::new();
        for point in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            positions.extend_from_slice(&point.to_le_bytes());
        }

        let mut extension = serde_json::json!({
            "diffuseFactor": [0.2, 0.4, 0.6, 1.0],
            "glossinessFactor": 0.5,
            "specularFactor": [1.0, 1.0, 1.0],
            "diffuseTexture": {"index": 0},
        });
        if with_picture {
            extension["specularGlossinessTexture"] = serde_json::json!({"index": 1});
        }

        let document = serde_json::json!({
            "asset": {"version": "2.0"},
            "extensionsRequired": ["KHR_materials_pbrSpecularGlossiness"],
            "materials": [{
                "extensions": {"KHR_materials_pbrSpecularGlossiness": extension}
            }],
            "textures": [{"source": 0}, {"source": 1}],
            "images": [
                {"uri": a_data_uri(&a_picture_png()), "mimeType": "image/png"},
                {"uri": a_data_uri(&a_shine_png()), "mimeType": "image/png"}
            ],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
            "buffers": [{
                "uri": format!(
                    "data:application/octet-stream;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&positions)
                ),
                "byteLength": positions.len()
            }],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": positions.len()}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}]
        });

        let path = temp_path(name);
        std::fs::write(&path, serde_json::to_vec(&document).expect("json")).expect("write");
        path
    }

    #[test]
    fn the_old_specular_glossiness_material_is_read_as_a_metallic_one() {
        let path = an_old_material_file("old-material-plain.gltf", false);
        let scene = load(&path).expect("load");
        let material = &scene.node(scene.roots()[0]).unwrap().material();

        // The colour of the surface is the diffuse colour.
        assert!((material.base_color[0] - 0.2).abs() < 1e-5, "{:?}", material.base_color);
        // The glossiness says how rough the surface is.
        assert!((material.roughness - 0.5).abs() < 1e-5, "{}", material.roughness);
        // The old workflow has no metals in it.
        assert_eq!(material.metallic, 0.0);
        // The picture of the colour of the surface is kept as it is.
        assert!(
            material.base_color_texture.is_some(),
            "the picture of the colour was lost"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_picture_of_a_shine_becomes_a_picture_of_numbers() {
        let path = an_old_material_file("old-material-shine.gltf", true);
        let scene = load(&path).expect("load");
        let material = &scene.node(scene.roots()[0]).unwrap().material();

        // The picture carries the whole of the roughness, so the number of
        // the material itself is left alone.
        assert_eq!(material.roughness, 1.0);
        let numbers = material
            .metallic_roughness_texture
            .as_ref()
            .expect("the picture of the shine was lost");
        let decoded = numbers.decoded.as_ref().expect("the picture was not decoded");

        // The glossiness of the picture is 128 of 255, and the glossiness of
        // the material is half of it, so the roughness is what is left.
        let expected = (255.0f32 * (1.0 - 0.5 * (128.0 / 255.0))).round() as u8;
        assert_eq!(decoded.pixels[1], expected, "the roughness is wrong");
        assert_eq!(decoded.pixels[2], 0, "the surface is not a metal");
        assert_eq!(decoded.pixels[0], 255, "there is no occlusion");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_file_of_old_materials_survives_the_trip() {
        let path = an_old_material_file("old-material-trip.gltf", true);
        let scene = load(&path).expect("load");

        let saved = temp_path("specular-glossiness-saved.glb");
        save(&scene, &saved).expect("save");
        let back = load(&saved).expect("load");
        let material = &back.node(back.roots()[0]).unwrap().material();

        // What came out is the same thing that went in.
        assert!((material.base_color[1] - 0.4).abs() < 1e-5);
        assert_eq!(material.roughness, 1.0);
        assert_eq!(material.metallic, 0.0);
        let numbers = material
            .metallic_roughness_texture
            .as_ref()
            .expect("the picture of the numbers was lost");
        let decoded = numbers.decoded.as_ref().expect("the picture was not decoded");
        let expected = (255.0f32 * (1.0 - 0.5 * (128.0 / 255.0))).round() as u8;
        assert_eq!(decoded.pixels[1], expected, "the roughness is wrong");

        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&saved).ok();
    }

    #[test]
    fn a_picture_used_twice_is_only_in_the_file_once() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "shared".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(a_picture()),
            decoded: None,
            sampler: Default::default(),
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().base_color_texture = Some(picture.clone().into());
            node.material_mut().metallic_roughness_texture = Some(picture.into());
        }

        let path = temp_path("shared.gltf");
        save(&scene, &path).expect("save");
        let text = std::fs::read_to_string(&path).expect("read");
        let document: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(
            document["images"].as_array().expect("images").len(),
            1,
            "the picture was written twice"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_gltf_file_keeps_its_picture_inside_it() {
        let mut scene = Scene::new();
        let id = scene.add_mesh("Cube", alita_mesh::Mesh::new(), None);
        let picture = alita_scene::MaterialTexture {
            name: "tex".into(),
            mime: "image/png".into(),
            data: std::sync::Arc::new(vec![1, 2, 3, 4]),
            decoded: None,
            sampler: Default::default(),
        };
        if let Some(node) = scene.node_mut(id) {
            node.material_mut().base_color_texture = Some(picture.into());
        }

        let path = temp_path("picture.gltf");
        save(&scene, &path).expect("save");
        let back = load(&path).expect("load");
        let texture = back.node(back.roots()[0]).unwrap().material().base_color_texture.clone();
        assert_eq!(
            texture.expect("the picture was lost").data.as_ref(),
            &[1u8, 2, 3, 4]
        );
        std::fs::remove_file(&path).ok();
    }

    /// A file whose mesh is made of two pieces, each with its own material.
    fn a_file_of_two_pieces(name: &str) -> std::path::PathBuf {
        let mut positions = Vec::new();
        for point in [
            0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 0.0, 0.0, 6.0, 0.0, 0.0, 5.0, 1.0,
            0.0,
        ] {
            positions.extend_from_slice(&point.to_le_bytes());
        }

        let document = serde_json::json!({
            "asset": {"version": "2.0"},
            "materials": [
                {"pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.1, 0.1, 1.0]}},
                {"pbrMetallicRoughness": {"baseColorFactor": [0.1, 0.1, 0.8, 1.0]}}
            ],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0}, "material": 0},
                {"attributes": {"POSITION": 1}, "material": 1}
            ]}],
            "buffers": [{
                "uri": format!(
                    "data:application/octet-stream;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&positions)
                ),
                "byteLength": positions.len()
            }],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 36}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}
            ]
        });

        let path = temp_path(name);
        std::fs::write(&path, serde_json::to_vec(&document).expect("json")).expect("write");
        path
    }

    #[test]
    fn a_mesh_of_several_pieces_keeps_all_of_them() {
        let path = a_file_of_two_pieces("two-pieces.gltf");
        let scene = load(&path).expect("load");
        let node = scene.node(scene.roots()[0]).expect("node");
        let mesh = node.mesh.as_ref().expect("mesh");

        // Both pieces are read: the mesh holds the six corners of the two
        // triangles, and not the three of one of them.
        assert_eq!(mesh.vertex_count(), 6, "a piece of the mesh was lost");
        assert_eq!(mesh.face_count(), 2, "a piece of the mesh was lost");

        // Each piece is drawn with the material of the file.
        assert_eq!(node.materials.len(), 2, "the materials were lost");
        assert!((node.materials[0].base_color[0] - 0.8).abs() < 1e-5);
        assert!((node.materials[1].base_color[2] - 0.8).abs() < 1e-5);

        // The faces say which material they are drawn with.
        assert_eq!(mesh.faces[0].material, Some(0));
        assert_eq!(mesh.faces[1].material, Some(1));

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_mesh_of_several_pieces_survives_the_trip() {
        let path = a_file_of_two_pieces("two-pieces-trip.gltf");
        let scene = load(&path).expect("load");

        let out = temp_path("two-pieces-out.gltf");
        save(&scene, &out).expect("save");
        let back = load(&out).expect("load");

        let node = back.node(back.roots()[0]).expect("node");
        let mesh = node.mesh.as_ref().expect("mesh");
        assert_eq!(
            mesh.vertex_count(),
            6,
            "a piece of the mesh was lost on the way back"
        );
        assert_eq!(
            mesh.face_count(),
            2,
            "a piece of the mesh was lost on the way back"
        );
        assert_eq!(
            node.materials.len(),
            2,
            "the materials were lost on the way back"
        );

        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&out).ok();
    }
}
