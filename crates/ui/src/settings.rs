//! The settings of the window.
//!
//! There is one setting so far: the appearance the window is drawn with.
//! The appearance is not the model, so nothing here changes the file, and
//! there is nothing to undo.
//!
//! The settings stand in the middle of the window with a backdrop over the
//! rest of it, so that the window behind them cannot be used while they
//! are open. They do not move, because a window that moves is a window
//! that is put somewhere, and these are put in the middle.

use super::icons::{self, Icon};
use super::language::Language;
use super::theme::color;
use super::AlitaApp;
use alita_theme::{Appearance, Tokens};
use egui::{Align, Color32, Context, FontId, Layout, Rect, RichText, Sense, Shape, TextStyle, Ui, vec2};

/// How big the button that closes the settings is, in points.
const CLOSE: f32 = 22.0;

/// How big the name of the settings is, in points.
///
/// The name of a window is bigger than the words in it, so that the eye
/// knows what it is looking at before it reads anything.
const TITLE: f32 = 18.0;

/// How tall the row of the name is, in points.
///
/// It is a little taller than the name itself, so that the name has room
/// to stand in.
const TITLE_ROW: f32 = 26.0;

/// How wide the settings are, in points.
///
/// A window that is as narrow as its words looks like a message and not
/// like a window of settings.
const WIDTH: f32 = 280.0;

/// How wide the drop down of the theme is, in points.
const CHOICE: f32 = 150.0;

/// How far the shadow of the settings falls below them, in points.
const SHADOW_DROP: f32 = 5.0;

/// The rings the shadow of the settings is made of.
///
/// A dialog that stands over the window casts a shadow, and the shadow is
/// what says that it is above the window and not part of it. The shadow is
/// drawn as rings of colour, one inside the other, and not as a blurred
/// shape: a frame with a blurred shadow takes the whole dialog with it in
/// this version of egui, and leaves the window bare.
const SHADOW_RINGS: [(f32, u8); 5] = [(6.0, 14), (4.5, 18), (3.0, 22), (1.5, 26), (0.0, 30)];

impl AlitaApp {
    /// Draw the settings, if they are open.
    pub(super) fn settings(&mut self, ctx: &Context) {
        if !self.settings_open {
            return;
        }
        let id = egui::Id::unique("alita.settings");
        let modal = egui::Modal::new(id)
            .frame(egui::Frame::new().inner_margin(egui::Margin::ZERO))
            .show(ctx, |ui| self.settings_panel(ui));
        // A click on the backdrop closes the settings, the way a dialog
        // that asks nothing is closed.
        if modal.backdrop_response.clicked() {
            self.settings_open = false;
        }
    }

    /// The settings themselves, in the dialog they stand in.
    ///
    /// The dialog is drawn in the colours of the palette, so that it
    /// belongs to the window it stands in, and the shadow under it is
    /// painted before it, so that it falls behind it.
    fn settings_panel(&mut self, ui: &mut Ui) {
        let tokens = self.theme.tokens();
        let frame = egui::Frame::new()
            .fill(color(tokens.surface_dialog))
            .corner_radius(egui::CornerRadius::same(tokens.radius_large))
            .stroke(egui::Stroke::new(1.0, color(tokens.border_dialog)))
            .inner_margin(egui::Margin::symmetric(18, 16));

        // The shadow takes a place in the painter before the frame takes
        // one, so that it is painted behind the frame.
        let slot = ui.painter().add(Shape::Noop);
        let mut prepared = frame.begin(ui);
        self.settings_body(&mut prepared.content_ui);
        // The frame is where the content turned out to be, so the shadow
        // can only be drawn now.
        let rect = prepared.frame.widget_rect(prepared.content_ui.min_rect());
        ui.painter().set(slot, shadow(rect, tokens.radius_large as f32));
        prepared.end(ui);
    }

    /// The settings themselves.
    fn settings_body(&mut self, ui: &mut Ui) {
        let tokens = self.theme.tokens();
        let text = self.text;
        ui.set_min_width(WIDTH);

        // The name of the settings at the left of the row, and the button
        // that closes them at the right of it.
        //
        // The row is given its width, so that the button stands at the
        // right of the dialog and the dialog does not grow with the row.
        let galley = ui.painter().layout_no_wrap(
            text.settings.to_string(),
            FontId::proportional(TITLE),
            color(tokens.text),
        );
        let space = (WIDTH - galley.size().x - CLOSE - 16.0).max(0.0);
        ui.allocate_ui_with_layout(
            vec2(WIDTH, TITLE_ROW),
            Layout::right_to_left(Align::Center),
            |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(CLOSE, CLOSE), Sense::hover());
                let id = ui.make_persistent_id("settings_close");
                let close = icons::button_at(ui, rect, id, Icon::Close, true, &tokens);
                if close.clicked() {
                    self.settings_open = false;
                }
                ui.add_space(space);
                ui.label(RichText::new(text.settings).strong().size(TITLE));
            },
        );

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);

        // The appearance of the window: a drop down, because there are
        // three of them and only one of them is in use.
        row(ui, text.theme, &tokens, |ui| {
            egui::ComboBox::from_id_salt("theme")
                .selected_text(text.appearance(self.appearance))
                .width(CHOICE)
                .show_ui(ui, |ui| {
                    for appearance in Appearance::ALL {
                        ui.selectable_value(
                            &mut self.appearance,
                            appearance,
                            text.appearance(appearance),
                        );
                    }
                });
        });

        ui.add_space(8.0);

        // The language of the window: a drop down as well, because there
        // are three of them and only one of them is in use.
        row(ui, text.language, &tokens, |ui| {
            egui::ComboBox::from_id_salt("language")
                .selected_text(text.language(self.language))
                .width(CHOICE)
                .show_ui(ui, |ui| {
                    for language in Language::ALL {
                        ui.selectable_value(
                            &mut self.language,
                            language,
                            text.language(language),
                        );
                    }
                });
        });
    }
}

/// The shadow under the settings.
///
/// The rings are drawn from the largest to the smallest, so that each one
/// is a little darker than the one around it.
fn shadow(rect: Rect, radius: f32) -> Shape {
    let fallen = rect.translate(egui::Vec2::new(0.0, SHADOW_DROP));
    let mut shapes = Vec::new();
    for (grow, alpha) in SHADOW_RINGS {
        shapes.push(Shape::Rect(egui::epaint::RectShape::filled(
            fallen.expand(grow),
            egui::CornerRadius::same((radius + grow) as u8),
            Color32::from_black_alpha(alpha),
        )));
    }
    Shape::Vec(shapes)
}

/// A row of the settings: the name of the setting at the left of it and
/// the choice at the right of it.
///
/// The space between them is worked out from the width of the name, so
/// that the choices of the settings stand in one column.
fn row(ui: &mut Ui, name: &str, tokens: &Tokens, add: impl FnOnce(&mut Ui)) {
    let galley = ui.painter().layout_no_wrap(
        name.to_string(),
        ui.style().text_styles[&TextStyle::Body].clone(),
        color(tokens.text),
    );
    let space = (WIDTH - galley.size().x - CHOICE - 16.0).max(0.0);
    ui.horizontal(|ui| {
        // The name of the setting is quiet, and the choice in it is not:
        // the eye is to go to the choice.
        ui.label(RichText::new(name).weak());
        ui.add_space(space);
        add(ui);
    });
}
