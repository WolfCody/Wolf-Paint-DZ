use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::icon::{VectorIcon, icon_button_sized, paint_icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomDockAction {
    OpenBrushLibrary,
    SelectSmudge,
    ToggleEraser,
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
    pub brush_active: bool,
    pub finger_drawing: bool,
    pub smudge_active: bool,
    pub eraser_active: bool,
    pub can_switch_tool: bool,
    pub can_manage_project: bool,
    pub brush_panel_open: bool,
    pub color_panel_open: bool,
    pub layers_panel_open: bool,
    pub current_color: Color32,
    pub previous_color: Color32,
    pub active_layer_label: &'a str,
}

const DOCK_ITEM_WIDTH: f32 = 48.0;
const DOCK_ITEM_HEIGHT: f32 = 62.0;
const SWITCH_WIDTH: f32 = 84.0;
const MENU_WIDTH: f32 = 48.0;

/// Give every dock entry a compact, fixed cell. The four scrolling entries
/// fit beside the pinned switch on most phones.
fn dock_item(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(DOCK_ITEM_WIDTH, DOCK_ITEM_HEIGHT),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.spacing_mut().item_spacing.y = 0.0;
            add_contents(ui);
        },
    );
}

fn dock_label(ui: &mut Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(DOCK_ITEM_WIDTH, 16.0), Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        ui.visuals().text_color(),
    );
}

fn labeled_icon_button(
    ui: &mut Ui,
    icon: VectorIcon,
    active: bool,
    label: &str,
    tooltip: &str,
) -> bool {
    let mut clicked = false;
    dock_item(ui, |ui| {
        clicked = icon_button_sized(ui, icon, active, true, 44.0)
            .on_hover_text(tooltip)
            .clicked();
        dock_label(ui, label);
    });
    clicked
}

fn color_button(ui: &mut Ui, state: &BottomDockState<'_>) -> bool {
    let mut clicked = false;
    dock_item(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let center = rect.center();
            ui.painter()
                .circle_filled(center, 15.0, state.current_color);
            ui.painter()
                .circle_stroke(center, 15.0, Stroke::new(2.0, Color32::WHITE));
            let previous_center = pos2(rect.right() - 7.0, rect.bottom() - 7.0);
            ui.painter()
                .circle_filled(previous_center, 6.0, state.previous_color);
            ui.painter()
                .circle_stroke(previous_center, 6.0, Stroke::new(1.0, Color32::WHITE));
            if state.color_panel_open {
                ui.painter().circle_stroke(
                    center,
                    20.0,
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                );
            }
        }
        clicked = response
            .on_hover_text("Current color and palette")
            .clicked();
        dock_label(ui, "Color");
    });
    clicked
}

fn layers_button(ui: &mut Ui, state: &BottomDockState<'_>) -> bool {
    let mut clicked = false;
    dock_item(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
        if ui.is_rect_visible(rect) {
            paint_icon(
                ui.painter(),
                rect.shrink(12.0),
                VectorIcon::Layers,
                ui.visuals().text_color(),
            );
            let badge = Rect::from_center_size(
                pos2(rect.right() - 10.0, rect.top() + 7.0),
                vec2(22.0, 16.0),
            );
            ui.painter().rect_filled(
                badge,
                5.0,
                if state.layers_panel_open {
                    ui.visuals().selection.bg_fill
                } else {
                    Color32::from_gray(62)
                },
            );
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                state.active_layer_label,
                FontId::proportional(8.0),
                Color32::WHITE,
            );
            if state.layers_panel_open {
                ui.painter().rect_stroke(
                    rect.shrink(1.0),
                    10.0,
                    Stroke::new(1.5, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            }
        }
        clicked = response.on_hover_text("Open layer stack").clicked();
        dock_label(ui, "Layers");
    });
    clicked
}

/// Only implemented tools are shown. Keep the popup's contact ownership
/// separate from the canvas, including the frame on which it closes.
fn show_primary_actions(
    ui: &mut Ui,
    state: &BottomDockState<'_>,
    actions: &mut Vec<BottomDockAction>,
) -> bool {
    let mut menu_open = false;
    dock_item(ui, |ui| {
        ui.spacing_mut().interact_size = vec2(44.0, 56.0);
        ui.spacing_mut().button_padding = vec2(2.0, 2.0);
        let menu = ui.menu_button(egui::RichText::new("Tools").size(12.0), |ui| {
            ui.set_min_width(208.0);
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.label(egui::RichText::new("Tools").strong());
            for (label, action) in [
                ("Smudge", BottomDockAction::SelectSmudge),
                (
                    if state.finger_drawing {
                        "Finger drawing: on"
                    } else {
                        "Finger drawing: off"
                    },
                    BottomDockAction::ToggleFingerDrawing,
                ),
            ] {
                if ui
                    .add_sized([208.0, 44.0], egui::Button::new(label))
                    .clicked()
                {
                    actions.push(action);
                    ui.close();
                }
            }
            if ui
                .add_sized([208.0, 44.0], egui::Button::new("Zoom 100%"))
                .clicked()
            {
                actions.push(BottomDockAction::ResetZoom);
                ui.close();
            }
        });
        menu_open = menu.inner.is_some();
        menu.response.on_hover_text("All painting tools");
    });

    if labeled_icon_button(
        ui,
        VectorIcon::Brush,
        state.brush_active || state.brush_panel_open,
        if state.smudge_active {
            "Smudge"
        } else {
            "Brush"
        },
        "Open the brush library",
    ) {
        actions.push(BottomDockAction::OpenBrushLibrary);
    }
    if color_button(ui, state) {
        actions.push(BottomDockAction::OpenColorPicker);
    }
    if layers_button(ui, state) {
        actions.push(BottomDockAction::ToggleLayers);
    }
    menu_open
}

/// One full-cell toggle with both tools always visible. The highlighted
/// half indicates the current mode, not a separate hit target.
fn pinned_tool_switch(ui: &mut Ui, state: &BottomDockState<'_>) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        vec2(SWITCH_WIDTH, DOCK_ITEM_HEIGHT),
        if state.can_switch_tool {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let visuals = ui.visuals();
        let background = if response.hovered() || response.is_pointer_button_down_on() {
            visuals.widgets.hovered.bg_fill
        } else {
            visuals.widgets.inactive.bg_fill
        };
        painter.rect_filled(rect.shrink(2.0), 10.0, background);

        for (offset, icon, label, active) in [
            (19.0, VectorIcon::Brush, "Brush", !state.eraser_active),
            (65.0, VectorIcon::Eraser, "Eraser", state.eraser_active),
        ] {
            let x = rect.left() + offset;
            let tool_rect = Rect::from_center_size(
                pos2(x, rect.center().y),
                vec2(34.0, DOCK_ITEM_HEIGHT - 8.0),
            );
            if active {
                painter.rect_filled(tool_rect, 7.0, visuals.selection.bg_fill);
                painter.rect_stroke(
                    tool_rect,
                    7.0,
                    Stroke::new(1.0, visuals.selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            }
            let color = if !state.can_switch_tool {
                Color32::from_gray(100)
            } else if active {
                Color32::WHITE
            } else {
                visuals.text_color()
            };
            let icon_rect = Rect::from_center_size(pos2(x, rect.top() + 23.0), vec2(22.0, 22.0));
            paint_icon(painter, icon_rect, icon, color);
            painter.text(
                pos2(x, rect.bottom() - 16.0),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(10.0),
                color,
            );
        }

        let arrow = pos2(rect.center().x, rect.top() + 23.0);
        let color = if state.can_switch_tool {
            visuals.text_color()
        } else {
            Color32::from_gray(100)
        };
        let stroke = Stroke::new(1.3, color);
        painter.line_segment([arrow - vec2(5.0, 0.0), arrow + vec2(5.0, 0.0)], stroke);
        for sign in [-1.0, 1.0] {
            let tip = arrow + vec2(sign * 5.0, 0.0);
            painter.line_segment([tip, tip + vec2(-sign * 3.0, -3.0)], stroke);
            painter.line_segment([tip, tip + vec2(-sign * 3.0, 3.0)], stroke);
        }
    }
    let hint = if state.eraser_active {
        "Eraser active — tap to switch to brush"
    } else {
        "Brush active — tap to switch to eraser"
    };
    response.on_hover_text(hint).clicked() && state.can_switch_tool
}

/// Large text rows use existing editor actions, not placeholder commands.
/// Export formats and native-project operations are grouped to avoid clutter.
fn show_editor_menu(
    ui: &mut Ui,
    state: &BottomDockState<'_>,
    actions: &mut Vec<BottomDockAction>,
) -> bool {
    ui.allocate_ui_with_layout(
        vec2(MENU_WIDTH, DOCK_ITEM_HEIGHT),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.spacing_mut().interact_size = vec2(MENU_WIDTH, 56.0);
            ui.spacing_mut().button_padding = vec2(2.0, 2.0);
            let menu = ui.menu_button(egui::RichText::new("Menu").size(12.0), |ui| {
                ui.set_min_width(210.0);
                ui.spacing_mut().interact_size.y = 44.0;
                for (label, action) in [
                    ("?  How to use", BottomDockAction::OpenHelp),
                    ("Settings", BottomDockAction::OpenSettings),
                ] {
                    if ui
                        .add_sized([210.0, 44.0], egui::Button::new(label))
                        .clicked()
                    {
                        actions.push(action);
                        ui.close();
                    }
                }
                ui.add_enabled_ui(state.can_manage_project, |ui| {
                    ui.menu_button("Save image >", |ui| {
                        ui.spacing_mut().interact_size.y = 44.0;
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
                        ui.spacing_mut().interact_size.y = 44.0;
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
                        egui::Button::new("My gallery").min_size(vec2(210.0, 44.0)),
                    )
                    .clicked()
                {
                    actions.push(BottomDockAction::Gallery);
                    ui.close();
                }
            });
            let open = menu.inner.is_some();
            menu.response
                .on_hover_text("Help, settings, save and gallery");
            open
        },
    )
    .inner
}

/// Keep both corner controls pinned, outside the horizontal scroller.
/// The four drawing tools scroll independently on narrow devices.
pub fn show_bottom_dock(ui: &mut Ui, state: BottomDockState<'_>) -> (Vec<BottomDockAction>, bool) {
    let mut actions = Vec::new();
    let mut menu_open = false;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.spacing_mut().interact_size.y = 0.0;

    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        menu_open = show_editor_menu(ui, &state, &mut actions);
        let width = ui.available_width().max(1.0);
        ui.allocate_ui_with_layout(
            vec2(width, DOCK_ITEM_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if pinned_tool_switch(ui, &state) {
                    actions.push(BottomDockAction::ToggleEraser);
                }
                let remaining = ui.available_width().max(1.0);
                ui.allocate_ui_with_layout(
                    vec2(remaining, DOCK_ITEM_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt("dzp-bottom-paint-tools")
                            .auto_shrink([false, false])
                            .max_width(remaining)
                            .max_height(DOCK_ITEM_HEIGHT + 2.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    menu_open |= show_primary_actions(ui, &state, &mut actions);
                                });
                            });
                    },
                );
            },
        );
    });

    (actions, menu_open)
}

/// Use a stable geometry decision based only on preferences and the safe viewport.
pub fn use_bottom_controls(phone: bool, enabled: bool, size: egui::Vec2) -> bool {
    phone && enabled && size.y >= 420.0 && size.x >= 250.0
}

/// A fixed bottom shelf on phones, so a stroke never needs to cross a floating
/// size rail. Keep the same geometry during drawing and while a drawer opens.
pub fn show_quick_brush_controls(
    ui: &mut Ui,
    settings: &mut crate::runtime::BrushSettings,
) -> bool {
    let mut changed = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        ui.spacing_mut().interact_size.y = 44.0;
        ui.horizontal(|ui| {
            ui.add_sized(
                [70.0, 44.0],
                egui::Label::new(format!("{:.1} px", settings.size)),
            );
            if ui.add_sized([44.0, 44.0], egui::Button::new("-")).clicked() {
                settings.size = (settings.size / 1.1).max(core_brush::MIN_BRUSH_SIZE);
                changed = true;
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 48.0).max(24.0);
            changed |= ui
                .add(
                    egui::Slider::new(
                        &mut settings.size,
                        core_brush::MIN_BRUSH_SIZE..=core_brush::MAX_BRUSH_SIZE,
                    )
                    .logarithmic(true)
                    .show_value(false),
                )
                .on_hover_text("Brush size")
                .changed();
            if ui.add_sized([44.0, 44.0], egui::Button::new("+")).clicked() {
                settings.size = (settings.size * 1.1).min(core_brush::MAX_BRUSH_SIZE);
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.add_sized(
                [70.0, 44.0],
                egui::Label::new(format!("{:.0}%", settings.opacity * 100.0)),
            );
            if ui.add_sized([44.0, 44.0], egui::Button::new("-")).clicked() {
                settings.opacity = (settings.opacity - 0.05).max(0.0);
                changed = true;
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 48.0).max(24.0);
            changed |= ui
                .add(egui::Slider::new(&mut settings.opacity, 0.0..=1.0).show_value(false))
                .on_hover_text("Brush opacity")
                .changed();
            if ui.add_sized([44.0, 44.0], egui::Button::new("+")).clicked() {
                settings.opacity = (settings.opacity + 0.05).min(1.0);
                changed = true;
            }
        });
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_controls_leave_room_on_short_or_narrow_viewports() {
        assert!(use_bottom_controls(true, true, vec2(360.0, 640.0)));
        assert!(use_bottom_controls(true, true, vec2(250.0, 420.0)));
        assert!(!use_bottom_controls(true, true, vec2(360.0, 419.0)));
        assert!(!use_bottom_controls(true, true, vec2(249.0, 640.0)));
        assert!(!use_bottom_controls(false, true, vec2(800.0, 900.0)));
        assert!(!use_bottom_controls(true, false, vec2(360.0, 640.0)));
    }
}
