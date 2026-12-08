//! What a canvas frame draws.
//!
//! The scene is drawn by the compose step. The canvas draws the things that
//! sit over it: the floor grid, the world axes, the cursor, the outline
//! around what is selected. Those things are not part of the scene, so they
//! are not part of the render plan either. They have their own plan, their
//! own passes and their own depth rules.
//!
//! The vocabulary lives here, in the crate that turns a scene into something
//! drawable, so the renderer and the canvas can both speak it without either
//! of them depending on the other.

use bytemuck::{Pod, Zeroable};

/// A pass in the order the canvas draws.
///
/// The canvas never writes to the depth buffer. Everything it draws is
/// tested against the depth of the scene, so the things standing in front
/// hide it, and nothing the canvas draws hides anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Solid things, in front of everything else.
    Opaque,
    /// Solid things that let what is behind them show through.
    Transparent,
    /// The things drawn over the scene: the grid, the axes, the cursor.
    Overlay,
    /// The things drawn over everything, for the tools to grab.
    Gizmo,
}

impl Pass {
    /// Every pass, in the order they are drawn.
    pub const ALL: [Pass; 4] = [
        Pass::Opaque,
        Pass::Transparent,
        Pass::Overlay,
        Pass::Gizmo,
    ];

    /// The pass's place in the drawing order.
    pub fn index(self) -> usize {
        match self {
            Pass::Opaque => 0,
            Pass::Transparent => 1,
            Pass::Overlay => 2,
            Pass::Gizmo => 3,
        }
    }

}

/// A vertex of the canvas geometry.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CanvasVertex {
    /// The position in world space.
    pub position: [f32; 3],
    /// The colour, in gamma space.
    ///
    /// The canvas draws lines and marks, not lit surfaces, so its colours are
    /// already the colours of a line on the screen.
    pub color: [f32; 4],
}

/// The geometry of one pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PassGeometry {
    /// The lines, as pairs of vertices.
    pub lines: Vec<CanvasVertex>,
    /// The triangles, as triples of vertices.
    pub triangles: Vec<CanvasVertex>,
}

impl PassGeometry {
    /// Whether the pass has anything to draw.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.triangles.is_empty()
    }
}

/// A whole canvas frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CanvasPlan {
    /// The viewport the canvas was built for, in pixels.
    pub viewport: [u32; 2],
    /// The geometry of each pass, in the order the passes are drawn.
    pub passes: [PassGeometry; 4],
}

impl CanvasPlan {
    /// An empty canvas for a viewport of the given size.
    pub fn new(viewport: [u32; 2]) -> Self {
        Self {
            viewport,
            passes: Default::default(),
        }
    }

    /// The geometry of one pass.
    pub fn pass(&self, pass: Pass) -> &PassGeometry {
        &self.passes[pass.index()]
    }

    /// The geometry of one pass, to add to.
    pub fn pass_mut(&mut self, pass: Pass) -> &mut PassGeometry {
        &mut self.passes[pass.index()]
    }

    /// How many lines the whole canvas draws.
    pub fn line_count(&self) -> usize {
        self.passes.iter().map(|p| p.lines.len() / 2).sum()
    }

    /// How many triangles the whole canvas draws.
    pub fn triangle_count(&self) -> usize {
        self.passes.iter().map(|p| p.triangles.len() / 3).sum()
    }
}

/// Which overlays the canvas draws.
///
/// These are a view of the scene and not a part of it, so they are not in
/// the history and nothing is undone when they change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayFlags {
    /// The floor grid.
    pub grid: bool,
    /// The three world axes.
    pub axes: bool,
    /// The cursor, at the origin.
    pub cursor: bool,
    /// The outline around what is selected.
    pub selection: bool,
    /// The overlay of the edit mode: the mesh being edited and the elements
    /// that are selected.
    pub edit: bool,
}

impl Default for OverlayFlags {
    fn default() -> Self {
        Self {
            grid: true,
            axes: true,
            cursor: true,
            selection: true,
            edit: true,
        }
    }
}

impl OverlayFlags {
    /// The names the commands use for the overlays.
    pub const NAMES: [&'static str; 5] = ["grid", "axes", "cursor", "selection", "edit"];

    /// Whether an overlay is on, by name.
    pub fn get(&self, name: &str) -> Option<bool> {
        match name {
            "grid" => Some(self.grid),
            "axes" => Some(self.axes),
            "cursor" => Some(self.cursor),
            "selection" => Some(self.selection),
            "edit" => Some(self.edit),
            _ => None,
        }
    }

    /// Turn an overlay on or off, by name.
    ///
    /// It says whether the name was one of the overlays.
    pub fn set(&mut self, name: &str, visible: bool) -> bool {
        match name {
            "grid" => self.grid = visible,
            "axes" => self.axes = visible,
            "cursor" => self.cursor = visible,
            "selection" => self.selection = visible,
            "edit" => self.edit = visible,
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passes_are_drawn_in_order() {
        let mut order: Vec<usize> = Pass::ALL.iter().map(|p| p.index()).collect();
        order.sort_unstable();
        assert_eq!(order, vec![0, 1, 2, 3]);
    }

    #[test]
    fn the_plan_keeps_each_pass_apart() {
        let mut plan = CanvasPlan::new([800, 600]);
        let vertex = |x: f32| CanvasVertex {
            position: [x, 0.0, 0.0],
            color: [1.0, 1.0, 1.0, 1.0],
        };

        // A line is two vertices, so a pass holds two of them per line.
        plan.pass_mut(Pass::Overlay).lines.push(vertex(0.0));
        plan.pass_mut(Pass::Overlay).lines.push(vertex(1.0));
        plan.pass_mut(Pass::Gizmo).lines.push(vertex(2.0));
        plan.pass_mut(Pass::Gizmo).lines.push(vertex(3.0));

        assert_eq!(plan.pass(Pass::Overlay).lines.len(), 2);
        assert_eq!(plan.pass(Pass::Gizmo).lines.len(), 2);
        assert!(plan.pass(Pass::Opaque).is_empty());
        assert_eq!(plan.line_count(), 2);
    }

    #[test]
    fn the_overlays_are_named_the_same_way_everywhere() {
        let mut flags = OverlayFlags::default();
        for name in OverlayFlags::NAMES {
            assert_eq!(flags.get(name), Some(true), "{name} is not on to begin with");
            assert!(flags.set(name, false));
            assert_eq!(flags.get(name), Some(false));
        }
        assert_eq!(flags.get("nothing"), None);
        assert!(!flags.set("nothing", false));
    }
}
