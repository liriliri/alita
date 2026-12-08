//! The workspace's own tools.
//!
//! The main one is "layers", which checks that no crate depends on one above
//! it. The layering is what keeps the engine independent of the UI: the rule
//! is checked by a tool, so it cannot rot as the code grows.
//!
//! Run it with: cargo xtask layers

use std::collections::BTreeMap;
use std::process::Command;

/// Where a crate sits in the layering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// A crate at a numbered layer. A crate may only depend on crates at a
    /// lower layer.
    Layer(u8),
    /// A binary or a tool: exempt from the rules.
    Exempt,
}

impl Class {
    /// The layer number, if the crate has one.
    fn layer(self) -> Option<u8> {
        match self {
            Class::Layer(l) => Some(l),
            Class::Exempt => None,
        }
    }
}

/// The layering table: crate name without the "alita-" prefix, and its class.
const TABLE: &[(&str, Class)] = &[
    // L0: the foundation. These depend on nothing of ours.
    ("geom", Class::Layer(0)),
    ("mesh", Class::Layer(0)),
    // L1: the document model, and the palettes it is drawn with.
    ("scene", Class::Layer(1)),
    ("theme", Class::Layer(1)),
    // L2: the operations on a document.
    ("ops", Class::Layer(2)),
    // L2: reading and writing model files.
    ("gltf", Class::Layer(2)),
    // L3: turning a document into something drawable.
    ("compose", Class::Layer(3)),
    ("gpu", Class::Layer(3)),
    // L4: the 3D view, and the layers drawn over it.
    ("canvas", Class::Layer(4)),
    // L5: the session and the commands.
    ("engine", Class::Layer(5)),
    // L6: the user interface.
    ("ui", Class::Layer(6)),
    // The binaries and the tools: exempt.
    ("alita", Class::Exempt),
    ("alita-cli", Class::Exempt),
    ("xtask", Class::Exempt),
];

/// The order within a layer: a crate may depend on the ones before it.
///
/// Two crates at the same layer may depend on each other only when the order
/// says so. The order is a chain inside the layer, so the dependency still
/// runs one way.
const WITHIN_LAYER: &[(&str, &[&str])] = &[
    // The mesh builds on the geometry.
    ("mesh", &["geom"]),
    // The renderer draws what the compose step planned.
    ("gpu", &["compose"]),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("layers");

    match command {
        "layers" => {
            if layers().is_err() {
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("unknown command '{other}'");
            eprintln!("usage: cargo xtask layers");
            std::process::exit(2);
        }
    }
}

/// Check the layering, and report what is wrong.
fn layers() -> Result<(), String> {
    let metadata = cargo_metadata()?;
    let classes: BTreeMap<&str, Class> = TABLE.iter().copied().collect();
    let mut problems: Vec<String> = Vec::new();

    let packages = metadata["packages"].as_array().ok_or("no packages in the metadata")?;
    for package in packages {
        let name = package["name"].as_str().unwrap_or_default();
        // The tools and the binaries are exempt, and so is anything the
        // table does not know about.
        let Some(&class) = classes.get(short_name(name)) else {
            continue;
        };
        let Some(own_layer) = class.layer() else {
            continue;
        };

        let empty = Vec::new();
        let dependencies = package["dependencies"].as_array().unwrap_or(&empty);
        for dependency in dependencies {
            let dep_name = dependency["name"].as_str().unwrap_or_default();
            let Some(&dep_class) = classes.get(short_name(dep_name)) else {
                continue;
            };
            let Some(dep_layer) = dep_class.layer() else {
                continue;
            };

            // A dev-dependency does not count: a test may use anything.
            if dependency["kind"].as_str() == Some("dev") {
                continue;
            }

            if dep_layer < own_layer {
                continue;
            }
            if dep_layer > own_layer {
                problems.push(format!(
                    "{name} (L{own_layer}) depends on {dep_name} (L{dep_layer}): \
                     a crate may only depend on crates below it"
                ));
                continue;
            }
            // The same layer: only the order inside the layer allows it.
            if !within_layer_allows(name, dep_name) {
                problems.push(format!(
                    "{name} (L{own_layer}) depends on {dep_name} (L{dep_layer}): \
                     the order inside the layer does not allow it"
                ));
            }
        }
    }

    if problems.is_empty() {
        println!("the layering holds: {} crates checked", classes.len());
        Ok(())
    } else {
        eprintln!("the layering is broken:");
        for problem in &problems {
            eprintln!("  {problem}");
        }
        Err(format!("{} layering problems", problems.len()))
    }
}

/// The crate name without the "alita-" prefix.
fn strip_prefix(name: &str) -> &str {
    name.strip_prefix("alita-").unwrap_or(name)
}

/// The name the layering table uses for a crate.
///
/// The libraries drop the "alita-" prefix; the binaries keep their own name,
/// so they are looked up as they are.
fn short_name(name: &str) -> &str {
    match name {
        "alita" | "alita-cli" | "xtask" => name,
        other => strip_prefix(other),
    }
}

/// Whether a crate at the same layer may depend on another one.
///
/// The names are the short ones, without the "alita-" prefix.
fn within_layer_allows(crate_name: &str, dependency: &str) -> bool {
    let crate_name = strip_prefix(crate_name);
    let dependency = strip_prefix(dependency);
    for (name, allowed) in WITHIN_LAYER {
        if *name == crate_name {
            return allowed.contains(&dependency);
        }
    }
    // Two crates at the same layer with no order between them may not depend
    // on each other.
    false
}

/// Read the workspace's metadata.
fn cargo_metadata() -> Result<serde_json::Value, String> {
    let output = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|e| format!("could not run cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err("cargo metadata failed".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("could not read the metadata: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_covers_every_crate() {
        // Every crate in the workspace has a class, so no crate is quietly
        // left out of the check.
        let metadata = cargo_metadata().expect("cargo metadata");
        let packages = metadata["packages"].as_array().expect("packages");
        for package in packages {
            let name = package["name"].as_str().expect("name");
            assert!(
                TABLE.iter().any(|(n, _)| *n == short_name(name)),
                "{name} has no class in the layering table"
            );
        }
    }

    #[test]
    fn the_layers_are_numbered_in_order() {
        assert!(Class::Layer(0) < Class::Layer(1));
        assert!(Class::Layer(5) < Class::Layer(6));
    }
}
