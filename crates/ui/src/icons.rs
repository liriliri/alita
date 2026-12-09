//! The icons the window draws, and the buttons that hold them.
//!
//! The icons are drawn by hand, the way the balls of the shading modes are
//! drawn by hand: there is no set of pictures to draw them from, and a
//! glyph that is a handful of lines is worth less than a dependency.
//!
//! Every icon is drawn on a grid of sixteen points across, so a shape can
//! be written as a handful of numbers rather than as a picture of a
//! handful of numbers. Each icon says which box of that grid its
//! artwork fills, and the artwork is moved so that the middle of its box
//! is the middle of the space the icon is drawn in. Every icon then sits
//! in the same place in its button, whatever shape the artwork has.

use alita_theme::Tokens;
use egui::{Color32, Painter, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::theme::color;

/// How big an icon button is, in points.
const BUTTON: f32 = 26.0;

/// How big the glyph of an icon button is, in points.
const GLYPH: f32 = 16.0;

/// How many points across the grid an icon is drawn on.
const GRID: f32 = 16.0;

/// The icons the window draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// A folder: opening a file.
    Open,
    /// A floppy disk: saving a file.
    Save,
    /// A floppy disk and a pencil: saving a file under another name.
    SaveAs,
    /// Four corners: putting the whole model in the view.
    Frame,
    /// A cube: an object that has a shape of its own.
    Mesh,
    /// A folder: an object that holds other objects.
    Group,
}

impl Icon {
    /// The box the artwork of the icon fills, on the grid.
    ///
    /// The boxes are of a size and a place alike, so that the icons in a
    /// row of buttons read as one set.
    fn artwork(self) -> Rect {
        match self {
            Icon::Open | Icon::Group => Rect::from_min_max(pos2(1.5, 2.0), pos2(14.5, 14.0)),
            Icon::Save => Rect::from_min_max(pos2(1.5, 1.5), pos2(14.5, 14.5)),
            Icon::SaveAs => Rect::from_min_max(pos2(0.5, 0.5), pos2(14.8, 11.8)),
            Icon::Frame => Rect::from_min_max(pos2(1.5, 1.5), pos2(14.5, 14.5)),
            Icon::Mesh => Rect::from_min_max(pos2(2.5, 2.0), pos2(13.5, 14.0)),
        }
    }
}

/// Draw an icon in a square.
///
/// The square is the box the icon is drawn in, and the icon is drawn to
/// fill it. The weight of the line comes from the size of the square, so
/// that a small icon is drawn with a small line.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, ink: Color32) {
    let grid = Grid::new(rect, icon.artwork());
    let stroke = Stroke::new(rect.width() * 0.085, ink);
    match icon {
        Icon::Open | Icon::Group => folder(painter, &grid, stroke),
        Icon::Save => save(painter, &grid, stroke),
        Icon::SaveAs => save_as(painter, &grid, stroke, ink),
        Icon::Frame => frame(painter, &grid, stroke),
        Icon::Mesh => mesh(painter, &grid, stroke),
    }
}

/// Draw a button with an icon in it, and say whether it was clicked.
///
/// The button is a square with rounded corners. It is filled in when the
/// pointer is over it, so that it is clear that it can be pressed. A
/// button that cannot be pressed is dimmed and does not answer a click.
pub fn button(ui: &mut Ui, icon: Icon, enabled: bool, tokens: &Tokens) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), sense);
    let painter = ui.painter();

    if enabled {
        if response.is_pointer_button_down_on() {
            painter.rect_filled(rect, tokens.radius as f32, color(tokens.pressed));
        } else if response.hovered() {
            painter.rect_filled(rect, tokens.radius as f32, color(tokens.hover));
        }
    }

    let ink = if enabled {
        color(tokens.icon)
    } else {
        color(tokens.text_dim)
    };
    let glyph = Rect::from_center_size(rect.center(), vec2(GLYPH, GLYPH));
    paint(painter, glyph, icon, ink);

    response
}

/// A folder, with its tab at the top left.
fn folder(painter: &Painter, grid: &Grid, stroke: Stroke) {
    grid.shape(
        painter,
        &[
            (1.5, 14.0),
            (1.5, 2.0),
            (5.5, 2.0),
            (7.0, 3.5),
            (14.5, 3.5),
            (14.5, 14.0),
        ],
        stroke,
    );
}

/// A floppy disk: a square with a shutter at the top and a label below.
fn save(painter: &Painter, grid: &Grid, stroke: Stroke) {
    grid.shape(
        painter,
        &[(1.5, 1.5), (14.5, 1.5), (14.5, 14.5), (1.5, 14.5)],
        stroke,
    );
    // The shutter, where the disk is read.
    grid.shape(
        painter,
        &[(4.5, 1.5), (11.5, 1.5), (11.5, 6.0), (4.5, 6.0)],
        stroke,
    );
    // The label, where the name of the file is written.
    grid.shape(
        painter,
        &[(4.0, 9.0), (12.0, 9.0), (12.0, 14.5), (4.0, 14.5)],
        stroke,
    );
}

/// A floppy disk with a pencil across it: saving under another name.
fn save_as(painter: &Painter, grid: &Grid, stroke: Stroke, ink: Color32) {
    // The disk, in the top left, so that the pencil has room for itself.
    grid.shape(
        painter,
        &[(0.5, 0.5), (11.5, 0.5), (11.5, 11.5), (0.5, 11.5)],
        stroke,
    );
    grid.shape(
        painter,
        &[(3.5, 0.5), (7.5, 0.5), (7.5, 4.0), (3.5, 4.0)],
        stroke,
    );

    // The pencil: a thick line for the body, and a point for the tip.
    grid.line(
        painter,
        (14.8, 6.2),
        (10.4, 10.6),
        Stroke::new(stroke.width * 1.7, ink),
    );
    grid.filled(painter, &[(11.0, 11.2), (9.8, 10.0), (9.27, 11.73)], ink);
}

/// Four corners: putting the whole model in the view.
fn frame(painter: &Painter, grid: &Grid, stroke: Stroke) {
    let arm = 4.0;
    for (x, y, dx, dy) in [
        (1.5, 1.5, 1.0, 1.0),
        (14.5, 1.5, -1.0, 1.0),
        (14.5, 14.5, -1.0, -1.0),
        (1.5, 14.5, 1.0, -1.0),
    ] {
        grid.line(painter, (x, y), (x + arm * dx, y), stroke);
        grid.line(painter, (x, y), (x, y + arm * dy), stroke);
    }
}

/// A cube: an object that has a shape of its own.
fn mesh(painter: &Painter, grid: &Grid, stroke: Stroke) {
    grid.shape(
        painter,
        &[
            (8.0, 2.0),
            (13.5, 8.0),
            (13.5, 11.0),
            (8.0, 14.0),
            (2.5, 11.0),
            (2.5, 8.0),
        ],
        stroke,
    );
    // The three edges that meet at the front corner of the cube.
    grid.line(painter, (2.5, 8.0), (13.5, 8.0), stroke);
    grid.line(painter, (8.0, 8.0), (8.0, 14.0), stroke);
}

/// The grid an icon is drawn on.
///
/// The grid is sixteen points across and sixteen down, and a shape on it
/// is written as points between zero and sixteen.
struct Grid {
    /// The box the icon is drawn in.
    rect: Rect,
    /// How far the artwork is moved, in grid points.
    offset: egui::Vec2,
}

impl Grid {
    /// The grid of a box, for artwork that fills the given box of it.
    ///
    /// The artwork is moved so that the middle of its own box is the
    /// middle of the space the icon is drawn in.
    fn new(rect: Rect, artwork: Rect) -> Self {
        let centre = artwork.center();
        Self {
            rect,
            offset: vec2(GRID / 2.0 - centre.x, GRID / 2.0 - centre.y),
        }
    }

    /// A point of the grid.
    fn point(&self, x: f32, y: f32) -> egui::Pos2 {
        let x = (x + self.offset.x) / GRID;
        let y = (y + self.offset.y) / GRID;
        egui::Pos2::new(
            self.rect.left() + x * self.rect.width(),
            self.rect.top() + y * self.rect.height(),
        )
    }

    /// A line of the grid.
    fn line(&self, painter: &Painter, from: (f32, f32), to: (f32, f32), stroke: Stroke) {
        painter.line_segment([self.point(from.0, from.1), self.point(to.0, to.1)], stroke);
    }

    /// A closed shape of the grid, drawn as a line.
    fn shape(&self, painter: &Painter, points: &[(f32, f32)], stroke: Stroke) {
        let points: Vec<egui::Pos2> = points.iter().map(|p| self.point(p.0, p.1)).collect();
        painter.add(egui::Shape::closed_line(points, stroke));
    }

    /// A closed shape of the grid, filled in.
    fn filled(&self, painter: &Painter, points: &[(f32, f32)], fill: Color32) {
        let points: Vec<egui::Pos2> = points.iter().map(|p| self.point(p.0, p.1)).collect();
        painter.add(egui::Shape::convex_polygon(points, fill, Stroke::NONE));
    }
}
