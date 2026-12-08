use eframe::egui::{self, Align2, Color32, Id, LayerId, Order, Rect, Ui, Vec2};

/// Phone/tablet breakpoint shared by editor panels.
pub const PHONE_MAX_WIDTH: f32 = 600.0;

pub fn is_phone(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < PHONE_MAX_WIDTH
}

/// Shows a compact foreground drawer. The dimmed backdrop is deliberately
/// non-interactive: a pointer-down outside the drawer can reach the canvas,
/// where CanvasInputGate latches ownership and Canvas Focus Mode hides/restores
/// the drawer around the stroke. Controls inside the drawer still own input.
pub fn show_floating_drawer(
    ctx: &egui::Context,
    safe_rect: Rect,
    id: &'static str,
    title: &'static str,
    anchor: Align2,
    offset: Vec2,
    width: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> (Rect, bool) {
    let mut close_button = false;
    let mut drawer_rect = Rect::NOTHING;

    let backdrop = ctx.layer_painter(LayerId::new(
        Order::Middle,
        Id::new((id, "backdrop")),
    ));
    backdrop.rect_filled(safe_rect, 0.0, Color32::from_black_alpha(92));

    egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .anchor(anchor, offset)
        .show(ctx, |ui| {
            let frame_response = egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 242))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(34)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.strong(title);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close_button = ui.small_button("×").clicked();
                        });
                    });
                    ui.separator();
                    add_contents(ui);
                });
            drawer_rect = frame_response.response.rect;
        });

    let outside_pressed = ctx.input(|input| {
        input.pointer.button_pressed(egui::PointerButton::Primary)
            && input
                .pointer
                .interact_pos()
                .is_some_and(|position| safe_rect.contains(position) && !drawer_rect.contains(position))
    });

    (drawer_rect, close_button || outside_pressed)
}
