//! Turning a palette into the styles egui draws with.
//!
//! The palette itself lives in the theme crate, which knows nothing about
//! egui. This module is the one place that knows both: it reads the tokens
//! and writes them into egui's visuals and styles.
//!
//! Every widget in the app takes its colours from here, so a theme change
//! reaches the whole window at once.

use alita_theme::{Rgb, Theme};
use egui::style::WidgetVisuals;
use egui::{Color32, Context, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

/// Apply a theme to the context.
///
/// Both of egui's styles are set to the same thing, so the theme wins
/// whatever egui thinks the system preference is.
pub fn apply(ctx: &Context, theme: Theme) {
    let t = theme.tokens();

    let mut visuals = if theme.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    // The text and the surfaces.
    visuals.override_text_color = Some(color(t.text));
    visuals.weak_text_color = Some(color(t.text_dim));
    visuals.hyperlink_color = color(t.accent);
    visuals.warn_fg_color = color(t.warning);
    visuals.error_fg_color = color(t.error);
    visuals.panel_fill = color(t.surface);
    visuals.window_fill = color(t.surface_raised);
    visuals.window_stroke = Stroke::new(1.0, color(t.border));
    visuals.window_corner_radius = CornerRadius::same(t.radius_large);
    visuals.menu_corner_radius = CornerRadius::same(t.radius);
    visuals.faint_bg_color = color(t.border);
    visuals.extreme_bg_color = color(t.field);
    visuals.text_edit_bg_color = Some(color(t.field));

    // The selection: the accent behind the text, and the text on the accent.
    visuals.selection.bg_fill = color(t.accent);
    visuals.selection.stroke = Stroke::new(1.0, color(t.accent_text()));

    visuals.button_frame = true;
    visuals.slider_trailing_fill = true;

    // The widgets, one style per state.
    let radius = CornerRadius::same(t.radius);
    let small = CornerRadius::same(t.radius_small);

    visuals.widgets.noninteractive = WidgetVisuals {
        bg_fill: color(t.surface),
        weak_bg_fill: color(t.surface),
        bg_stroke: Stroke::new(1.0, color(t.border)),
        corner_radius: small,
        fg_stroke: Stroke::new(1.0, color(t.text)),
        expansion: 0.0,
    };
    visuals.widgets.inactive = WidgetVisuals {
        bg_fill: color(t.field),
        weak_bg_fill: color(t.surface_raised),
        bg_stroke: Stroke::new(1.0, color(t.border)),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, color(t.text)),
        expansion: 0.0,
    };
    visuals.widgets.hovered = WidgetVisuals {
        bg_fill: color(t.field),
        weak_bg_fill: color(t.surface_raised.mix(t.accent, 0.16)),
        bg_stroke: Stroke::new(1.0, color(t.accent)),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, color(t.text)),
        expansion: 0.0,
    };
    visuals.widgets.active = WidgetVisuals {
        bg_fill: color(t.field),
        weak_bg_fill: color(t.accent),
        bg_stroke: Stroke::new(1.0, color(t.accent)),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, color(t.accent_text())),
        expansion: 0.0,
    };
    visuals.widgets.open = visuals.widgets.hovered;

    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
    ctx.set_theme(if theme.is_dark() {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });

    // The text sizes and the spacing. The panels are narrow, so the body
    // text is a little smaller than egui's default.
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(16.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        );
        style.spacing.item_spacing = egui::vec2(6.0, 5.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.indent = 16.0;
    });
}

/// The colour egui draws with.
pub(crate) fn color(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_paints_the_panels_in_its_own_colour() {
        let ctx = Context::default();
        apply(&ctx, Theme::StudioDark);
        let dark = ctx.style_of(egui::Theme::Dark).visuals.panel_fill;

        apply(&ctx, Theme::StudioLight);
        let light = ctx.style_of(egui::Theme::Dark).visuals.panel_fill;

        assert_ne!(dark, light, "the two themes paint the panels the same");
    }

    #[test]
    fn a_theme_reaches_both_of_egui_styles() {
        let ctx = Context::default();
        apply(&ctx, Theme::Midnight);
        let dark = ctx.style_of(egui::Theme::Dark).visuals.panel_fill;
        let light = ctx.style_of(egui::Theme::Light).visuals.panel_fill;
        assert_eq!(dark, light, "the theme only reached one of the two styles");
    }

    #[test]
    fn a_dark_theme_makes_egui_dark() {
        let ctx = Context::default();
        apply(&ctx, Theme::StudioDark);
        assert_eq!(ctx.theme(), egui::Theme::Dark);

        apply(&ctx, Theme::StudioLight);
        assert_eq!(ctx.theme(), egui::Theme::Light);
    }

    #[test]
    fn the_accent_reaches_the_selection() {
        let ctx = Context::default();
        apply(&ctx, Theme::StudioDark);
        let accent = Theme::StudioDark.tokens().accent;
        let visuals = &ctx.style_of(egui::Theme::Dark).visuals;
        assert_eq!(visuals.selection.bg_fill, Color32::from_rgb(accent.r, accent.g, accent.b));
    }
}
