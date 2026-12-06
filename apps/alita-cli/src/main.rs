//! The Alita command line.
//!
//! The CLI is another client of the engine: it dispatches the same commands
//! the menus do, by id. Everything the app can do can be done from here, with
//! no window and no screen.

use alita_compose::compose;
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
    },
    /// Start a script of commands, one per line, each a JSON object with an
    /// "id" and its "args".
    Script {
        /// The file to read. "-" reads the standard input.
        path: String,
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
        Some(Command::Run { id, args }) => {
            let mut session = Session::new();
            let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
            let result = dispatch(&mut session, &registry, &id, &args)?;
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
        }) => {
            let theme = Theme::from_name(&theme)
                .ok_or_else(|| std::io::Error::other(format!("unknown theme '{theme}'")))?;
            let mut session = Session::new();
            for line in &command {
                run_script_line(&mut session, &registry, line)?;
            }
            render(&session, &output, width, height, theme)?;
            Ok(())
        }
        Some(Command::Script { path }) => {
            let mut session = Session::new();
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
            println!("{}", serde_json::to_string_pretty(&session.summary())?);
            Ok(())
        }
    }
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
    let plan = compose(
        &session.scene,
        session.camera,
        [width, height],
        &session.selection,
        theme.tokens().viewport_background.normalized(),
    );

    let mut renderer = Renderer::new(width, height)?;
    let pixels = renderer.render_to_rgba(&plan)?;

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
    // A PNG is a series of chunks, each with a length, a type and its data,
    // followed by a CRC. The image data is compressed with zlib.
    let mut raw = Vec::with_capacity((height * (width * 4 + 1)) as usize);
    for row in 0..height {
        // Every row starts with a filter byte. Zero means no filtering.
        raw.push(0);
        let start = (row * width * 4) as usize;
        let end = start + (width * 4) as usize;
        raw.extend_from_slice(&pixels[start..end]);
    }

    let mut png = Vec::new();
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    // The header: the image's size and its colour type.
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.push(8); // The bit depth.
    header.push(6); // The colour type: RGBA.
    header.push(0); // The compression method.
    header.push(0); // The filter method.
    header.push(0); // The interlace method.
    write_chunk(&mut png, b"IHDR", &header);

    // The image data.
    write_chunk(&mut png, b"IDAT", &zlib_store(&raw));
    // The end of the file.
    write_chunk(&mut png, b"IEND", &[]);

    std::fs::write(path, png)?;
    Ok(())
}

/// Write one PNG chunk: its length, its type, its data and its CRC.
fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);

    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

/// Wrap the data in a zlib stream that stores it without compressing.
///
/// PNG readers accept a stored deflate block, and writing one here keeps the
/// file free of a compression dependency.
fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65535 * 5 + 11);
    // The zlib header: deflate, a 32k window, no dictionary, the default
    // compression level, and a check bit.
    out.extend_from_slice(&[0x78, 0x01]);

    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
        return out;
    }

    // The deflate blocks: each holds up to 65535 bytes.
    let mut offset = 0;
    while offset < data.len() {
        let take = (data.len() - offset).min(65535);
        let last = offset + take >= data.len();
        out.push(if last { 1 } else { 0 });
        out.extend_from_slice(&(take as u16).to_le_bytes());
        out.extend_from_slice(&(!(take as u16)).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + take]);
        offset += take;
    }

    // The Adler-32 checksum of the uncompressed data.
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for byte in data {
        a = (a + *byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// The CRC-32 of some bytes, as PNG defines it.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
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
    fn a_png_starts_with_its_signature() {
        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        write_chunk(&mut png, b"IEND", &[]);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // The file ends with the IEND chunk.
        assert!(png.ends_with(&[0xae, 0x42, 0x60, 0x82]));
    }

    #[test]
    fn the_crc_matches_the_known_value() {
        // The CRC of "IEND" is a fixed value every PNG reader relies on.
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
    }

    #[test]
    fn a_stored_zlib_stream_has_the_right_header() {
        let stream = zlib_store(b"hello");
        assert_eq!(stream[0], 0x78);
        assert_eq!(stream[1], 0x01);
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
