# Rules for agents working on Alita

The rules that keep the program coherent as it grows. The reasoning is in
docs/architecture.md.

## Where the three documents belong

Each has one job, and a change goes to the one that owns the subject:

- README.md: for the person using the program — what it does, how to run it,
  what it cannot do yet.
- AGENTS.md: this file — the rules for changing the program.
- docs/architecture.md: why the program is put together the way it is, and
  what each crate is for.

The crates and the order they sit in are at the top of docs/architecture.md.

## The layering is not a suggestion

A crate may only depend on crates below it, and a crate at the same layer may
only depend on the ones the order inside the layer allows. Run
"cargo run -p xtask -- layers" before you finish; it reads the workspace's own
metadata, so it cannot be fooled.

A new crate either belongs at a layer that already exists, or the layering
itself has to change. Say so in the change; do not quietly reach around it.

## Everything the user can do is a command

A user-visible action gets a stable id, such as "object.add". The command
line dispatches it by id, and so can any code that holds the registry. A
feature that only the window can do is not finished: give it a command and
wire the command line to it too.

The window changes nothing in the model. It is a view of the scene, because
the app is driven by an agent and the agent calls the commands. A feature
that needs a control in the window should not have one: give it a command.

## The engine does not know about the window

crates/engine must not depend on crates/ui, and crates/compose, crates/gpu
and crates/canvas must not depend on either. The engine holds the scene, the
selection and the history, and nothing else.

## One thing to a file

A file holds one thing, and a thing that can be said in one sentence belongs
in a file of its own. Length is not the measure: a long file that does one
thing is fine, and a short file that does two is not.

A crate that has outgrown one file is split by what it holds, not by how many
lines it has. The commands of the engine go into one file for each group
they belong to, the window has a file for the panels and a file for the
viewport, and the renderer has a file for the shaders and a file for the
pipelines. The name of a file says what is in it.

## The canvas grows by adding a layer

The canvas is the 3D view and the layers drawn over it: the grid, the axes,
the cursor, the outline of the selection. A new thing drawn over the scene is
a new layer, not a new branch in the drawing code: implement the Layer trait,
put it in its own file, and list it where the layers are listed. The renderer
must not learn what the layer was.

## The document is a model file

The app works on model files: glTF and GLB. Opening a file makes it the
document and saving writes it back, so a change that is not in the file is
not done. The window watches the file and shows what is in it now, so the
agent and the window always look at the same model.

What the format cannot hold is not held in the model either: if the format
has no place for a texture, the texture is left behind rather than kept in
the scene where it would pretend to be saved.

## The selection is not the mesh

The mesh is the shape. The selection is what is being worked on, and it
belongs to the scene, not to the mesh: which elements are picked changes
when the mode changes and when the object being edited changes. A mesh that
carries its own selection cannot be shared between the object mode and the
edit mode without copying it.

## Keep the mesh editable

Faces are loops of vertex indices, not triangles. The renderer triangulates.
Do not bake triangles into the mesh.

## The wheels are not ours to write

A standard algorithm that somebody maintains as a library comes from that
library: base64 for the data uris a glTF file holds its buffer in, earcut
for turning a face into triangles, image for reading and writing pictures,
glam for the maths, serde for the JSON.

A formula that is three lines long and is written to match its standard
stays ours: the sRGB transfer curve, for one.

What we write is what is ours to write: what the format means, what the
scene holds, how the picture is put together. Writing our own base64 or our
own PNG encoder is not a virtue, it is a hundred lines somebody else has
already kept correct.

A library that would take over the architecture is not a wheel: bevy, kiss3d
and threers bring their own scene graph and their own window, and the rules
above forbid that.

## No unsafe

The workspace forbids unsafe code. If something needs it, that something
belongs in its own crate with the narrowest possible surface, and it has to
be argued for in the change.

## No tests

Do not write tests, and do not add a harness for them. The program is
checked by being run: it builds, the layers hold, the clippy is quiet, and
the picture it draws is looked at by the person who asked for the change.

What the program is for is the picture it draws and the file it writes. A
test that has to stand up a window and a model file to check those is a
copy of the program rather than a check on it, and a test of one part of it
stands for nothing the user can see. A test that passes while the window is
wrong is worse than no test at all, because it is taken for proof.

## Before you finish

    cargo build --workspace
    cargo run -p xtask -- layers
    cargo clippy --workspace --all-targets -- -D warnings
