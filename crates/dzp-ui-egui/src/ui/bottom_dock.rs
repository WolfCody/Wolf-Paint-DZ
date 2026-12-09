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
    pub brush_panel_open: bool,
    pub color_panel_open: bool,
    pub layers_panel_open: bool,
    pub current_color: Color32,
    pub previous_color: Color32,
    pub active_layer_label: &'a str,
}

fn labeled_icon_button(
    ui: &mut Ui,
    icon: VectorIcon,
    active: bool,
    label: &str,
    tooltip: &str,
) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        clicked = icon_button_sized(ui, icon, active, true, 48.0)
            .on_hover_text(tooltip)
            .clicked();
        ui.label(egui::RichText::new(label).size(10.0));
    });
    clicked
}

/// Canvas-first dock with labeled, one-tap access to the five most-used actions.
/// The dock scrolls horizontally on narrow phones instead of shrinking touch targets.
pub fn show_bottom_dock(ui: &mut Ui, state: BottomDockState<'_>) -> Vec<BottomDockAction> {
    let mut actions = Vec::new();
    let spacing = ui.spacing_mut();
    spacing.item_spacing.x = 4.0;
    spacing.item_spacing.y = 0.0;

    egui::ScrollArea::horizontal()
        .auto_shrink([false, false])
        .max_height(72.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);

                let tool = if state.eraser_active {
                    VectorIcon::Eraser
                } else {
                    VectorIcon::Brush
                };
                let tool_label = if state.eraser_active {
                    "Eraser"
                } else {
                    "Brush"
                };
                if labeled_icon_button(
                    ui,
                    tool,
                    true,
                    tool_label,
                    "Switch between brush and eraser",
                ) {
                    actions.push(BottomDockAction::ToolTap);
                }

                if labeled_icon_button(
                    ui,
                    VectorIcon::Settings,
                    state.brush_panel_open,
                    "Brushes",
                    "Open brush library and brush settings",
                ) {
                    actions.push(BottomDockAction::OpenBrushSettings);
                }

                if labeled_icon_button(
                    ui,
                    VectorIcon::Eyedropper,
                    state.eyedropper_active,
                    "Dropper",
                    "Pick a color from the canvas",
                ) {
                    actions.push(BottomDockAction::ToggleEyedropper);
                }

                ui.vertical_centered(|ui| {
                    let (color_rect, color_response) =
                        ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
                    if ui.is_rect_visible(color_rect) {
                        let center = color_rect.center();
                        ui.painter()
                            .circle_filled(center, 15.0, state.current_color);
                        ui.painter()
                            .circle_stroke(center, 15.0, Stroke::new(2.0, Color32::WHITE));
                        let previous_center =
                            pos2(color_rect.right() - 7.0, color_rect.bottom() - 7.0);
                        ui.painter()
                            .circle_filled(previous_center, 6.0, state.previous_color);
                        ui.painter().circle_stroke(
                            previous_center,
                            6.0,
                            Stroke::new(1.0, Color32::WHITE),
                        );
                        if state.color_panel_open {
                            ui.painter().circle_stroke(
                                center,
                                20.0,
                                Stroke::new(2.0, Color32::from_rgb(112, 168, 238)),
                            );
                        }
                    }
                    if color_response
                        .on_hover_text("Current color and palette")
                        .clicked()
                    {
                        actions.push(BottomDockAction::OpenColorPicker);
                    }
                    ui.label(egui::RichText::new("Color").size(10.0));
                });

                ui.vertical_centered(|ui| {
                    let (layers_rect, layers_response) =
                        ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
                    if ui.is_rect_visible(layers_rect) {
                        paint_icon(
                            ui.painter(),
                            layers_rect.shrink(12.0),
                            VectorIcon::Layers,
                            ui.visuals().text_color(),
                        );
                        let badge = Rect::from_center_size(
                            pos2(layers_rect.right() - 7.0, layers_rect.top() + 7.0),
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
                                layers_rect.shrink(1.0),
                                10.0,
                                Stroke::new(1.5, Color32::from_rgb(112, 168, 238)),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    if layers_response.on_hover_text("Open layer stack").clicked() {
                        actions.push(BottomDockAction::ToggleLayers);
                    }
                    ui.label(egui::RichText::new("Layers").size(10.0));
                });

                ui.vertical_centered(|ui| {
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
                    ui.label(egui::RichText::new("Tools").size(10.0));
                });

                ui.add_space(4.0);
            });
        });

    actions
}
