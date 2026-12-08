//! Lightweight editor diagnostics rendering.

use core_session::MemoryUsage;
use eframe::egui;

use crate::ui::compact_hud::{FrameTimings, MemorySummary, paint_compact_hud};

pub(super) fn paint_memory_hud(
    ui: &egui::Ui,
    canvas_rect: egui::Rect,
    fps: f32,
    memory: &MemoryUsage,
    render_ms: f32,
    copy_ms: f32,
    presentation_bytes: usize,
) {
    paint_compact_hud(
        ui.painter(),
        canvas_rect,
        fps,
        FrameTimings {
            render_ms,
            copy_ms,
            // eframe swaps the EGL surface after App::ui returns and exposes
            // no per-frame swap-completion callback.
            surface_ms: None,
        },
        MemorySummary {
            tiles_mib: memory.engine_tile_payload_bytes / (1024 * 1024),
            stroke_mib: memory.engine_active_stroke_bytes / (1024 * 1024),
            history_mib: memory.history_snapshot_bytes / (1024 * 1024),
            workspace_mib: memory.render_workspace_bytes / (1024 * 1024),
            import_mib: memory.image_import_source_bytes / (1024 * 1024),
            frame_mib: presentation_bytes / (1024 * 1024),
        },
    );
}
