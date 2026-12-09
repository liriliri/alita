# Alita

A 3D modelling program in Rust. It works on one model file at a time, glTF or
GLB: open it, work on it, save it back.

The window is a view, not an editor. It shows the scene, what is selected and
where the camera is, and nothing in it changes the model: the app is driven
by an agent, which calls the same commands the command line dispatches.

## What it does today

- A scene of objects in a tree, each with a transform and its materials. A
  mesh may be made of several pieces, and each piece has its own material.
  The window shows the tree, with a triangle in front of the rows that have
  children: the triangle opens and closes them.
- Polygonal meshes that keep their quads, so they stay editable. The
  renderer triangulates on the way out.
- Modelling operations: extrude a face, subdivide, move, turn, scale, rename,
  show and hide.
- An undo history.
- A canvas: a 3D viewport with a floor grid, the world axes, the cursor and
  the outline of the selection, drawn over the scene on the GPU. The outline
  follows the shape of the object, the way Blender draws it, and in the
  wireframe the wire of a selected object is in the selection colour. The
  lines have a width of their own in pixels and soft edges, and the picture
  is drawn with several samples in every pixel, so the edges of the models
  are smooth as well.
- Three ways to look at the scene, the way Blender has them: the edges of
  the meshes, the surfaces in the colour of their materials, and the
  surfaces with the pictures of their materials. Three balls in the top
  right corner of the viewport pick one.
- An edit mode: the vertices, edges and faces of one object can be selected,
  moved and extruded.
- Model files: glTF and GLB are opened and saved. The toolbar opens a file, a
  file dropped on the window is opened the same way, and the old specular-
  glossiness materials are read and turned into metallic-roughness ones.
- A command line that does everything the window does, and renders a scene to
  a PNG file.

## Getting it running

Rust 1.95 or newer; the pinned toolchain is in rust-toolchain.toml.

    cargo run -p alita

That opens the window. Give it a model file and it opens that:

    cargo run -p alita -- lamp.glb

## The window

    +-----------------------------------------------------------------+
    | (o) (o) (o) | (o)                                            (#)|
    +---------------------------------------+-------------------------+
    |                                       | Scene                   |
    |                                       |   v [] Cube             |
    |             3D canvas                 |     [] Sphere           |
    |                                       | Selection               |
    |                                       |   Cube 1                |
    |                                       |   Position  1 0 0       |
    |                                       | View                    |
    |                                       |   Camera  1 2 3         |
    |                                       | Editing                 |
    |                                       | Overlays                |
    +---------------------------------------+-------------------------+
    | model.glb - 2 objects - 1 selected - undo 0 - Studio Dark       |
    +-----------------------------------------------------------------+
    |                                       | Scene                   |
    |                                       |   v [] Cube             |
    |             3D canvas                 |     [] Sphere           |
    |                                       | Selection               |
    |                                       |   Cube 1                |
    |                                       |   Position  1 0 0       |
    |                                       | View                    |
    |                                       |   Camera  1 2 3         |
    |                                       | Editing                 |
    |                                       | Overlays                |
    +---------------------------------------+-------------------------+
    | model.glb - 2 objects - 1 selected - undo 0 - Studio Dark       |
    +---------------------------------------+-------------------------+

The four buttons at the top are pictures rather than words, and the pointer
says what each of them does. A folder opens a model file, a disk saves it, a
disk with a pencil saves it under another name, and the four corners put the
camera where the whole model can be seen. A model file dropped on the window
is opened the same way. Which file is open is in the title of the window.

The button at the right of the toolbar opens the settings, and the settings
hold two things: the appearance of the window and the language it is drawn
in. The appearance can follow the appearance of the system the window runs
on, or be light or dark whatever the system says. The language can follow
the language of the system, or be English or Chinese whatever the system
says.

The three balls in the top right corner of the viewport say how the scene is
to be shaded: the edges of the meshes, the surfaces in the colour of their
materials, or the surfaces with the pictures of their materials. The one in
use is the one that is filled in.

The pointer does five things:

- A click selects the object under the pointer, and a click on nothing
  clears the selection. Ctrl and the shift key change what the click does
  with the selection: ctrl turns the object on and off, and shift adds to
  the selection.
- Dragging in the viewport turns the model the way the mouse goes.
- Holding the right button drags the canvas sideways.
- The wheel zooms in towards the point under the pointer, one notch at a
  time.
- F frames the selection.

The right of the window is a column of sections, and every one of them is
shown: the scene, what is selected and the transform of what is selected,
the view, what is being edited and the overlays. Each section is a small
panel with a title bar, and the edge of the column can be pulled to make
the sidebar wider or narrower. The scene is a tree: a row that has children
in it has a triangle in front of it, and the triangle opens and closes the
rows under it. Clicking a row picks the object.

The line along the bottom says which file is open, how many objects there
are, how many are selected, how deep the undo history is and which palette
is in use. The title of the window says which file is open as well, and it
follows the document when another file is opened.

## The command line

    cargo run -p alita-cli -- list
    cargo run -p alita-cli -- run object.add --args '{"shape":"sphere"}'
    cargo run -p alita-cli -- render --output picture.png

`list` says what the commands are:

    $ alita-cli list
    {"id":"object.add","label":"Add Object","menu":["Object","Add"],...}
    {"id":"mesh.extrude","label":"Extrude Face","menu":["Mesh","Extrude"],...}

`run` runs one of them. Every action the program has has an id like that, so
anything asked of the window can be asked of the command line too.

A picture can be taken with commands run first, the way an agent would work:

    cargo run -p alita-cli -- render --output picture.png \
        --command '{"id":"selection.set","args":{"node":0}}' \
        --command '{"id":"object.translate","args":{"node":0,"offset":[2,0,0]}}'

## Model files

    cargo run -p alita-cli -- run file.open --args '{"path":"lamp.glb"}'
    cargo run -p alita-cli -- run file.save --args '{"path":"lamp.glb"}'

The command line can open a file before it runs the commands and write it
back afterwards, so that the whole edit is one command:

    cargo run -p alita-cli -- run object.translate \
        --args '{"node":0,"offset":[0,1,0]}' \
        --file lamp.glb --save lamp.glb

The window watches the file it is showing. When the agent writes to it, the
window reads it again and shows what is in it now, so the window and the
agent always look at the same model. The reading is a command of its own,
`file.reload`, and it keeps the history: what was on the screen can be
undone like anything else.

Worth knowing:

- The pictures of a material are drawn. The colour, and the roughness and
  metallicness, are read with the file, sampled across the mesh, and written
  back out with it.
- Shared meshes are not shared. Two objects pointing at one mesh each get
  their own copy, so editing one does not change the other.
- A mesh that is made of several pieces keeps all of them, and each piece
  keeps its own material. Opening a file and saving it again gives back the
  same model.
- A file whose meshes are compressed with Draco is refused, with the reason
  given, because half a model is worse than none.

## Edit mode

The work is on the objects, or on the elements of one of them. The edit mode
is the second: the vertices, edges and faces of a single object.

    cargo run -p alita-cli -- run selection.set --args '{"node":0}'
    cargo run -p alita-cli -- run mesh.mode --args '{"mode":"edit"}'
    cargo run -p alita-cli -- run mesh.selectFaces --args '{"faces":[1]}'
    cargo run -p alita-cli -- run mesh.extrudeFaces --args '{"distance":0.5}'
    cargo run -p alita-cli -- run mesh.moveVertices --args '{"offset":[0,0,1]}'

One kind of element is selected at a time: a vertex, an edge or a face.
Selecting a face covers its edges and its corners, so moving a face moves
the shape around it.

The offset of a move is given in world space, because that is how the world
looks. It is turned into the object's own space, so an object that is turned
round still moves the way it looks like it should.

The edit mode is part of the history: a move in it is one step of undo, and
so is coming out of it.

## The canvas

The canvas is the 3D view: the scene, and the layers drawn over it.

    grid        the floor, drawn as a grid that fades out with distance
    axes        the three world axes, through the origin
    cursor      the mark that says where the origin is
    selection   the outline around what is selected
    edit        the mesh being edited, and the elements that are selected

The overlays are switched with a command:

    cargo run -p alita-cli -- run canvas.setOverlay \
        --args '{"layer":"grid","visible":false}'

## Themes

The window is drawn in one of three palettes, taken from the command line:

    cargo run -p alita -- --theme studio-light

| | |
|---|---|
| Studio Dark | Near black surfaces, a violet accent. The default. |
| Studio Light | The same system on light surfaces. |
| Midnight | Very dark, a cold blue accent, square corners. |

The command line uses the same palettes:

    cargo run -p alita-cli -- render --output picture.png --theme midnight

## Languages

The window is drawn in English or in Chinese, and the language is chosen in
the settings:

    cargo run -p alita -- --lang chinese

| | |
|---|---|
| System | The language of the machine the window runs on. |
| English | English. |
| 中文 | Chinese. |

With the system chosen, the window is in Chinese when the machine says it
speaks Chinese, and in English otherwise.

## What is not here yet

- The words of the engine are in English only. The window speaks English and
  Chinese, but the errors of a command and the messages of the model file
  are said in English whatever the window is drawn in.
- No transparency. A surface that is not fully opaque is drawn as if it
  were. A normal map is read, written and used to draw, but there is no way
  to change one from the app.
- The texture coordinates cannot be edited by hand. They are read from the
  file and written back, and the operations that build new geometry carry
  them over as well as they can, but there is no way to unwrap a mesh.
- The bones are not moved. A file with a skinned mesh is drawn in the pose
  the mesh was made in: the weights are in the file, and nothing applies them
  yet.
- Shared meshes are not shared. A file with two nodes pointing at one mesh
  gives each node its own copy, so editing one does not change the other.
- The edit mode is young. Vertices, edges and faces can be picked, moved and
  extruded, but there is no sliding an edge along a face, no loop selection,
  no proportional editing and no way to add a vertex by hand.
- One material per object, as far as the app is concerned. A file whose mesh
  is made of several pieces keeps all of them, and each piece keeps its own
  material, but there is no way to add a slot or to give a piece another
  material from the app.
- The grid is drawn, not picked. There is no snapping to the grid.
- The canvas has no gizmos yet: nothing to grab and move with the mouse,
  because the mouse does not change the model.

## Working on the code

The rules for changing Alita are in [AGENTS.md](AGENTS.md), and the reasoning
behind the shape of the program is in
[docs/architecture.md](docs/architecture.md).
