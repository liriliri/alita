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
