use eframe::egui::{self, Align2, Button, Color32, Id, LayerId, Order, Rect, ScrollArea, Ui, Vec2, vec2};

/// Phone/tablet breakpoint shared by editor panels.
pub const PHONE_MAX_WIDTH: f32 = 600.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerAction {
    None,
    Close,
    Collapse,
    Expand,
}

pub fn is_phone(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < PHONE_MAX_WIDTH
}

/// Shows a touch-sized edge drawer. Its area remains movable so egui remembers
/// the user's last position while the editor session is alive. The dimmed
/// backdrop is deliberately non-interactive: a pointer-down outside the drawer
/// can still reach the canvas after the drawer closes.
pub fn show_floating_drawer(
    ctx: &egui::Context,
    safe_rect: Rect,
    id: &'static str,
    title: &'static str,
    anchor: Align2,
    offset: Vec2,
    width: f32,
    collapsed: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> (Rect, DrawerAction) {
    let mut action = DrawerAction::None;
    let mut drawer_rect = Rect::NOTHING;
    let width = width.min((safe_rect.width() - 16.0).max(160.0));

    if collapsed {
        let response = egui::Area::new(Id::new(id))
            .order(Order::Foreground)
            .anchor(anchor, offset)
            .movable(true)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 248))
                    .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(48)))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(vec2(width.min(180.0), 44.0), Button::new(title))
                                .clicked()
                            {
                                action = DrawerAction::Expand;
                            }
                            if ui
                                .add_sized(Vec2::splat(44.0), Button::new("×"))
                                .clicked()
                            {
                                action = DrawerAction::Close;
                            }
                        });
                    })
                    .response
                    .rect
            });
        drawer_rect = response.inner;
        return (drawer_rect, action);
    }

    let backdrop = ctx.layer_painter(LayerId::new(Order::Middle, Id::new((id, "backdrop"))));
    backdrop.rect_filled(safe_rect, 0.0, Color32::from_black_alpha(92));

    let response = egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .anchor(anchor, offset)
        .movable(true)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 242))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(34)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.strong(title);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(Vec2::splat(44.0), Button::new("×"))
                                .clicked()
                            {
                                action = DrawerAction::Close;
                            }
                            if ui
                                .add_sized(Vec2::splat(44.0), Button::new("—"))
                                .clicked()
                            {
                                action = DrawerAction::Collapse;
                            }
                        });
                    });
                    ui.separator();
                    ScrollArea::vertical()
                        .max_height((safe_rect.height() - 112.0).max(160.0))
                        .show(ui, add_contents);
                })
                .response
                .rect
        });
    drawer_rect = response.inner;

    let outside_pressed = ctx.input(|input| {
        input.pointer.button_pressed(egui::PointerButton::Primary)
            && input.pointer.interact_pos().is_some_and(|position| {
                safe_rect.contains(position) && !drawer_rect.contains(position)
            })
    });
    if outside_pressed && action == DrawerAction::None {
        action = DrawerAction::Close;
    }

    (drawer_rect, action)
}
