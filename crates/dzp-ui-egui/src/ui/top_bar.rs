use eframe::egui::{self, Color32, Ui, vec2};

use super::icon::{VectorIcon, icon_button_sized};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    Gallery,
    Save,
    SaveAs,
    OpenProject,
    ImportImage,
    ExportPng,
    ExportJpeg,
    ExportWebp,
    ToggleDebugHud,
    ToggleHandedness,
    Undo,
    Redo,
    Brush,
    Eraser,
    ToggleBrushSettings,
    ToggleLayers,
    OpenColorPicker,
}

#[derive(Debug, Clone, Copy)]
pub struct TopBarState {
    pub can_edit: bool,
    pub eraser_active: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub debug_hud: bool,
    pub left_handed: bool,
    pub color: Color32,
}

/// One fixed-height toolbar row. Every interactive icon has at least a 44 dp target.
pub fn show_top_bar(ui: &mut Ui, state: TopBarState) -> Vec<TopBarAction> {
    let mut actions = Vec::new();
    let spacing = ui.spacing_mut();
    spacing.item_spacing.x = 6.0;
    spacing.button_padding = vec2(2.0, 2.0);
    spacing.interact_size = vec2(44.0, 44.0);

    egui::ScrollArea::horizontal()
        .auto_shrink([false, false])
        .max_height(48.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if icon_button_sized(ui, VectorIcon::Gallery, false, true, 44.0).clicked() {
                    actions.push(TopBarAction::Gallery);
                }

                ui.menu_button(egui::Button::new("File").min_size(vec2(44.0, 44.0)), |ui| {
                    let enabled = state.can_edit;
                    if ui
                        .add_enabled(enabled, egui::Button::new("Save .rpx"))
                        .clicked()
                    {
                        actions.push(TopBarAction::Save);
                        ui.close();
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Save As .rpx…"))
                        .clicked()
                    {
                        actions.push(TopBarAction::SaveAs);
                        ui.close();
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Open RPX from device…"))
                        .clicked()
                    {
                        actions.push(TopBarAction::OpenProject);
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(enabled, egui::Button::new("Import image"))
                        .clicked()
                    {
                        actions.push(TopBarAction::ImportImage);
                        ui.close();
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Export PNG"))
                        .clicked()
                    {
                        actions.push(TopBarAction::ExportPng);
                        ui.close();
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Export JPEG"))
                        .clicked()
                    {
                        actions.push(TopBarAction::ExportJpeg);
                        ui.close();
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Export WebP"))
                        .clicked()
                    {
                        actions.push(TopBarAction::ExportWebp);
                        ui.close();
                    }
                    ui.separator();
                    let mut debug_hud = state.debug_hud;
                    if ui.checkbox(&mut debug_hud, "Debug HUD").changed() {
                        actions.push(TopBarAction::ToggleDebugHud);
                        ui.close();
                    }
                    let mut left_handed = state.left_handed;
                    if ui
                        .checkbox(&mut left_handed, "Left-handed layout")
                        .changed()
                    {
                        actions.push(TopBarAction::ToggleHandedness);
                        ui.close();
                    }
                });

                if icon_button_sized(ui, VectorIcon::Undo, false, state.can_undo, 48.0).clicked() {
                    actions.push(TopBarAction::Undo);
                }
                if icon_button_sized(ui, VectorIcon::Redo, false, state.can_redo, 48.0).clicked() {
                    actions.push(TopBarAction::Redo);
                }

                // One segmented slot switches between Brush and Eraser without
                // duplicating high-frequency controls on narrow phone layouts.
                let tool_icon = if state.eraser_active {
                    VectorIcon::Eraser
                } else {
                    VectorIcon::Brush
                };
                if icon_button_sized(ui, tool_icon, true, state.can_edit, 44.0).clicked() {
                    actions.push(if state.eraser_active {
                        TopBarAction::Brush
                    } else {
                        TopBarAction::Eraser
                    });
                }

                if icon_button_sized(ui, VectorIcon::Settings, false, true, 44.0).clicked() {
                    actions.push(TopBarAction::ToggleBrushSettings);
                }
                if icon_button_sized(ui, VectorIcon::Layers, false, true, 44.0).clicked() {
                    actions.push(TopBarAction::ToggleLayers);
                }

                let (rect, response) =
                    ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::click());
                if ui.is_rect_visible(rect) {
                    ui.painter().circle_filled(rect.center(), 15.0, state.color);
                    ui.painter().circle_stroke(
                        rect.center(),
                        15.0,
                        egui::Stroke::new(1.5, Color32::WHITE),
                    );
                }
                if response.clicked() {
                    actions.push(TopBarAction::OpenColorPicker);
                }
            });
        });

    actions
}
