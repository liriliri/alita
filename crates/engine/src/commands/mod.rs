//! The commands, one file for each group they belong to.
//!
//! The commands are the way the program is driven, so they are kept
//! together by what they do: the commands of the file, of the objects, of
//! the mesh, of the selection, of the history and of the view.

pub mod edit;
pub mod file;
pub mod mesh;
pub mod object;
pub mod params;
pub mod scene;
pub mod selection;
pub mod viewport;

use crate::{CommandSpec, Table};

/// Every command, in the order they are shown.
pub fn core_commands() -> Vec<CommandSpec> {
    tables()
        .iter()
        .flat_map(|(_, make)| make())
        .collect()
}

/// The tables the registry is built from.
pub fn tables() -> Vec<Table> {
    vec![
        ("file", file::table),
        ("object", object::table),
        ("mesh", mesh::table),
        ("selection", selection::table),
        ("scene", scene::table),
        ("edit", edit::table),
        ("viewport", viewport::table),
    ]
}
