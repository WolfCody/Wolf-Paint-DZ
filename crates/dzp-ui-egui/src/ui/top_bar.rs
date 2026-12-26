use crate::runtime::RasterTool;
use crate::ui::egui::{self, Ui, vec2};

use super::{
    bottom_dock::BottomDockAction,
    icon::{VectorIcon, icon_button_sized, paint_icon},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    ImportImage,
    Reference,
    FitView,
    Undo,
    Redo,
    Tool(BottomDockAction),
    Select(RasterTool),
}

#[derive(Debug, Clone, Copy)]
pub struct TopBarState {
    pub mode: RasterTool,
    pub can_edit: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub eraser: bool,
    pub smudge: bool,
    pub finger_drawing: bool,
}

fn tool_cell(ui: &mut Ui, icon: VectorIcon, label: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(92.0, 66.0), egui::Sense::click());
    let color = ui.visuals().text_color();
    let background = if selected {
        ui.visuals().selection.bg_fill
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    ui.painter().rect_filled(rect, 8.0, background);
    let center = rect.center_top() + vec2(0.0, 22.0);
    paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(center, vec2(24.0, 24.0)),
        icon,
        color,
    );
    ui.painter().text(
        rect.center_bottom() - vec2(0.0, 14.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.0),
        color,
    );
    response.clicked()
}

/// Direct history and drawing controls; a menu is the narrow-screen fallback.
pub fn show_top_bar(ui: &mut Ui, state: TopBarState) -> (Vec<TopBarAction>, bool) {
    let mut actions = Vec::new();
    let mut menu_open = false;
    ui.spacing_mut().item_spacing.x = 2.0;
    ui.spacing_mut().interact_size = vec2(44.0, 44.0);
    let direct_tools = ui.available_width() >= 348.0;
    ui.horizontal(|ui| {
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
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button_sized(ui, VectorIcon::ImportImage, false, state.can_edit, 44.0)
                .on_hover_text("Import image")
                .clicked()
            {
                actions.push(TopBarAction::ImportImage);
            }
            if direct_tools {
                for (icon, selected, hint, action) in [
                    (
                        VectorIcon::Fullscreen,
                        false,
                        "Reset zoom to 100%",
                        BottomDockAction::ResetZoom,
                    ),
                    (
                        VectorIcon::Finger,
                        state.finger_drawing,
                        "Toggle finger drawing",
                        BottomDockAction::ToggleFingerDrawing,
                    ),
                    (
                        VectorIcon::Smudge,
                        state.smudge,
                        "Select smudge tool",
                        BottomDockAction::SelectSmudge,
                    ),
                ] {
                    if icon_button_sized(ui, icon, selected, state.can_edit, 44.0)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        actions.push(TopBarAction::Tool(action));
                    }
                }
            }
            ui.add_enabled_ui(state.can_edit, |ui| {
                let label = if state.mode == RasterTool::Freehand {
                    "Tools"
                } else {
                    state.mode.label()
                };
                ui.spacing_mut().button_padding = vec2(5.0, 3.0);
                let menu = ui.menu_button(label, |ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    let height = (ui.ctx().content_rect().height() - 112.0).clamp(94.0, 310.0);
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .show(ui, |ui| {
                            egui::Grid::new("dzp-raster-tools")
                                .num_columns(2)
                                .show(ui, |ui| {
                                    for (index, (mode, name)) in [
                                        (RasterTool::Freehand, "Freehand"),
                                        (RasterTool::Fill, "Fill"),
                                        (RasterTool::Line, "Line"),
                                        (RasterTool::Rectangle, "Rectangle"),
                                        (RasterTool::Ellipse, "Ellipse"),
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    {
                                        let button = egui::Button::new(name)
                                            .selected(state.mode == mode && !state.eraser);
                                        if ui.add_sized([98.0, 44.0], button).clicked() {
                                            actions.push(TopBarAction::Select(mode));
                                            ui.close();
                                        }
                                        if index % 2 == 1 {
                                            ui.end_row();
                                        }
                                    }
                                    if ui
                                        .add_sized([98.0, 44.0], egui::Button::new("Smudge"))
                                        .clicked()
                                    {
                                        actions.push(TopBarAction::Tool(
                                            BottomDockAction::SelectSmudge,
                                        ));
                                        ui.close();
                                    }
                                    ui.end_row();
                                    if ui
                                        .add_sized([98.0, 44.0], egui::Button::new("Fit view"))
                                        .clicked()
                                    {
                                        actions.push(TopBarAction::FitView);
                                        ui.close();
                                    }
                                    if ui
                                        .add_sized([98.0, 44.0], egui::Button::new("Brushes"))
                                        .clicked()
                                    {
                                        actions.push(TopBarAction::Tool(
                                            BottomDockAction::OpenBrushLibrary,
                                        ));
                                        ui.close();
                                    }
                                    ui.end_row();
                                    for (label, action) in [
                                        ("Add photo", TopBarAction::ImportImage),
                                        ("Reference", TopBarAction::Reference),
                                    ] {
                                        if ui
                                            .add_sized([98., 44.], egui::Button::new(label))
                                            .clicked()
                                        {
                                            actions.push(action);
                                            ui.close();
                                        }
                                    }
                                    ui.end_row();
                                    if !direct_tools {
                                        for (icon, label, active, action) in [
                                            (
                                                VectorIcon::Finger,
                                                "Finger draw",
                                                state.finger_drawing,
                                                BottomDockAction::ToggleFingerDrawing,
                                            ),
                                            (
                                                VectorIcon::Fullscreen,
                                                "Zoom 100%",
                                                false,
                                                BottomDockAction::ResetZoom,
                                            ),
                                        ] {
                                            if tool_cell(ui, icon, label, active) {
                                                actions.push(TopBarAction::Tool(action));
                                                ui.close();
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                });
                menu_open = menu.inner.is_some();
            });
        });
    });
    (actions, menu_open)
}
