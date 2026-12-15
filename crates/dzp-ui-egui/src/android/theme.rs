//! Jack Graphite: neutral surfaces and restrained crimson accents.
use eframe::egui::{self, Color32};

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(21, 21, 23);
pub(super) const SURFACE: Color32 = Color32::from_rgb(32, 32, 35);
pub(super) const TEXT: Color32 = Color32::from_rgb(237, 237, 240);
pub(super) const MUTED: Color32 = Color32::from_rgb(168, 168, 175);
pub(super) const ACCENT: Color32 = Color32::from_rgb(239, 82, 90);

pub(super) fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(14, 14, 16);
    visuals.override_text_color = Some(TEXT);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 43, 47);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(60, 57, 62);
    visuals.widgets.active.bg_fill = Color32::from_rgb(93, 43, 49);
    visuals.selection.bg_fill = Color32::from_rgb(111, 44, 52);
    visuals.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    visuals
}
