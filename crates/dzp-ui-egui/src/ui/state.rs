//! Presentation-only state. Document pixels, layers and history stay in EditorRuntime.

use std::collections::HashMap;

use eframe::egui::TextureHandle;

use super::{AppScreen, ImportDragState};

pub(super) struct UiState {
    pub(super) show_saved_projects: bool,
    pub(super) show_save_dialog: bool,
    pub(super) save_file_name: String,
    pub(super) screen: AppScreen,
    pub(super) thumbnail_cache: HashMap<u64, TextureHandle>,
    pub(super) texture: Option<TextureHandle>,
    pub(super) panel_opacity: f32,
    pub(super) finger_drawing: bool,
    pub(super) show_debug_hud: bool,
    pub(super) brush_rail_left: bool,
    pub(super) show_color_picker: bool,
    pub(super) drawer_restore: Option<(bool, bool, bool)>,
    pub(super) fps: f32,
    pub(super) last_error: Option<String>,
    pub(super) show_layers: bool,
    pub(super) rename_layer: Option<(u64, String)>,
    pub(super) show_brush: bool,
    pub(super) brush_profile: usize,
    pub(super) show_new_document_dialog: bool,
    pub(super) new_document_name: String,
    pub(super) new_canvas_width: String,
    pub(super) new_canvas_height: String,
    pub(super) file_transfer_in_progress: bool,
    pub(super) last_status: Option<String>,
    pub(super) import_preview_active: bool,
    pub(super) import_display_name: String,
    pub(super) import_layer_name: String,
    pub(super) import_drag: Option<ImportDragState>,
    pub(super) focus_restore: Option<(bool, bool, bool)>,
    pub(super) left_handed: bool,
    pub(super) touch_style_phone: Option<bool>,
    pub(super) debug_hud: bool,
}
