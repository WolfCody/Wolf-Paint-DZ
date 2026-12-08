use eframe::egui::{self, Color32, Ui};

use super::icon::{VectorIcon, icon_button};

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
    ToggleRailSide,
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
    pub rail_left: bool,
    pub color: Color32,
    pub show_handedness: bool,
    pub left_handed: bool,
    pub color: Color32,
}

/// Draws one horizontally scrollable 52 dp row. The controller executes actions.
pub fn show_top_bar(ui: &mut Ui, state: TopBarState) -> Vec<TopBarAction> {
    let mut actions = Vec::new();

    egui::ScrollArea::horizontal()
        .id_salt("dzp-mobile-top-bar-scroll")
        .auto_shrink([false, true])
        .max_height(52.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if icon_button(ui, VectorIcon::Gallery, false, true).clicked() {
                    actions.push(TopBarAction::Gallery);
                }
                ui.menu_button("📁", |ui| {
                    let enabled = state.can_edit;
                    if ui.add_enabled(enabled, egui::Button::new("Save .rpx")).clicked() {
                        actions.push(TopBarAction::Save);
                        ui.close();
                    }
                    if ui.add_enabled(enabled, egui::Button::new("Save As .rpx…")).clicked() {
                    if ui.add_enabled(state.can_edit, egui::Button::new("Save .rpx")).clicked() {
                        actions.push(TopBarAction::Save);
                        ui.close();
                    }
                    if ui.add_enabled(state.can_edit, egui::Button::new("Save As .rpx")).clicked() {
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
                    if ui
                        .add_enabled(enabled, egui::Button::new("Export project as RPX…"))
                        .clicked()
                    {
                        actions.push(TopBarAction::ExportRpx);
                        ui.close();
                    }
                    ui.separator();
                    if ui.add_enabled(state.can_edit, egui::Button::new("Import image")).clicked() {
                        actions.push(TopBarAction::ImportImage);
                        ui.close();
                    }
                    if ui.add_enabled(state.can_edit, egui::Button::new("Export PNG")).clicked() {
                        actions.push(TopBarAction::ExportPng);
                        ui.close();
                    }
                    if ui.add_enabled(state.can_edit, egui::Button::new("Export JPEG")).clicked() {
                        actions.push(TopBarAction::ExportJpeg);
                        ui.close();
                    }
                    if ui.add_enabled(state.can_edit, egui::Button::new("Export WebP")).clicked() {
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
                    if ui.checkbox(&mut left_handed, "Left-handed layout").changed() {
                        actions.push(TopBarAction::ToggleHandedness);
                    let mut rail_left = state.rail_left;
                    if ui.checkbox(&mut rail_left, "Brush rail on left").changed() {
                        actions.push(TopBarAction::ToggleRailSide);
                        ui.close();
                    }
                });
                if icon_button(ui, VectorIcon::Undo, false, state.can_undo).clicked() {
                    actions.push(TopBarAction::Undo);
                }
                if icon_button(ui, VectorIcon::Redo, false, state.can_redo).clicked() {
                    actions.push(TopBarAction::Redo);
                }
                if icon_button(ui, VectorIcon::Brush, !state.eraser_active, state.can_edit)
                    .clicked()
                {
                    actions.push(TopBarAction::Brush);
                }
                if icon_button(ui, VectorIcon::Eraser, state.eraser_active, state.can_edit)
                    .clicked()
                {
                    actions.push(TopBarAction::Eraser);
                }
                if icon_button(ui, VectorIcon::Settings, false, true).clicked() {
                    actions.push(TopBarAction::ToggleBrushSettings);
                }
                if icon_button(ui, VectorIcon::Layers, false, true).clicked() {
                    actions.push(TopBarAction::ToggleLayers);
                }
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::click());
                if ui.is_rect_visible(rect) {
                    ui.painter().circle_filled(rect.center(), 18.0, state.color);
                    ui.painter().circle_stroke(
                        rect.center(),
                        18.0,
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
