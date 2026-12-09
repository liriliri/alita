//! The commands of the mesh: the mode, the elements that are picked and the
//! operations that change the shape.

use super::params::{param_f32, param_indices, param_string, param_vec3, target_node};
use crate::{EngineError, Result, Session};
use alita_geom::Vec3;
use alita_scene::{EditMode, EditState};
use serde_json::{Value, json};

use crate::CommandSpec;

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "mesh.extrude",
            label: "Extrude Face",
            menu: &["Mesh", "Extrude"],
            shortcut: None,
            params: r#"{"node":"optional node id","face":number,"distance":number}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_mesh_extrude,
        },
        CommandSpec {
            id: "mesh.subdivide",
            label: "Subdivide",
            menu: &["Mesh", "Subdivide"],
            shortcut: None,
            params: r#"{"node":"optional node id"}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_mesh_subdivide,
        },
        CommandSpec {
            id: "mesh.mode",
            label: "Edit Mode",
            menu: &["Mesh", "Mode"],
            shortcut: None,
            params: r#"{"mode":"object or edit"}"#,
            enabled: |_| Ok(()),
            run: run_mesh_mode,
        },
        CommandSpec {
            id: "mesh.selectAll",
            label: "Select All Elements",
            menu: &["Select", "Edit"],
            shortcut: None,
            params: r#"{}"#,
            enabled: in_edit_mode,
            run: run_mesh_select_all,
        },
        CommandSpec {
            id: "mesh.selectNone",
            label: "Select No Elements",
            menu: &["Select", "Edit"],
            shortcut: None,
            params: r#"{}"#,
            enabled: in_edit_mode,
            run: run_mesh_select_none,
        },
        CommandSpec {
            id: "mesh.selectVertices",
            label: "Select Vertices",
            menu: &["Select", "Edit"],
            shortcut: None,
            params: r#"{"vertices":[numbers]}"#,
            enabled: in_edit_mode,
            run: run_mesh_select_vertices,
        },
        CommandSpec {
            id: "mesh.selectEdges",
            label: "Select Edges",
            menu: &["Select", "Edit"],
            shortcut: None,
            params: r#"{"edges":[numbers]}"#,
            enabled: in_edit_mode,
            run: run_mesh_select_edges,
        },
        CommandSpec {
            id: "mesh.selectFaces",
            label: "Select Faces",
            menu: &["Select", "Edit"],
            shortcut: None,
            params: r#"{"faces":[numbers]}"#,
            enabled: in_edit_mode,
            run: run_mesh_select_faces,
        },
        CommandSpec {
            id: "mesh.moveVertices",
            label: "Move Vertices",
            menu: &["Mesh", "Move"],
            shortcut: None,
            params: r#"{"offset":[number,number,number]}"#,
            enabled: in_edit_mode,
            run: run_mesh_move_vertices,
        },
        CommandSpec {
            id: "mesh.extrudeFaces",
            label: "Extrude Faces",
            menu: &["Mesh", "Extrude"],
            shortcut: None,
            params: r#"{"distance":number}"#,
            enabled: in_edit_mode,
            run: run_mesh_extrude_faces,
        },
    ]
}

/// Whether a command that works on the elements of an object is allowed.
///
/// It is only allowed in edit mode, and it says why when it is not.
fn in_edit_mode(session: &Session) -> std::result::Result<(), String> {
    if session.mode == EditMode::Edit {
        Ok(())
    } else {
        Err("the session is not in edit mode".into())
    }
}

/// Switch between working with objects and working with the elements of one.
fn run_mesh_mode(session: &mut Session, args: &Value) -> Result<Value> {
    let mode = param_string(args, "mode")?;
    match mode.as_str() {
        "edit" => {
            let id = session.primary_selection()?;
            if session.node(id)?.mesh.is_none() {
                return Err(EngineError::NoMesh);
            }
            session.push_undo();
            session.mode = EditMode::Edit;
            session.edit = Some(EditState::new(id));
            Ok(json!({"mode": "edit", "node": id.0}))
        }
        "object" => {
            session.push_undo();
            session.mode = EditMode::Object;
            session.edit = None;
            Ok(json!({"mode": "object"}))
        }
        other => Err(EngineError::BadParameter {
            name: "mode".to_string(),
            reason: format!("'{other}' is not a mode"),
        }),
    }
}

/// Select every vertex of the object being edited.
fn run_mesh_select_all(session: &mut Session, _args: &Value) -> Result<Value> {
    let id = session.edit.as_ref().ok_or(EngineError::NotInEditMode)?.node;
    let mesh = session.mesh_shared(id)?;
    let vertices: Vec<u32> = (0..mesh.vertex_count() as u32).collect();

    session.push_undo();
    if let Some(edit) = session.edit.as_mut() {
        edit.selection.select_vertices(&vertices);
    }
    Ok(json!({"vertices": vertices.len()}))
}

/// Select nothing of the object being edited.
fn run_mesh_select_none(session: &mut Session, _args: &Value) -> Result<Value> {
    session.edit.as_ref().ok_or(EngineError::NotInEditMode)?;
    session.push_undo();
    if let Some(edit) = session.edit.as_mut() {
        edit.selection.clear();
    }
    Ok(json!({"selected": 0}))
}

/// Select some vertices of the object being edited.
fn run_mesh_select_vertices(session: &mut Session, args: &Value) -> Result<Value> {
    let id = session.edit.as_ref().ok_or(EngineError::NotInEditMode)?.node;
    let vertices = param_indices(args, "vertices")?;
    let mesh = session.mesh_shared(id)?;
    for &v in &vertices {
        if v as usize >= mesh.vertex_count() {
            return Err(EngineError::Operation(format!(
                "vertex {v} is out of range (the mesh has {})",
                mesh.vertex_count()
            )));
        }
    }

    session.push_undo();
    if let Some(edit) = session.edit.as_mut() {
        edit.selection.select_vertices(&vertices);
    }
    Ok(json!({"vertices": vertices.len()}))
}

/// Select some edges of the object being edited.
fn run_mesh_select_edges(session: &mut Session, args: &Value) -> Result<Value> {
    let id = session.edit.as_ref().ok_or(EngineError::NotInEditMode)?.node;
    let edges = param_indices(args, "edges")?;
    let mesh = session.mesh_shared(id)?;
    let available = mesh.edges().len();
    for &e in &edges {
        if e as usize >= available {
            return Err(EngineError::Operation(format!(
                "edge {e} is out of range (the mesh has {available})"
            )));
        }
    }

    session.push_undo();
    if let Some(edit) = session.edit.as_mut() {
        edit.selection.select_edges(&edges);
    }
    Ok(json!({"edges": edges.len()}))
}

/// Select some faces of the object being edited.
fn run_mesh_select_faces(session: &mut Session, args: &Value) -> Result<Value> {
    let id = session.edit.as_ref().ok_or(EngineError::NotInEditMode)?.node;
    let faces = param_indices(args, "faces")?;
    let mesh = session.mesh_shared(id)?;
    for &f in &faces {
        if f as usize >= mesh.face_count() {
            return Err(EngineError::Operation(format!(
                "face {f} is out of range (the mesh has {})",
                mesh.face_count()
            )));
        }
    }

    session.push_undo();
    if let Some(edit) = session.edit.as_mut() {
        edit.selection.select_faces(&faces);
    }
    Ok(json!({"faces": faces.len()}))
}

/// Move the selected vertices.
///
/// The offset is given in world space, because that is how the world looks;
/// the mesh is in the object's own space, so the offset is turned into it.
fn run_mesh_move_vertices(session: &mut Session, args: &Value) -> Result<Value> {
    let id = session.edit.as_ref().ok_or(EngineError::NotInEditMode)?.node;
    let offset = param_vec3(args, "offset", Vec3::ZERO)?;
    let mesh = session.mesh_shared(id)?;
    let selection = session
        .edit
        .as_ref()
        .ok_or(EngineError::NotInEditMode)?
        .selection
        .clone();
    let vertices = selection.vertices_to_move(&mesh);
    if vertices.is_empty() {
        return Err(EngineError::NothingSelected);
    }

    let world = session.scene.world_transform(id);
    let local = alita_ops::local_delta_for_world_move(world, offset);
    let moved = alita_ops::translate_vertices(&mesh, &vertices, local)
        .map_err(|e| EngineError::Operation(e.to_string()))?;

    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.mesh = Some(std::sync::Arc::new(moved));
    }
    Ok(json!({"node": id.0, "moved": vertices.len()}))
}

/// Extrude the selected faces.
fn run_mesh_extrude_faces(session: &mut Session, args: &Value) -> Result<Value> {
    let id = session.edit.as_ref().ok_or(EngineError::NotInEditMode)?.node;
    let distance = param_f32(args, "distance", 1.0)?;
    let mesh = session.mesh_shared(id)?;
    let selection = session
        .edit
        .as_ref()
        .ok_or(EngineError::NotInEditMode)?
        .selection
        .clone();
    let faces: Vec<usize> = selection.faces.iter().map(|&f| f as usize).collect();
    if faces.is_empty() {
        return Err(EngineError::NothingSelected);
    }

    let extruded = alita_ops::extrude_faces(&mesh, &faces, distance)
        .map_err(|e| EngineError::Operation(e.to_string()))?;

    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.mesh = Some(std::sync::Arc::new(extruded));
    }
    Ok(json!({"node": id.0, "faces": faces.len()}))
}

fn run_mesh_extrude(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let face = param_f32(args, "face", 0.0)? as usize;
    let distance = param_f32(args, "distance", 1.0)?;

    let mesh = session.mesh(id)?.clone();
    let extruded = alita_ops::extrude_face(&mesh, face, distance)
        .map_err(|e| EngineError::Operation(e.to_string()))?;

    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.mesh = Some(std::sync::Arc::new(extruded));
    }
    Ok(json!({"node": id.0, "face": face}))
}

fn run_mesh_subdivide(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let mesh = session.mesh(id)?.clone();
    let subdivided = alita_ops::subdivide(&mesh)
        .map_err(|e| EngineError::Operation(e.to_string()))?;

    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.mesh = Some(std::sync::Arc::new(subdivided));
    }
    Ok(json!({"node": id.0}))
}
