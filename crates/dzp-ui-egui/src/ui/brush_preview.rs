use eframe::egui::{self, Color32, Pos2, Stroke};

/// Paints a translucent brush preview at the centre of the active canvas.
pub fn paint_brush_preview(
    painter: &egui::Painter,
    center: Pos2,
    brush_size: f32,
    zoom: f32,
    opacity: f32,
    color: Color32,
) {
    let radius = (brush_size * zoom * 0.5).clamp(3.0, 220.0);
    let fill = Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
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
