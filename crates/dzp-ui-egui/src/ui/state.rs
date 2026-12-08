//! Presentation-only state. Raster/document buffers stay in EditorRuntime.

use std::collections::HashMap;

use eframe::egui::TextureHandle;

use super::super::{AppScreen, ImportDragState, DEFAULT_PANEL_OPACITY};

pub(super) struct UiState {
    pub(in crate::android) show_saved_projects: bool,
    pub(in crate::android) show_save_dialog: bool,
    pub(in crate::android) save_file_name: String,
    pub(in crate::android) screen: AppScreen,
    pub(in crate::android) thumbnail_cache: HashMap<u64, TextureHandle>,
    pub(in crate::android) texture: Option<TextureHandle>,
    pub(in crate::android) panel_opacity: f32,
    pub(in crate::android) finger_drawing: bool,
    pub(in crate::android) fps: f32,
    pub(in crate::android) last_error: Option<String>,
    pub(in crate::android) show_layers: bool,
    pub(in crate::android) rename_layer: Option<(u64, String)>,
    pub(in crate::android) show_brush: bool,
    pub(in crate::android) brush_profile: usize,
    pub(in crate::android) show_new_document_dialog: bool,
    pub(in crate::android) new_document_name: String,
    pub(in crate::android) new_canvas_width: String,
    pub(in crate::android) new_canvas_height: String,
    pub(in crate::android) file_transfer_in_progress: bool,
    pub(in crate::android) last_status: Option<String>,
    pub(in crate::android) import_preview_active: bool,
    pub(in crate::android) import_display_name: String,
    pub(in crate::android) import_layer_name: String,
    pub(in crate::android) import_drag: Option<ImportDragState>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            show_saved_projects: false,
            show_save_dialog: false,
            save_file_name: "Untitled".to_owned(),
            screen: AppScreen::Welcome,
            thumbnail_cache: HashMap::new(),
            texture: None,
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: true,
            fps: 0.0,
            last_error: None,
            show_layers: false,
            rename_layer: None,
            show_brush: false,
            brush_profile: 1,
            show_new_document_dialog: false,
            new_document_name: "Untitled".to_owned(),
            new_canvas_width: "2048".to_owned(),
            new_canvas_height: "2048".to_owned(),
            file_transfer_in_progress: false,
            last_status: None,
            import_preview_active: false,
            import_display_name: String::new(),
            import_layer_name: String::new(),
            import_drag: None,
        }
    }
}
