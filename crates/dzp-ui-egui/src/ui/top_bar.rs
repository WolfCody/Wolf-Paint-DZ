use crate::ui::egui::{self, Ui, vec2};

use super::icon::{VectorIcon, icon_button_sized};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    ImportImage,
    Undo,
    Redo,
}

#[derive(Debug, Clone, Copy)]
pub struct TopBarState {
    pub can_edit: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Only immediate canvas actions belong here. Project actions and settings
/// live in the pinned bottom-right menu.
pub fn show_top_bar(ui: &mut Ui, state: TopBarState) -> Vec<TopBarAction> {
    let mut actions = Vec::new();
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().interact_size = vec2(48.0, 48.0);
    ui.horizontal(|ui| {
        if icon_button_sized(ui, VectorIcon::Undo, false, state.can_undo, 48.0)
            .on_hover_text("Undo")
            .clicked()
        {
            actions.push(TopBarAction::Undo);
        }
        if icon_button_sized(ui, VectorIcon::Redo, false, state.can_redo, 48.0)
            .on_hover_text("Redo")
            .clicked()
        {
            actions.push(TopBarAction::Redo);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(
                    state.can_edit,
                    egui::Button::new("Import image").min_size(vec2(48.0, 48.0)),
                )
                .clicked()
            {
                actions.push(TopBarAction::ImportImage);
            }
        });
    });
    actions
}
