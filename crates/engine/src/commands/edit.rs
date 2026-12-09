//! The commands of the history: undoing and redoing.

use serde_json::json;

use crate::CommandSpec;

/// The commands of this group.
pub fn table() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "edit.undo",
            label: "Undo",
            menu: &["Edit"],
            shortcut: Some("Cmd+Z"),
            params: "{}",
            enabled: |s| {
                if s.undo_depth() == 0 {
                    Err("there is nothing to undo".into())
                } else {
                    Ok(())
                }
            },
            run: |s, _| {
                s.undo()?;
                Ok(json!({"ok": true}))
            },
        },
        CommandSpec {
            id: "edit.redo",
            label: "Redo",
            menu: &["Edit"],
            shortcut: Some("Cmd+Shift+Z"),
            params: "{}",
            enabled: |s| {
                if s.redo_depth() == 0 {
                    Err("there is nothing to redo".into())
                } else {
                    Ok(())
                }
            },
            run: |s, _| {
                s.redo()?;
                Ok(json!({"ok": true}))
            },
        },
    ]
}
