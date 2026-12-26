use crate::ui::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, vec2};

use super::icon::{VectorIcon, paint_icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomDockAction {
    OpenBrushLibrary,
    SelectSmudge,
    ToggleEraser,
    ToggleQuickControls,
    ToggleFingerDrawing,
    ResetZoom,
    OpenColorPicker,
    ToggleLayers,
    OpenHelp,
    OpenSettings,
    SaveProject,
    ExportProject,
    OpenProject,
    ExportPng,
    ExportJpeg,
    ExportWebp,
    Gallery,
}

pub struct BottomDockState<'a> {
    pub smudge_active: bool,
    pub eraser_active: bool,
    pub can_switch_tool: bool,
    pub can_manage_project: bool,
    pub brush_panel_open: bool,
    pub quick_panel_open: bool,
    pub brush_size: f32,
    pub color_panel_open: bool,
    pub layers_panel_open: bool,
    pub current_color: Color32,
    pub previous_color: Color32,
    pub active_layer_label: &'a str,
}

const DOCK_MIN_WIDTH: f32 = 44.0;
const DOCK_ITEM_HEIGHT: f32 = 48.0;
const DOCK_GAP: f32 = 2.0;
const DOCK_COUNT: f32 = 6.0;
const PRIMARY_COUNT: f32 = 4.0;

fn dock_cell_width(available: f32) -> f32 {
    ((available - DOCK_GAP * (DOCK_COUNT - 1.0)) / DOCK_COUNT)
        .floor()
        .clamp(DOCK_MIN_WIDTH, 76.0)
}

fn dock_cell(ui: &mut Ui, width: f32, active: bool, enabled: bool) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, DOCK_ITEM_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let visuals = ui.visuals();
    if active && enabled {
        painter.rect_filled(rect.shrink(3.0), 8.0, visuals.selection.bg_fill);
        let marker = Rect::from_center_size(rect.center_top() + vec2(0.0, 1.0), vec2(16.0, 2.0));
        painter.rect_filled(marker, 1.0, visuals.selection.stroke.color);
    } else if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        painter.rect_filled(rect.shrink(3.0), 8.0, visuals.widgets.hovered.bg_fill);
    }
    (
        Rect::from_min_max(rect.min, rect.max - vec2(0., 10.)),
        response,
    )
}
fn caption(ui: &Ui, rect: Rect, text: &str) {
    ui.painter().text(
        rect.center_bottom() - vec2(0., 1.),
        Align2::CENTER_BOTTOM,
        text,
        FontId::proportional(10.),
        ui.visuals().text_color(),
    );
}

fn icon_rect(center: egui::Pos2, size: f32) -> Rect {
    Rect::from_center_size(center, vec2(size, size))
}

fn color_button(ui: &mut Ui, state: &BottomDockState<'_>, width: f32) -> bool {
    let (rect, response) = dock_cell(ui, width, state.color_panel_open, true);
    caption(ui, response.rect, "Color");
    let swatch = icon_rect(rect.center(), 27.0);
    ui.painter().rect_filled(swatch, 6.0, state.current_color);
    ui.painter().rect_stroke(
        swatch,
        6.0,
        Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    let previous = Rect::from_center_size(swatch.right_bottom() - vec2(1.0, 1.0), vec2(11.0, 11.0));
    ui.painter()
        .rect_filled(previous, 3.0, state.previous_color);
    ui.painter().rect_stroke(
        previous,
        3.0,
        Stroke::new(1.0, Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    response
        .on_hover_text("Current color and palette")
        .clicked()
}

fn layers_button(ui: &mut Ui, state: &BottomDockState<'_>, width: f32) -> bool {
    let (rect, response) = dock_cell(ui, width, state.layers_panel_open, true);
    caption(ui, response.rect, "Layers");
    let center = rect.center();
    paint_icon(
        ui.painter(),
        icon_rect(center + vec2(-3.0, 2.0), 24.0),
        VectorIcon::Layers,
        ui.visuals().text_color(),
    );
    let badge = Rect::from_center_size(center + vec2(10.0, -13.0), vec2(25.0, 13.0));
    ui.painter()
        .rect_filled(badge, 4.0, ui.visuals().widgets.inactive.bg_fill);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        state.active_layer_label,
        FontId::proportional(9.0),
        Color32::WHITE,
    );
    response.on_hover_text("Open layer stack").clicked()
}

fn show_primary_actions(
    ui: &mut Ui,
    state: &BottomDockState<'_>,
    actions: &mut Vec<BottomDockAction>,
    width: f32,
) {
    let (rect, response) = dock_cell(ui, width, state.brush_panel_open, true);
    caption(ui, response.rect, "Brushes");
    let color = ui.visuals().text_color();
    paint_icon(
        ui.painter(),
        icon_rect(rect.center() + vec2(-4.0, 0.0), 24.0),
        VectorIcon::Brush,
        color,
    );
    // The short list beside the brush distinguishes presets from tool switching.
    for y in [-7.0, 0.0, 7.0] {
        let start = rect.center() + vec2(8.0, y);
        ui.painter()
            .line_segment([start, start + vec2(8.0, 0.0)], Stroke::new(1.5, color));
    }
    if response
        .on_hover_text("Brush library and presets")
        .clicked()
    {
        actions.push(BottomDockAction::OpenBrushLibrary);
    }

    let (rect, response) = dock_cell(ui, width, state.quick_panel_open, true);
    caption(ui, response.rect, "Size");
    let center = rect.center();
    let pill = Rect::from_center_size(center, vec2(36.0, 27.0));
    ui.painter().rect_stroke(
        pill,
        8.0,
        Stroke::new(1.2, ui.visuals().weak_text_color()),
        egui::StrokeKind::Inside,
    );
    let label = if state.brush_size < 10.0 {
        format!("{:.1}", state.brush_size)
    } else {
        format!("{:.0}", state.brush_size)
    };
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        Color32::WHITE,
    );
    if response
        .on_hover_text("Show or hide brush size and opacity")
        .clicked()
    {
        actions.push(BottomDockAction::ToggleQuickControls);
    }
    if color_button(ui, state, width) {
        actions.push(BottomDockAction::OpenColorPicker);
    }
    if layers_button(ui, state, width) {
        actions.push(BottomDockAction::ToggleLayers);
    }
}

/// One full-size target, with the current tool large and the next tool small.
fn pinned_tool_switch(ui: &mut Ui, state: &BottomDockState<'_>, width: f32) -> bool {
    let (rect, response) = dock_cell(ui, width, true, state.can_switch_tool);
    caption(ui, response.rect, "Switch");
    let (current, next, hint) = if state.eraser_active {
        (
            VectorIcon::Eraser,
            VectorIcon::Brush,
            "Eraser active — tap for brush",
        )
    } else if state.smudge_active {
        (
            VectorIcon::Smudge,
            VectorIcon::Eraser,
            "Smudge active — tap for eraser",
        )
    } else {
        (
            VectorIcon::Brush,
            VectorIcon::Eraser,
            "Brush active — tap for eraser",
        )
    };
    let color = if state.can_switch_tool {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let center = rect.center();
    paint_icon(
        ui.painter(),
        icon_rect(center + vec2(-6.0, -4.0), 23.0),
        current,
        color,
    );
    paint_icon(
        ui.painter(),
        icon_rect(center + vec2(11.0, 9.0), 14.0),
        next,
        color,
    );
    // Draw the swap arrow between the two silhouettes.
    let arrow = center + vec2(8.0, -8.0);
    let stroke = Stroke::new(1.3, color);
    ui.painter()
        .line_segment([arrow, arrow + vec2(7.0, 0.0)], stroke);
    ui.painter()
        .line_segment([arrow + vec2(7.0, 0.0), arrow + vec2(4.0, -3.0)], stroke);
    ui.painter()
        .line_segment([arrow + vec2(7.0, 0.0), arrow + vec2(4.0, 3.0)], stroke);
    response.on_hover_text(hint).clicked() && state.can_switch_tool
}

/// Large text rows use existing editor actions, not placeholder commands.
/// Export formats and native-project operations are grouped to avoid clutter.
fn show_editor_menu(
    ui: &mut Ui,
    state: &BottomDockState<'_>,
    actions: &mut Vec<BottomDockAction>,
    width: f32,
) -> bool {
    ui.allocate_ui_with_layout(
        vec2(width, DOCK_ITEM_HEIGHT),
        egui::Layout::top_down_justified(egui::Align::Center),
        |ui| {
            ui.spacing_mut().interact_size = vec2(width, DOCK_ITEM_HEIGHT);
            ui.spacing_mut().button_padding = vec2(2.0, 2.0);
            let label = egui::RichText::new("Menu")
                .size(11.0)
                .color(Color32::TRANSPARENT);
            let menu = ui.menu_button(label, |ui| {
                ui.set_min_width(210.0);
                ui.spacing_mut().interact_size.y = 48.0;
                for (label, action) in [
                    ("?  How to use", BottomDockAction::OpenHelp),
                    ("Settings", BottomDockAction::OpenSettings),
                ] {
                    if ui
                        .add_sized([210.0, 48.0], egui::Button::new(label))
                        .clicked()
                    {
                        actions.push(action);
                        ui.close();
                    }
                }
                ui.add_enabled_ui(state.can_manage_project, |ui| {
                    ui.menu_button("Save image >", |ui| {
                        ui.spacing_mut().interact_size.y = 48.0;
                        for (label, action) in [
                            ("PNG", BottomDockAction::ExportPng),
                            ("JPEG", BottomDockAction::ExportJpeg),
                            ("WebP", BottomDockAction::ExportWebp),
                        ] {
                            if ui.button(label).clicked() {
                                actions.push(action);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Project (.rpx) >", |ui| {
                        ui.spacing_mut().interact_size.y = 48.0;
                        for (label, action) in [
                            ("Save project", BottomDockAction::SaveProject),
                            ("Save as...", BottomDockAction::ExportProject),
                            ("Open project...", BottomDockAction::OpenProject),
                        ] {
                            if ui.button(label).clicked() {
                                actions.push(action);
                                ui.close();
                            }
                        }
                    });
                });
                ui.separator();
                if ui
                    .add_enabled(
                        state.can_manage_project,
                        egui::Button::new("My gallery").min_size(vec2(210.0, 48.0)),
                    )
                    .clicked()
                {
                    actions.push(BottomDockAction::Gallery);
                    ui.close();
                }
            });
            // The menu owns the entire slot. Draw the dots at its geometric
            // center instead of using a font-dependent ellipsis baseline.
            caption(ui, menu.response.rect, "Menu");
            let center = menu.response.rect.center() - vec2(0., 5.);
            let color = ui.visuals().text_color();
            for offset in [-7.0, 0.0, 7.0] {
                ui.painter()
                    .circle_filled(center + vec2(offset, 0.0), 1.8, color);
            }
            let open = menu.inner.is_some();
            menu.response
                .on_hover_text("Help, settings, save and gallery");
            open
        },
    )
    .inner
}

/// Distribute six thumb targets across normal phone widths. Keep the two
/// corner actions reachable even in a very narrow split-screen viewport.
pub fn show_bottom_dock(ui: &mut Ui, state: BottomDockState<'_>) -> (Vec<BottomDockAction>, bool) {
    let mut actions = Vec::new();
    let mut menu_open = false;
    ui.spacing_mut().item_spacing = vec2(DOCK_GAP, 0.0);
    ui.spacing_mut().interact_size = vec2(DOCK_MIN_WIDTH, DOCK_ITEM_HEIGHT);
    let width = dock_cell_width(ui.available_width());

    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        menu_open = show_editor_menu(ui, &state, &mut actions, width);
        let remaining = ui.available_width().max(1.0);
        ui.allocate_ui_with_layout(
            vec2(remaining, DOCK_ITEM_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if pinned_tool_switch(ui, &state, width) {
                    actions.push(BottomDockAction::ToggleEraser);
                }
                let remaining = ui.available_width().max(1.0);
                let primary_width = width * PRIMARY_COUNT + DOCK_GAP * (PRIMARY_COUNT - 1.0);
                if remaining + 0.1 >= primary_width {
                    show_primary_actions(ui, &state, &mut actions, width);
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("dzp-bottom-paint-tools")
                        .auto_shrink([false, false])
                        .max_width(remaining)
                        .max_height(DOCK_ITEM_HEIGHT)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                show_primary_actions(ui, &state, &mut actions, width);
                            });
                        });
                }
            },
        );
    });

    (actions, menu_open)
}

/// The same controls are available on a sheet when the viewport is too short
/// to reserve shelf space.
pub fn show_quick_brush_controls(
    ui: &mut Ui,
    settings: &mut crate::runtime::BrushSettings,
) -> bool {
    show_inline_brush_controls(ui, settings)
}

/// Keep the two high-frequency controls reachable without opening a modal.
pub fn inline_controls_fit(width: f32, height: f32) -> bool {
    (280.0..600.0).contains(&width) && height >= 560.0
}

const SHELF_ROW_HEIGHT: f32 = 38.0;
const SHELF_STEP_WIDTH: f32 = 44.0;

fn step_button(ui: &mut Ui, symbol: &str, hint: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(SHELF_STEP_WIDTH, SHELF_ROW_HEIGHT), Sense::click());
    let color = ui.style().interact(&response).text_color();
    let fill = if response.hovered() || response.is_pointer_button_down_on() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    ui.painter().circle_filled(rect.center(), 12.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        symbol,
        FontId::proportional(18.0),
        color,
    );
    response.on_hover_text(hint).clicked()
}

/// Small visual controls with wide touch targets and a long native slider.
pub fn show_inline_brush_controls(
    ui: &mut Ui,
    settings: &mut crate::runtime::BrushSettings,
) -> bool {
    let original = (settings.size, settings.opacity);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        ui.spacing_mut().interact_size.y = SHELF_ROW_HEIGHT;
        for (label, value, min, max, logarithmic, step) in [
            (
                "Size",
                &mut settings.size,
                core_brush::MIN_BRUSH_SIZE,
                core_brush::MAX_BRUSH_SIZE,
                true,
                1.1,
            ),
            ("Opacity", &mut settings.opacity, 0.0, 1.0, false, 0.05),
        ] {
            ui.horizontal(|ui| {
                let text = if logarithmic {
                    format!("{:.1} px", *value)
                } else {
                    format!("{:.0}%", *value * 100.0)
                };
                ui.add_sized([58.0, SHELF_ROW_HEIGHT], egui::Label::new(text).truncate());
                let buttons = ui.available_width() >= 154.0;
                if buttons && step_button(ui, "−", &format!("Decrease {label}")) {
                    *value = if logarithmic {
                        *value / step
                    } else {
                        *value - step
                    };
                    *value = value.clamp(min, max);
                }
                let step_slot = if buttons { SHELF_STEP_WIDTH + 2.0 } else { 0.0 };
                ui.spacing_mut().slider_width = (ui.available_width() - step_slot).max(12.0);
                ui.add(
                    egui::Slider::new(value, min..=max)
                        .logarithmic(logarithmic)
                        .show_value(false),
                )
                .on_hover_text(label);
                if buttons && step_button(ui, "+", &format!("Increase {label}")) {
                    *value = if logarithmic {
                        *value * step
                    } else {
                        *value + step
                    };
                    *value = value.clamp(min, max);
                }
            });
        }
    });
    original != (settings.size, settings.opacity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_controls_leave_room_for_canvas_and_hide_in_landscape() {
        assert!(inline_controls_fit(320.0, 640.0));
        assert!(inline_controls_fit(393.0, 780.0));
        assert!(!inline_controls_fit(640.0, 360.0));
        assert!(!inline_controls_fit(320.0, 480.0));
    }

    #[test]
    fn phone_dock_has_six_equal_touch_targets_without_scrolling() {
        for device_width in [280.0, 320.0, 360.0, 393.0, 600.0, 800.0] {
            let available = device_width - 4.0;
            let cell = dock_cell_width(available);
            assert!(cell >= DOCK_MIN_WIDTH);
            assert!(cell * DOCK_COUNT + DOCK_GAP * (DOCK_COUNT - 1.0) <= available + 0.01);
        }
        assert_eq!(dock_cell_width(240.0), DOCK_MIN_WIDTH);
    }
}
