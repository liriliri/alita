# Architecture

This document explains how Alita is put together and why.

## The shape of the program

Alita is a layered workspace. Every crate has one job, and the layers say
which job may lean on which.

    L0   geom      vectors, matrices, bounds, rays
    L0   mesh      vertices, faces, primitives
    L1   scene     objects, their tree, their materials
    L1   theme     the palettes the app is drawn with
    L2   ops       the modelling operations
    L3   compose   a scene turned into a plan of things to draw
    L3   gpu       the wgpu renderer
    L5   engine    the session, the commands, the history
    L6   ui        the egui shell

The rule is that a crate may only depend on crates below it. Two crates at the
same layer may depend on each other only where the order inside the layer
says so: the mesh builds on the geometry, and the renderer draws what the
compose step planned.

The rule is checked by "cargo run -p xtask -- layers", which reads the
workspace's own metadata and reports any crate that reaches too high. A rule
that is only written down rots; a rule that is checked does not.

## Why the engine knows nothing about the window

The engine holds the scene, the selection and the history. It has no idea
that a window exists.

This is not tidiness for its own sake. It means:

- Every feature can be tested without a window, a GPU or a display.
- The command line can do everything the window does, because both dispatch
  the same commands.
- The rendering can be replaced without touching the modelling.

The "everything is a command" rule follows from this. Each action has a
stable id and typed arguments. The menus dispatch by id, the command line
dispatches by id, and a test calls the same function the menu calls.

## Why the mesh keeps its quads

A mesh stores faces as loops of vertex indices, so a cube has six quads
rather than twelve triangles. The renderer triangulates on the way out.

This matters because a modeller wants to work with the shape the artist
thought of. A cube that is already twelve triangles has a hard time being
extruded, because there is no face to extrude. Keeping the quads until the
last moment keeps the edit meaningful.

The cost is that the renderer has to triangulate every frame. For a mesh of a
few thousand faces that is nothing.

## Why hard edges are split

A cube's corners are shared by three faces, but those faces want three
different normals. The mesh therefore splits a corner into three, one per
face, and each face then gets a flat normal.

Splitting has a consequence that bit us while building this: two faces that
meet at an edge no longer share a vertex, so "do these faces share an edge?"
cannot be answered by looking at the indices. It has to be answered by
looking at where the vertices are. The mesh operations do that, through a
quantised position key.

## Why the scene is drawn offscreen

The obvious way to put a 3D view into an egui window is to draw it straight
into egui's render pass. That does not work: egui's pass carries no depth
attachment, so there is nothing to sort the parts of an object by, and every
object would look as if it were painted on top of everything else.

So the scene is drawn into an offscreen texture that has its own depth
buffer, and the window shows that texture through egui's paint callback. The
texture is sampled by a pipeline that draws one triangle over the viewport.

The picture never comes back through the CPU, so the cost of the offscreen
step is one texture, not a copy per frame.

## The camera and the depth range

The projection matrix uses the DirectX depth range of 0 to 1, which is what
wgpu expects. The OpenGL range of -1 to 1 would put half the scene behind
the near plane.

The camera is an orbit around a target: a position, a target, and a field of
view. Dragging in the viewport turns it around the target; ctrl-dragging
moves the selected object instead.

The angles follow one convention everywhere: the camera sits at x = r cos(yaw)
cos(pitch), y = r sin(pitch) and z = r sin(yaw) cos(pitch), so the yaw is
the angle atan2(z, x). The engine's orbit command and the pointer drag both
use it, and a test holds them to each other.

A drag reads the camera's angles when the drag starts and adds the pointer's
travel to them. It does not read them back every frame: the camera's own
angle is the base for the next frame, so adding the frame's travel to it
would make the camera turn faster and faster.

## Where the colour is turned from light into pixels

The lighting is done in linear light, because that is where light adds up
correctly. The picture is then turned into gamma space, because that is
where a display reads it.

That conversion happens in the shader, at the end of the fragment stage, and
every target the picture is drawn into is a plain unorm texture that the
display reads as gamma space. The window draws into egui's target, and the
command line draws into one of its own, so both take the same path and give
the same picture.

This is worth stating because the two halves can disagree. The command line
once drew into an sRGB texture while the window drew into a plain one, and
the shader wrote linear light into both: the command line's picture came out
in the right gamma and the window's came out too dark, and the background
colour, which is a gamma value, came out light in the command line and right
in the window. One convention, applied everywhere, is the fix.

The grid is drawn in gamma space already, because a grid line is the colour
of a line on the screen and not a lit surface.

## The history

Every change pushes a snapshot of the scene and the selection onto the undo
stack. A snapshot is cheap because the mesh data is behind an Arc.

This is the "immutable snapshots" idea from PhotoCraft, and it is simpler
than storing an inverse operation for each change. The trade is memory: a
long session with a large model holds on to a copy of the scene per step.

A drag is the awkward case: it runs a command on every frame, so it would
push a step per frame and take a press of undo per frame to get back. The
session can collapse the stack, so the drag records the depth before it
starts and the stack is cut back to that depth when it ends. The whole drag
is then a single step, which is what the user expects.

The settings panel is the one thing in the window that is not a command. It
shows what the app knows about the camera, the renderer and the scene, and
changes nothing in the model, so it has nothing to undo.

## Why the theme is its own crate

A palette is a set of colours and shapes and nothing else, so it sits at
L1, below both the window and the renderer. The window reads it to build
egui's styles; the renderer reads it for the colour behind the scene. Neither
of them knows about the other.

The colour behind the scene travels with the render plan rather than being a
constant in the compose step. A plan says what to draw, and the colour
behind it is part of that, so the one that asks for the picture decides what
it looks like.

A theme is not a command. It changes nothing in the model, so there is
nothing to undo, and putting it in the engine would have put a window
concern inside the engine.

The tokens are written as hex values in sRGB, the way a designer writes
them, and the renderer works in that same space, so a colour written in the
palette is the colour on the screen.

## What is not here yet

- No file format. The scene lives in memory; there is no save and no open.
- No edge or vertex editing. Faces can be extruded and subdivided, but there
  is no way to select an edge and slide it.
- One material per object. There are no material slots yet, though the mesh
  has room for them.
- The grid is drawn, not picked. There is no snapping to the grid.
