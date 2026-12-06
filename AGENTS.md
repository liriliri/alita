# Rules for agents working on Alita

These rules are what keep the program coherent as it grows. They are short on
purpose; the reasoning is in docs/architecture.md.

## The layering is not a suggestion

A crate may only depend on crates below it, and a crate at the same layer may
only depend on the ones the order inside the layer allows. Run
"cargo run -p xtask -- layers" before you finish. It reads the workspace's
own metadata, so it cannot be fooled.

If a new crate does not fit, either it belongs at a layer that already
exists, or the layering itself needs to change. Say so in the change, do not
quietly reach around it.

## Everything the user can do is a command

A user-visible action gets a stable id, such as "object.add". The window
dispatches it by id, the command line dispatches it by id, and a test can
call it. If you add a feature that only the window can do, that feature is
not finished: give it a command and wire the command line to it too.

## The engine does not know about the window

crates/engine must not depend on crates/ui, and crates/compose and crates/gpu
must not depend on either. The engine holds the scene, the selection and the
history, and nothing else.

## Keep the mesh editable

Faces are loops of vertex indices, not triangles. The renderer triangulates.
Do not bake triangles into the mesh.

## No unsafe

The workspace forbids unsafe code. If something needs it, that something
belongs in its own crate with the narrowest possible surface, and it has to
be argued for in the change.

## Tests

A test earns its place by guarding a behaviour a plausible change could
break. Tests check relations, not exact values: "the cube's faces point
outward", not "the normal is 0.0, 0.0, 1.0".

## Before you finish

    cargo test --workspace
    cargo run -p xtask -- layers
    cargo clippy --workspace --all-targets -- -D warnings
