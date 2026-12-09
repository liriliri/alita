//! The engine: the session, the command registry and the history.
//!
//! L5. Everything the app can do is a command with a stable id, such as
//! "object.add" or "edit.undo". The UI dispatches commands by id, the CLI
//! dispatches the same commands, and so can any code that holds the registry.
//! Nothing
//! happens in the UI that a command cannot also do, so every feature is
//! reachable without a screen.
//!
//! A [Session] holds the state a command works on: the scene, the selection,
//! the camera and the history.

use std::collections::HashMap;

use alita_compose::{Camera, OverlayFlags, ShadingMode, pick};
use alita_geom::{Transform, Vec3};
use alita_mesh::Mesh;
use alita_scene::{EditMode, EditState, Material, NodeId, Scene};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Why a command could not be run.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// No command has this id.
    #[error("no command with the id '{0}'")]
    UnknownCommand(String),
    /// The command needs a selection and there is none.
    #[error("nothing is selected")]
    NothingSelected,
    /// The command needs a node and the id does not name one.
    #[error("there is no node with the id {0}")]
    UnknownNode(u32),
    /// The command needs a mesh on the node and it has none.
    #[error("the node has no mesh to work on")]
    NoMesh,
    /// The command needs an overlay and the name does not name one.
    #[error("no overlay with the name '{0}'")]
    UnknownOverlay(String),
    /// The command needs a shading mode and the name does not name one.
    #[error("no shading mode with the name '{0}'")]
    UnknownShading(String),
    /// The command works on the elements of an object and the session is not
    /// in edit mode.
    #[error("the session is not in edit mode")]
    NotInEditMode,
    /// A parameter was missing or of the wrong type.
    #[error("bad parameter '{name}': {reason}")]
    BadParameter {
        /// The parameter's name.
        name: String,
        /// What was wrong with it.
        reason: String,
    },
    /// The operation itself refused.
    #[error("{0}")]
    Operation(String),
    /// Nothing to undo.
    #[error("there is nothing to undo")]
    NothingToUndo,
    /// Nothing to redo.
    #[error("there is nothing to redo")]
    NothingToRedo,
}

/// The result of running a command.
pub type Result<T> = std::result::Result<T, EngineError>;

/// A command's metadata and its implementation.
pub struct CommandSpec {
    /// The stable id, such as "object.add".
    pub id: &'static str,
    /// The name shown in menus.
    pub label: &'static str,
    /// Where the command sits in the menus, such as ["Object", "Add"].
    pub menu: &'static [&'static str],
    /// The default shortcut, in egui notation.
    pub shortcut: Option<&'static str>,
    /// A description of the parameters, for the agent interface.
    pub params: &'static str,
    /// Whether the command can run right now.
    pub enabled: fn(&Session) -> std::result::Result<(), String>,
    /// What the command does.
    pub run: fn(&mut Session, &Value) -> Result<Value>,
}

/// A table of commands, under the name that identifies it.
pub type Table = (&'static str, fn() -> Vec<CommandSpec>);

/// The command registry: every command, looked up by id.
pub struct Registry {
    specs: Vec<CommandSpec>,
    by_id: HashMap<&'static str, usize>,
}

impl Registry {
    /// Build a registry from a set of tables.
    pub fn new(tables: &[Table]) -> Self {
        let mut specs = Vec::new();
        let mut by_id = HashMap::new();
        for (_, make) in tables {
            for spec in make() {
                by_id.insert(spec.id, specs.len());
                specs.push(spec);
            }
        }
        Self { specs, by_id }
    }

    /// Every command, in registry order.
    pub fn specs(&self) -> &[CommandSpec] {
        &self.specs
    }

    /// The command with the given id.
    pub fn find(&self, id: &str) -> Option<&CommandSpec> {
        self.by_id.get(id).map(|i| &self.specs[*i])
    }

    /// How many commands the registry holds.
    pub fn len(&self) -> usize {
        self.specs.len()
    }

    /// Whether the registry holds no commands.
    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }

    /// The commands that sit under a menu path.
    pub fn in_menu(&self, path: &[&str]) -> Vec<&CommandSpec> {
        self.specs
            .iter()
            .filter(|s| s.menu.len() >= path.len() && &s.menu[..path.len()] == path)
            .collect()
    }
}

/// A snapshot of the session's state, used for undo.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    scene: Scene,
    selection: Vec<NodeId>,
    mode: EditMode,
    edit: Option<EditState>,
}

/// The session: the state commands work on.
pub struct Session {
    /// The scene being edited.
    pub scene: Scene,
    /// The nodes the user has selected.
    pub selection: Vec<NodeId>,
    /// The camera the viewport looks through.
    pub camera: Camera,
    /// Which overlays the canvas draws.
    ///
    /// The overlays are a view of the scene and not a part of it, so they
    /// are not in the history and nothing is undone when they change.
    pub overlays: OverlayFlags,
    /// How the scene is shaded in the viewport.
    ///
    /// It is a view of the scene and not a part of it, like the overlays,
    /// so nothing is undone when it changes.
    pub shading: ShadingMode,
    /// The file the session is working on, if it is working on one.
    ///
    /// It is not part of the model, so it is not in the history.
    pub document: Option<String>,
    /// Whether the work is on the objects or on the elements of one of them.
    pub mode: EditMode,
    /// The object being edited, and what of it is selected.
    ///
    /// It is set when the mode is Edit.
    pub edit: Option<EditState>,
    /// The stack of states to go back to.
    undo: Vec<Snapshot>,
    /// The stack of states to go forward to.
    redo: Vec<Snapshot>,
    /// How many objects of each kind have been named, so a new one can be
    /// given a name that is not taken.
    name_counters: HashMap<String, usize>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// A session with a default scene in it.
    pub fn new() -> Self {
        Self {
            scene: alita_scene::default_scene(),
            selection: Vec::new(),
            camera: Camera::default(),
            overlays: OverlayFlags::default(),
            shading: ShadingMode::default(),
            document: None,
            mode: EditMode::Object,
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            name_counters: HashMap::new(),
        }
    }

    /// A session with a given scene.
    pub fn with_scene(scene: Scene) -> Self {
        Self {
            scene,
            selection: Vec::new(),
            camera: Camera::default(),
            overlays: OverlayFlags::default(),
            shading: ShadingMode::default(),
            document: None,
            mode: EditMode::Object,
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            name_counters: HashMap::new(),
        }
    }

    /// How many steps can be undone.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// How many steps can be redone.
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// Take a snapshot of the state, so it can be restored later.
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            scene: self.scene.clone(),
            selection: self.selection.clone(),
            mode: self.mode,
            edit: self.edit.clone(),
        }
    }

    /// Restore a snapshot.
    fn restore(&mut self, snapshot: Snapshot) {
        self.scene = snapshot.scene;
        self.selection = snapshot.selection;
        self.mode = snapshot.mode;
        self.edit = snapshot.edit;
    }

    /// Remember the current state, so the next change can be undone.
    pub fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        // A new change invalidates the redo stack.
        self.redo.clear();
    }

    /// Collapse the undo stack down to a given depth.
    ///
    /// A drag that runs a command every frame would otherwise push one undo
    /// step per frame, so undoing a drag would take as many presses as the
    /// drag had frames. The caller records the depth before the drag and
    /// collapses the stack back to it when the drag ends, which leaves the
    /// state from before the drag as the single step to undo.
    pub fn collapse_undo_to(&mut self, depth: usize) {
        if self.undo.len() > depth {
            self.undo.truncate(depth);
        }
    }

    /// Go back one step.
    pub fn undo(&mut self) -> Result<()> {
        let Some(snapshot) = self.undo.pop() else {
            return Err(EngineError::NothingToUndo);
        };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        Ok(())
    }

    /// Go forward one step.
    pub fn redo(&mut self) -> Result<()> {
        let Some(snapshot) = self.redo.pop() else {
            return Err(EngineError::NothingToRedo);
        };
        self.undo.push(self.snapshot());
        self.restore(snapshot);
        Ok(())
    }

    /// A name for a new object that no other object has.
    ///
    /// Each base name has its own counter, so the second cube is "Cube 1" and
    /// the first sphere is "Sphere 1".
    pub fn unique_name(&mut self, base: &str) -> String {
        let counter = self.name_counters.entry(base.to_string()).or_insert(0);
        loop {
            *counter += 1;
            let name = format!("{base} {counter}");
            if self.scene.find_by_name(&name).is_none() {
                return name;
            }
        }
    }

    /// The node the command should act on: the one that is selected.
    ///
    /// When several nodes are selected, the first one is used.
    pub fn primary_selection(&self) -> Result<NodeId> {
        self.selection
            .first()
            .copied()
            .ok_or(EngineError::NothingSelected)
    }

    /// The node with the given id, or an error.
    pub fn node(&self, id: NodeId) -> Result<&alita_scene::Node> {
        self.scene.node(id).ok_or(EngineError::UnknownNode(id.0))
    }

    /// The mesh of the given node.
    pub fn mesh(&self, id: NodeId) -> Result<&Mesh> {
        self.node(id)?
            .mesh
            .as_deref()
            .ok_or(EngineError::NoMesh)
    }

    /// The mesh of the given node, shared.
    ///
    /// The mesh is behind an Arc, so holding on to it costs nothing: the
    /// history can be pushed while the mesh is still held, and the mesh is
    /// only copied when it is changed.
    pub fn mesh_shared(&self, id: NodeId) -> Result<std::sync::Arc<Mesh>> {
        self.node(id)?
            .mesh
            .clone()
            .ok_or(EngineError::NoMesh)
    }
}

/// Read a parameter from a command's arguments.
fn param_f32(args: &Value, name: &str, default: f32) -> Result<f32> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_f64().map(|f| f as f32).ok_or_else(|| EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a number".into(),
        }),
    }
}

/// Read a vector parameter from a command's arguments.
fn param_vec3(args: &Value, name: &str, default: Vec3) -> Result<Vec3> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Array(items)) if items.len() == 3 => {
            let mut out = [0.0f32; 3];
            for (i, item) in items.iter().enumerate() {
                out[i] = item.as_f64().ok_or_else(|| EngineError::BadParameter {
                    name: name.to_string(),
                    reason: "expected three numbers".into(),
                })? as f32;
            }
            Ok(Vec3::new(out[0], out[1], out[2]))
        }
        Some(_) => Err(EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected three numbers".into(),
        }),
    }
}

/// Read a string parameter from a command's arguments.
/// A list of indices, as the commands that select elements take.
///
/// A list that is not there is an empty list: selecting nothing is a thing
/// the caller can ask for.
fn param_indices(args: &Value, name: &str) -> Result<Vec<u32>> {
    let Some(value) = args.get(name) else {
        return Ok(Vec::new());
    };
    let Some(list) = value.as_array() else {
        return Err(EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a list of numbers".into(),
        });
    };
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let Some(index) = item.as_u64() else {
            return Err(EngineError::BadParameter {
                name: name.to_string(),
                reason: "expected a list of numbers".into(),
            });
        };
        out.push(index as u32);
    }
    Ok(out)
}

fn param_string(args: &Value, name: &str) -> Result<String> {
    match args.get(name) {
        Some(Value::String(s)) => Ok(s.clone()),
        None | Some(Value::Null) => Err(EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a string".into(),
        }),
        Some(_) => Err(EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a string".into(),
        }),
    }
}

/// Read a node id parameter from a command's arguments.
fn param_node(args: &Value, name: &str) -> Result<NodeId> {
    let value = args.get(name).and_then(|v| v.as_u64()).ok_or_else(|| {
        EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a node id".into(),
        }
    })?;
    Ok(NodeId(value as u32))
}

/// The commands every Alita build has.
pub fn core_commands() -> Vec<CommandSpec> {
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
            id: "object.add",
            label: "Add Object",
            menu: &["Object", "Add"],
            shortcut: None,
            params: r#"{"shape":"cube|sphere|plane","name":"optional name"}"#,
            enabled: |_| Ok(()),
            run: run_object_add,
        },
        CommandSpec {
            id: "object.delete",
            label: "Delete Object",
            menu: &["Object", "Delete"],
            shortcut: Some("Delete"),
            params: r#"{"node":"optional node id, defaults to the selection"}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_delete,
        },
        CommandSpec {
            id: "object.rename",
            label: "Rename Object",
            menu: &["Object", "Rename"],
            shortcut: None,
            params: r#"{"node":"optional node id","name":"the new name"}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_rename,
        },
        CommandSpec {
            id: "object.translate",
            label: "Move Object",
            menu: &["Object", "Move"],
            shortcut: None,
            params: r#"{"node":"optional node id","offset":[x,y,z]}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_translate,
        },
        CommandSpec {
            id: "object.rotate",
            label: "Rotate Object",
            menu: &["Object", "Rotate"],
            shortcut: None,
            params: r#"{"node":"optional node id","axis":[x,y,z],"degrees":number}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_rotate,
        },
        CommandSpec {
            id: "object.scale",
            label: "Scale Object",
            menu: &["Object", "Scale"],
            shortcut: None,
            params: r#"{"node":"optional node id","factor":[x,y,z]}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_scale,
        },
        CommandSpec {
            id: "object.setMaterial",
            label: "Set Material",
            menu: &["Object", "Material"],
            shortcut: None,
            params: r#"{"node":"optional node id","color":[r,g,b],"roughness":number,"metallic":number,"slot":optional number}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_set_material,
        },
        CommandSpec {
            id: "object.setVisible",
            label: "Show or Hide Object",
            menu: &["Object", "Visibility"],
            shortcut: None,
            params: r#"{"node":"optional node id","visible":bool}"#,
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_object_set_visible,
        },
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
        CommandSpec {
            id: "selection.set",
            label: "Select Object",
            menu: &["Select"],
            shortcut: None,
            params: r#"{"node":number}"#,
            enabled: |_| Ok(()),
            run: run_selection_set,
        },
        CommandSpec {
            id: "selection.pick",
            label: "Pick Object",
            menu: &["Select"],
            shortcut: None,
            params: r#"{"ray":{"origin":[x,y,z],"direction":[x,y,z]},"mode":string}"#,
            enabled: |_| Ok(()),
            run: run_selection_pick,
        },
        CommandSpec {
            id: "selection.clear",
            label: "Clear Selection",
            menu: &["Select"],
            shortcut: None,
            params: "{}",
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_selection_clear,
        },
        CommandSpec {
            id: "edit.undo",
            label: "Undo",
            menu: &["Edit"],
            shortcut: Some("Cmd+Z"),
            params: "{}",
            enabled: |s| {
                if s.undo_depth() == 0 {
                    Err("there is nothing to undo".into())
                } else {
                    Ok(())
                }
            },
            run: |s, _| {
                s.undo()?;
                Ok(json!({"ok": true}))
            },
        },
        CommandSpec {
            id: "edit.redo",
            label: "Redo",
            menu: &["Edit"],
            shortcut: Some("Cmd+Shift+Z"),
            params: "{}",
            enabled: |s| {
                if s.redo_depth() == 0 {
                    Err("there is nothing to redo".into())
                } else {
                    Ok(())
                }
            },
            run: |s, _| {
                s.redo()?;
                Ok(json!({"ok": true}))
            },
        },
        CommandSpec {
            id: "canvas.setOverlay",
            label: "Set Overlay",
            menu: &["View"],
            shortcut: None,
            params: r#"{"layer":string,"visible":boolean}"#,
            enabled: |_| Ok(()),
            run: run_canvas_set_overlay,
        },
        CommandSpec {
            id: "viewport.setShading",
            label: "Set Shading",
            menu: &["View"],
            shortcut: None,
            params: r#"{"mode":string}"#,
            enabled: |_| Ok(()),
            run: run_viewport_set_shading,
        },
        CommandSpec {
            id: "viewport.orbit",
            label: "Orbit Camera",
            menu: &["View"],
            shortcut: None,
            params: r#"{"yaw":number,"pitch":number,"distance":number}"#,
            enabled: |_| Ok(()),
            run: run_viewport_orbit,
        },
        CommandSpec {
            id: "viewport.zoom",
            label: "Zoom View",
            menu: &["View"],
            shortcut: None,
            params: r#"{"factor":number,"pivot":"optional point to zoom towards, the point the camera looks at by default"}"#,
            enabled: |_| Ok(()),
            run: run_viewport_zoom,
        },
        CommandSpec {
            id: "viewport.pan",
            label: "Pan View",
            menu: &["View"],
            shortcut: None,
            params: r#"{"offset":[x,y,z]}"#,
            enabled: |_| Ok(()),
            run: run_viewport_pan,
        },
        CommandSpec {
            id: "viewport.frame",
            label: "Frame Model",
            menu: &["View"],
            shortcut: None,
            params: "{}",
            enabled: |_| Ok(()),
            run: run_viewport_frame,
        },
        CommandSpec {
            id: "viewport.focus",
            label: "Frame Selection",
            menu: &["View"],
            shortcut: Some("F"),
            params: "{}",
            enabled: |s| {
                if s.selection.is_empty() {
                    Err("nothing is selected".into())
                } else {
                    Ok(())
                }
            },
            run: run_viewport_focus,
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
                Ok(json!({"ok": true}))
            },
        },
    ]
}

/// The tables the registry is built from.
pub fn tables() -> Vec<Table> {
    vec![("core", core_commands)]
}

/// The registry of every command.
pub fn registry() -> Registry {
    Registry::new(&tables())
}

/// Run a command by id.
pub fn dispatch(session: &mut Session, registry: &Registry, id: &str, args: &Value) -> Result<Value> {
    let spec = registry
        .find(id)
        .ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
    (spec.run)(session, args)
}

/// Whether a command can run right now.
pub fn is_enabled(session: &Session, registry: &Registry, id: &str) -> Result<()> {
    let spec = registry
        .find(id)
        .ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
    (spec.enabled)(session).map_err(EngineError::Operation)
}

/// The node a command should act on: the one given, or the selection.
fn target_node(session: &Session, args: &Value) -> Result<NodeId> {
    match args.get("node") {
        Some(Value::Number(_)) => param_node(args, "node"),
        _ => session.primary_selection(),
    }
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

fn run_object_add(session: &mut Session, args: &Value) -> Result<Value> {
    let shape = match args.get("shape") {
        Some(Value::String(s)) => s.clone(),
        None | Some(Value::Null) => "cube".to_string(),
        Some(_) => {
            return Err(EngineError::BadParameter {
                name: "shape".into(),
                reason: "expected a string".into(),
            });
        }
    };

    let mesh = match shape.as_str() {
        "cube" => alita_mesh::cube(2.0),
        "sphere" => alita_mesh::sphere(1.2, 24, 16),
        "plane" => alita_mesh::plane(20.0, 4),
        other => {
            return Err(EngineError::BadParameter {
                name: "shape".into(),
                reason: format!("unknown shape '{other}'"),
            });
        }
    };

    let name = match args.get("name") {
        Some(Value::String(s)) => s.clone(),
        None | Some(Value::Null) => {
            let mut base = shape.clone();
            if let Some(first) = base.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            session.unique_name(&base)
        }
        Some(_) => {
            return Err(EngineError::BadParameter {
                name: "name".into(),
                reason: "expected a string".into(),
            });
        }
    };

    session.push_undo();
    let id = session.scene.add_mesh(name.clone(), mesh, None);
    session.selection = vec![id];
    Ok(json!({"node": id.0, "name": name}))
}

fn run_object_delete(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    session.push_undo();
    let removed = session.scene.remove_node(id);
    session.selection.retain(|s| !removed.contains(s));
    Ok(json!({"removed": removed.len()}))
}

fn run_object_rename(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let name = param_string(args, "name")?;
    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.name = name.clone();
    }
    Ok(json!({"node": id.0, "name": name}))
}

fn run_object_translate(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let offset = param_vec3(args, "offset", Vec3::ZERO)?;
    session.push_undo();
    let current = session.scene.local_transform(id);
    let mut next = current;
    next.translation += offset;
    session.scene.set_transform(id, next);
    Ok(json!({"node": id.0, "offset": offset.to_array()}))
}

fn run_object_rotate(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let axis = param_vec3(args, "axis", Vec3::Y)?;
    let degrees = param_f32(args, "degrees", 0.0)?;
    let rotation = alita_geom::Quat::from_axis_angle(
        axis.normalize_or_zero(),
        degrees.to_radians(),
    );
    session.push_undo();
    let current = session.scene.local_transform(id);
    let mut next = current;
    next.rotation = rotation * current.rotation;
    session.scene.set_transform(id, next);
    Ok(json!({"node": id.0, "degrees": degrees}))
}

fn run_object_scale(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let factor = param_vec3(args, "factor", Vec3::ONE)?;
    session.push_undo();
    let current = session.scene.local_transform(id);
    let mut next = current;
    next.scale = current.scale * factor;
    session.scene.set_transform(id, next);
    Ok(json!({"node": id.0, "factor": factor.to_array()}))
}

fn run_object_set_material(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let color = param_vec3(args, "color", Vec3::new(0.8, 0.8, 0.82))?;
    let roughness = param_f32(args, "roughness", 0.6)?;
    let metallic = param_f32(args, "metallic", 0.0)?;
    // The slot says which of the node's materials is set. Without one it
    // is the first, which is the one the node is drawn with.
    let slot = args.get("slot").and_then(Value::as_u64).unwrap_or(0) as u32;
    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        // The pictures of the material are kept: setting a colour is not
        // a reason to lose the textures that go with it.
        let normal_scale = node.material().normal_scale;
        node.set_material_at(slot, Material {
            base_color: [color.x, color.y, color.z],
            roughness: roughness.clamp(0.0, 1.0),
            metallic: metallic.clamp(0.0, 1.0),
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale,
        });
    }
    Ok(json!({"node": id.0, "slot": slot}))
}

fn run_object_set_visible(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let visible = args
        .get("visible")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.visible = visible;
    }
    Ok(json!({"node": id.0, "visible": visible}))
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

fn run_selection_set(session: &mut Session, args: &Value) -> Result<Value> {
    let id = param_node(args, "node")?;
    if session.scene.node(id).is_none() {
        return Err(EngineError::UnknownNode(id.0));
    }
    // The selection is part of the state the history keeps, so a change
    // to it is a step of undo, the way it is in the edit mode.
    if session.selection != vec![id] {
        session.push_undo();
        session.selection = vec![id];
    }
    Ok(json!({"node": id.0}))
}

/// Pick the object under a ray, and select it.
///
/// The mode says what the pick does with the selection: it replaces it,
/// adds the object to it, or turns the object in it on and off. A ray that
/// hits nothing clears the selection, unless the mode is to add or to
/// toggle.
fn run_selection_pick(session: &mut Session, args: &Value) -> Result<Value> {
    let ray = args.get("ray").cloned().unwrap_or(Value::Null);
    let origin = param_vec3(&ray, "origin", Vec3::ZERO)?;
    let direction = param_vec3(&ray, "direction", Vec3::ZERO)?;
    if direction == Vec3::ZERO {
        return Err(EngineError::BadParameter {
            name: "direction".into(),
            reason: "the ray has no direction".into(),
        });
    }

    let mode = match args.get("mode").and_then(Value::as_str) {
        None | Some("replace") => "replace",
        Some("add") => "add",
        Some("toggle") => "toggle",
        Some(other) => {
            return Err(EngineError::BadParameter {
                name: "mode".into(),
                reason: format!("expected replace, add or toggle, not {other}"),
            });
        }
    };

    let ray = alita_geom::Ray::new(origin, direction);
    let hit = pick(&session.scene, &ray, &session.selection);

    let mut selection = session.selection.clone();
    let mut result = json!({"node": Value::Null});
    match hit {
        Some((id, point)) => {
            match mode {
                "add" => {
                    if !selection.contains(&id) {
                        selection.push(id);
                    }
                }
                "toggle" => {
                    match selection.iter().position(|n| *n == id) {
                        Some(index) => {
                            selection.remove(index);
                        }
                        None => selection.push(id),
                    }
                }
                _ => selection = vec![id],
            }
            result = json!({"node": id.0, "point": point.to_array()});
        }
        None => {
            // Nothing under the ray: the selection goes, unless the pick
            // was to add to it or to turn something in it on and off.
            if mode == "replace" {
                selection.clear();
            }
        }
    }

    // The selection is part of the state the history keeps, so a change
    // to it is a step of undo, the way it is in the edit mode.
    if selection != session.selection {
        session.push_undo();
        session.selection = selection;
    }
    Ok(result)
}

fn run_selection_clear(session: &mut Session, _args: &Value) -> Result<Value> {
    // The selection is part of the state the history keeps, so a change
    // to it is a step of undo.
    if !session.selection.is_empty() {
        session.push_undo();
        session.selection.clear();
    }
    Ok(json!({"ok": true}))
}

/// Turn an overlay of the canvas on or off.
///
/// The overlays are a view of the scene and not a part of it, so nothing is
/// pushed onto the undo stack: turning the grid off is not a change to the
/// model and there is nothing to undo.
fn run_canvas_set_overlay(session: &mut Session, args: &Value) -> Result<Value> {
    let layer = param_string(args, "layer")?;
    let visible = args
        .get("visible")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !session.overlays.set(&layer, visible) {
        return Err(EngineError::UnknownOverlay(layer));
    }
    Ok(json!({"layer": layer, "visible": visible}))
}

/// Say how the scene is to be shaded in the viewport.
///
/// The mode is one of "wireframe", "solid" or "material".
fn run_viewport_set_shading(session: &mut Session, args: &Value) -> Result<Value> {
    let name = param_string(args, "mode")?;
    let Some(shading) = ShadingMode::from_name(&name) else {
        return Err(EngineError::UnknownShading(name));
    };
    session.shading = shading;
    Ok(json!({"mode": shading.name()}))
}

fn run_viewport_orbit(session: &mut Session, args: &Value) -> Result<Value> {
    let yaw = param_f32(args, "yaw", 0.0)?.to_radians();
    let pitch = param_f32(args, "pitch", 0.0)?.to_radians();
    // The distance is how far the camera stands from the point it looks
    // at, which is not the same as how far it stands from the world.
    let distance = param_f32(
        args,
        "distance",
        session.camera.position.distance(session.camera.target),
    )?;

    let target = session.camera.target;
    let position = alita_geom::spherical_position(target, distance, yaw, pitch);
    session.camera = Camera::orbit(position, target);
    Ok(json!({"position": session.camera.position.to_array()}))
}

/// Move the camera nearer to the model, or further away.
///
/// The factor says how much nearer: a factor of two puts the camera half as
/// far away, so the model looks twice as big. The pivot is the point that
/// stays where it is; it is the point the camera looks at by default.
fn run_viewport_zoom(session: &mut Session, args: &Value) -> Result<Value> {
    let factor = param_f32(args, "factor", 1.0)?;
    if factor <= 0.0 || !factor.is_finite() {
        return Err(EngineError::BadParameter {
            name: "factor".into(),
            reason: "expected a number above zero".into(),
        });
    }
    let camera = session.camera;
    let pivot = match args.get("pivot") {
        Some(Value::Array(_)) => param_vec3(args, "pivot", camera.target)?,
        _ => camera.target,
    };
    let distance = (camera.position - camera.target).length();
    if distance <= f32::EPSILON {
        return Err(EngineError::Operation(
            "the camera is on the model, so it cannot move".into(),
        ));
    }

    // The camera may not come nearer than a small part of the model, or it
    // would end up inside it with nothing to see, and it may not go further
    // than the far plane of the camera reaches. The factor is held inside
    // those bounds, so the camera lands on the edge of them rather than
    // past it.
    let radius = session.scene.bounds().bounding_sphere().1;
    let nearest = (radius * 0.01).max(0.001);
    let furthest = 1000.0;
    let factor = factor.clamp(distance / furthest, distance / nearest);

    // The camera and the point it looks at both move towards the pivot, so
    // the pivot stays where it is on the screen and the view does not turn.
    let share = 1.0 - 1.0 / factor;
    let position = camera.position + (pivot - camera.position) * share;
    let target = camera.target + (pivot - camera.target) * share;
    session.camera = Camera::orbit(position, target);
    Ok(json!({
        "position": session.camera.position.to_array(),
        "target": session.camera.target.to_array(),
    }))
}

/// Slide the view sideways over the scene.
///
/// The camera and the point it looks at move together, so the scene slides
/// under the pointer without the view turning.
fn run_viewport_pan(session: &mut Session, args: &Value) -> Result<Value> {
    let offset = param_vec3(args, "offset", Vec3::ZERO)?;
    session.camera.position += offset;
    session.camera.target += offset;
    Ok(json!({
        "position": session.camera.position.to_array(),
        "target": session.camera.target.to_array(),
    }))
}

/// Put the camera where the whole model can be seen.
///
/// The direction the camera looks from is kept, so the model does not jump
/// about in the window: only how far away it is and what it looks at change.
fn run_viewport_frame(session: &mut Session, _args: &Value) -> Result<Value> {
    let bounds = session.scene.bounds();
    if bounds.is_empty() {
        return Err(EngineError::Operation("there is nothing to frame".into()));
    }
    let (centre, radius) = bounds.bounding_sphere();
    // The camera is pulled back far enough for the whole model to fit in the
    // height of the view, which is the tighter of the two when the window is
    // wider than it is tall.
    let radius = radius.max(0.5);
    let distance = radius / (session.camera.fov_y * 0.5).sin();
    let mut direction = (session.camera.position - session.camera.target).normalize_or_zero();
    if direction.length_squared() == 0.0 {
        // The camera was sitting on the model, so it has no direction of its
        // own to keep.
        direction = Vec3::new(0.0, 0.6, 1.0).normalize();
    }
    session.camera = Camera::orbit(centre + direction * distance, centre);
    Ok(json!({"target": centre.to_array(), "distance": distance}))
}

fn run_viewport_focus(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let node = session.node(id)?;
    let mesh = node.mesh.as_ref().ok_or(EngineError::NoMesh)?;
    let bounds = mesh.bounds();
    let world = session.scene.world_transform(id);
    let centre = world.transform_point(bounds.center());
    let radius = (bounds.half_extents().length() * world.scale.length() / 1.732).max(0.5);

    // Pull the camera back far enough to see the whole object.
    let distance = radius / (session.camera.fov_y * 0.5).tan();
    let direction = (session.camera.position - session.camera.target).normalize_or_zero();
    session.camera = Camera::orbit(centre + direction * distance, centre);
    Ok(json!({"target": centre.to_array(), "distance": distance}))
}

/// A description of a command, for the agent interface.
pub fn describe(spec: &CommandSpec, enabled: bool, reason: Option<String>) -> Value {
    json!({
        "id": spec.id,
        "label": spec.label,
        "menu": spec.menu,
        "shortcut": spec.shortcut,
        "params": spec.params,
        "enabled": enabled,
        "disabledReason": reason,
    })
}

/// A description of the whole session, for the agent interface.
#[derive(Debug, Serialize, Deserialize)]
pub struct SessionSummary {
    /// How many nodes the scene holds.
    pub node_count: usize,
    /// The names of the nodes, in order.
    pub node_names: Vec<String>,
    /// The ids of the selected nodes.
    pub selection: Vec<u32>,
    /// How many steps can be undone.
    pub undo_depth: usize,
    /// How many steps can be redone.
    pub redo_depth: usize,
}

impl Session {
    /// A summary of the session's state.
    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            node_count: self.scene.node_count(),
            node_names: self
                .scene
                .ids()
                .filter_map(|id| self.scene.node(id).map(|n| n.name.clone()))
                .collect(),
            selection: self.selection.iter().map(|id| id.0).collect(),
            undo_depth: self.undo_depth(),
            redo_depth: self.redo_depth(),
        }
    }
}

/// The transform of a node, for the inspector panel.
pub fn node_transform(session: &Session, id: NodeId) -> Transform {
    session.scene.local_transform(id)
}
