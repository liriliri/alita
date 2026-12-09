//! The tree of objects, in the panel on the right.
//!
//! The tree is a view of the scene: it shows what the scene holds and
//! nothing else. A row that has children in it has a triangle in front of
//! it, and the triangle opens and closes the rows under it.
//!
//! Opening and closing is a command, `scene.setExpanded`, so that the
//! command line can open the tree as well.

use super::icons::{self, Icon};
use super::theme::color;
use super::AlitaApp;
use alita_scene::NodeId;
use alita_theme::Tokens;
use egui::{Color32, Painter, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2};

/// How far a row is indented for each level of the tree, in points.
const INDENT: f32 = 15.0;

/// How wide the triangle in front of a row is, in points.
const TRIANGLE: f32 = 16.0;

/// How wide the icon in front of a name is, in points.
const ICON: f32 = 17.0;

/// How tall a row of the tree is, in points.
const ROW: f32 = 22.0;

impl AlitaApp {
    /// The tree of objects.
    pub(super) fn scene_tree(&mut self, ui: &mut Ui) {
        let tokens = self.theme.tokens();
        let roots = self.session.scene.roots().to_vec();
        if roots.is_empty() {
            ui.label(RichText::new("The scene is empty.").weak());
            return;
        }
        for root in roots {
            self.tree_row(ui, root, 0, &tokens);
        }
    }

    /// One row of the tree, and the rows under it.
    ///
    /// The row is laid out by hand, so that the indent of a level, the
    /// triangle and the icon all sit where they belong.
    fn tree_row(&mut self, ui: &mut Ui, id: NodeId, depth: usize, tokens: &Tokens) {
        let Some(node) = self.session.scene.node(id) else {
            // The object is gone, so there is no row to draw.
            return;
        };
        let name = node.name.clone();
        let children = node.children.clone();
        let drawable = node.mesh.is_some();
        let visible = node.visible;
        let selected = self.session.selection.contains(&id);
        let open = self.session.is_expanded(id);

        // The row is filled in before it is drawn, so the pointer has to be
        // asked where it is.
        let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW));
        let hovered = ui.rect_contains_pointer(rect);
        if selected {
            ui.painter()
                .rect_filled(rect, tokens.radius_small as f32, color(tokens.accent_soft));
        } else if hovered {
            ui.painter()
                .rect_filled(rect, tokens.radius_small as f32, color(tokens.hover));
        }

        // The ids are made outside the row, so that they are the same from
        // one frame to the next.
        let triangle_id = ui.make_persistent_id(("tree_triangle", id.0));
        let name_id = ui.make_persistent_id(("tree_name", id.0));

        let mut opened = false;
        let mut picked = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            // The indent of the level the row is on.
            let _indent = ui.allocate_space(vec2(depth as f32 * INDENT, ROW));

            // The triangle that opens and closes the row.
            let (_, triangle) = ui.allocate_space(vec2(TRIANGLE, ROW));
            let response = ui.interact(triangle, triangle_id, Sense::click());
            if !children.is_empty() {
                triangle_mark(ui.painter(), triangle, open, color(tokens.text_dim));
            }
            opened = response.clicked();

            // The icon of the kind of object.
            let (_, glyph) = ui.allocate_space(vec2(ICON, ROW));
            let icon = if drawable { Icon::Mesh } else { Icon::Group };
            icons::paint(ui.painter(), glyph, icon, color(tokens.icon));

            // The name of the object.
            let mut text = RichText::new(name.as_str());
            if selected {
                text = text.color(color(tokens.selection));
            } else if !visible {
                text = text.weak();
            }
            ui.add(egui::Label::new(text));
            let _rest = ui.allocate_space(vec2(ui.available_width(), ROW));

            // The rest of the row picks the object, so that the whole of
            // the row is a thing to click on and not only the name.
            let pick = Rect::from_min_max(
                Pos2::new(glyph.left(), rect.top()),
                Pos2::new(rect.right(), rect.bottom()),
            );
            picked = ui.interact(pick, name_id, Sense::click()).clicked();
        });

        if opened {
            let open = !self.session.is_expanded(id);
            self.run_command(
                "scene.setExpanded",
                &serde_json::json!({ "node": id.0, "expanded": open }),
            );
        }
        if picked {
            self.run_command("selection.set", &serde_json::json!({ "node": id.0 }));
        }
        if self.session.is_expanded(id) {
            for child in children {
                self.tree_row(ui, child, depth + 1, tokens);
            }
        }
    }
}

/// The triangle in front of a row.
///
/// It points down when the row is open and to the side when it is closed.
fn triangle_mark(painter: &Painter, rect: Rect, open: bool, ink: Color32) {
    let size = rect.width() * 0.42;
    let centre = rect.center();
    let points = if open {
        vec![
            Pos2::new(centre.x - size * 0.5, centre.y - size * 0.35),
            Pos2::new(centre.x + size * 0.5, centre.y - size * 0.35),
            Pos2::new(centre.x, centre.y + size * 0.45),
        ]
    } else {
        vec![
            Pos2::new(centre.x - size * 0.35, centre.y - size * 0.5),
            Pos2::new(centre.x - size * 0.35, centre.y + size * 0.5),
            Pos2::new(centre.x + size * 0.45, centre.y),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, ink, Stroke::NONE));
}
