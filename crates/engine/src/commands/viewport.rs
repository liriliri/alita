//! The commands of the view: the camera, the shading and the overlays.

use super::params::{param_f32, param_string, param_vec3, target_node};
use crate::{EngineError, Result, Session};
use alita_compose::{Camera, ShadingMode};
use alita_geom::Vec3;
use serde_json::{Value, json};

use crate::CommandSpec;

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
    vec![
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
    ]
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
