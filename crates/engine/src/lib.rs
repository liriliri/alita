//! The engine: the session, the command registry and the history.
//!
//! L5. Everything the app can do is a command with a stable id, such as
//! "object.add" or "edit.undo". The UI dispatches commands by id, the CLI
//! dispatches the same commands, and so can any code that holds the registry.
//! Nothing happens in the UI that a command cannot also do, so every feature
//! is reachable without a screen.
//!
//! A [Session] holds the state a command works on: the scene, the selection,
//! the camera and the history.

pub mod commands;
pub use commands::core_commands;

use std::collections::{BTreeSet, HashMap};

use alita_compose::{Camera, OverlayFlags, ShadingMode};
use alita_geom::Transform;
use alita_mesh::Mesh;
use alita_scene::{EditMode, EditState, NodeId, Scene};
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
    /// The nodes whose children the scene tree shows.
    ///
    /// The tree is a view of the scene and not a part of it, so this is
    /// not in the history, like the overlays and the shading.
    expanded: BTreeSet<NodeId>,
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
        let mut session = Self {
            scene: alita_scene::default_scene(),
            selection: Vec::new(),
            camera: Camera::default(),
            overlays: OverlayFlags::default(),
            shading: ShadingMode::default(),
            expanded: BTreeSet::new(),
            document: None,
            mode: EditMode::Object,
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            name_counters: HashMap::new(),
        };
        // The tree of a new scene is open, so that what is in it can be
        // seen without asking for it.
        session.expand_all();
        session
    }

    /// A session with a given scene.
    pub fn with_scene(scene: Scene) -> Self {
        let mut session = Self {
            scene,
            selection: Vec::new(),
            camera: Camera::default(),
            overlays: OverlayFlags::default(),
            shading: ShadingMode::default(),
            expanded: BTreeSet::new(),
            document: None,
            mode: EditMode::Object,
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            name_counters: HashMap::new(),
        };
        session.expand_all();
        session
    }

    /// How many steps can be undone.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// How many steps can be redone.
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// Whether the children of a node are shown in the scene tree.
    pub fn is_expanded(&self, id: NodeId) -> bool {
        self.expanded.contains(&id)
    }

    /// Show the children of a node in the scene tree, or hide them.
    pub fn set_expanded(&mut self, id: NodeId, expanded: bool) {
        if expanded {
            self.expanded.insert(id);
        } else {
            self.expanded.remove(&id);
        }
    }

    /// Show the children of every node that has any.
    pub fn expand_all(&mut self) {
        let open: Vec<NodeId> = self
            .scene
            .ids()
            .filter(|id| self.scene.node(*id).is_some_and(|n| !n.children.is_empty()))
            .collect();
        self.expanded = open.into_iter().collect();
    }

    /// Hide the children of every node.
    pub fn collapse_all(&mut self) {
        self.expanded.clear();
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







/// The tables the registry is built from.
pub fn tables() -> Vec<Table> {
    commands::tables()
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
