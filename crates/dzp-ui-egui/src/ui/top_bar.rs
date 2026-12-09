use eframe::egui::{self, Ui, vec2};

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
    ResetZoom,
    Undo,
    Redo,
    OpenSettings,
}

#[derive(Debug, Clone, Copy)]
pub struct TopBarState {
    pub can_edit: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub settings_open: bool,
}

/// Compact single-row toolbar. Drawing tools and panels live in the bottom dock.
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
                if icon_button_sized(ui, VectorIcon::Gallery, false, true, 44.0)
                    .on_hover_text("Gallery")
                    .clicked()
                {
                    actions.push(TopBarAction::Gallery);
                }

                ui.menu_button("File", |ui| {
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
                    if ui.button("Reset canvas zoom to 100%").clicked() {
                        actions.push(TopBarAction::ResetZoom);
                        ui.close();
                    }
                    ui.separator();

                });

                if icon_button_sized(ui, VectorIcon::Undo, false, state.can_undo, 44.0)
                    .on_hover_text("Undo")
                    .clicked()
                {
                    actions.push(TopBarAction::Undo);
                }
                if icon_button_sized(ui, VectorIcon::Redo, false, state.can_redo, 44.0)
                    .on_hover_text("Redo")
                    .clicked()
                {
                    actions.push(TopBarAction::Redo);
                }
                if icon_button_sized(
                    ui,
                    VectorIcon::Settings,
                    state.settings_open,
                    true,
                    44.0,
                )
                .on_hover_text("Editor settings")
                .clicked()
                {
                    actions.push(TopBarAction::OpenSettings);
                }
            });
        });

    actions
}
