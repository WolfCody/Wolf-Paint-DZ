use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::icon::{VectorIcon, icon_button_sized, paint_icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomDockAction {
    OpenBrushLibrary,
    SelectSmudge,
    SelectEraser,
    OpenColorPicker,
    ToggleLayers,
    ResetZoom,
    ImportImage,
    ExportPng,
    ToggleDebugHud,
}

pub struct BottomDockState<'a> {
    pub brush_active: bool,
    pub smudge_active: bool,
    pub eraser_active: bool,
    pub brush_panel_open: bool,
    pub color_panel_open: bool,
    pub layers_panel_open: bool,
    pub current_color: Color32,
    pub previous_color: Color32,
    pub active_layer_label: &'a str,
}

const DOCK_ITEM_WIDTH: f32 = 60.0;
const DOCK_ITEM_HEIGHT: f32 = 64.0;

/// Give every dock entry a compact, fixed cell. The five primary tools fit a
/// 360 dp phone without wrapping; narrower screens scroll instead of shrinking.
fn dock_item(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(DOCK_ITEM_WIDTH, DOCK_ITEM_HEIGHT),
        egui::Layout::top_down(egui::Align::Center),
        add_contents,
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
        clicked = icon_button_sized(ui, icon, active, true, 48.0)
            .on_hover_text(tooltip)
            .clicked();
        ui.label(egui::RichText::new(label).size(10.0));
    });
    clicked
}

fn color_button(ui: &mut Ui, state: &BottomDockState<'_>) -> bool {
    let mut clicked = false;
    dock_item(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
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
                    Stroke::new(2.0, Color32::from_rgb(112, 168, 238)),
                );
            }
        }
        clicked = response
            .on_hover_text("Current color and palette")
            .clicked();
        ui.label(egui::RichText::new("Color").size(10.0));
    });
    clicked
}

fn layers_button(ui: &mut Ui, state: &BottomDockState<'_>) -> bool {
    let mut clicked = false;
    dock_item(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
        if ui.is_rect_visible(rect) {
            paint_icon(
                ui.painter(),
                rect.shrink(12.0),
                VectorIcon::Layers,
                ui.visuals().text_color(),
            );
            let badge = Rect::from_center_size(
                pos2(rect.right() - 7.0, rect.top() + 7.0),
                vec2(26.0, 16.0),
            );
            ui.painter().rect_filled(
                badge,
                5.0,
                if state.layers_panel_open {
                    Color32::from_rgb(83, 139, 221)
                } else {
                    Color32::from_rgb(56, 78, 101)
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
                    Stroke::new(1.5, Color32::from_rgb(112, 168, 238)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        clicked = response.on_hover_text("Open layer stack").clicked();
        ui.label(egui::RichText::new("Layers").size(10.0));
    });
    clicked
}

/// Paint actions shared by the phone scroll dock and the wide-screen toolbar.
/// Passing the action buffer explicitly keeps its mutable borrow scoped to this call.
fn show_primary_actions(
    ui: &mut Ui,
    state: &BottomDockState<'_>,
    actions: &mut Vec<BottomDockAction>,
) {
    ui.add_space(4.0);

    if labeled_icon_button(
        ui,
        VectorIcon::Brush,
        state.brush_active || state.brush_panel_open,
        "Brush",
        "Open the brush library and select a painting brush",
    ) {
        actions.push(BottomDockAction::OpenBrushLibrary);
    }

    if labeled_icon_button(
        ui,
        VectorIcon::Smudge,
        state.smudge_active,
        "Smudge",
        "Switch to the Smudge tool",
    ) {
        actions.push(BottomDockAction::SelectSmudge);
    }

    if labeled_icon_button(
        ui,
        VectorIcon::Eraser,
        state.eraser_active,
        "Eraser",
        "Switch to the eraser",
    ) {
        actions.push(BottomDockAction::SelectEraser);
    }

    if layers_button(ui, state) {
        actions.push(BottomDockAction::ToggleLayers);
    }

    if color_button(ui, state) {
        actions.push(BottomDockAction::OpenColorPicker);
    }

    ui.add_space(4.0);
}

/// Five always-visible painting actions, ordered like a drawing-app tool strip:
/// Brush, Smudge, Eraser, Layers and Color. On small phones the dock scrolls
/// rather than wrapping into a second row or compressing touch targets.
pub fn show_bottom_dock(ui: &mut Ui, state: BottomDockState<'_>) -> Vec<BottomDockAction> {
    let mut actions = Vec::new();
    let phone_layout = ui.available_width() < 600.0;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().item_spacing.y = 0.0;

    if phone_layout {
        egui::ScrollArea::horizontal()
            .id_salt("dzp-phone-primary-tool-dock")
            .auto_shrink([false, false])
            .max_height(DOCK_ITEM_HEIGHT + 2.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| show_primary_actions(ui, &state, &mut actions));
            });
    } else {
        ui.horizontal(|ui| {
            show_primary_actions(ui, &state, &mut actions);
            dock_item(ui, |ui| {
                ui.menu_button("More", |ui| {
                    if ui.button("Reset canvas zoom to 100%").clicked() {
                        actions.push(BottomDockAction::ResetZoom);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Import image").clicked() {
                        actions.push(BottomDockAction::ImportImage);
                        ui.close();
                    }
                    if ui.button("Export PNG").clicked() {
                        actions.push(BottomDockAction::ExportPng);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Toggle debug HUD").clicked() {
                        actions.push(BottomDockAction::ToggleDebugHud);
                        ui.close();
                    }
                });
                ui.label(egui::RichText::new("More").size(10.0));
            });
        });
    }

    actions
}
