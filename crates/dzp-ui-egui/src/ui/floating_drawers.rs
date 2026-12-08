use eframe::egui::{self, Align2, Color32, Id, Order, Pos2, Rect, Ui, Vec2};

/// Phone/tablet breakpoint shared by editor panels.
pub const PHONE_MAX_WIDTH: f32 = 600.0;

pub fn is_phone(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < PHONE_MAX_WIDTH
}

/// Shows a compact foreground drawer. The closure owns the actual panel controls.
pub fn show_floating_drawer(
    ctx: &egui::Context,
    id: &'static str,
    title: &'static str,
    anchor: Align2,
    offset: Vec2,
    width: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> (Rect, bool) {
    let mut close = false;
    let mut drawer_rect = Rect::NOTHING;
    egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .anchor(anchor, offset)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 238))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(30)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.strong(title);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui.small_button("×").clicked();
                        });
                    });
                    ui.separator();
                    add_contents(ui);
                });
            drawer_rect = ui.min_rect();
        });

    let pointer_outside = ctx.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|position: Pos2| !drawer_rect.contains(position))
    });
    (drawer_rect, close || pointer_outside)
}
