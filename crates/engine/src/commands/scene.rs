//! The commands of the scene tree: which nodes are open in it.

use super::params::param_node;
use crate::CommandSpec;
use crate::{EngineError, Result, Session};
use serde_json::{Value, json};

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "scene.setExpanded",
        label: "Set Expanded",
        menu: &["View"],
        shortcut: None,
        params: r#"{"node":number,"expanded":boolean}"#,
        enabled: |_| Ok(()),
        run: run_scene_set_expanded,
    }]
}

/// Open a node in the scene tree, or close it again.
///
/// The tree is a view of the scene and not a part of it, so nothing is
/// pushed onto the undo stack: opening a node is not a change to the model
/// and there is nothing to undo.
///
/// The node may be left out and "all" given instead, which opens or closes
/// every node at once.
fn run_scene_set_expanded(session: &mut Session, args: &Value) -> Result<Value> {
    let expanded = args
        .get("expanded")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    if args.get("all").and_then(Value::as_bool).unwrap_or(false) {
        if expanded {
            session.expand_all();
        } else {
            session.collapse_all();
        }
        return Ok(json!({"all": true, "expanded": expanded}));
    }

    let node = param_node(args, "node")?;
    if session.scene.node(node).is_none() {
        return Err(EngineError::UnknownNode(node.0));
    }
    session.set_expanded(node, expanded);
    Ok(json!({"node": node.0, "expanded": expanded}))
}
