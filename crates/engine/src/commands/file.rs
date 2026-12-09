//! The commands of the file: opening it, reading it again and saving it.

use super::params::param_string;
use crate::{EngineError, Result, Session};
use alita_scene::EditMode;
use serde_json::{Value, json};

use crate::CommandSpec;

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "file.open",
            label: "Open Model",
            menu: &["File", "Open"],
            shortcut: None,
            params: r#"{"path":string}"#,
            enabled: |_| Ok(()),
            run: run_file_open,
        },
        CommandSpec {
            id: "file.reload",
            label: "Reload Document",
            menu: &["File", "Reload"],
            shortcut: None,
            params: r#"{"path":"optional path of the file"}"#,
            enabled: |s| {
                if s.document.is_none() {
                    Err("there is no file to read the model from".into())
                } else {
                    Ok(())
                }
            },
            run: run_file_reload,
        },
        CommandSpec {
            id: "file.save",
            label: "Save Model",
            menu: &["File", "Save"],
            shortcut: None,
            params: r#"{"path":"optional path, the file that was opened by default"}"#,
            enabled: |_| Ok(()),
            run: run_file_save,
        },
        CommandSpec {
            id: "scene.reset",
            label: "New Scene",
            menu: &["File", "New"],
            shortcut: Some("Cmd+N"),
            params: "{}",
            enabled: |_| Ok(()),
            run: |s, _| {
                s.push_undo();
                s.scene = alita_scene::default_scene();
                s.selection.clear();
                // The tree of a new scene is open, so that what is in it
                // can be seen without asking for it.
                s.expand_all();
                Ok(json!({"ok": true}))
            },
        },
    ]
}

/// Open a model file into the session.
///
/// The session becomes the file: the scene is what the file holds, and the
/// history starts again, because the file is where the work is kept.
fn run_file_open(session: &mut Session, args: &Value) -> Result<Value> {
    let path = param_string(args, "path")?;
    // A file that is opened is a new document, so the history of the old
    // one is of no use to the new one.
    let result = read_document(session, &path)?;
    session.undo.clear();
    session.redo.clear();
    Ok(result)
}

/// Read the document again, because the file on disk has changed.
///
/// The file is the document, so what is in it now is what the app works on.
/// The state that was on the screen is remembered, so that the change can
/// be undone like any other.
fn run_file_reload(session: &mut Session, args: &Value) -> Result<Value> {
    let path = match args.get("path").and_then(Value::as_str) {
        Some(path) => path.to_string(),
        None => session.document.clone().ok_or_else(|| {
            EngineError::Operation("there is no file to read the model from".into())
        })?,
    };
    session.push_undo();
    read_document(session, &path)
}

/// Read a file into the session, and say what is in it.
fn read_document(session: &mut Session, path: &str) -> Result<Value> {
    let scene = alita_gltf::load(std::path::Path::new(path))
        .map_err(|e| EngineError::Operation(e.to_string()))?;

    session.scene = scene;
    session.selection.clear();
    session.mode = EditMode::Object;
    session.edit = None;
    session.document = Some(path.to_string());
    // The tree of a new document is open, so that what is in the file can
    // be seen without asking for it.
    session.expand_all();

    let summary = session.summary();
    // How many of the objects have a picture on them. The renderer does not
    // draw them yet, but they are in the file, and they are kept.
    let textured = session
        .scene
        .ids()
        .filter(|id| {
            session
                .scene
                .node(*id)
                .map(|n| n.material().base_color_texture.is_some())
                .unwrap_or(false)
        })
        .count();
    Ok(json!({"path": path, "objects": summary.node_count, "textures": textured}))
}

/// Save the session's model to a file.
///
/// Without a path the model goes back to the file it was opened from.
fn run_file_save(session: &mut Session, args: &Value) -> Result<Value> {
    let path = match args.get("path").and_then(Value::as_str) {
        Some(path) => path.to_string(),
        None => session.document.clone().ok_or_else(|| {
            EngineError::Operation("there is no file to save the model to".into())
        })?,
    };
    alita_gltf::save(&session.scene, std::path::Path::new(&path))
        .map_err(|e| EngineError::Operation(e.to_string()))?;
    session.document = Some(path.clone());
    Ok(json!({"path": path}))
}
