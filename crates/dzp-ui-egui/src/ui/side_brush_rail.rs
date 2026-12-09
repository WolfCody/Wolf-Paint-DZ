use eframe::egui::{self, Color32, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use crate::runtime::BrushSettings;

use super::icon::{VectorIcon, icon_button};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailAction {
    ToggleFingerDrawing,
    ResetZoom,
}

#[derive(Debug, Clone, Copy)]
pub struct RailState {
    pub brush_size: f32,
    pub opacity: f32,
    pub zoom: f32,
    pub finger_drawing: bool,
    pub left_side: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RailResult {
    pub size_changed: bool,
    pub opacity_changed: bool,
    pub preview_size: Option<f32>,
    pub action: Option<RailAction>,
}

/// Draws the floating size/opacity rail and returns changes for the editor controller.
pub fn show_side_brush_rail(
    ctx: &egui::Context,
    safe_rect: Rect,
    state: &mut RailState,
) -> RailResult {
    let mut result = RailResult::default();

    // On narrow screens, a vertical rail steals too much canvas width and
    // becomes difficult to reach around the drawing hand. Use a compact
    // two-row control shelf above the bottom dock instead.
    if safe_rect.width() < 720.0 {
        let shelf_width = safe_rect.width().min(340.0);
        let x = safe_rect.center().x - shelf_width * 0.5;
        let y = (safe_rect.bottom() - 92.0).max(safe_rect.top() + 8.0);

        egui::Area::new(egui::Id::new("dzp-side-brush-rail"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y))
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(22, 28, 36, 232))
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(32)))
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(shelf_width - 16.0);
                        ui.horizontal(|ui| {
                            ui.label("Size");
                            let response = ui.add_sized(
                                vec2((shelf_width - 150.0).max(64.0), 40.0),
                                egui::Slider::new(&mut state.brush_size, 1.0..=1000.0)
                                    .logarithmic(true)
                                    .show_value(true),
                            );
                            result.size_changed = response.changed();
                            if response.dragged() {
                                result.preview_size = Some(state.brush_size);
                            }
                            if icon_button(ui, VectorIcon::Finger, state.finger_drawing, true)
                                .clicked()
                            {
                                result.action = Some(RailAction::ToggleFingerDrawing);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Opacity");
                            let response = ui.add_sized(
                                vec2((shelf_width - 150.0).max(64.0), 40.0),
                                egui::Slider::new(&mut state.opacity, 0.0..=1.0)
                                    .show_value(true),
                            );
                            result.opacity_changed = response.changed();
                            if response.dragged() {
                                result.preview_size = Some(state.brush_size);
                            }
                            if (state.zoom - 1.0).abs() > 0.01
                                && ui.small_button("100%").clicked()
                            {
                                result.action = Some(RailAction::ResetZoom);
                            }
                        });
                    });
            });
        return result;
    }

    let x = if state.left_side {
        safe_rect.left() + 6.0
    } else {
        safe_rect.right() - 64.0
    };
    let y = (safe_rect.center().y - 164.0).max(safe_rect.top() + 8.0);

    egui::Area::new(egui::Id::new("dzp-side-brush-rail"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(22, 28, 36, 218))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(28)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label("Size");
                        let (size_response, size_changed) = vertical_brush_slider(
                            ui,
                            &mut state.brush_size,
                            1.0,
                            1000.0,
                            true,
                            Color32::from_rgb(86, 151, 230),
                        );
                        result.size_changed = size_changed;
                        if size_response.dragged() {
                            result.preview_size = Some(state.brush_size);
                        }

                        ui.add_space(8.0);
                        ui.label("Opacity");
                        let (opacity_response, opacity_changed) = vertical_brush_slider(
                            ui,
                            &mut state.opacity,
                            0.0,
                            1.0,
                            false,
                            Color32::from_rgb(86, 151, 230),
                        );
                        result.opacity_changed = opacity_changed;
                        if opacity_response.dragged() {
                            result.preview_size = Some(state.brush_size);
                        }

                        ui.add_space(4.0);
                        if icon_button(ui, VectorIcon::Finger, state.finger_drawing, true).clicked()
                        {
                            result.action = Some(RailAction::ToggleFingerDrawing);
                        }
                        if (state.zoom - 1.0).abs() > 0.01 && ui.small_button("100%").clicked() {
                            result.action = Some(RailAction::ResetZoom);
                        }
                    });
                });
        });
    result
}

/// A vertical drag slider with a 48 dp hit target.
pub fn vertical_brush_slider(
    ui: &mut Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    logarithmic: bool,
    accent: Color32,
) -> (Response, bool) {
    let (rect, mut response) = ui.allocate_exact_size(vec2(48.0, 148.0), Sense::click_and_drag());
    let mut changed = false;
    let mut normalized = value_to_norm(*value, min, max, logarithmic);

    if let Some(pointer) = response.interact_pointer_pos() {
        if response.dragged() || response.clicked() {
            let top = rect.top() + 12.0;
            let bottom = rect.bottom() - 12.0;
            let next = 1.0 - ((pointer.y - top) / (bottom - top)).clamp(0.0, 1.0);
            if (next - normalized).abs() > f32::EPSILON {
                normalized = next;
                *value = norm_to_value(next, min, max, logarithmic);
                changed = true;
                response.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let center = rect.center();
        let top = rect.top() + 12.0;
        let bottom = rect.bottom() - 12.0;
        let track_width = if response.dragged() { 10.0 } else { 7.0 };
        let track = Rect::from_center_size(
            pos2(center.x, (top + bottom) * 0.5),
            vec2(track_width, bottom - top),
        );
        ui.painter()
            .rect_filled(track, track_width * 0.5, Color32::from_black_alpha(130));
        ui.painter().rect_stroke(
            track,
            track_width * 0.5,
            Stroke::new(1.0, Color32::from_white_alpha(40)),
            egui::StrokeKind::Middle,
        );

        let thumb_y = egui::lerp(bottom..=top, normalized);
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(center.x - track_width * 0.5, thumb_y),
                pos2(center.x + track_width * 0.5, bottom),
            ),
            track_width * 0.5,
            accent,
        );
        let radius = if response.dragged() { 11.0 } else { 8.5 };
        ui.painter()
            .circle_filled(pos2(center.x, thumb_y), radius, Color32::WHITE);
        ui.painter().circle_stroke(
            pos2(center.x, thumb_y),
            radius,
            Stroke::new(2.0, Color32::from_black_alpha(160)),
        );
    }

    (response, changed)
}

fn value_to_norm(value: f32, min: f32, max: f32, logarithmic: bool) -> f32 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return 0.0;
    }

    let value = value.clamp(min, max);
    let normalized = if logarithmic && min > 0.0 {
        (value / min).ln() / (max / min).ln()
    } else {
        (value - min) / (max - min)
    };

    if normalized.is_finite() {
        normalized.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn norm_to_value(normalized: f32, min: f32, max: f32, logarithmic: bool) -> f32 {
    if !normalized.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return min;
    }

    let normalized = normalized.clamp(0.0, 1.0);
    if logarithmic && min > 0.0 {
        min * (max / min).powf(normalized)
    } else {
        min + normalized * (max - min)
    }
}

pub fn apply_rail_to_brush(settings: &mut BrushSettings, state: &RailState) {
    settings.size = if state.brush_size.is_finite() {
        state.brush_size.clamp(1.0, 1000.0)
    } else {
        settings.size
    };
    settings.opacity = if state.opacity.is_finite() {
        state.opacity.clamp(0.0, 1.0)
    } else {
        settings.opacity
    };
}

#[cfg(test)]
mod tests {
    use super::{norm_to_value, value_to_norm};

    #[test]
    fn logarithmic_slider_round_trips_midpoint() {
        let normalized = value_to_norm(16.0, 1.0, 256.0, true);
        assert!((normalized - 0.5).abs() < 0.0001);
        assert!((norm_to_value(normalized, 1.0, 256.0, true) - 16.0).abs() < 0.001);
    }

    #[test]
    fn linear_slider_clamps_to_its_range() {
        assert_eq!(norm_to_value(-1.0, 0.0, 1.0, false), 0.0);
        assert_eq!(norm_to_value(2.0, 0.0, 1.0, false), 1.0);
    }

    #[test]
    fn invalid_ranges_and_non_finite_values_are_safe() {
        assert_eq!(value_to_norm(f32::NAN, 1.0, 10.0, false), 0.0);
        assert_eq!(value_to_norm(5.0, 2.0, 2.0, false), 0.0);
        assert_eq!(norm_to_value(0.5, 2.0, 2.0, false), 2.0);
        assert!(value_to_norm(5.0, 1.0, 10.0, false).is_finite());
    }
}
