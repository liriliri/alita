# Alita

A 3D modelling program, written in Rust.

Alita is a desktop application for building and editing polygonal 3D models. It
follows the architecture of PhotoCraft, the 2D image editor in
.references/photocraft: a layered workspace where the modelling engine knows
nothing about the user interface, and everything the program can do is a
command that both the window and the command line dispatch by id.

## What it does today

- A scene of objects, arranged in a tree, each with a transform and a material.
- Polygonal meshes that keep their quads, so they stay editable. The renderer
  triangulates on the way out.
- Modelling operations: extrude a face, subdivide, move, turn, scale, rename,
  show and hide.
- An undo history.
- A 3D viewport with a ground grid, drawn on the GPU.
- A command line that does everything the window does, and renders a scene to
  a PNG file.

## The window

    +---------------------------------------------------------------+
    | File  Edit  Object  Mesh  View                                 |
    +----------------+------------------+-----------------------------+
    | Outliner       | 3D viewport     | Inspector                   |
    |                |                 |                             |
    +----------------+------------------+-----------------------------+
    | 1 objects - 0 selected - undo 0                                |
    +---------------------------------------------------------------+

Dragging in the viewport turns the camera around its target, and
ctrl-dragging moves the selected object across the screen. Cmd+Z undoes,
Cmd+Shift+Z redoes, Delete removes the selection, F frames it, and Cmd+,
opens the settings panel.

## Getting it running

The workspace needs Rust 1.95 or newer; the pinned toolchain is set in
rust-toolchain.toml.

    cargo run -p alita

That opens the window. The command line is:

    cargo run -p alita-cli -- list
    cargo run -p alita-cli -- run object.add --args '{"shape":"sphere"}'
    cargo run -p alita-cli -- render --output picture.png

## The layering

Every crate sits at a layer, and a crate may only depend on the crates below
it. The rule is checked by a tool, so it cannot quietly rot:

    cargo run -p xtask -- layers

    crates/geom      L0   vectors, matrices, bounds, rays
    crates/mesh      L0   vertices and faces, and the primitives
    crates/scene     L1   the scene: objects, their tree, their materials
    crates/theme     L1   the palettes the app is drawn with
    crates/ops       L2   the modelling operations
    crates/compose   L3   a scene turned into a plan of things to draw
    crates/gpu       L3   the wgpu renderer that draws the plan
    crates/engine    L5   the session, the commands and the history
    crates/ui        L6   the egui shell

The engine sits above the rendering, and the shell above the engine, so the
modelling rules can be tested with no window and no GPU.

## Themes

The window is drawn in one of three palettes. View, Theme picks another one
while the app is running, and the desktop app takes one from the command
line:

    cargo run -p alita -- --theme studio-light

| | |
|---|---|
| Studio Dark | Near black surfaces, a violet accent. The default. |
| Studio Light | The same system on light surfaces. |
| Midnight | Very dark, a cold blue accent, square corners. |

The palette lives in its own crate, below the window and below the renderer,
so the 3D scene sits in the colour the palette asks for. The command line
uses the same palettes:

    cargo run -p alita-cli -- render --output picture.png --theme midnight

## Everything is a command

Each user-visible action has a stable id, such as "object.add" or
"edit.undo". The menus dispatch them, the command line dispatches them, and a
test can call them directly. There is no way to change the scene from the
window that the command line cannot do.

    $ alita-cli list
    {"id":"object.add","label":"Add Object","menu":["Object","Add"],...}
    {"id":"mesh.extrude","label":"Extrude Face","menu":["Mesh","Extrude"],...}

## How a frame is drawn

The scene is turned into a render plan, which holds the vertices in world
space and the materials, with no reference back to the scene. The wgpu
renderer draws that plan into an offscreen texture, and the window shows the
texture through egui's paint callback. The picture never makes a round trip
through the CPU.

The offscreen step is not decoration: egui's own render pass carries no depth
attachment, so a 3D scene drawn straight into it would have no way to hide the
parts of an object that stand behind other objects.

## Checks

    cargo test --workspace
    cargo run -p xtask -- layers
