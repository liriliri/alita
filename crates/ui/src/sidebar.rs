//! The sidebar on the right of the window.
//!
//! The sidebar is a column of sections, and each section is a small panel
//! with a title bar. Everything the app knows is in one of them: the
//! scene, the selection, the view, what is being edited and the overlays.
//! They are all shown, because a section that is folded away is a thing
//! that has to be found again before it can be read.
//!
//! The edge of the column can be pulled, so that the sidebar is as wide as
//! the reader wants it. How wide it is is a thing about the window and not
//! about the model, so it is kept in the window and not in the session,
//! and it is not in the history either: there is nothing to undo about a
//! width.

use super::theme::color;
use alita_theme::Tokens;
use egui::{
    Align, Align2, CornerRadius, FontFamily, FontId, Layout, Rangef, Rect, Sense, Stroke, Ui, pos2,
    vec2,
};

/// How wide the column of sections is when the window opens.
pub(super) const COLUMN: f32 = 264.0;

/// The narrowest the column may be.
const COLUMN_MIN: f32 = 200.0;

/// The widest the column may be.
const COLUMN_MAX: f32 = 480.0;

/// How tall the title bar of a section is, in points.
const BAR: f32 = 26.0;

/// How much room there is around the body of a section, in points.
const PAD: i8 = 9;

/// How far two sections stand from each other, in points.
const GAP: f32 = 6.0;

/// How much room there is around the column of sections, in points.
///
/// The cards stand in the middle of the strip of the window, and not
/// against its edges: a card with its border on the edge of the window
/// looks like part of the window rather than a thing on it.
const MARGIN: f32 = 8.0;

/// How wide the strip on the edge of the column that widens it is.
const SPLIT: f32 = 5.0;

/// One section of the sidebar.
pub struct Section<A> {
    /// The name on its title bar.
    pub title: &'static str,
    /// What the section holds.
    pub body: fn(&mut A, &mut Ui),
}

/// Draw the sidebar: the column of sections on the right of the window.
///
/// It says how wide the column is when it is done, because the edge of it
/// can be pulled.
pub fn sidebar<A>(
    ui: &mut Ui,
    width: f32,
    sections: &[Section<A>],
    tokens: &Tokens,
    app: &mut A,
) -> f32 {
    egui::containers::Panel::right("sidebar")
        .resizable(false)
        .exact_size(SPLIT + MARGIN * 2.0 + width)
        .frame(
            egui::Frame::new()
                .fill(color(tokens.background))
                .inner_margin(egui::Margin::ZERO),
        )
        .show(ui, |ui| {
            let rect = ui.max_rect();
            let column = Rect::from_min_max(
                pos2(rect.left() + SPLIT + MARGIN, rect.top() + MARGIN),
                pos2(rect.right() - MARGIN, rect.bottom() - MARGIN),
            );
            let width = splitter(ui, width, rect, tokens);
            column_of_sections(ui, sections, column, tokens, app);
            width
        })
        .inner
}

/// The strip on the edge of the column that widens it.
///
/// The column is measured from the edge of the window, so the strip is
/// pulled to the left to make the column wider.
fn splitter(ui: &mut Ui, width: f32, panel: Rect, tokens: &Tokens) -> f32 {
    let strip = Rect::from_min_max(
        pos2(panel.left(), panel.top()),
        pos2(panel.left() + SPLIT, panel.bottom()),
    );
    let response = ui.interact(
        strip,
        ui.make_persistent_id("sidebar_splitter"),
        Sense::hover().union(Sense::drag()),
    );
    if response.hovered() || response.dragged() {
        // The handle is a line, and not a band of colour: the strip is
        // there to be grabbed, not to be looked at.
        ui.painter().vline(
            strip.center().x,
            Rangef::new(strip.top(), strip.bottom()),
            Stroke::new(2.0, color(tokens.accent)),
        );
    }
    if response.dragged() {
        (width - response.drag_delta().x).clamp(COLUMN_MIN, COLUMN_MAX)
    } else {
        width
    }
}

/// The column of sections.
fn column_of_sections<A>(
    ui: &mut Ui,
    sections: &[Section<A>],
    column: Rect,
    tokens: &Tokens,
    app: &mut A,
) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(column)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (index, section) in sections.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(GAP);
                    }
                    card(ui, section, tokens, app);
                }
            });
        },
    );
}

/// One section: the card, its title bar, and what it holds.
fn card<A>(ui: &mut Ui, section: &Section<A>, tokens: &Tokens, app: &mut A) {
    egui::Frame::new()
        .fill(color(tokens.surface))
        .corner_radius(CornerRadius::same(tokens.radius))
        .stroke(Stroke::new(1.0, color(tokens.border)))
        .inner_margin(egui::Margin::ZERO)
        .show(ui, |ui| {
            title_bar(ui, section.title, tokens);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(PAD, 6))
                .show(ui, |ui| {
                    (section.body)(app, ui);
                });
        });
}

/// The title bar of a section: the name of it.
fn title_bar(ui: &mut Ui, title: &str, tokens: &Tokens) {
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), BAR));
    let painter = ui.painter();
    painter.text(
        pos2(rect.left() + PAD as f32, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(12.0, FontFamily::Proportional),
        color(tokens.text),
    );
    // The line under the bar.
    painter.hline(
        Rangef::new(rect.left(), rect.right()),
        rect.bottom(),
        Stroke::new(1.0, color(tokens.border)),
    );
    ui.allocate_space(vec2(rect.width(), BAR));
}
