//! The shading buttons in the corner of the viewport.
//!
//! They are balls rather than words, the way Blender has them: a ball of
//! wire, a solid ball, and a ball with a material on it. The buttons sit in
//! the top right corner of the viewport, over the picture, because the
//! viewport has no header of its own to put them in.

use alita_compose::ShadingMode;
use alita_theme::Tokens;
use egui::{Color32, Painter, Pos2, Sense, Stroke, Ui, vec2};

use super::theme::color;
use super::AlitaApp;

/// How wide a button is, in points.
const BUTTON: f32 = 22.0;

/// How far the buttons are from the corner of the viewport, in points.
const MARGIN: f32 = 6.0;

/// How far apart the buttons are, in points.
const SPACING: f32 = 2.0;

/// How big the ball in a button is.
const BALL: f32 = 7.0;

/// Where the buttons sit: the top right corner of the viewport.
pub fn corner(viewport: egui::Rect) -> egui::Rect {
    let buttons = ShadingMode::ALL.len() as f32;
    let width = BUTTON * buttons + SPACING * (buttons - 1.0);
    egui::Rect::from_min_size(
        egui::Pos2::new(
            viewport.right() - width - MARGIN,
            viewport.top() + MARGIN,
        ),
        vec2(width, BUTTON),
    )
}

impl AlitaApp {
    /// Say how the scene is to be shaded in the viewport.
    ///
    /// It is a command, so the command line can change the shading too.
    pub fn set_shading(&mut self, mode: ShadingMode) -> bool {
        self.run_command(
            "viewport.setShading",
            &serde_json::json!({ "mode": mode.name() }),
        )
    }
}

/// Draw the buttons in the corner of the viewport, and say which one was
/// clicked.
pub fn buttons(
    ui: &mut Ui,
    viewport: egui::Rect,
    current: ShadingMode,
    tokens: &Tokens,
) -> Option<ShadingMode> {
    let mut clicked = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(corner(viewport))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(SPACING, 0.0);
            for mode in ShadingMode::ALL.into_iter().rev() {
                if button(ui, mode, mode == current, tokens) {
                    clicked = Some(mode);
                }
            }
        },
    );
    clicked
}

/// Draw one button, and say whether it was clicked.
///
/// The mode that is in use is filled in, so it is the one that stands out.
fn button(ui: &mut Ui, mode: ShadingMode, current: bool, tokens: &Tokens) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), Sense::click());
    let painter = ui.painter();

    if current {
        painter.rect_filled(rect, 4.0, color(tokens.accent));
    } else if response.hovered() {
        // A button under the pointer is filled in with the colour of the
        // fields, so it is clear that it can be pressed.
        painter.rect_filled(rect, 4.0, color(tokens.field));
    }

    // The ball is the colour of the text, or the colour that reads on the
    // accent when the button is filled in.
    let ink = if current {
        color(tokens.accent_text())
    } else {
        color(tokens.text)
    };
    let centre = rect.center();
    match mode {
        ShadingMode::Wireframe => wireframe_ball(painter, centre, BALL, ink),
        ShadingMode::Solid => {
            painter.circle_filled(centre, BALL, ink);
        }
        ShadingMode::Material => material_ball(painter, centre, BALL, ink),
    }

    response.clicked()
}

/// A ball of wire: a sphere with the lines of its surface on.
fn wireframe_ball(painter: &Painter, centre: Pos2, radius: f32, ink: Color32) {
    let stroke = Stroke::new(1.0, ink);
    // The rim of the ball.
    painter.circle_stroke(centre, radius, stroke);
    // A meridian and the equator, so the ball looks like a ball.
    painter.add(egui::Shape::line(
        ellipse(centre, radius * 0.42, radius, 16),
        stroke,
    ));
    painter.add(egui::Shape::line(
        ellipse(centre, radius, radius * 0.34, 16),
        stroke,
    ));
}

/// A ball with a material on it: the half that catches the light is
/// lighter than the rest.
fn material_ball(painter: &Painter, centre: Pos2, radius: f32, ink: Color32) {
    painter.circle_filled(centre, radius, shade_of(ink));

    let mut points = vec![centre];
    for step in 0..=12 {
        let angle = std::f32::consts::PI + step as f32 / 12.0 * std::f32::consts::PI;
        points.push(Pos2::new(
            centre.x + radius * angle.cos(),
            centre.y + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::convex_polygon(points, ink, Stroke::NONE));
}

/// The darker half of a ball with a material on it.
///
/// It is a different colour from the ink whatever the ink is, so that the
/// two halves of the ball can always be told apart.
fn shade_of(ink: Color32) -> Color32 {
    if ink.intensity() > 0.5 {
        ink.gamma_multiply(0.55)
    } else {
        ink.lerp_to_gamma(Color32::WHITE, 0.5)
    }
}

/// An ellipse, as a ring of points.
fn ellipse(centre: Pos2, across: f32, up: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|step| {
            let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
            Pos2::new(
                centre.x + across * angle.cos(),
                centre.y + up * angle.sin(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ball_with_a_material_has_two_tones() {
        // The two halves of the ball are told apart, whatever colour the
        // ball is drawn in.
        for ink in [Color32::WHITE, Color32::BLACK, Color32::GRAY] {
            assert_ne!(shade_of(ink), ink, "the two halves are the same colour");
        }
    }

    #[test]
    fn the_buttons_sit_in_the_top_right_corner_of_the_viewport() {
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0));
        let corner = corner(viewport);

        // They are inside the viewport.
        assert!(corner.right() <= viewport.right());
        assert!(corner.bottom() <= viewport.bottom());
        assert!(corner.top() >= viewport.top());

        // At the right, and near the top.
        assert!(
            corner.center().x > viewport.center().x,
            "the buttons are not at the right: {corner:?}"
        );
        assert!(
            corner.center().y < viewport.center().y,
            "the buttons are not at the top: {corner:?}"
        );
    }
}
