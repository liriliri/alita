//! The commands of the objects: adding them, naming them and moving them.

use super::params::{param_f32, param_string, param_vec3, target_node};
use crate::{EngineError, Result, Session};
use alita_geom::Vec3;
use alita_scene::Material;
use serde_json::{Value, json};

use crate::CommandSpec;

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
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
    ]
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
