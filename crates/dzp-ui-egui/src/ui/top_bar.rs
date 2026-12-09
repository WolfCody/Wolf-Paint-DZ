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
    /// Phone layouts render Settings as a pinned overlay so it stays visible
    /// even when the compact toolbar is clipped by an Android viewport inset.
    pub compact_phone: bool,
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
                if !state.compact_phone
                    && icon_button_sized(ui, VectorIcon::Settings, state.settings_open, true, 44.0)
                        .on_hover_text("Editor settings")
                        .clicked()
                {
                    actions.push(TopBarAction::OpenSettings);
                }
            });
        });

    actions
}


/// Displays the phone Settings control independently of the scrollable top toolbar.
/// The dedicated hit target remains pinned to the safe-area corner on portrait screens.
pub fn show_compact_settings_button(
    ctx: &egui::Context,
    safe_rect: egui::Rect,
    settings_open: bool,
) -> bool {
    let position = egui::pos2(
        (safe_rect.right() - 56.0).max(safe_rect.left() + 4.0),
        safe_rect.top() + 4.0,
    );
    let mut clicked = false;
    egui::Area::new(egui::Id::new("dzp-compact-settings-shortcut"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(egui::Color32::from_rgb(19, 24, 31))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(44)))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::same(2))
                .show(ui, |ui| {
                    clicked = icon_button_sized(
                        ui,
                        VectorIcon::Settings,
                        settings_open,
                        true,
                        48.0,
                    )
                    .on_hover_text("Editor settings")
                    .clicked();
                });
        });
    clicked
}
