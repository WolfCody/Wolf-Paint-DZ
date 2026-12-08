use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::icon::{VectorIcon, icon_button_sized, paint_icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomDockAction {
    ToolTap,
    OpenColorPicker,
    ToggleEyedropper,
    ToggleLayers,
    OpenBrushSettings,
    ResetZoom,
    ImportImage,
    ExportPng,
    ToggleDebugHud,
}

pub struct BottomDockState<'a> {
    pub eraser_active: bool,
    pub eyedropper_active: bool,
    pub current_color: Color32,
    pub previous_color: Color32,
    pub active_layer_label: &'a str,
}

/// Canvas-first bottom dock. High-frequency controls use at least 48 dp targets.
pub fn show_bottom_dock(ui: &mut Ui, state: BottomDockState<'_>) -> Vec<BottomDockAction> {
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let tool = if state.eraser_active {
            VectorIcon::Eraser
        } else {
            VectorIcon::Brush
        };
        if icon_button_sized(ui, tool, true, true, 52.0)
            .on_hover_text("Tap to switch tool · double-tap for brush library")
            .clicked()
        {
            actions.push(BottomDockAction::ToolTap);
        }

        let (color_rect, color_response) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::click());
        if ui.is_rect_visible(color_rect) {
            let center = color_rect.center();
            ui.painter()
                .circle_filled(center, 17.0, state.current_color);
            ui.painter()
                .circle_stroke(center, 17.0, Stroke::new(2.0, Color32::WHITE));
            let previous_center = pos2(color_rect.right() - 8.0, color_rect.bottom() - 8.0);
            ui.painter()
                .circle_filled(previous_center, 7.0, state.previous_color);
            ui.painter()
                .circle_stroke(previous_center, 7.0, Stroke::new(1.0, Color32::WHITE));
        }
        if color_response
            .on_hover_text("Current and previous color")
            .clicked()
        {
            actions.push(BottomDockAction::OpenColorPicker);
        }

        let (layers_rect, layers_response) =
            ui.allocate_exact_size(vec2(64.0, 52.0), Sense::click());
        if ui.is_rect_visible(layers_rect) {
            paint_icon(
                ui.painter(),
                layers_rect.shrink(13.0),
                VectorIcon::Layers,
                ui.visuals().text_color(),
            );
            let badge = Rect::from_center_size(
                pos2(layers_rect.right() - 10.0, layers_rect.top() + 10.0),
                vec2(28.0, 18.0),
            );
            ui.painter()
                .rect_filled(badge, 6.0, Color32::from_rgb(56, 114, 224));
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                state.active_layer_label,
                FontId::proportional(9.0),
                Color32::WHITE,
            );
        }
        if layers_response.on_hover_text("Layers").clicked() {
            actions.push(BottomDockAction::ToggleLayers);
        }

        ui.menu_button("More", |ui| {
            if ui
                .selectable_label(state.eyedropper_active, "Eyedropper · tap canvas")
                .clicked()
            {
                actions.push(BottomDockAction::ToggleEyedropper);
                ui.close();
            }
            if ui.button("Brush settings").clicked() {
                actions.push(BottomDockAction::OpenBrushSettings);
                ui.close();
            }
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
    });
    actions
}
