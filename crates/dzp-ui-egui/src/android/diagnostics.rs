//! Lightweight editor diagnostics rendering.
//!
//! This module reads existing runtime counters only; it never owns or copies
//! document pixels. Phase timing fields will be wired at the presentation
//! boundaries in the next diagnostics slice.

use core_session::MemoryUsage;
use eframe::egui::{self, Color32};

pub(super) fn paint_memory_hud(
    ui: &egui::Ui,
    canvas_rect: egui::Rect,
    fps: f32,
    memory: &MemoryUsage,
    panel_opacity: f32,
) {
    let hud = format!(
        "FPS {:.0}  |  Tiles {} / 512 MiB  |  Stroke {} / 128 MiB  |  History {} / 256 MiB",
        fps,
        memory.engine_tile_payload_bytes / (1024 * 1024),
        memory.engine_active_stroke_bytes / (1024 * 1024),
        memory.history_snapshot_bytes / (1024 * 1024),
    );
    let hud_rect = egui::Rect::from_min_size(
        canvas_rect.left_bottom() - egui::vec2(0.0, 30.0),
        egui::vec2(canvas_rect.width(), 30.0),
    );
    ui.painter().rect_filled(
        hud_rect,
        0.0,
        Color32::from_rgba_unmultiplied(
            20,
            25,
            32,
            (panel_opacity * 255.0).round() as u8,
        ),
    );
    ui.painter().text(
        hud_rect.left_center() + egui::vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        hud,
        egui::FontId::monospace(11.0),
        Color32::from_rgb(175, 190, 204),
    );
}
