//! The canvas: the 3D view, and the layers drawn over it.
//!
//! L4. The canvas is what the user looks at: the scene, drawn by the
//! renderer, and the layers over it: the floor grid, the world axes, the
//! cursor, the outline around what is selected.
//!
//! Each of those is a layer, and a layer is anything that implements
//! [Layer]. A layer says which pass it draws in, and builds its geometry
//! when the frame is built. Adding a layer is adding a file and one line in
//! [Canvas::new]; nothing else in the program has to change. That is the
//! point of the shape: a canvas that cannot grow is a canvas that will not
//! grow into the thing the app needs.
//!
//! The canvas produces a [CanvasPlan], which is data: the geometry, in the
//! order it is drawn. The renderer draws the plan. Neither of them knows
//! what a grid is.

use alita_compose::{Camera, CanvasPlan, OverlayFlags, Pass, PassGeometry, ShadingMode};
use alita_scene::{EditState, NodeId, Scene};
use alita_theme::Tokens;

pub mod cursor;
pub mod edit;
pub mod grid;
pub mod selection;

/// What a layer sees when it builds its geometry.
pub struct CanvasState<'a> {
    /// The scene being looked at.
    pub scene: &'a Scene,
    /// The camera the view is seen through.
    pub camera: &'a Camera,
    /// The viewport, in pixels.
    pub viewport: [u32; 2],
    /// What is selected.
    pub selection: &'a [NodeId],
    /// The palette the canvas is drawn with.
    pub tokens: &'a Tokens,
    /// Which overlays are on.
    pub flags: OverlayFlags,
    /// The object being edited, and what of it is selected.
    ///
    /// It is set when the session is in edit mode.
    pub edit: Option<&'a EditState>,
    /// How the scene is drawn.
    ///
    /// A layer draws over the scene, so it has to know how the scene is
    /// being drawn: the outline of a selection and the wire of a selected
    /// object say the same thing in two different ways.
    pub shading: ShadingMode,
}

/// One thing drawn over the scene.
pub trait Layer {
    /// The name the commands and the tests use.
    fn id(&self) -> &str;

    /// The pass the layer draws in.
    fn pass(&self) -> Pass;

    /// Whether the layer draws at all this frame.
    fn enabled(&self, _state: &CanvasState<'_>) -> bool {
        true
    }

    /// Build the geometry for this frame.
    fn sync(&mut self, state: &CanvasState<'_>);

    /// The geometry to draw.
    fn geometry(&self) -> &PassGeometry;
}

/// The canvas: the layers, and the plan they build.
pub struct Canvas {
    /// The layers, in the order they were added.
    layers: Vec<Box<dyn Layer>>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    /// A canvas with the usual layers.
    pub fn new() -> Self {
        let mut canvas = Self { layers: Vec::new() };
        canvas.add_layer(Box::new(grid::GridLayer::new()));
        canvas.add_layer(Box::new(grid::AxesLayer::new()));
        canvas.add_layer(Box::new(cursor::CursorLayer::new()));
        canvas.add_layer(Box::new(selection::SelectionLayer::new()));
        canvas.add_layer(Box::new(edit::EditLayer::new()));
        canvas
    }

    /// Add a layer.
    ///
    /// The layer draws after the ones already there.
    pub fn add_layer(&mut self, layer: Box<dyn Layer>) {
        self.layers.push(layer);
    }

    /// A layer, by name.
    pub fn layer(&self, id: &str) -> Option<&dyn Layer> {
        self.layers.iter().find(|l| l.id() == id).map(|l| l.as_ref())
    }

    /// A layer, by name, to change.
    pub fn layer_mut(&mut self, id: &str) -> Option<&mut (dyn Layer + '_)> {
        let layer = self.layers.iter_mut().find(|l| l.id() == id)?;
        Some(layer.as_mut())
    }

    /// How many layers the canvas has.
    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    /// Build the frame.
    ///
    /// A layer that is switched off is not built at all, so an overlay that
    /// is off costs nothing.
    pub fn build(&mut self, state: &CanvasState<'_>) -> CanvasPlan {
        let mut plan = CanvasPlan::new(state.viewport);
        for layer in &mut self.layers {
            if !layer.enabled(state) {
                continue;
            }
            layer.sync(state);
            let geometry = layer.geometry();
            let target = plan.pass_mut(layer.pass());
            target.lines.extend_from_slice(&geometry.lines);
            target.triangles.extend_from_slice(&geometry.triangles);
        }
        plan
    }
}
