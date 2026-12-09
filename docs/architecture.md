# Architecture

How Alita is put together, and why.

## The shape of the program

Alita is a layered workspace. Every crate has one job, and the layers say
which job may lean on which.

    L0   geom      vectors, matrices, bounds, rays
    L0   mesh      vertices, faces, primitives
    L1   scene     objects, their tree, their materials
    L1   theme     the palettes the app is drawn with
    L2   ops       the modelling operations
    L2   gltf      reading and writing model files
    L3   compose   a scene turned into a plan of things to draw
    L3   gpu       the wgpu renderer
    L4   canvas    the 3D view and the layers drawn over it
    L5   engine    the session, the commands, the history
    L6   ui        the egui shell

A crate may only depend on crates below it. Two crates at the same layer may
depend on each other only where the order inside the layer says so: the mesh
builds on the geometry, and the renderer draws what the compose step
planned.

`cargo run -p xtask -- layers` checks this, reading the workspace's own
metadata. A rule that is only written down rots; a rule that is checked does
not.

## One thing to a file

The crates are split into files by what they hold, and the name of a file says
what is in it. The engine keeps the session, the registry and the history in
one file, and the commands in one file for each group they belong to: the
file, the objects, the mesh, the selection, the scene, the edit and the view.
The window keeps the app in one file, and the panels, the sidebar, the
tree, the inspector, the status bar, the viewport, the picture cache, the
icons, the shading buttons, the toolbar, the title, the settings, the
language, the words, the ellipse and the palette in files of their own. The
renderer keeps the renderer itself in one file, and the shaders, the
pipelines, the offscreen target, the pictures of the materials, the frames
and the readback in files of their own.

The measure is not the number of lines. A file that does one thing can be
long, and a file that does two things is wrong however short it is. The
question to ask of a file is whether one sentence says what it is for.

## Why the engine knows nothing about the window

The engine holds the scene, the selection and the history. It has no idea
that a window exists.

That is not tidiness. It means every feature can be driven without a window,
a GPU or a display; the command line can do everything the window does,
because both dispatch the same commands; and the rendering can be replaced
without touching the modelling.

## Why the window changes nothing

The app is driven by an agent, so the useful window is the one that shows the
state of the work. Panels that edit the model would be a second way in, and
a second way in means two things to keep in step.

So the window has no controls that change the model. Turning the camera is
still there, because that is a view of the scene and not a change to it, and
the camera is not in the history.

Everything that does change the model is a command. The toolbar holds the
actions that work on the file itself: opening a model, saving it, and
putting the camera where the model can be seen. They are commands as well —
`file.open`, `file.save`, `viewport.frame` — so the command line does the
same thing. The one part that is not a command is the file dialog that picks
the path, because it only chooses an argument.

The window is driven by an agent, so a button that only the window has is a
button the agent cannot press. Every action the window offers has an id and
a command behind it, and the window draws the command's result rather than
keeping a state of its own.

## The sidebar is a column of sections

The right of the window is a column of sections, and each section is a
small panel with a title bar. Everything the app knows is in one of them:
the scene, the selection, the view, what is being edited and the overlays.
They are all shown, because a section that is folded away is a thing that
has to be found again before it can be read.

The sections are a column and not a tree, because the things they hold do
not hang from one another: they are five things side by side. A tree of
folding headers says that they hang from one another, and they do not.
What is inside a section may well be a tree, as the tree of objects is, and
that tree is a tree because the objects really are inside one another.

The edge of the column can be pulled, so that the sidebar is as wide as the
reader wants it. How wide it is is a thing about the window and not about
the model, so it is kept in the window and not in the session, and it is
not in the history either: there is nothing to undo about a width.

## The tree of objects

The Scene section holds a tree of the objects in the scene. A row that has
children in it has a triangle in front of it, and the triangle opens and
closes the rows under it. Clicking a row picks the object, which is the
selection command the viewport uses as well.

The tree is a view of the scene, like the camera and the overlays, so the
nodes that are open sit in the session and not in the history: opening a node
is not a change to the model and there is nothing to undo. It is a command
all the same, `scene.setExpanded`, so that the command line can open the
tree as well. A new document opens the whole tree, because a tree that is
shut says nothing about what is in the file.

The tree has no switch for showing and hiding an object. A model file does
not say whether an object is to be drawn, so a switch in the tree would be a
thing in the model that the file cannot hold, and the rule that the document
is the model file would be broken. An object that is hidden is hidden in the
scene, and it is the file that decides.

## The pictures of the window

The toolbar holds pictures rather than words, and the pictures are drawn by
hand, the way the balls of the shading modes are drawn by hand. The window
has no set of icons to draw them from, and a glyph that is a handful of
lines is worth less than a dependency.

Each icon is drawn on a grid of sixteen points across, so a shape is written
as a handful of numbers rather than as a picture of a handful of numbers.

## The settings of the window

The button at the right of the toolbar opens the settings, and the settings
hold two things: the appearance the window is drawn with and the language
it is drawn in.

The settings stand in the middle of the window with a backdrop over the
rest of it, so that the window behind them cannot be used while they are
open. They do not move: a window that moves is a window that is put
somewhere, and these are put in the middle.

The theme is a drop down and not a set of buttons, because there are three
of them and only one of them is in use: a button would say three times
what the drop down says once. The language is a drop down for the same
reason.

The appearance is a choice and not a palette. It can be the appearance of
the machine the window runs on, or light or dark whatever the machine says,
and what the choice turns into is worked out again every frame, because the
appearance of the machine can change while the window is open.

The appearance is not the model, so it is kept in the window and not in the
session, and it is not in the history either: there is nothing to undo
about the way the window looks.

The settings stand above the window, and the palette says how they stand
above it: a dialog has a surface of its own, brighter than the surfaces
under it, a line around it that is brighter than the lines between things,
and a shadow under it. The words in a dialog are of three kinds: the name
of it, which is the biggest; the names of the settings, which are quiet;
and the choices, which are not.

## The window speaks two languages

There are two languages and the choice of one of them: English, Chinese, or
the language of the machine the window runs on. The last one is asked of the
system itself, with `sys-locale`, because the window does not know it by
itself. A machine that says it speaks Chinese gets Chinese, and every other
machine gets English: English is the language the program is written in,
and a machine that says nothing is taken to speak it.

The words are in a table of their own, one table for each language, and the
window draws the table of the language it is in. A sentence that has
something in it says where the words go with `{0}` and `{1}` and so on, so
that a language may put a word before the number it belongs to: the
summary in the status bar says "1 selected" in English and "已选 1" in
Chinese. The ids of the commands are not translated, because an id is the
same in every language and a translated id would be an id nobody could
call.

The language is a thing about the window and not about the model, so it is
kept in the window and not in the session, and there is nothing to undo
about it.

The words of the Chinese need glyphs that the default fonts of egui do not
have, so the window asks eframe for the fonts of the system, which is how
they are drawn.

## The title of the window

The title of the window says which file the window is working on: the name
of the file and the name of the program. It is a thing about the window and
not about the model, so it is the window that sets it and not the engine,
and the engine never hears of it.

The title follows the document, so it changes when another file is opened
or when the model is saved under another name. It is written to the window
system only when it has changed, because writing it asks for the title bar
to be drawn again.

## The canvas is a set of layers

The canvas is what the user looks at: the scene, and the layers drawn over
it. The floor grid, the world axes, the cursor and the outline of the
selection are four separate things, each with its own switch, and each is a
layer.

A layer says which pass it draws in and builds its geometry when the frame
is built. It is a trait with four methods, so a new layer is a new file and
one line where the layers are listed. The renderer never learns what the
layer was: the canvas hands it lines and triangles and a pass, and that is
all it needs. A 3D view always needs one more small thing — a measurement, a
bounding box, a motion path — and a canvas that cannot hold one of those has
to be rewritten before it can hold any of them.

The passes are the drawing order, and they are also the depth rules:

    opaque        solid things, in front of everything else
    transparent   solid things that let what is behind them show through
    overlay       over the scene: the grid, the axes, the cursor
    gizmo         over everything: the outline of the selection

The canvas never writes to the depth buffer. The gizmo pass is drawn over
everything else, so what it draws is not tested against the depth of the
scene at all: the outline of a selection is not swallowed by the object it
belongs to. The other passes are tested against the depth of the scene, so
the parts of an object that stand in front hide the grid, and nothing the
canvas draws hides anything else.

The grid's step follows the camera and it fades out radially, so it holds
about the same number of lines near and far and the horizon does not turn
into noise. The fade is worked out for each piece of a line rather than for
the line as a whole, because the two ends of a grid line are its furthest
points from the camera.

A line is not a hairline. The graphics card draws a line one pixel wide and
no wider, so a line that runs away from the camera is no thinner than one
that faces it, and its edge is a hard step. The lines of the canvas are
therefore drawn as bands: the renderer puts the two ends of a line through
the same matrix the scene is drawn with, works out where they are on the
screen, and draws a rectangle of so many pixels across the line. The width
is counted in pixels, so it does not shrink with the distance, and the edge
of the band fades out, so the line has a soft edge. This is how Blender
draws its lines, and it is the difference between a line and a row of
stairs.

The width belongs to the line and not to the renderer: the grid is thin, the
outline of a selection is bold, and the wire of the scene is thin again.
The renderer is told how wide a line is and nothing else.

## The three ways of looking at the scene

The viewport can show the scene in three ways, and they are the three ways
Blender has: the edges of the meshes, the surfaces in the colour of their
materials, and the surfaces with the pictures of their materials. The balls
in the corner of the viewport pick one, and they are balls because Blender
has them as balls: the icons are drawn by hand, as the canvas draws its
lines.

The mode is a view of the scene and not a part of it, so it sits in the
session next to the overlays and the camera. Nothing is undone when it
changes and nothing is written to the file: a model file says what the
model is, not how it was looked at.

It is a command as well, `viewport.setShading`, so the command line changes
the shading the same way the buttons do, and the command line renders a
scene in the mode it is given.

The plan says what to draw, so the mode is worked out in the compose step
rather than in the renderer. A wireframe is a set of edges and no surfaces,
and a solid surface is a surface without the pictures of its material, so
the plan holds one or the other. The renderer is not told what a wireframe
is: it draws the lines and the surfaces it is given, and the lines are the
lines of the canvas, because a wireframe is a set of lines and not a set of
surfaces.

The mode says how a selection is shown, because Blender says it the same
way. In the wireframe the wire of a selected object is in the selection
colour, so the mode is worked out in the compose step, where the wire is
built. In the other two modes the object is outlined: the outline is the
set of edges where one face of the mesh points at the camera and the
neighbouring face points away, which is the edge of the shape. Blender
finds that edge in screen space, by looking at a picture of the object and
finding where it ends; here it is worked out from the faces themselves, so
the mesh crate is asked which edges are on the outline and the canvas is
asked to draw them. The camera is what says which way a face points, so
that question is answered where the camera is, and the mesh is only asked
about the shape.

## The document is a file

The app works on model files: glTF and GLB. Opening a file makes it the
document, and saving writes it back. The session is the file that has been
read, and the history starts again when a file is opened, because the file is
where the work is kept.

The window watches the file it is showing and reads it again when it
changes, which is what lets the agent and the window look at the same model
without the window being the one that changes it. The reading is the reload
command, and it keeps the history: what was on the screen is remembered, so
that the change can be undone like any other. Opening a file is different:
it is a new document, and the history starts again.

Two things are worth knowing about:

- Textures are kept and drawn. The picture of a material is carried along
  and written back out, because a file saved without it has lost something
  the user had. It is also decoded when the file is read, so the renderer can
  sample it without decoding it again on every frame.
- Shared meshes are not shared. A glTF file may have two nodes pointing at one
  mesh. Alita gives each node its own copy, so editing one of them does not
  change the other.
- A mesh that is made of several pieces keeps all of them. The format calls
  the pieces "primitives": each has its own material, and each is read and
  written on its own. The materials of the pieces are the slots of the node,
  and the faces of the mesh say which slot they are drawn with. A file that
  is opened and saved again comes back with the same pieces and the same
  materials.

A file that cannot be read without an extension, such as one whose meshes
are compressed with Draco, is refused with the reason given. Half a model is
worse than none, and a model that looks right but is missing its faces is
worse still.

## The edit mode

There are two ways of working: on the objects, or on the elements of one of
them. The edit mode is the second. The mesh of one object is opened up, and
its vertices, its edges and its faces can be picked and moved.

The selection is not part of the mesh. The mesh is the shape; the selection is
what the modeller is working on, and it changes when the mode changes and
when the object being edited changes. So it lives with the scene, as an
[EditState]: the object being edited, and which of its elements are picked.

One kind of element is picked at a time, the way a modeller thinks of them: a
vertex, an edge and a face are different things to grab. The picking is not
only what was picked: a picked face covers its edges and its corners, so
moving a face moves the shape around it. That is worked out from the
selection rather than stored in it, so the two cannot disagree.

The moves are given in world space, because that is how the world looks. The
mesh is in the object's own space, and a turned round object would move the
wrong way if the offset were taken into the mesh as it is, so the offset is
turned into the object's space through the inverse of its world transform.

The edit mode is in the history: a move in it is one step of undo, and so is
coming out of it, because both change what the model is.

## Why the mesh keeps its quads

A mesh stores faces as loops of vertex indices, so a cube has six quads
rather than twelve triangles. The renderer triangulates on the way out.

A modeller wants to work with the shape the artist thought of, and a cube
that is already twelve triangles has a hard time being extruded, because
there is no face to extrude. The cost is that the renderer triangulates every
frame, which for a mesh of a few thousand faces is nothing.

## Why hard edges are split

A cube's corners are shared by three faces, but those faces want three
different normals, so the mesh splits a corner into three and each face gets
a flat normal.

That has a consequence: two faces that meet at an edge no longer share a
vertex, so "do these faces share an edge?" cannot be answered by looking at
the indices. It has to be answered by looking at where the vertices are,
which the mesh operations do through a quantised position key.

## Why the scene is drawn offscreen

The obvious way to put a 3D view into an egui window is to draw it straight
into egui's render pass. That does not work: egui's pass carries no depth
attachment, so there is nothing to sort the parts of an object by, and every
object would look as if it were painted on top of everything else.

So the scene is drawn into an offscreen texture that has its own depth
buffer, and the window shows that texture through egui's paint callback. The
picture never comes back through the CPU, so the offscreen step costs one
texture, not a copy per frame.

The canvas is drawn into the same target, over the scene, in the same pass.
That is what gives the overlays their depth: the grid is drawn after the
scene and tested against the scene's depth, so an object standing on the
floor hides the grid behind it.

## Why the picture is drawn with several samples

A pixel is either in a face or out of it, so the edge of a face in the
picture is a hard step, and a picture of a cube looks like a staircase. The
picture is therefore drawn with four samples in every pixel, and the samples
are resolved into the picture that is shown: a pixel that an edge runs
through holds some of what is on either side of it, and the edge is soft.
This is what the viewport of Blender does, and it costs one extra texture
and no time at all.

## Why the model is not built every frame

Turning the camera changes the picture but not the model, so the model is
built only when it has changed. The scene says when it has changed: it
counts the changes, and the number is the version of the model.

The window keeps the plan of the last frame, and builds it again only when
the model, the selection, the shading or the theme have changed. The
camera is in the plan, so it is brought up to date every frame, but the
geometry of the model is not touched.

The plan says which version of the model it holds, and the renderer keeps
the buffers it has filled for that version. Turning the camera therefore
costs a picture and nothing else: the model is not sent to the card again.

Blender does the same thing with its depsgraph: a change is flagged with
DEG_id_tag_update, and only what was flagged is evaluated again. The
counting here is the small version of that.

## The camera and the depth range

The projection matrix uses the DirectX depth range of 0 to 1, which is what
wgpu expects. The OpenGL range of -1 to 1 would put half the scene behind
the near plane.

The camera is an orbit around a target: a position, a target, and a field of
view. Dragging in the viewport turns it around the target.

The angles follow one convention everywhere: the camera sits at x = r
cos(yaw) cos(pitch), y = r sin(pitch) and z = r sin(yaw) cos(pitch), so the
yaw is the angle atan2(z, x). The pointer drag is the orbit command, so the
command line turns the view the way the pointer does. The distance of the
camera is how far it stands from the point it looks at, and not how far it
stands from the world.

A drag reads the camera's angles when the drag starts and adds the pointer's
travel to them. It does not read them back every frame: the camera's own
angle is the base for the next frame, so adding the frame's travel to it
would make the camera turn faster and faster.

The right button drags the canvas instead: the camera and the point it looks
at move together, so the scene slides sideways under the pointer without the
view turning. That is the `viewport.pan` command, so the command line can
slide the view as well. How far the scene moves for one point of the mouse
depends on how far the camera stands from the model and on how tall the view
is, so that the scene moves the same amount whatever it is being looked at.

The wheel zooms in towards the point under the pointer, so that the point
stays where it is on the screen while the model grows around it. That is the
`viewport.zoom` command, and the step is the one Blender takes: one notch
makes the model a fifth bigger. The camera and the point it looks at both
move towards the pivot, which is what keeps the pivot still.

Notches are counted, not distance. A mouse wheel sends one event for every
notch it turned, however many lines it says it scrolls, so the events are
counted and the lines ignored. A trackpad sends the distance it moved, and
that distance is counted in notches. What a wheel reports is in points, and
a wheel that says it scrolls fourteen lines sends hundreds of points, so
counting those points as notches turns one notch into a jump the size of the
model.

The sign of that travel is the one that makes the model follow the mouse:
dragging to the right turns the model to the right, and dragging down tips
it towards the viewer. The camera travels the other way round, because the
camera is the thing that moves.

## Where the colour is turned from light into pixels

The lighting is done in linear light, because that is where light adds up
correctly. The picture is then turned into gamma space, because that is
where a display reads it.

That conversion happens in the shader, at the end of the fragment stage, and
every target the picture is drawn into is a plain unorm texture that the
display reads as gamma space. The window draws into egui's target and the
command line into one of its own, so both take the same path and give the
same picture. One convention, applied everywhere, is the fix: the command
line once drew into an sRGB texture while the window drew into a plain one,
and the two halves came out different.

The grid is drawn in gamma space already, because a grid line is the colour
of a line on the screen and not a lit surface. The canvas is the same: every
colour it draws is already the colour of a line on the screen.

## How a picture reaches the screen

A material may have pictures. They arrive as bytes in the file and the same
bytes are kept, so saving writes them back; they are also decoded when the
file is read, because a picture decoded on every frame would be decoded on
every frame.

The decoded pictures live in the scene, next to the materials they belong
to, and travel to the GPU in the render plan: the plan holds them once,
however many materials use them, and each item says which pictures are its
own. The renderer keeps the pictures it has already given to the GPU and
gives them again only when they have changed.

A material has three pictures. One is the colour of the surface, one holds
the roughness and the metallicness, and one holds the normal. The format
packs the second one, so that its green channel is the roughness, its blue
channel is the metallicness and its red channel is the occlusion.

The three are not read the same way. The colour is gamma encoded, so its
texture on the GPU is an sRGB one and the hardware turns the bytes into light
as it reads them. The other two hold numbers, so they are read as they are:
a roughness of half is half, and not the number that half would become if it
were read as colour.

A material without a picture is drawn with a white one, so it keeps the
colour it has; without a picture of the roughness it keeps the numbers it
has; without a picture of the normal it is drawn with a flat one, which says
the surface faces straight out of itself.

A file may still use the old specular-glossiness materials, which are the
ones glTF had before metallic-roughness: a diffuse colour and a shine with a
glossiness. They are turned into the workflow we draw with when the file is
read: the diffuse colour becomes the colour of the surface, the glossiness
says how rough it is, and the surface is not a metal, because the old
workflow has none. The colour of the shine is the one thing left behind,
because the metallic-roughness workflow has no place for it. Its picture
holds the glossiness in the alpha channel, so it is turned into a picture of
numbers before it is drawn, and the file that comes out is a plain glTF file
with no extensions in it.

The shading is the same as the reference on the CPU: the roughness says how
tight the shine is, and the metallicness says how much of the colour comes
from the light rather than from the surface. The GPU does what
[compose::shade] does, so a frame drawn on one and a frame drawn on the
other look the same.

The picture of the normal is in the frame of the surface, not the frame of
the world, so it needs a tangent to be read: the tangent says which way the
texture runs across the surface. It comes from the file when the file has
one, and is worked out from the texture coordinates when it does not. The
bitangent follows from the two, and the fourth number of the tangent says
which way the texture turns, which is what keeps the corners of a mirrored
surface from lighting the wrong way. The normal is then put back into the
frame of the world, and the light is computed with that.

## How an object is picked

A click in the viewport picks the object under the pointer. The window
builds a ray from the camera through the point under the pointer and asks
the scene what the ray meets, and the answer is a command:
`selection.pick`. The mode says what the pick does with the selection, so
the same command replaces the selection, adds to it, or turns the object
in it on and off, which is what ctrl and the shift key do in the window.

The pick is a command and not a thing the window does, so the command line
can pick as well: a ray is a place and a direction, and nothing more. The
window is the only thing that knows where the pointer is.

## The history

Every change pushes a snapshot of the scene and the selection onto the undo
stack. A snapshot is cheap because the mesh data is behind an Arc: a step of
the history holds the meshes it already has, and a mesh is only copied when
it is changed.

This is the "immutable snapshots" idea from PhotoCraft, and it is simpler
than storing an inverse operation for each change. The trade is memory: a
long session with a large model holds the model of every step.

The selection is part of the snapshot, so a change to it is a step of the
history as well: picking an object and picking an element of a mesh are
both remembered, and both can be undone.

## Why the theme is its own crate

A palette is a set of colours and shapes and nothing else, so it sits at L1,
below both the window and the renderer. The window reads it to build egui's
styles; the renderer reads it for the colour behind the scene. Neither knows
about the other.

The colour behind the scene travels with the render plan rather than being a
constant in the compose step: a plan says what to draw, and the colour behind
it is part of that.

A theme is not a command. It changes nothing in the model, so there is
nothing to undo, and putting it in the engine would have put a window
concern inside the engine.

The tokens are written as hex values in sRGB, the way a designer writes them,
and the renderer works in that same space, so a colour written in the palette
is the colour on the screen.

## The wheels and the parts that are ours

The program is two things at once. The wheels come from libraries: `glam`
for the maths, `serde` for JSON, `base64` for the data uris a glTF file can
hold its buffer in, `earcut` for turning a face into triangles, `image` for
reading and writing pictures, `wgpu` for the graphics card, `egui` for the
window, `rfd` for the file dialog.

The rest is ours: what the glTF format means, what the scene holds, how the
canvas layers are put together, and the rules that keep the crates apart. A
standard algorithm is a wheel and is not written again here; a decision about
our own model is ours and is not delegated.

Three things look like wheels and are not:

- The projection of a face onto its own plane stays ours, because earcut
  only knows flat polygons and the projection has to keep the winding of the
  face. The ear clipping itself is earcut's.
- The window watches the file by asking for its time twice a second, which is
  all that is needed to see what the agent wrote. A file watcher would bring a
  thread and a platform layer for it.
- The transfer curve between linear light and gamma encoded pixels is three
  lines each way, written once in Rust and once in the shader, and written to
  match the standard curve. The colour libraries that exist, moxcms and
  palette, manage whole colour spaces, and this program has two of them.

The libraries do their own work with unsafe inside them, as wgpu does. Ours
does not, and the base64 crate is asked not to: the version used here has its
SIMD engine switched off, so the crate forbids unsafe itself.

## What is not here yet

The list of what the program cannot do yet is in the README, because that is
where somebody deciding whether it will do the job looks for it.
