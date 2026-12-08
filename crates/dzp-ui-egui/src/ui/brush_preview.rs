use eframe::egui::{self, Color32, Stroke};

/// Shows a centered brush outline while the user adjusts a rail control.
pub fn paint_brush_preview(
    ctx: &egui::Context,
    brush_size: f32,
    zoom: f32,
    opacity: f32,
    brush_color: Color32,
) {
    let center = ctx.content_rect().center();
    let radius = (brush_size * zoom * 0.5).clamp(3.0, 220.0);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("dzp-brush-preview"),
    ));
    let fill = Color32::from_rgba_unmultiplied(
        brush_color.r(),
        brush_color.g(),
        brush_color.b(),
        (opacity.clamp(0.0, 1.0) * 150.0).round() as u8,
    );
    painter.circle_filled(center, radius, fill);
    painter.circle_stroke(center, radius, Stroke::new(2.0, Color32::WHITE));
    painter.circle_stroke(
        center,
        radius + 1.5,
        Stroke::new(1.0, Color32::from_black_alpha(180)),
    );
}
