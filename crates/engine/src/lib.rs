//! The engine: the session, the command registry and the history.
//!
//! L5. Everything the app can do is a command with a stable id, such as
//! "object.add" or "edit.undo". The UI dispatches commands by id, the CLI
//! dispatches the same commands, and a test can call them directly. Nothing
//! happens in the UI that a command cannot also do, so every feature is
//! reachable without a screen.
//!
//! A [Session] holds the state a command works on: the scene, the selection,
//! the camera and the history.

use std::collections::HashMap;

use alita_compose::Camera;
use alita_geom::{Transform, Vec3};
use alita_mesh::Mesh;
use alita_scene::{Material, NodeId, Scene};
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
}

/// The session: the state commands work on.
pub struct Session {
    /// The scene being edited.
    pub scene: Scene,
    /// The nodes the user has selected.
    pub selection: Vec<NodeId>,
    /// The camera the viewport looks through.
    pub camera: Camera,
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
        }
    }

    /// Restore a snapshot.
    fn restore(&mut self, snapshot: Snapshot) {
        self.scene = snapshot.scene;
        self.selection = snapshot.selection;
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
            .as_ref()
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
            params: r#"{"node":"optional node id","color":[r,g,b],"roughness":number,"metallic":number}"#,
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
            id: "selection.set",
            label: "Select Object",
            menu: &["Select"],
            shortcut: None,
            params: r#"{"node":number}"#,
            enabled: |_| Ok(()),
            run: run_selection_set,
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
            id: "viewport.orbit",
            label: "Orbit Camera",
            menu: &["View"],
            shortcut: None,
            params: r#"{"yaw":number,"pitch":number,"distance":number}"#,
            enabled: |_| Ok(()),
            run: run_viewport_orbit,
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
    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.material = Material {
            base_color: [color.x, color.y, color.z],
            roughness: roughness.clamp(0.0, 1.0),
            metallic: metallic.clamp(0.0, 1.0),
        };
    }
    Ok(json!({"node": id.0}))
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

fn run_mesh_extrude(session: &mut Session, args: &Value) -> Result<Value> {
    let id = target_node(session, args)?;
    let face = param_f32(args, "face", 0.0)? as usize;
    let distance = param_f32(args, "distance", 1.0)?;

    let mesh = session.mesh(id)?.clone();
    let extruded = alita_ops::extrude_face(&mesh, face, distance)
        .map_err(|e| EngineError::Operation(e.to_string()))?;

    session.push_undo();
    if let Some(node) = session.scene.node_mut(id) {
        node.mesh = Some(extruded);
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
        node.mesh = Some(subdivided);
    }
    Ok(json!({"node": id.0}))
}

fn run_selection_set(session: &mut Session, args: &Value) -> Result<Value> {
    let id = param_node(args, "node")?;
    if session.scene.node(id).is_none() {
        return Err(EngineError::UnknownNode(id.0));
    }
    session.selection = vec![id];
    Ok(json!({"node": id.0}))
}

fn run_selection_clear(session: &mut Session, _args: &Value) -> Result<Value> {
    session.selection.clear();
    Ok(json!({"ok": true}))
}

fn run_viewport_orbit(session: &mut Session, args: &Value) -> Result<Value> {
    let yaw = param_f32(args, "yaw", 0.0)?.to_radians();
    let pitch = param_f32(args, "pitch", 0.0)?.to_radians();
    let distance = param_f32(args, "distance", session.camera.position.length())?;

    let target = session.camera.target;
    let position = target
        + Vec3::new(
            distance * yaw.cos() * pitch.cos(),
            distance * pitch.sin(),
            distance * yaw.sin() * pitch.cos(),
        );
    session.camera = Camera::orbit(position, target);
    Ok(json!({"position": session.camera.position.to_array()}))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn session_with_registry() -> (Session, Registry) {
        (Session::new(), registry())
    }

    #[test]
    fn the_registry_holds_the_core_commands() {
        let r = registry();
        assert!(r.len() > 10);
        assert!(r.find("object.add").is_some());
        assert!(r.find("edit.undo").is_some());
        assert!(r.find("no.such.command").is_none());
    }

    #[test]
    fn a_command_can_be_run_by_id() {
        let (mut s, r) = session_with_registry();
        let result = dispatch(&mut s, &r, "object.add", &json!({"shape": "sphere"})).expect("run");
        assert!(result.get("node").is_some());
        assert_eq!(s.scene.node_count(), 2);
    }

    #[test]
    fn an_unknown_command_is_an_error() {
        let (mut s, r) = session_with_registry();
        let err = dispatch(&mut s, &r, "no.such.command", &json!({})).expect_err("should fail");
        assert!(matches!(err, EngineError::UnknownCommand(_)));
    }

    #[test]
    fn adding_an_object_can_be_undone() {
        let (mut s, r) = session_with_registry();
        let before = s.scene.node_count();
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        assert_eq!(s.scene.node_count(), before + 1);

        dispatch(&mut s, &r, "edit.undo", &json!({})).expect("undo");
        assert_eq!(s.scene.node_count(), before);
    }

    #[test]
    fn undo_and_redo_walk_back_and_forth() {
        let (mut s, r) = session_with_registry();
        let before = s.scene.node_count();
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");

        dispatch(&mut s, &r, "edit.undo", &json!({})).expect("undo");
        assert_eq!(s.scene.node_count(), before);

        dispatch(&mut s, &r, "edit.redo", &json!({})).expect("redo");
        assert_eq!(s.scene.node_count(), before + 1);
    }

    #[test]
    fn undoing_with_nothing_to_undo_is_an_error() {
        let (mut s, r) = session_with_registry();
        let err = dispatch(&mut s, &r, "edit.undo", &json!({})).expect_err("should fail");
        assert!(matches!(err, EngineError::NothingToUndo));
    }

    #[test]
    fn a_new_change_clears_the_redo_stack() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        dispatch(&mut s, &r, "edit.undo", &json!({})).expect("undo");
        assert_eq!(s.redo_depth(), 1);

        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        assert_eq!(s.redo_depth(), 0);
    }

    #[test]
    fn moving_an_object_twice_moves_it_twice_as_far() {
        // The pointer drag sends one step per frame, so the command has to
        // add the offset rather than replace the position.
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "selection.set", &json!({"node": 0})).expect("select");
        dispatch(&mut s, &r, "object.translate", &json!({"offset": [1.0, 0.0, 0.0]})).expect("move");
        dispatch(&mut s, &r, "object.translate", &json!({"offset": [1.0, 0.0, 0.0]})).expect("move");

        let node = s.scene.node(NodeId(0)).expect("node");
        assert_eq!(node.transform.translation, Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn a_drag_can_be_undone_in_one_step() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "selection.set", &json!({"node": 0})).expect("select");
        let depth = s.undo_depth();

        // A drag runs a command on every frame, so the stack grows every
        // frame.
        dispatch(&mut s, &r, "object.translate", &json!({"offset": [0.1, 0.0, 0.0]})).expect("move");
        dispatch(&mut s, &r, "object.translate", &json!({"offset": [0.1, 0.0, 0.0]})).expect("move");
        assert_eq!(s.undo_depth(), depth + 2);

        // Collapsing to one step past the start leaves the whole drag as a
        // single undo.
        s.collapse_undo_to(depth + 1);
        assert_eq!(s.undo_depth(), depth + 1);

        dispatch(&mut s, &r, "edit.undo", &json!({})).expect("undo");
        let node = s.scene.node(NodeId(0)).expect("node");
        assert_eq!(node.transform.translation, Vec3::ZERO);
    }

    #[test]
    fn a_command_needs_a_selection() {
        let (mut s, r) = session_with_registry();
        s.selection.clear();
        let err = dispatch(&mut s, &r, "object.delete", &json!({})).expect_err("should fail");
        assert!(matches!(err, EngineError::NothingSelected));
    }

    #[test]
    fn a_disabled_command_says_why() {
        let (s, r) = session_with_registry();
        let err = is_enabled(&s, &r, "object.delete").expect_err("should be disabled");
        assert!(err.to_string().contains("nothing is selected"));
    }

    #[test]
    fn moving_an_object_changes_its_transform() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "selection.set", &json!({"node": 0})).expect("select");
        dispatch(
            &mut s,
            &r,
            "object.translate",
            &json!({"offset": [1.0, 2.0, 3.0]}),
        )
        .expect("move");

        let node = s.scene.node(NodeId(0)).expect("node");
        assert_eq!(node.transform.translation, Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn extruding_grows_the_mesh() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "selection.set", &json!({"node": 0})).expect("select");
        let before = s.scene.node(NodeId(0)).unwrap().mesh.as_ref().unwrap().face_count();
        dispatch(&mut s, &r, "mesh.extrude", &json!({"face": 0, "distance": 1.0})).expect("extrude");
        let after = s.scene.node(NodeId(0)).unwrap().mesh.as_ref().unwrap().face_count();
        assert!(after > before);
    }

    #[test]
    fn extruding_a_missing_face_fails_cleanly() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "selection.set", &json!({"node": 0})).expect("select");
        let err = dispatch(&mut s, &r, "mesh.extrude", &json!({"face": 99})).expect_err("should fail");
        assert!(matches!(err, EngineError::Operation(_)));
    }

    #[test]
    fn a_bad_parameter_is_reported() {
        let (mut s, r) = session_with_registry();
        let err = dispatch(&mut s, &r, "object.add", &json!({"shape": "dodecahedron"}))
            .expect_err("should fail");
        assert!(matches!(err, EngineError::BadParameter { .. }));
    }

    #[test]
    fn commands_are_grouped_by_menu() {
        let r = registry();
        let add = r.in_menu(&["Object", "Add"]);
        assert_eq!(add.len(), 1);
        assert_eq!(add[0].id, "object.add");
    }

    #[test]
    fn new_objects_get_names_that_are_not_taken() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        let names: Vec<String> = s
            .scene
            .ids()
            .filter_map(|id| s.scene.node(id).map(|n| n.name.clone()))
            .collect();
        // Every name is different.
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }

    #[test]
    fn each_kind_of_object_counts_its_names_separately() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        dispatch(&mut s, &r, "object.add", &json!({"shape": "sphere"})).expect("run");
        dispatch(&mut s, &r, "object.add", &json!({"shape": "cube"})).expect("run");
        let names: Vec<String> = s
            .scene
            .ids()
            .filter_map(|id| s.scene.node(id).map(|n| n.name.clone()))
            .collect();
        // The first sphere is "Sphere 1", not "Sphere 2": each kind counts on
        // its own.
        assert!(names.contains(&"Sphere 1".to_string()), "names were {names:?}");
        assert!(names.contains(&"Cube 1".to_string()), "names were {names:?}");
        assert!(names.contains(&"Cube 2".to_string()), "names were {names:?}");
    }

    #[test]
    fn framing_the_selection_moves_the_camera_to_it() {
        let (mut s, r) = session_with_registry();
        dispatch(&mut s, &r, "selection.set", &json!({"node": 0})).expect("select");
        dispatch(&mut s, &r, "viewport.focus", &json!({})).expect("focus");
        // The camera now looks at the cube, which sits at the origin.
        assert!(s.camera.target.length() < 2.0);
    }
}
