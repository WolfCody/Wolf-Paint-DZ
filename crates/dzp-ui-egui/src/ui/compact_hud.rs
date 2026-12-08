use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTimings {
    pub render_ms: f32,
    pub copy_ms: f32,
    pub surface_ms: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MemorySummary {
    pub tiles_mib: usize,
    pub stroke_mib: usize,
    pub history_mib: usize,
    pub workspace_mib: usize,
    pub import_mib: usize,
    pub frame_mib: usize,
}

/// Paints a compact three-line diagnostic chip in the lower-left corner.
pub fn paint_compact_hud(
    painter: &egui::Painter,
    canvas_rect: Rect,
    fps: f32,
    timings: FrameTimings,
    memory: MemorySummary,
) {
    let width = (canvas_rect.width() - 16.0).max(0.0).min(360.0);
    let rect = Rect::from_min_size(
        Pos2::new(canvas_rect.left() + 8.0, canvas_rect.bottom() - 62.0),
        Vec2::new(width, 54.0),
    );
    painter.rect_filled(rect, 8.0, Color32::from_rgba_unmultiplied(15, 20, 27, 196));
    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0, Color32::from_white_alpha(24)),
        egui::StrokeKind::Middle,
    );

    let surface = timings
        .surface_ms
        .map_or_else(|| "—".to_owned(), |value| format!("{value:.1}"));
    let first = format!(
        "FPS: {:.0} | R/C/S: {:.1}/{:.1}/{} ms",
        fps, timings.render_ms, timings.copy_ms, surface
    );
    let second = format!(
        "Tracked T {}M · S {}M · H {}M",
        memory.tiles_mib, memory.stroke_mib, memory.history_mib
    );
    let third = format!(
        "Aux W {}M · Import {}M · Frame {}M",
        memory.workspace_mib, memory.import_mib, memory.frame_mib
    );
    let color = Color32::from_rgb(190, 203, 216);
    painter.text(
        rect.left_top() + Vec2::new(8.0, 6.0),
        Align2::LEFT_TOP,
        first,
        FontId::monospace(10.0),
        color,
    );
    painter.text(
        rect.left_top() + Vec2::new(8.0, 22.0),
        Align2::LEFT_TOP,
        second,
        FontId::monospace(10.0),
        color,
    );
    painter.text(
        rect.left_top() + Vec2::new(8.0, 38.0),
        Align2::LEFT_TOP,
        third,
        FontId::monospace(10.0),
        color,
    );
}
