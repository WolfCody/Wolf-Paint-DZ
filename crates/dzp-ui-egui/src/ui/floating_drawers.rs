use eframe::egui::{
    self, Button, Color32, Id, LayerId, Order, Rect, ScrollArea, Sense, Ui, Vec2, vec2,
};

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

#[derive(Clone, Copy)]
struct HeaderPressState {
    pressed_at: f64,
    start_position: egui::Pos2,
    start_pointer: egui::Pos2,
}

fn update_header_drag(
    ctx: &egui::Context,
    id: &'static str,
    position: &mut egui::Pos2,
    response: &egui::Response,
) {
    const LONG_PRESS_SECONDS: f64 = 0.4;
    let press_id = Id::new((id, "header-long-press"));
    if response.is_pointer_button_down_on() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let now = ctx.input(|input| input.time);
            let state = ctx.data(|data| data.get_temp::<HeaderPressState>(press_id));
            match state {
                Some(state) if now - state.pressed_at >= LONG_PRESS_SECONDS => {
                    *position = state.start_position + (pointer - state.start_pointer);
                }
                Some(_) => {}
                None => {
                    ctx.data_mut(|data| {
                        data.insert_temp(
                            press_id,
                            HeaderPressState {
                                pressed_at: now,
                                start_position: *position,
                                start_pointer: pointer,
                            },
                        )
                    });
                }
            }
        }
    } else {
        ctx.data_mut(|data| data.remove::<HeaderPressState>(press_id));
    }
}

/// Shows a touch-sized edge drawer. Only the title bar is a drag handle; content
/// buttons, sliders and layer rows keep their normal click/drag behavior.
pub fn show_floating_drawer(
    ctx: &egui::Context,
    safe_rect: Rect,
    id: &'static str,
    title: &'static str,
    initial_pos: egui::Pos2,
    width: f32,
    collapsed: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> (Rect, DrawerAction) {
    let mut action = DrawerAction::None;
    let width = width.min((safe_rect.width() - 16.0).max(160.0));
    let position_id = Id::new((id, "position"));
    let mut position = ctx
        .data(|data| data.get_temp::<egui::Pos2>(position_id))
        .unwrap_or(initial_pos);

    if collapsed {
        let response = egui::Area::new(Id::new(id))
            .order(Order::Foreground)
            .fixed_pos(position)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 248))
                    .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(48)))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let header = ui.add_sized(
                                vec2(width.min(180.0), 44.0),
                                egui::Label::new(title).sense(Sense::click_and_drag()),
                            );
                            if header.clicked() {
                                action = DrawerAction::Expand;
                            }
                            update_header_drag(ctx, id, &mut position, &header);
                            if ui.add_sized(Vec2::splat(44.0), Button::new("×")).clicked() {
                                action = DrawerAction::Close;
                            }
                        });
                    })
                    .response
                    .rect
            });
        let mut drawer_rect = response.inner;
        position.x = position.x.clamp(
            safe_rect.left(),
            (safe_rect.right() - drawer_rect.width()).max(safe_rect.left()),
        );
        position.y = position.y.clamp(
            safe_rect.top(),
            (safe_rect.bottom() - drawer_rect.height()).max(safe_rect.top()),
        );
        drawer_rect = drawer_rect.translate(position - drawer_rect.min);
        ctx.data_mut(|data| data.insert_temp(position_id, position));
        return (drawer_rect, action);
    }

    let backdrop = ctx.layer_painter(LayerId::new(Order::Middle, Id::new((id, "backdrop"))));
    backdrop.rect_filled(safe_rect, 0.0, Color32::from_black_alpha(92));

    let response = egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 242))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(34)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        let header_width = (width - 96.0).max(44.0);
                        let header = ui.add_sized(
                            vec2(header_width, 44.0),
                            egui::Label::new(title).sense(Sense::drag()),
                        );
                        update_header_drag(ctx, id, &mut position, &header);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_sized(Vec2::splat(44.0), Button::new("×")).clicked() {
                                action = DrawerAction::Close;
                            }
                            if ui.add_sized(Vec2::splat(44.0), Button::new("—")).clicked() {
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
    let mut drawer_rect = response.inner;
    position.x = position.x.clamp(
        safe_rect.left(),
        (safe_rect.right() - drawer_rect.width()).max(safe_rect.left()),
    );
    position.y = position.y.clamp(
        safe_rect.top(),
        (safe_rect.bottom() - drawer_rect.height()).max(safe_rect.top()),
    );
    drawer_rect = drawer_rect.translate(position - drawer_rect.min);
    ctx.data_mut(|data| data.insert_temp(position_id, position));

    let outside_pressed = ctx.input(|input| {
        input.pointer.button_pressed(egui::PointerButton::Primary)
            && input.pointer.interact_pos().is_some_and(|pointer| {
                safe_rect.contains(pointer) && !drawer_rect.contains(pointer)
            })
    });
    if outside_pressed && action == DrawerAction::None {
        action = DrawerAction::Close;
    }

    (drawer_rect, action)
}
