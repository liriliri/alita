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

#[cfg(test)]
mod tests {
    use super::*;
    use alita_compose::CanvasLine;
    use alita_geom::Vec3;
    use alita_scene::{EditState, ElementSelection, NodeId, default_scene};
    use alita_theme::Theme;

    /// A state to build a canvas against.
    fn state<'a>(
        scene: &'a Scene,
        camera: &'a Camera,
        tokens: &'a Tokens,
        flags: OverlayFlags,
    ) -> CanvasState<'a> {
        CanvasState {
            scene,
            camera,
            viewport: [800, 600],
            selection: &[],
            tokens,
            flags,
            edit: None,
            shading: ShadingMode::Material,
        }
    }

    #[test]
    fn the_grid_step_follows_the_camera() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let near = Camera::orbit(Vec3::new(0.0, 1.0, 2.0), Vec3::ZERO);
        let far = Camera::orbit(Vec3::new(0.0, 100.0, 200.0), Vec3::ZERO);

        let close = grid::grid_step(&state(&scene, &near, &tokens, OverlayFlags::default()));
        let distant = grid::grid_step(&state(&scene, &far, &tokens, OverlayFlags::default()));

        assert!(
            distant > close,
            "the grid did not follow the camera: {close} close by, {distant} far away"
        );
    }

    #[test]
    fn the_grid_is_made_of_whole_steps() {
        // Every line of the grid sits on a multiple of a tenth of the step,
        // the finest distance between two lines. If it did not, the lines
        // would not line up with each other.
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let flags = OverlayFlags::default();
        let state = state(&scene, &camera, &tokens, flags);

        let finest = grid::grid_step(&state) / 10.0;
        let mut canvas = Canvas::new();
        let plan = canvas.build(&state);
        let lines = &plan.pass(Pass::Overlay).lines;

        assert!(!lines.is_empty(), "the grid drew nothing");
        for line in lines {
            for position in [line.start, line.end] {
                for value in [position[0], position[2]] {
                    let steps = value / finest;
                    assert!(
                        (steps - steps.round()).abs() < 1e-3,
                        "a line sits at {value}, which is not a multiple of {finest}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_overlays_draw_in_their_own_passes() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let plan = canvas.build(&state(&scene, &camera, &tokens, OverlayFlags::default()));
        assert!(
            !plan.pass(Pass::Overlay).lines.is_empty(),
            "the grid and the axes are not in the overlay pass"
        );
        assert!(
            plan.pass(Pass::Gizmo).lines.is_empty(),
            "the gizmo pass drew something with nothing selected"
        );
    }

    #[test]
    fn the_selection_is_outlined_where_the_object_is() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let selection = scene.roots().to_vec();
        let mut state = state(&scene, &camera, &tokens, OverlayFlags::default());
        state.selection = &selection;

        let plan = canvas.build(&state);
        let lines = &plan.pass(Pass::Gizmo).lines;
        assert!(!lines.is_empty(), "the selection was not outlined");

        // The outline is of the object, so it sits inside the object's own
        // bounds. The default cube is two units across and centred on the
        // origin.
        for line in lines {
            for position in [line.start, line.end] {
                assert!(
                    position[0].abs() <= 1.5
                        && position[1].abs() <= 1.5
                        && position[2].abs() <= 1.5,
                    "the outline leaves the object: {position:?}"
                );
            }
        }
    }

    #[test]
    fn the_selection_is_outlined_and_not_drawn_as_a_wireframe() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let selection = scene.roots().to_vec();
        let mut state = state(&scene, &camera, &tokens, OverlayFlags::default());
        state.selection = &selection;

        let plan = canvas.build(&state);
        let lines = &plan.pass(Pass::Gizmo).lines;
        assert!(!lines.is_empty(), "the selection was not outlined");

        // The outline of the cube is the six edges around it, so it is
        // shorter than the twelve edges of the cube.
        let cube = scene.roots()[0];
        let mesh = scene
            .node(cube)
            .and_then(|n| n.mesh.as_ref())
            .expect("the cube has a mesh");
        let drawn = lines.len();
        assert!(
            drawn < mesh.edges().len(),
            "the selection was drawn as a wireframe: {drawn} lines for {} edges",
            mesh.edges().len()
        );
    }

    #[test]
    fn the_outline_of_the_selection_follows_the_camera() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let mut canvas = Canvas::new();

        let selection = scene.roots().to_vec();
        let front = Camera::default();
        let mut near = state(&scene, &front, &tokens, OverlayFlags::default());
        near.selection = &selection;
        let first = canvas.build(&near).pass(Pass::Gizmo).lines.clone();

        // The camera moves to another corner of the cube, so the outline
        // is a different set of edges. A cube looks the same from the
        // opposite corner, so the camera has to end up somewhere else.
        let camera = Camera::orbit(Vec3::new(6.0, 5.0, -7.0), Vec3::ZERO);
        let mut far = state(&scene, &camera, &tokens, OverlayFlags::default());
        far.selection = &selection;
        let second = canvas.build(&far).pass(Pass::Gizmo).lines.clone();

        assert!(
            first != second,
            "the outline did not follow the camera"
        );
    }

    #[test]
    fn the_wireframe_shading_leaves_the_outline_to_the_wire() {
        // In the wireframe the wire of the selected object is already in
        // the selection colour, so the outline is not drawn again.
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let selection = scene.roots().to_vec();
        let mut state = state(&scene, &camera, &tokens, OverlayFlags::default());
        state.selection = &selection;
        state.shading = ShadingMode::Wireframe;

        let plan = canvas.build(&state);
        let lines = &plan.pass(Pass::Gizmo).lines;
        // Only the marker at the origin is drawn, and a marker is three
        // lines.
        assert_eq!(lines.len(), 3, "the outline was drawn over the wireframe");
    }

    #[test]
    fn an_overlay_that_is_off_draws_nothing() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let flags = OverlayFlags {
            grid: false,
            axes: false,
            cursor: false,
            selection: false,
            edit: false,
        };
        let mut canvas = Canvas::new();

        let plan = canvas.build(&state(&scene, &camera, &tokens, flags));
        assert_eq!(plan.line_count(), 0, "a switched-off overlay drew something");
    }

    #[test]
    fn a_layer_can_be_added() {
        // The canvas grows by adding a layer, so a new one has to reach the
        // plan without anything else changing.
        struct Marker {
            geometry: PassGeometry,
        }

        impl Layer for Marker {
            fn id(&self) -> &str {
                "marker"
            }

            fn pass(&self) -> Pass {
                Pass::Gizmo
            }

            fn sync(&mut self, _state: &CanvasState<'_>) {
                self.geometry = PassGeometry::default();
                self.geometry.lines.push(CanvasLine {
                    start: [0.0, 0.0, 0.0],
                    end: [1.0, 0.0, 0.0],
                    color: [1.0, 1.0, 1.0, 1.0],
                    width: 1.0,
                });
            }

            fn geometry(&self) -> &PassGeometry {
                &self.geometry
            }
        }

        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();
        canvas.add_layer(Box::new(Marker {
            geometry: PassGeometry::default(),
        }));

        let plan = canvas.build(&state(&scene, &camera, &tokens, OverlayFlags::default()));
        assert!(
            !plan.pass(Pass::Gizmo).lines.is_empty(),
            "the added layer drew nothing"
        );
        assert!(canvas.layer("marker").is_some());
    }

    #[test]
    fn the_outline_is_bolder_than_the_grid() {
        // The outline has to be seen at a glance, so it is drawn wider
        // than the grid it stands in front of.
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let selection = scene.roots().to_vec();
        let mut state = state(&scene, &camera, &tokens, OverlayFlags::default());
        state.selection = &selection;

        let plan = canvas.build(&state);
        let grid = &plan.pass(Pass::Overlay).lines;
        let outline = &plan.pass(Pass::Gizmo).lines;
        assert!(!grid.is_empty(), "the grid drew nothing");
        assert!(!outline.is_empty(), "the selection was not outlined");

        let grid_width = grid.iter().map(|l| l.width).fold(f32::INFINITY, f32::min);
        let outline_width = outline.iter().map(|l| l.width).fold(f32::INFINITY, f32::min);
        assert!(
            outline_width > grid_width,
            "the outline is {outline_width} pixels wide and the grid is {grid_width}"
        );
    }

    #[test]
    fn the_edit_overlay_draws_the_mesh_and_the_selected_vertices() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let mut selection = ElementSelection::new();
        selection.select_vertices(&[0]);
        let edit = EditState {
            node: NodeId(0),
            selection,
        };

        let mut state = state(&scene, &camera, &tokens, OverlayFlags::default());
        state.edit = Some(&edit);

        let plan = canvas.build(&state);
        let gizmo = &plan.pass(Pass::Gizmo).lines;
        assert!(!gizmo.is_empty(), "the edit overlay drew nothing");
        // The wireframe of the mesh and the cross of the vertex.
        assert!(gizmo.len() > 4, "only the vertex cross was drawn");
    }

    #[test]
    fn there_is_no_edit_overlay_outside_edit_mode() {
        let scene = default_scene();
        let tokens = Theme::StudioDark.tokens();
        let camera = Camera::default();
        let mut canvas = Canvas::new();

        let plan = canvas.build(&state(&scene, &camera, &tokens, OverlayFlags::default()));
        assert!(
            plan.pass(Pass::Gizmo).lines.is_empty(),
            "the edit overlay drew something with nothing being edited"
        );
    }
}
