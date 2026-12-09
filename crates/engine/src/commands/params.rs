//! The parameters of the commands: what a command is told.

use crate::{EngineError, Result, Session};
use alita_geom::Vec3;
use alita_scene::NodeId;
use serde_json::Value;

/// Read a parameter from a command's arguments.
pub(crate) fn param_f32(args: &Value, name: &str, default: f32) -> Result<f32> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_f64().map(|f| f as f32).ok_or_else(|| EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a number".into(),
        }),
    }
}

/// Read a vector parameter from a command's arguments.
pub(crate) fn param_vec3(args: &Value, name: &str, default: Vec3) -> Result<Vec3> {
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
pub(crate) fn param_indices(args: &Value, name: &str) -> Result<Vec<u32>> {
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

pub(crate) fn param_string(args: &Value, name: &str) -> Result<String> {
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
pub(crate) fn param_node(args: &Value, name: &str) -> Result<NodeId> {
    let value = args.get(name).and_then(|v| v.as_u64()).ok_or_else(|| {
        EngineError::BadParameter {
            name: name.to_string(),
            reason: "expected a node id".into(),
        }
    })?;
    Ok(NodeId(value as u32))
}

/// The node a command should act on: the one given, or the selection.
pub(crate) fn target_node(session: &Session, args: &Value) -> Result<NodeId> {
    match args.get("node") {
        Some(Value::Number(_)) => param_node(args, "node"),
        _ => session.primary_selection(),
    }
}
