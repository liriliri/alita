//! The commands of the selection: what is picked in the scene.

use super::params::{param_node, param_vec3};
use crate::{EngineError, Result, Session};
use alita_compose::pick;
use alita_geom::Vec3;
use serde_json::{Value, json};

use crate::CommandSpec;

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
    vec![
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
    ]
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
