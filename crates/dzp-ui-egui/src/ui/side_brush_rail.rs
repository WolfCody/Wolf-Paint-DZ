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

#[derive(Clone, Copy)]
struct RailDragState {
    start_position: egui::Pos2,
    start_pointer: egui::Pos2,
}

const PHONE_SHELF_HEIGHT: f32 = 164.0;
const PHONE_SHELF_GAP: f32 = 8.0;

fn default_phone_shelf_position(safe_rect: Rect, width: f32, left_side: bool) -> egui::Pos2 {
    let x = if left_side {
        safe_rect.left() + PHONE_SHELF_GAP
    } else {
        safe_rect.right() - width - PHONE_SHELF_GAP
    };
    let y = (safe_rect.bottom() - PHONE_SHELF_HEIGHT - PHONE_SHELF_GAP)
        .max(safe_rect.top() + PHONE_SHELF_GAP);
    pos2(x, y)
}

fn clamp_rail_position(position: egui::Pos2, panel_rect: Rect, safe_rect: Rect) -> egui::Pos2 {
    pos2(
        position.x.clamp(
            safe_rect.left(),
            (safe_rect.right() - panel_rect.width()).max(safe_rect.left()),
        ),
        position.y.clamp(
            safe_rect.top(),
            (safe_rect.bottom() - panel_rect.height()).max(safe_rect.top()),
        ),
    )
}

fn update_rail_drag(ctx: &egui::Context, position: &mut egui::Pos2, response: &Response) {
    let drag_id = egui::Id::new("dzp-side-brush-rail-drag");
    if response.drag_started() {
        if let Some(pointer) = response.interact_pointer_pos() {
            ctx.data_mut(|data| {
                data.insert_temp(
                    drag_id,
                    RailDragState {
                        start_position: *position,
                        start_pointer: pointer,
                    },
                )
            });
        }
    }
    if response.dragged() {
        if let (Some(pointer), Some(state)) = (
            response.interact_pointer_pos(),
            ctx.data(|data| data.get_temp::<RailDragState>(drag_id)),
        ) {
            *position = state.start_position + (pointer - state.start_pointer);
        }
    }
    if !response.is_pointer_button_down_on() {
        ctx.data_mut(|data| data.remove::<RailDragState>(drag_id));
    }
}

/// Resets the movable phone Size/Opacity shelf to its default position and expanded state.
pub fn reset_rail_position(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        data.remove::<egui::Pos2>(egui::Id::new("dzp-side-brush-rail-position"));
        data.remove::<bool>(egui::Id::new("dzp-side-brush-rail-collapsed"));
        data.remove::<RailDragState>(egui::Id::new("dzp-side-brush-rail-drag"));
    });
}

/// Draws the Size/Opacity controls as a movable shelf on phones and a movable sidebar on tablets.
pub fn show_side_brush_rail(
    ctx: &egui::Context,
    safe_rect: Rect,
    state: &mut RailState,
) -> RailResult {
    let mut result = RailResult::default();

    // A compact two-row shelf is easier to reach on a phone, but it must remain
    // above the bottom tool dock and must not be pinned there after every frame.
    if safe_rect.width() < 720.0 {
        let shelf_width = (safe_rect.width() - 16.0).clamp(180.0, 340.0);
        let position_id = egui::Id::new("dzp-side-brush-rail-position");
        let collapsed_id = egui::Id::new("dzp-side-brush-rail-collapsed");
        let default_position = default_phone_shelf_position(safe_rect, shelf_width, state.left_side);
        let mut position = ctx
            .data(|data| data.get_temp::<egui::Pos2>(position_id))
            .unwrap_or(default_position);
        let mut collapsed = ctx
            .data(|data| data.get_temp::<bool>(collapsed_id))
            .unwrap_or(false);

        let area = egui::Area::new(egui::Id::new("dzp-side-brush-rail"))
            .order(egui::Order::Foreground)
            .fixed_pos(position)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(22, 28, 36, 244))
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(40)))
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(shelf_width - 16.0);
                        let mut toggle_collapsed = false;
                        ui.horizontal(|ui| {
                            let handle = ui
                                .add_sized(
                                    vec2(44.0, 44.0),
                                    egui::Label::new("⠿").sense(Sense::drag()),
                                )
                                .on_hover_text("Drag to move Size/Opacity controls");
                            update_rail_drag(ctx, &mut position, &handle);
                            ui.label("Brush controls");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let label = if collapsed { "▾" } else { "—" };
                                    if ui
                                        .add_sized(vec2(44.0, 44.0), egui::Button::new(label))
                                        .on_hover_text(if collapsed {
                                            "Expand controls"
                                        } else {
                                            "Collapse controls"
                                        })
                                        .clicked()
                                    {
                                        toggle_collapsed = true;
                                    }
                                },
                            );
                        });

                        if toggle_collapsed {
                            collapsed = !collapsed;
                        }

                        if !collapsed {
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label("Size");
                                let response = ui.add_sized(
                                    vec2((shelf_width - 150.0).max(56.0), 44.0),
                                    egui::Slider::new(&mut state.brush_size, 1.0..=1000.0)
                                        .logarithmic(true)
                                        .show_value(true),
                                );
                                result.size_changed = response.changed();
                                if response.dragged() {
                                    result.preview_size = Some(state.brush_size);
                                }
                                if icon_button(
                                    ui,
                                    VectorIcon::Finger,
                                    state.finger_drawing,
                                    true,
                                )
                                .on_hover_text("Toggle finger drawing")
                                .clicked()
                                {
                                    result.action = Some(RailAction::ToggleFingerDrawing);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Opacity");
                                let response = ui.add_sized(
                                    vec2((shelf_width - 150.0).max(56.0), 44.0),
                                    egui::Slider::new(&mut state.opacity, 0.0..=1.0)
                                        .show_value(true),
                                );
                                result.opacity_changed = response.changed();
                                if response.dragged() {
                                    result.preview_size = Some(state.brush_size);
                                }
                                if (state.zoom - 1.0).abs() > 0.01
                                    && ui.button("100%").clicked()
                                {
                                    result.action = Some(RailAction::ResetZoom);
                                }
                            });
                        }
                    })
                    .response
                    .rect
            });

        let panel_rect = area.inner;
        position = clamp_rail_position(position, panel_rect, safe_rect);
        ctx.data_mut(|data| {
            data.insert_temp(position_id, position);
            data.insert_temp(collapsed_id, collapsed);
        });
        return result;
    }

    let width = 64.0;
    let height = 376.0;
    let position_id = egui::Id::new("dzp-side-brush-rail-position");
    let default_x = if state.left_side {
        safe_rect.left() + 6.0
    } else {
        safe_rect.right() - width - 6.0
    };
    let default_position = pos2(default_x, (safe_rect.center().y - height * 0.5).max(safe_rect.top() + 8.0));
    let mut position = ctx
        .data(|data| data.get_temp::<egui::Pos2>(position_id))
        .unwrap_or(default_position);
    let mut collapsed = ctx
        .data(|data| data.get_temp::<bool>(egui::Id::new("dzp-side-brush-rail-collapsed")))
        .unwrap_or(false);

    let area = egui::Area::new(egui::Id::new("dzp-side-brush-rail"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(22, 28, 36, 232))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(32)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let handle = ui
                        .add_sized(
                            vec2(48.0, 44.0),
                            egui::Label::new("⠿").sense(Sense::drag()),
                        )
                        .on_hover_text("Drag to move Size/Opacity controls");
                    update_rail_drag(ctx, &mut position, &handle);
                    if ui
                        .add_sized(
                            vec2(48.0, 40.0),
                            egui::Button::new(if collapsed { "▾" } else { "—" }),
                        )
                        .clicked()
                    {
                        collapsed = !collapsed;
                    }

                    if !collapsed {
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
                            if icon_button(ui, VectorIcon::Finger, state.finger_drawing, true)
                                .clicked()
                            {
                                result.action = Some(RailAction::ToggleFingerDrawing);
                            }
                            if (state.zoom - 1.0).abs() > 0.01 && ui.small_button("100%").clicked()
                            {
                                result.action = Some(RailAction::ResetZoom);
                            }
                        });
                    }
                })
                .response
                .rect
        });

    position = clamp_rail_position(position, area.inner, safe_rect);
    ctx.data_mut(|data| {
        data.insert_temp(position_id, position);
        data.insert_temp(egui::Id::new("dzp-side-brush-rail-collapsed"), collapsed);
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


#[cfg(test)]
mod movable_rail_tests {
    use super::{PHONE_SHELF_GAP, PHONE_SHELF_HEIGHT, clamp_rail_position, default_phone_shelf_position};
    use eframe::egui::{Rect, pos2, vec2};

    #[test]
    fn default_phone_shelf_stays_clear_of_the_reserved_bottom_dock() {
        let safe_rect = Rect::from_min_size(pos2(0.0, 64.0), vec2(460.0, 820.0));
        let position = default_phone_shelf_position(safe_rect, 340.0, true);
        let estimated_bottom = position.y + PHONE_SHELF_HEIGHT;
        assert!(position.x >= safe_rect.left());
        assert!(position.y >= safe_rect.top());
        assert!(estimated_bottom <= safe_rect.bottom() - PHONE_SHELF_GAP);
    }

    #[test]
    fn moved_shelf_is_clamped_inside_the_safe_area() {
        let safe_rect = Rect::from_min_size(pos2(8.0, 52.0), vec2(440.0, 820.0));
        let oversized_rect = Rect::from_min_size(pos2(900.0, -200.0), vec2(340.0, 164.0));
        let position = clamp_rail_position(pos2(900.0, -200.0), oversized_rect, safe_rect);
        assert_eq!(position, pos2(108.0, 52.0));
    }
}
