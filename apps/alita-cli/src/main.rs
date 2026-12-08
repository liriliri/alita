//! The Alita command line.
//!
//! The CLI is another client of the engine: it dispatches the same commands
//! the menus do, by id. Everything the app can do can be done from here, with
//! no window and no screen.

use alita_compose::{Shading, compose};
use alita_engine::{Registry, Session, dispatch};
use alita_gpu::Renderer;
use alita_scene::NodeId;
use alita_theme::Theme;
use clap::{Parser, Subcommand};
use serde_json::Value;

/// The Alita command line.
#[derive(Parser)]
#[command(name = "alita-cli", about = "Drive Alita from the command line", version)]
struct Cli {
    /// The command to run. When it is missing, the command list is printed.
    #[command(subcommand)]
    command: Option<Command>,
}

/// What to do.
#[derive(Subcommand)]
enum Command {
    /// List every command, with its parameters.
    List {
        /// Only list the commands under this menu.
        #[arg(long)]
        menu: Option<String>,
    },
    /// Run one command.
    Run {
        /// The command's id, such as "object.add".
        id: String,
        /// The command's arguments, as JSON.
        #[arg(long, default_value = "{}")]
        args: String,
        /// The model file to work on.
        #[arg(long)]
        file: Option<String>,
        /// Where to write the model file back to.
        #[arg(long)]
        save: Option<String>,
    },
    /// Show what the scene holds.
    Scene,
    /// Render the scene to a PNG file.
    Render {
        /// Where to write the file.
        #[arg(long, default_value = "alita.png")]
        output: String,
        /// The width of the picture, in pixels.
        #[arg(long, default_value_t = 1280)]
        width: u32,
        /// The height of the picture, in pixels.
        #[arg(long, default_value_t = 720)]
        height: u32,
        /// Commands to run before the picture is taken.
        #[arg(long)]
        command: Vec<String>,
        /// The theme to draw with: studio-dark, studio-light or midnight.
        #[arg(long, default_value = "studio-dark")]
        theme: String,
        /// The model file to work on.
        #[arg(long)]
        file: Option<String>,
        /// Where to write the model file back to.
        #[arg(long)]
        save: Option<String>,
    },
    /// Start a script of commands, one per line, each a JSON object with an
    /// "id" and its "args".
    Script {
        /// The file to read. "-" reads the standard input.
        path: String,
        /// The model file to work on.
        #[arg(long)]
        file: Option<String>,
        /// Where to write the model file back to.
        #[arg(long)]
        save: Option<String>,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let cli = Cli::parse();
    let registry = alita_engine::registry();

    match cli.command {
        None | Some(Command::List { menu: None }) => {
            print_commands(&registry, None);
            Ok(())
        }
        Some(Command::List { menu: Some(path) }) => {
            print_commands(&registry, Some(&path));
            Ok(())
        }
        Some(Command::Run {
            id,
            args,
            file,
            save,
        }) => {
            let mut session = Session::new();
            open_document(&mut session, &registry, file.as_deref())?;
            let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
            let result = dispatch(&mut session, &registry, &id, &args)?;
            save_document(&mut session, &registry, save.as_deref())?;
            let summary = session.summary();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "result": result,
                    "scene": summary,
                }))?
            );
            Ok(())
        }
        Some(Command::Scene) => {
            let session = Session::new();
            println!("{}", serde_json::to_string_pretty(&session.summary())?);
            Ok(())
        }
        Some(Command::Render {
            output,
            width,
            height,
            command,
            theme,
            file,
            save,
        }) => {
            let theme = Theme::from_name(&theme)
                .ok_or_else(|| std::io::Error::other(format!("unknown theme '{theme}'")))?;
            let mut session = Session::new();
            open_document(&mut session, &registry, file.as_deref())?;
            for line in &command {
                run_script_line(&mut session, &registry, line)?;
            }
            save_document(&mut session, &registry, save.as_deref())?;
            render(&session, &output, width, height, theme)?;
            Ok(())
        }
        Some(Command::Script {
            path,
            file,
            save,
        }) => {
            let mut session = Session::new();
            open_document(&mut session, &registry, file.as_deref())?;
            let text = if path == "-" {
                std::io::read_to_string(std::io::stdin())?
            } else {
                std::fs::read_to_string(&path)?
            };
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                run_script_line(&mut session, &registry, line)?;
            }
            save_document(&mut session, &registry, save.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&session.summary())?);
            Ok(())
        }
    }
}

/// Open the model file, if there is one.
///
/// The file is opened before the commands run, so a command works on what is
/// in the file.
fn open_document(
    session: &mut Session,
    registry: &Registry,
    path: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(path) = path else {
        return Ok(());
    };
    dispatch(session, registry, "file.open", &serde_json::json!({"path": path}))?;
    Ok(())
}

/// Write the model file back, if there is somewhere to write it.
fn save_document(
    session: &mut Session,
    registry: &Registry,
    path: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(path) = path else {
        return Ok(());
    };
    dispatch(session, registry, "file.save", &serde_json::json!({"path": path}))?;
    Ok(())
}

/// Print the commands, one per line, as JSON.
fn print_commands(registry: &Registry, menu: Option<&str>) {
    for spec in registry.specs() {
        if let Some(path) = menu {
            let wanted: Vec<&str> = path.split('.').collect();
            let mut parts: Vec<&str> = spec.menu.to_vec();
            parts.push(spec.id);
            if !parts.starts_with(&wanted) {
                continue;
            }
        }
        let value = serde_json::json!({
            "id": spec.id,
            "label": spec.label,
            "menu": spec.menu,
            "shortcut": spec.shortcut,
            "params": spec.params,
        });
        println!("{value}");
    }
}

/// Run one line of a script.
///
/// The line is a JSON object with an "id" and its "args", or just the id.
fn run_script_line(
    session: &mut Session,
    registry: &Registry,
    line: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let value: Value = serde_json::from_str(line)
        .unwrap_or_else(|_| Value::String(line.trim().to_string()));
    let (id, args) = match &value {
        Value::String(s) => (s.clone(), Value::Null),
        Value::Object(map) => {
            let id = map
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or("a script line needs an 'id'")?
                .to_string();
            let args = map.get("args").cloned().unwrap_or(Value::Null);
            (id, args)
        }
        _ => return Err("a script line must be an object or a command id".into()),
    };
    dispatch(session, registry, &id, &args)?;
    Ok(())
}

/// Render the session's scene to a PNG file.
fn render(
    session: &Session,
    output: &str,
    width: u32,
    height: u32,
    theme: Theme,
) -> Result<(), Box<dyn std::error::Error>> {
    let tokens = theme.tokens();
    let plan = compose(
        &session.scene,
        session.camera,
        [width, height],
        &session.selection,
        Shading {
            mode: session.shading,
            background: tokens.viewport_background.normalized(),
            wireframe: tokens.wireframe.normalized(),
            selected: tokens.selection.normalized(),
        },
    );

    // The canvas is drawn over the scene, so the command line gives the
    // same picture as the window.
    let mut canvas = alita_canvas::Canvas::new();
    let state = alita_canvas::CanvasState {
        scene: &session.scene,
        camera: &session.camera,
        viewport: [width, height],
        selection: &session.selection,
        tokens: &tokens,
        flags: session.overlays,
        edit: session.edit.as_ref(),
        shading: session.shading,
    };
    let canvas_plan = canvas.build(&state);

    let mut renderer = Renderer::new(width, height)?;
    let pixels = renderer.render_to_rgba(&plan, &canvas_plan)?;

    write_png(output, width, height, &pixels)?;
    println!(
        "wrote {output} ({width}x{height}, {} objects)",
        session.scene.node_count()
    );
    Ok(())
}

/// Write the pixels as a PNG file.
///
/// The pixels are RGBA, which is the order a PNG file stores.
fn write_png(
    path: &str,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let picture = image::RgbaImage::from_raw(width, height, pixels.to_vec())
        .ok_or("the pixels do not make an image")?;
    picture.save(path)?;
    Ok(())
}

/// The nodes of a scene, for the summary.
pub fn node_names(session: &Session) -> Vec<String> {
    session
        .scene
        .ids()
        .filter_map(|id: NodeId| session.scene.node(id).map(|n| n.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_picture_is_a_png_that_can_be_read_back() {
        let path = std::env::temp_dir().join(format!("alita-cli-{}.png", std::process::id()));
        // Two by two pixels, in the order a PNG file stores them.
        let pixels: Vec<u8> = (0..16).map(|i| (i * 16) as u8).collect();
        write_png(path.to_str().expect("path"), 2, 2, &pixels).expect("should write");

        let back = image::open(&path).expect("the picture should be readable");
        assert_eq!(back.width(), 2);
        assert_eq!(back.height(), 2);
        assert_eq!(
            back.to_rgba8().as_raw(),
            &pixels,
            "the pixels changed on the way"
        );
        std::fs::remove_file(&path).ok();
    }


    #[test]
    fn a_script_line_can_be_just_an_id() {
        let mut session = Session::new();
        let registry = alita_engine::registry();
        run_script_line(&mut session, &registry, "object.add").expect("should run");
        assert_eq!(session.scene.node_count(), 2);
    }

    #[test]
    fn a_script_line_can_have_arguments() {
        let mut session = Session::new();
        let registry = alita_engine::registry();
        run_script_line(
            &mut session,
            &registry,
            r#"{"id":"object.add","args":{"shape":"sphere"}}"#,
        )
        .expect("should run");
        assert_eq!(session.scene.node_count(), 2);
    }
}
