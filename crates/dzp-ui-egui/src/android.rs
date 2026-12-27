#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::android_input::{self, NativePointerSample};
use core_brush::stylus_guard::{
    PointerAction, PointerReleaseDisposition, PointerToolType, StylusGuard,
    pointer_release_disposition,
};
use core_brush::{OneEuroConfig, OneEuroFilter2D};
use eframe::egui::{self, Color32, RichText, Sense, TextureHandle, TextureOptions};
use eframe::glow::{self, HasContext, PixelUnpackData};
use winit::platform::android::activity::AndroidApp;

use crate::ui::color_picker;
mod diagnostics;
mod gallery;
mod image_import;
mod image_picker;
mod input_router;
mod lifecycle;
mod panels;
mod persistence;
mod photos;
mod preferences;
mod presentation;
mod storage;
mod theme;
mod vectors;
use crate::touch;

use crate::image_export::{write_rgba_jpeg_atomic, write_rgba_webp_atomic};
use crate::png_export::write_rgba_png_atomic;
use crate::project_paths::safe_project_stem;
use crate::runtime::{BrushSettings, EditorRuntime, RasterTool};
use crate::ui::brush_preview::paint_brush_preview;
use image_picker::ImagePickerEvent;

const DEFAULT_PANEL_OPACITY: f32 = 0.82;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    Welcome,
    Gallery,
    Editor,
    Vector,
    VectorProjects,
}

#[derive(Debug, Clone, Copy)]
struct ImportDragState {
    pointer_start: [f32; 2],
    base_quad: [f32; 8],
    corner: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
struct QuickEyedropperPress {
    started_at: f64,
    origin: egui::Pos2,
    last_position: egui::Pos2,
    pressure: f32,
    activated: bool,
    native_pointer_id: Option<i32>,
    native_tool: Option<PointerToolType>,
    stylus_input: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileBrowserMode {
    Project,
    Image,
}

#[derive(Debug, Clone)]
struct FileBrowserState {
    mode: FileBrowserMode,
    root_label: String,
    root_path: PathBuf,
    current_dir: PathBuf,
}

impl FileBrowserState {
    fn new(mode: FileBrowserMode, label: impl Into<String>, path: PathBuf) -> Self {
        Self {
            mode,
            root_label: label.into(),
            root_path: path.clone(),
            current_dir: path,
        }
    }
}

struct DzpApp {
    runtime: EditorRuntime,
    project_dir: PathBuf,
    window_layout_path: PathBuf,
    editor_preferences_path: PathBuf,
    legacy_project_dir: PathBuf,
    project_paths: HashMap<u64, PathBuf>,
    show_saved_projects: bool,
    gallery_search: String,
    saved_project_search: String,
    show_save_dialog: bool,
    save_file_name: String,
    screen: AppScreen,
    thumbnail_cache: HashMap<u64, TextureHandle>,
    layer_thumbnail_cache: HashMap<u64, TextureHandle>,
    layer_thumbnail_key: Option<(u64, u64)>,
    texture: Option<TextureHandle>,
    gl_texture: Option<glow::Texture>,
    gl_texture_id: Option<egui::TextureId>,
    gl_context: Option<Arc<glow::Context>>,
    gl_texture_size: [u32; 2],
    panel_opacity: f32,
    finger_drawing: bool,
    show_color_picker: bool,
    quick_eyedropper_enabled: bool,
    quick_eyedropper_delay_ms: u16,
    quick_eyedropper_press: Option<QuickEyedropperPress>,
    previous_color: [u8; 4],
    palette_path: PathBuf,
    palette: Vec<[u8; 4]>,
    floating_windows: Option<crate::floating_windows::FloatingWindowManager>,
    window_layout_last_saved: String,
    window_layout_pending: Option<String>,
    window_layout_dirty_since: Option<Instant>,
    frame_render_ms: f32,
    frame_copy_ms: f32,
    stroke_filter: OneEuroFilter2D,
    stabilizer_level: u8,
    stylus_guard: StylusGuard,
    active_pointer_tool: Option<PointerToolType>,
    active_native_pointer_id: Option<i32>,
    last_native_pointer_time_ns: Option<i64>,
    hardware_eraser_restore: Option<BrushSettings>,
    fps: f32,
    last_error: Option<String>,
    // Last completed storage or import operation, shown in the foreground status toast.
    last_status: Option<String>,
    show_layers: bool,
    rename_layer: Option<(u64, String)>,
    show_brush: bool,
    show_quick_brush: bool,
    show_brush_shelf: bool,
    show_settings: bool,
    show_help: bool,
    show_brush_rail: bool,
    brush_profile: usize,
    brush_library: crate::brush_library::BrushLibrary,
    brush_writer: std::io::Result<crate::brush_library::LibraryWriter>,
    custom_brushes: Vec<crate::custom_brushes::CustomBrush>,
    custom_brush_path: PathBuf,
    custom_brush_name: String,
    show_new_document_dialog: bool,
    new_canvas_vector: bool,
    vector_editor: Option<crate::vector_editor::VectorEditor>,
    vector_files: Vec<PathBuf>,
    vector_browser_return: AppScreen,
    new_document_name: String,
    new_canvas_width: String,
    new_canvas_height: String,
    android_app: AndroidApp,
    file_transfer_in_progress: bool,
    photos: photos::Gallery,
    photo_grid_open: bool,
    as_reference: bool,
    reference: Option<TextureHandle>,
    reference_width: f32,
    reference_hit: bool,
    file_browser: Option<FileBrowserState>,
    import_preview_active: bool,
    import_display_name: String,
    import_layer_name: String,
    import_drag: Option<ImportDragState>,
    canvas_input_gate: touch::CanvasInputGate,
    multi_touch_active: bool,
    multi_touch_canvas_owned: bool,
    last_gesture_pivot: Option<[f32; 2]>,
    focus_restore: Option<(bool, bool, bool, bool)>,
    left_handed: bool,
    touch_style_phone: Option<bool>,
    debug_hud: bool,
    fullscreen: bool,
}

impl DzpApp {
    fn new(
        context: &eframe::CreationContext<'_>,
        work_dir: PathBuf,
        android_app: AndroidApp,
    ) -> Result<Self, core_model::RpxError> {
        let legacy_project_dir = work_dir.join("projects");
        let project_dir = work_dir.join("saved-projects");
        let window_layout_path = work_dir.join("editor-window-layout-v1.txt");
        let editor_preferences_path = work_dir.join("editor-preferences-v1.txt");
        let editor_preferences = preferences::load(&editor_preferences_path);
        std::fs::create_dir_all(&project_dir).map_err(|error| {
            core_model::RpxError::Io(format!(
                "unable to create app-private saved-project directory: {error}"
            ))
        })?;
        let brush_library_path = work_dir.join("brush-library-v1.txt");
        let brush_library = crate::brush_library::BrushLibrary::load(&brush_library_path);
        let custom_brush_path = work_dir.join("custom-brushes-v1.txt");
        let custom_brushes = crate::custom_brushes::load(&custom_brush_path);
        let runtime = EditorRuntime::new(&work_dir)?;
        let startup_warning = runtime.startup_warning().map(str::to_owned);

        context.egui_ctx.set_visuals(theme::visuals());

        context.egui_ctx.global_style_mut(|style| {
            style.spacing.interact_size = egui::Vec2::splat(48.0);
            style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        });

        image_picker::register_ui_context(context.egui_ctx.clone(), project_dir.clone());
        storage::register_ui_context(context.egui_ctx.clone());
        android_input::register_ui_context(context.egui_ctx.clone());
        let previous_color = runtime.brush_settings().color;
        let palette_path = work_dir.join("color-palette-v1.txt");
        let palette = color_picker::load_palette(&palette_path);
        Ok(Self {
            runtime,
            project_dir,
            window_layout_path,
            editor_preferences_path,
            legacy_project_dir,
            project_paths: HashMap::new(),
            show_saved_projects: false,
            gallery_search: String::new(),
            saved_project_search: String::new(),
            show_save_dialog: false,
            save_file_name: "Untitled".to_owned(),
            screen: AppScreen::Welcome,
            thumbnail_cache: HashMap::new(),
            layer_thumbnail_cache: HashMap::new(),
            layer_thumbnail_key: None,
            texture: None,
            gl_texture: None,
            gl_texture_id: None,
            gl_context: None,
            gl_texture_size: [0, 0],
            panel_opacity: f32::from(editor_preferences.panel_opacity_percent) / 100.0,
            finger_drawing: editor_preferences.finger_drawing,
            quick_eyedropper_enabled: editor_preferences.quick_eyedropper_enabled,
            quick_eyedropper_delay_ms: editor_preferences.quick_eyedropper_delay_ms,
            quick_eyedropper_press: None,
            show_color_picker: false,
            previous_color,
            palette_path,
            palette,
            floating_windows: None,
            window_layout_last_saved: String::new(),
            window_layout_pending: None,
            window_layout_dirty_since: None,
            frame_render_ms: 0.0,
            frame_copy_ms: 0.0,
            stroke_filter: OneEuroFilter2D::new(OneEuroConfig::from_stabilizer_level(
                editor_preferences.stabilizer_level,
            )),
            stabilizer_level: editor_preferences.stabilizer_level,
            stylus_guard: StylusGuard::default(),
            active_pointer_tool: None,
            active_native_pointer_id: None,
            last_native_pointer_time_ns: None,
            hardware_eraser_restore: None,
            fps: 0.0,
            last_error: startup_warning,
            last_status: None,
            show_layers: false,
            rename_layer: None,
            show_brush: false,
            show_quick_brush: false,
            show_brush_shelf: editor_preferences.show_brush_shelf,
            show_settings: false,
            show_help: false,
            show_brush_rail: editor_preferences.show_brush_rail,
            brush_profile: 1,
            brush_library,
            brush_writer: crate::brush_library::LibraryWriter::start(brush_library_path, {
                let ctx = context.egui_ctx.clone();
                move || ctx.request_repaint()
            }),
            custom_brushes,
            custom_brush_path,
            custom_brush_name: String::new(),
            show_new_document_dialog: false,
            new_canvas_vector: false,
            vector_editor: None,
            vector_files: Vec::new(),
            vector_browser_return: AppScreen::Welcome,
            new_document_name: "Untitled".to_owned(),
            new_canvas_width: "2048".to_owned(),
            new_canvas_height: "2048".to_owned(),
            android_app,
            file_transfer_in_progress: false,
            photos: photos::Gallery::default(),
            photo_grid_open: false,
            as_reference: false,
            reference: None,
            reference_width: 150.,
            reference_hit: false,
            file_browser: None,
            import_preview_active: false,
            import_display_name: String::new(),
            import_layer_name: String::new(),
            import_drag: None,
            canvas_input_gate: touch::CanvasInputGate::default(),
            multi_touch_active: false,
            multi_touch_canvas_owned: false,
            last_gesture_pivot: None,
            focus_restore: None,
            left_handed: editor_preferences.left_handed,
            touch_style_phone: None,
            debug_hud: editor_preferences.debug_hud,
            fullscreen: false,
        })
    }

    fn dismiss_drawer_after_outside_tap(&mut self) {
        self.show_layers = false;
        self.show_brush = false;
        self.show_quick_brush = false;
        self.show_color_picker = false;
        self.show_settings = false;
    }

    fn apply_drawer_result(
        &mut self,
        kind: crate::floating_windows::FloatingWindowKind,
        rect: egui::Rect,
        action: crate::ui::floating_drawers::DrawerAction,
        open: &mut bool,
    ) {
        if action == crate::ui::floating_drawers::DrawerAction::Close {
            *open = false;
        }
        if let Some(windows) = &mut self.floating_windows {
            windows.set_rect(
                kind,
                crate::floating_windows::WindowRect {
                    x: rect.min.x,
                    y: rect.min.y,
                    width: rect.width(),
                    height: rect.height(),
                },
            );
            match action {
                crate::ui::floating_drawers::DrawerAction::Collapse => windows.collapse(kind),
                crate::ui::floating_drawers::DrawerAction::Expand => windows.expand(kind),
                crate::ui::floating_drawers::DrawerAction::Rotate => windows.rotate(kind),
                crate::ui::floating_drawers::DrawerAction::Close => {
                    windows.set_visible(kind, false)
                }
                crate::ui::floating_drawers::DrawerAction::None => {}
            }
        }
    }

    fn sync_window_rect(
        &mut self,
        kind: crate::floating_windows::FloatingWindowKind,
        rect: egui::Rect,
    ) {
        if let Some(windows) = &mut self.floating_windows {
            if rect.height() < 64.0 {
                windows.collapse(kind);
            } else {
                windows.expand(kind);
            }
            windows.set_rect(
                kind,
                crate::floating_windows::WindowRect {
                    x: rect.min.x,
                    y: rect.min.y,
                    width: rect.width(),
                    height: rect.height(),
                },
            );
        }
    }

    fn apply_builtin_brush_preset(&mut self, index: usize) -> bool {
        let Some(preset) = core_brush::BUILTIN_BRUSH_PRESETS.get(index).copied() else {
            return false;
        };
        let mut settings = self.runtime.brush_settings();
        settings.tip = preset.tip;
        settings.hardness = preset.hardness;
        settings.flow = preset.flow;
        settings.opacity = preset.opacity;
        settings.angle_degrees = preset.angle_degrees;
        settings.eraser = false;
        match self.runtime.set_brush_settings(settings) {
            Ok(()) => {
                self.runtime.select_raster_tool(RasterTool::Freehand);
                self.brush_profile = index;
                self.brush_library.record_selection(index);
                self.save_brush_library();
                true
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                false
            }
        }
    }

    fn save_brush_library(&mut self) {
        let result = match &self.brush_writer {
            Ok(writer) => writer.queue(&self.brush_library),
            Err(e) => Err(std::io::Error::other(e.to_string())),
        };
        if let Err(error) = result {
            self.last_error = Some(format!("Could not save brush library: {error}"));
        }
    }

    fn record_result(&mut self, result: core_model::Result<()>) {
        if let Err(error) = result {
            self.last_error = Some(error.to_string());
        } else {
            self.last_error = None;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Winit's Android window size covers the full ANativeWindow. NativeActivity
        // reports a separate content rect for system bars, display cutouts and IME;
        // use it as the egui viewport instead of drawing interactive controls
        // beneath Android's edge-to-edge system UI.
        let content_rect = self.safe_content_rect(ui);
        ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(content_rect));
            self.ui_in_safe_area(ui, frame);
        });
    }

    fn safe_content_rect(&self, ui: &egui::Ui) -> egui::Rect {
        let screen_rect = ui.max_rect();
        let pixels_per_point = ui.ctx().pixels_per_point().max(f32::EPSILON);
        let content = self.android_app.content_rect();
        let window_width_px = (screen_rect.width() * pixels_per_point).max(0.0);
        let window_height_px = (screen_rect.height() * pixels_per_point).max(0.0);

        let left_px = (content.left as f32).clamp(0.0, window_width_px);
        let top_px = (content.top as f32).clamp(0.0, window_height_px);
        let right_px = (content.right as f32).clamp(0.0, window_width_px);
        let bottom_px = (content.bottom as f32).clamp(0.0, window_height_px);
        let native_content_rect = (right_px > left_px && bottom_px > top_px).then(|| {
            egui::Rect::from_min_max(
                screen_rect.min + egui::vec2(left_px / pixels_per_point, top_px / pixels_per_point),
                screen_rect.min
                    + egui::vec2(right_px / pixels_per_point, bottom_px / pixels_per_point),
            )
        });

        crate::ui::layout::android_safe_content_rect(screen_rect, native_content_rect)
    }

    fn show_global_settings(&mut self, ctx: &egui::Context, safe_area_rect: egui::Rect) {
        if self.show_settings {
            let mut reset_panel_layout = false;
            let close_requested =
                crate::ui::floating_drawers::show_settings_sheet(ctx, safe_area_rect, |ui| {
                    reset_panel_layout = self.show_editor_settings_panel(ui);
                });
            if close_requested {
                self.show_settings = false;
            }

            if reset_panel_layout {
                if let Some(viewport) = self
                    .floating_windows
                    .as_ref()
                    .map(crate::floating_windows::FloatingWindowManager::viewport)
                {
                    self.floating_windows = Some(
                        crate::floating_windows::FloatingWindowManager::new(viewport),
                    );
                    crate::ui::floating_drawers::reset_floating_drawer_positions(ctx);
                    self.window_layout_pending = None;
                    self.window_layout_dirty_since = Some(Instant::now());
                    self.persist_floating_window_layout(ctx);
                    ctx.request_repaint();
                }
            }
        }
    }

    fn ui_in_safe_area(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let safe_area_rect = ui.max_rect();
        let phone_layout = ui.available_width() < 600.0 || ui.available_height() < 500.0;
        if self.touch_style_phone != Some(phone_layout) {
            touch::apply_touch_style(ui.ctx(), if phone_layout { 0.0 } else { 600.0 });
            self.touch_style_phone = Some(phone_layout);
        }
        if let Ok(writer) = &self.brush_writer
            && let Some(e) = writer.take_error()
        {
            self.last_error = Some(format!("Unable to save brush library: {e}"));
        }
        self.poll_image_picker_events(ui.ctx());
        self.reference_hit = false;
        if matches!(self.screen, AppScreen::Editor | AppScreen::Vector)
            && self.file_browser.is_none()
        {
            self.show_reference(ui.ctx());
        }
        self.poll_export_events();
        self.process_autosave(ui.ctx());

        if let Some(status) = self.last_status.as_deref() {
            egui::Area::new(egui::Id::new("dzp-status-toast"))
                .interactable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                .show(ui.ctx(), |ui| {
                    egui::Frame::default()
                        .fill(Color32::from_rgba_unmultiplied(34, 43, 54, 238))
                        .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(36)))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| ui.label(status));
                });
        }

        let dt = ui.input(|input| input.stable_dt);
        if dt.is_finite() && dt > 0.0 {
            self.fps = 1.0 / dt;
        }

        match self.screen {
            AppScreen::Welcome => {
                self.show_welcome(ui);
                self.show_file_browser_window(ui.ctx());
                self.show_global_settings(ui.ctx(), safe_area_rect);
                self.persist_floating_window_layout(ui.ctx());
                self.process_autosave(ui.ctx());
                return;
            }
            AppScreen::Gallery => {
                self.show_gallery(ui);
                self.show_file_browser_window(ui.ctx());
                self.show_global_settings(ui.ctx(), safe_area_rect);
                self.persist_floating_window_layout(ui.ctx());
                self.process_autosave(ui.ctx());
                return;
            }
            AppScreen::Vector | AppScreen::VectorProjects => {
                let _ = android_input::take_samples();
                if self.screen == AppScreen::Vector {
                    self.show_vector_editor(ui);
                    self.show_file_browser_window(ui.ctx());
                } else {
                    self.show_vector_projects(ui);
                }
                return;
            }
            AppScreen::Editor => {}
        }

        // Remember the old state as well as the new state: a tap which closes
        // a tool sheet belongs to the sheet, never to the canvas.
        let use_phone_sheets = phone_layout && safe_area_rect.height() >= 480.0;
        let phone_sheet_was_open = self.show_quick_brush
            || (use_phone_sheets
                && (self.show_brush || self.show_color_picker || self.show_layers));
        let mut return_to_gallery = false;
        let mut export_rpx = false;

        let dock_brush = self.runtime.brush_settings();
        let mut top_tool_actions = Vec::new();
        let mut top_menu_open = false;
        let shelf_fits = crate::ui::bottom_dock::inline_controls_fit(
            safe_area_rect.width(),
            safe_area_rect.height(),
        );
        let shelf_visible = shelf_fits && self.show_brush_shelf;
        egui::Panel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(theme::SURFACE))
            .show(ui, |ui| {
                ui.set_min_height(44.0);
                let (actions, menu_open) = crate::ui::top_bar::show_top_bar(
                    ui,
                    crate::ui::top_bar::TopBarState {
                        mode: self.runtime.raster_tool(),
                        eraser: dock_brush.eraser,
                        smudge: !dock_brush.eraser
                            && dock_brush.tip == core_brush::BrushTip::Smudge,
                        finger_drawing: self.finger_drawing,
                        can_edit: !self.import_preview_active
                            && !self.file_transfer_in_progress
                            && !self.runtime.has_active_stroke()
                            && !phone_sheet_was_open
                            && !self.show_settings
                            && !self.show_help,
                        can_undo: !self.runtime.has_active_stroke()
                            && !phone_sheet_was_open
                            && !self.import_preview_active
                            && self.runtime.can_undo(),
                        can_redo: !self.runtime.has_active_stroke()
                            && !phone_sheet_was_open
                            && !self.import_preview_active
                            && self.runtime.can_redo(),
                    },
                );

                top_menu_open = menu_open;
                use crate::ui::top_bar::TopBarAction as Action;
                for action in actions {
                    match action {
                        Action::FitView => {
                            self.runtime.fit_view();
                            top_menu_open = true;
                            ui.ctx().request_repaint();
                        }
                        Action::Select(mode) => {
                            self.cancel_canvas_pointer_stroke();
                            self.runtime.set_eraser_enabled(false);
                            self.runtime.select_raster_tool(mode);
                            self.dismiss_drawer_after_outside_tap();
                            top_menu_open = true;
                            ui.ctx().request_repaint();
                        }
                        Action::Tool(action) => top_tool_actions.push(action),
                        Action::ImportImage => self.begin_import_image(),
                        Action::Reference => self.begin_reference(),
                        Action::Undo => {
                            self.runtime.undo();
                            ui.ctx().request_repaint();
                        }
                        Action::Redo => {
                            self.runtime.redo();
                            ui.ctx().request_repaint();
                        }
                    }
                }
            });

        let dock_layers = self.runtime.layers();
        let active_layer_label = dock_layers
            .iter()
            .position(|layer| layer.active)
            .map(|index| format!("{}/{}", dock_layers.len() - index, dock_layers.len()))
            .unwrap_or_else(|| "—".to_owned());
        let mut dock_actions = Vec::new();
        let menu_id = egui::Id::new("dzp-tool-menu-owned");
        let previous_menu_open = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(menu_id))
            .unwrap_or(false);
        let mut menu_open = false;

        // Reserve actual workspace space instead of painting controls over the canvas.
        egui::Panel::bottom("dzp-paint-tools")
            .frame(
                egui::Frame::default()
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::symmetric(2, 1)),
            )
            .show(ui, |ui| {
                (dock_actions, menu_open) = crate::ui::bottom_dock::show_bottom_dock(
                    ui,
                    crate::ui::bottom_dock::BottomDockState {
                        smudge_active: !dock_brush.eraser
                            && dock_brush.tip == core_brush::BrushTip::Smudge,
                        eraser_active: dock_brush.eraser,
                        can_manage_project: !self.runtime.has_active_stroke()
                            && !self.import_preview_active
                            && !self.file_transfer_in_progress,
                        can_switch_tool: !self.runtime.has_active_stroke()
                            && !self.import_preview_active
                            && !self.show_settings
                            && !self.show_help
                            && !self.show_brush,
                        current_color: Color32::from_rgba_unmultiplied(
                            dock_brush.color[0],
                            dock_brush.color[1],
                            dock_brush.color[2],
                            dock_brush.color[3],
                        ),
                        previous_color: Color32::from_rgba_unmultiplied(
                            self.previous_color[0],
                            self.previous_color[1],
                            self.previous_color[2],
                            self.previous_color[3],
                        ),
                        active_layer_label: &active_layer_label,
                        brush_panel_open: self.show_brush,
                        quick_panel_open: self.show_quick_brush || shelf_visible,
                        brush_size: dock_brush.size,
                        color_panel_open: self.show_color_picker,
                        layers_panel_open: self.show_layers,
                    },
                );
            });

        menu_open |= top_menu_open;
        ui.ctx()
            .data_mut(|data| data.insert_temp(menu_id, menu_open));
        let tool_menu_owned_frame = previous_menu_open || menu_open;

        if shelf_visible {
            egui::Panel::bottom("dzp-brush-shelf")
                .frame(
                    egui::Frame::default()
                        .fill(theme::SURFACE)
                        .inner_margin(egui::Margin::symmetric(6, 1)),
                )
                .show(ui, |ui| {
                    let mut settings = self.runtime.brush_settings();
                    let mut changed = false;
                    ui.add_enabled_ui(
                        !self.runtime.has_active_stroke()
                            && !self.import_preview_active
                            && !phone_sheet_was_open
                            && !self.show_settings
                            && !self.show_help
                            && !self.file_transfer_in_progress
                            && !tool_menu_owned_frame,
                        |ui| {
                            changed = crate::ui::bottom_dock::show_inline_brush_controls(
                                ui,
                                &mut settings,
                            )
                        },
                    );
                    if changed {
                        let result = self.runtime.set_brush_settings(settings);
                        self.record_result(result);
                        ui.ctx().request_repaint();
                    }
                });
        }
        dock_actions.extend(top_tool_actions);
        let workspace_rect = ui.available_rect_before_wrap();
        let viewport = crate::floating_windows::WindowRect {
            x: workspace_rect.min.x,
            y: workspace_rect.min.y,
            width: workspace_rect.width(),
            height: workspace_rect.height(),
        };
        if let Some(windows) = &mut self.floating_windows {
            windows.set_viewport(viewport);
        } else {
            let mut windows = crate::floating_windows::FloatingWindowManager::new(viewport);
            self.restore_floating_window_layout(&mut windows);
            self.floating_windows = Some(windows);
        }
        use crate::ui::bottom_dock::BottomDockAction as DockAction;
        let mut tool_switch_owned_frame = false;
        for action in dock_actions {
            match action {
                DockAction::SaveProject => {
                    let handle = self.runtime.active_document_handle().raw();
                    self.save_file_name = self
                        .project_paths
                        .get(&handle)
                        .and_then(|path| path.file_stem())
                        .and_then(|stem| stem.to_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| self.runtime.suggested_project_file_name());
                    self.show_save_dialog = true;
                }
                DockAction::ExportProject => export_rpx = true,
                DockAction::OpenProject => self.begin_open_project_from_device(),
                DockAction::ExportPng => self.export_active_canvas_as_png(),
                DockAction::ExportJpeg => self.export_active_canvas_as_jpeg(),
                DockAction::ExportWebp => self.export_active_canvas_as_webp(),
                DockAction::Gallery => return_to_gallery = true,
                DockAction::OpenHelp | DockAction::OpenSettings => {
                    self.dismiss_drawer_after_outside_tap();
                    self.show_help = action == DockAction::OpenHelp;
                    self.show_settings = action == DockAction::OpenSettings;
                    self.quick_eyedropper_press = None;
                    self.canvas_input_gate.finish();
                }
                DockAction::OpenBrushLibrary => {
                    if self.runtime.has_active_stroke() || self.import_preview_active {
                        continue;
                    }
                    let open = !self.show_brush;
                    self.dismiss_drawer_after_outside_tap();
                    self.show_brush = open;
                }
                DockAction::ToggleQuickControls => {
                    if self.runtime.has_active_stroke() || self.import_preview_active {
                        continue;
                    }
                    if shelf_fits {
                        self.show_brush_shelf = !self.show_brush_shelf;
                        self.persist_editor_preferences();
                        self.dismiss_drawer_after_outside_tap();
                        tool_switch_owned_frame = true;
                        ui.ctx().request_repaint();
                    } else {
                        let open = !self.show_quick_brush;
                        self.dismiss_drawer_after_outside_tap();
                        self.show_quick_brush = open;
                    }
                }
                DockAction::SelectSmudge => {
                    let smudge = core_brush::BUILTIN_BRUSH_PRESETS
                        .iter()
                        .position(|preset| preset.name.eq_ignore_ascii_case("Smudge"))
                        .or_else(|| {
                            core_brush::BUILTIN_BRUSH_PRESETS
                                .iter()
                                .position(|preset| preset.tip == core_brush::BrushTip::Smudge)
                        });
                    if let Some(index) = smudge {
                        self.apply_builtin_brush_preset(index);
                    }
                    self.dismiss_drawer_after_outside_tap();
                }
                DockAction::ToggleEraser => {
                    if self.runtime.has_active_stroke() || self.import_preview_active {
                        continue;
                    }
                    let eraser = self.runtime.brush_settings().eraser;
                    self.cancel_canvas_pointer_stroke();
                    self.runtime.select_raster_tool(RasterTool::Freehand);
                    self.runtime.set_eraser_enabled(!eraser);
                    tool_switch_owned_frame = true;
                    ui.ctx().request_repaint();
                    self.dismiss_drawer_after_outside_tap();
                }
                DockAction::ToggleFingerDrawing => {
                    self.finger_drawing = !self.finger_drawing;
                    self.persist_editor_preferences();
                }
                DockAction::ResetZoom => {
                    self.runtime.set_viewport_zoom(1.0);
                    ui.ctx().request_repaint();
                }
                DockAction::OpenColorPicker => {
                    if self.runtime.has_active_stroke() || self.import_preview_active {
                        continue;
                    }
                    let open = !self.show_color_picker;
                    self.dismiss_drawer_after_outside_tap();
                    self.show_color_picker = open;
                }
                DockAction::ToggleLayers => {
                    if self.runtime.has_active_stroke() || self.import_preview_active {
                        continue;
                    }
                    let open = !self.show_layers;
                    self.dismiss_drawer_after_outside_tap();
                    self.show_layers = open && self.file_browser.is_none();
                }
            }
        }

        if export_rpx {
            self.export_active_project_to_device();
        }

        if return_to_gallery {
            if self.import_preview_active {
                self.runtime.cancel_image_import();
                self.import_preview_active = false;
                self.import_drag = None;
            }
            self.dismiss_drawer_after_outside_tap();
            self.show_help = false;
            let _ = android_input::take_samples();
            self.screen = AppScreen::Gallery;
            self.thumbnail_cache.clear();
            self.process_autosave(ui.ctx());
            return;
        }

        let storage_dialog_owned_frame = self.show_save_dialog || self.file_browser.is_some();
        self.render_save_dialog(ui.ctx());
        self.show_file_browser_window(ui.ctx());
        self.show_import_preview_panel(ui.ctx());

        if let Some(windows) = &mut self.floating_windows {
            windows.set_visible(
                crate::floating_windows::FloatingWindowKind::BrushSettings,
                false,
            );
            windows.set_visible(
                crate::floating_windows::FloatingWindowKind::Layers,
                self.show_layers && !use_phone_sheets,
            );
            windows.set_visible(
                crate::floating_windows::FloatingWindowKind::Color,
                self.show_color_picker && !use_phone_sheets,
            );
        }

        // Keep phone drawer sizing independent of saved/rendered window geometry.
        // This prevents a short first-frame drawer from shrinking its own content.
        let (phone_drawer_width, rotated_drawer_width, phone_drawer_height) =
            crate::floating_windows::phone_drawer_dimensions(crate::floating_windows::WindowRect {
                x: workspace_rect.min.x,
                y: workspace_rect.min.y,
                width: workspace_rect.width(),
                height: workspace_rect.height(),
            });

        // All three tool windows are independent. egui owns their interactive
        // chrome; the platform-independent model supplies tested geometry and
        // keeps the hit-test/z-order contract aligned with canvas input routing.
        // The brush studio is a dedicated sheet: categories and previews need
        // the full phone width rather than a narrow movable drawer.
        let phone_sheet_owned_frame = phone_sheet_was_open
            || self.show_quick_brush
            || (use_phone_sheets
                && (self.show_brush || self.show_color_picker || self.show_layers));
        if self.show_quick_brush {
            let mut settings = self.runtime.brush_settings();
            let mut changed = false;
            let close = crate::ui::floating_drawers::show_editor_sheet(
                ui.ctx(),
                workspace_rect,
                "dzp-quick-brush",
                "Size and opacity",
                true,
                |ui| changed = crate::ui::bottom_dock::show_quick_brush_controls(ui, &mut settings),
            );
            if changed {
                let result = self.runtime.set_brush_settings(settings);
                self.record_result(result);
            }
            if close {
                self.show_quick_brush = false;
                ui.ctx().request_repaint();
            }
        }
        let brush_sheet_open = self.show_brush;
        if brush_sheet_open {
            let close = crate::ui::floating_drawers::show_editor_sheet(
                ui.ctx(),
                if use_phone_sheets {
                    workspace_rect
                } else {
                    safe_area_rect
                },
                "dzp-brush-studio",
                "Brush Studio",
                false,
                |ui| self.show_brush_panel(ui),
            );
            if close {
                self.show_brush = false;
                ui.ctx().request_repaint();
            }
        }

        if self.show_layers {
            let mut open = self.show_layers;
            let kind = crate::floating_windows::FloatingWindowKind::Layers;
            let state = self
                .floating_windows
                .as_ref()
                .and_then(|windows| windows.window(kind))
                .copied();
            if use_phone_sheets {
                if crate::ui::floating_drawers::show_editor_sheet(
                    ui.ctx(),
                    workspace_rect,
                    "dzp-layers-sheet",
                    "Layers",
                    false,
                    |ui| self.show_layer_panel(ui),
                ) {
                    open = false;
                    ui.ctx().request_repaint();
                }
            } else if phone_layout {
                let collapsed = state.is_some_and(|window| window.collapsed);
                let drawer_width = state
                    .filter(|window| window.rotated)
                    .map_or(phone_drawer_width, |_| rotated_drawer_width);
                let drawer_height = phone_drawer_height;
                let (rect, action) = crate::ui::floating_drawers::show_floating_drawer(
                    ui.ctx(),
                    workspace_rect,
                    "dzp-layers-window",
                    "Layers",
                    state.map_or_else(
                        || {
                            egui::pos2(
                                if self.left_handed {
                                    workspace_rect.right() - drawer_width - 8.0
                                } else {
                                    workspace_rect.left() + 8.0
                                },
                                (workspace_rect.bottom() - phone_drawer_height - 80.0)
                                    .max(workspace_rect.top() + 56.0),
                            )
                        },
                        |window| egui::pos2(window.rect.x, window.rect.y),
                    ),
                    drawer_width,
                    drawer_height,
                    collapsed,
                    |ui| self.show_layer_panel(ui),
                );
                self.apply_drawer_result(kind, rect, action, &mut open);
            } else {
                let default_pos = state.map_or_else(
                    || {
                        egui::pos2(
                            (workspace_rect.right() - 228.0).max(workspace_rect.left()),
                            workspace_rect.top() + 60.0,
                        )
                    },
                    |window| egui::pos2(window.rect.x, window.rect.y),
                );
                let default_size = state.map_or(egui::vec2(220.0, 380.0), |window| {
                    egui::vec2(window.rect.width, window.rect.height)
                });
                let response = egui::Window::new("Layers")
                    .id(egui::Id::new("dzp-layers-window"))
                    .open(&mut open)
                    .default_pos(default_pos)
                    .default_size(default_size)
                    .min_size(egui::vec2(180.0, 160.0))
                    .max_size(egui::vec2(360.0, 720.0))
                    .constrain_to(workspace_rect)
                    .resizable(true)
                    .collapsible(true)
                    .show(ui.ctx(), |ui| self.show_layer_panel(ui));
                if let Some(response) = response {
                    self.sync_window_rect(kind, response.response.rect);
                }
            }
            self.show_layers = open && self.file_browser.is_none();
        }

        if self.show_color_picker {
            let mut open = self.show_color_picker;
            let mut settings = self.runtime.brush_settings();
            let mut color = settings.color;
            let previous_palette = self.palette.clone();
            let mut changed = false;
            let kind = crate::floating_windows::FloatingWindowKind::Color;
            let state = self
                .floating_windows
                .as_ref()
                .and_then(|windows| windows.window(kind))
                .copied();
            if use_phone_sheets {
                if crate::ui::floating_drawers::show_editor_sheet(
                    ui.ctx(),
                    workspace_rect,
                    "dzp-color-sheet",
                    "Color",
                    true,
                    |ui| {
                        changed = color_picker::show(
                            ui,
                            &mut color,
                            self.previous_color,
                            &mut self.palette,
                        )
                    },
                ) {
                    open = false;
                    ui.ctx().request_repaint();
                }
            } else if phone_layout {
                let collapsed = state.is_some_and(|window| window.collapsed);
                let drawer_width = state
                    .filter(|window| window.rotated)
                    .map_or(phone_drawer_width, |_| rotated_drawer_width);
                let drawer_height = phone_drawer_height;
                let (rect, action) = crate::ui::floating_drawers::show_floating_drawer(
                    ui.ctx(),
                    workspace_rect,
                    "dzp-color-window",
                    "Color",
                    state.map_or_else(
                        || {
                            egui::pos2(
                                if self.left_handed {
                                    workspace_rect.right() - drawer_width - 8.0
                                } else {
                                    workspace_rect.left() + 8.0
                                },
                                (workspace_rect.bottom() - phone_drawer_height - 80.0)
                                    .max(workspace_rect.top() + 56.0),
                            )
                        },
                        |window| egui::pos2(window.rect.x, window.rect.y),
                    ),
                    drawer_width,
                    drawer_height,
                    collapsed,
                    |ui| {
                        changed = color_picker::show(
                            ui,
                            &mut color,
                            self.previous_color,
                            &mut self.palette,
                        );
                    },
                );
                self.apply_drawer_result(kind, rect, action, &mut open);
            } else {
                let default_pos = state.map_or_else(
                    || {
                        egui::pos2(
                            (workspace_rect.right() - 228.0).max(workspace_rect.left()),
                            (workspace_rect.bottom() - 420.0).max(workspace_rect.top()),
                        )
                    },
                    |window| egui::pos2(window.rect.x, window.rect.y),
                );
                let default_size = state.map_or(egui::vec2(320.0, 470.0), |window| {
                    egui::vec2(window.rect.width, window.rect.height)
                });
                let response = egui::Window::new("Color")
                    .id(egui::Id::new("dzp-color-window"))
                    .open(&mut open)
                    .default_pos(default_pos)
                    .default_size(default_size)
                    .min_size(egui::vec2(220.0, 300.0))
                    .max_size(egui::vec2(420.0, 620.0))
                    .constrain_to(workspace_rect)
                    .resizable(true)
                    .collapsible(true)
                    .show(ui.ctx(), |ui| {
                        changed = color_picker::show(
                            ui,
                            &mut color,
                            self.previous_color,
                            &mut self.palette,
                        );
                    });
                if let Some(response) = response {
                    self.sync_window_rect(kind, response.response.rect);
                }
            }
            if self.palette != previous_palette
                && let Err(error) = color_picker::save_palette(&self.palette_path, &self.palette)
            {
                self.last_error = Some(format!("Unable to save palette: {error}"));
            }
            if changed || color != settings.color {
                let next_color = color;
                if next_color != settings.color {
                    self.previous_color = settings.color;
                }
                settings.color = next_color;
                if let Err(error) = self.runtime.set_brush_settings(settings) {
                    self.last_error = Some(error.to_string());
                }
            }
            self.show_color_picker = open;
        }

        let settings_owned_frame = self.show_settings;
        self.show_global_settings(ui.ctx(), safe_area_rect);
        let help_owned_frame = self.show_help;
        if help_owned_frame
            && crate::ui::floating_drawers::show_editor_sheet(
                ui.ctx(),
                safe_area_rect,
                "dzp-editor-help",
                "How to use",
                true,
                |ui| {
                    ui.heading("Drawing");
                    ui.label("Tools: tap inside a closed area to fill the active layer. Drag to draw a line, rectangle or ellipse. Choose Freehand to return.");
                    ui.label("Fill matches the exact starting color. Hide gaps in the outline before filling.");
                    ui.label("Tap the left switch to alternate between brush and eraser.");
                    ui.label("Tap the size value to hide or show the quick controls.");
                    ui.label(
                        "Tap Brushes, then a preset to return to drawing. Tap a star to add a favorite or Adjust to tune your brush.",
                    );
                    ui.label("Pinch with two fingers to zoom, pan or rotate the canvas.");
                    ui.separator();
                    ui.heading("Projects");
                    ui.label("Color opens the palette. In Layers, tap a thumbnail or use Select to change layers.");
                    ui.label(
                        "Use the three-dot menu to save images or projects, open settings or return to the gallery.",
                    );
                },
            )
        {
            self.show_help = false;
        }

        if let (Some(position), Some(windows)) = (
            ui.ctx().input(|input| input.pointer.interact_pos()),
            &mut self.floating_windows,
        ) {
            if ui
                .ctx()
                .input(|input| input.pointer.button_pressed(egui::PointerButton::Primary))
            {
                if let Some(kind) = windows.topmost_at(position.x, position.y) {
                    windows.bring_to_front(kind);
                }
            }
        }

        self.persist_floating_window_layout(ui.ctx());

        let mut rail_preview_size = None;
        if self.show_brush_rail
            && !phone_layout
            && !self.show_quick_brush
            && !tool_menu_owned_frame
            && workspace_rect.height() >= 360.0
            && !brush_sheet_open
            && !settings_owned_frame
            && !help_owned_frame
            && !self.runtime.has_active_stroke()
            && !self.show_brush
            && !self.show_layers
            && !self.show_color_picker
            && !self.show_settings
        {
            let mut brush_settings = self.runtime.brush_settings();
            let mut rail_state = crate::ui::side_brush_rail::RailState {
                brush_size: brush_settings.size,
                opacity: brush_settings.opacity,
                zoom: self.runtime.viewport_zoom(),
                finger_drawing: self.finger_drawing,
                left_side: !self.left_handed,
            };
            let rail = crate::ui::side_brush_rail::show_side_brush_rail(
                ui.ctx(),
                workspace_rect,
                &mut rail_state,
            );
            if rail.size_changed || rail.opacity_changed {
                crate::ui::side_brush_rail::apply_rail_to_brush(&mut brush_settings, &rail_state);
                let result = self.runtime.set_brush_settings(brush_settings);
                self.record_result(result);
            }
            if let Some(action) = rail.action {
                match action {
                    crate::ui::side_brush_rail::RailAction::ToggleFingerDrawing => {
                        self.finger_drawing = !self.finger_drawing;
                        self.persist_editor_preferences();
                    }
                    crate::ui::side_brush_rail::RailAction::ResetZoom => {
                        self.runtime.set_viewport_zoom(1.0);
                        ui.ctx().request_repaint();
                    }
                }
            }
            rail_preview_size = rail.preview_size;
        }

        let mut brush_preview: Option<(f32, egui::Pos2)> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                let available = ui.available_size().max(egui::Vec2::splat(1.0));
                let response = ui.allocate_response(available, Sense::click_and_drag());
                let pixels_per_point = ui.ctx().pixels_per_point().max(f32::EPSILON);
                if let Some(size) = rail_preview_size {
                    brush_preview = Some((size, response.rect.center()));
                }
                let width = (response.rect.width() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;
                let height = (response.rect.height() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;

                // Route input after overlays register their widgets, but before
                // uploading the canvas so ordinary strokes appear in this frame.
                // On the first frame or a resize, prepare the viewport first so
                // input is mapped using the new surface dimensions.
                let viewport_ready = self.runtime.frame_size() == [width, height];
                let modal_owned_frame = phone_sheet_owned_frame
                    || brush_sheet_open
                    || settings_owned_frame
                    || self.show_settings
                    || tool_menu_owned_frame
                    || tool_switch_owned_frame
                    || help_owned_frame
                    || storage_dialog_owned_frame
                    || self.reference_hit
                    || self.show_save_dialog
                    || self.file_browser.is_some();
                let input_error = if modal_owned_frame {
                    // A closing tap still belongs to the modal for this frame.
                    let _ = android_input::take_samples();
                    self.cancel_canvas_pointer_stroke();
                    self.stylus_guard.cancel_all();
                    self.multi_touch_active = false;
                    self.multi_touch_canvas_owned = false;
                    self.last_gesture_pivot = None;
                    None
                } else if viewport_ready {
                    let previous_error = self.last_error.take();
                    self.route_canvas_pointer(ui, &response);
                    std::mem::replace(&mut self.last_error, previous_error)
                } else {
                    None
                };
                self.update_canvas_texture(ui.ctx(), frame, width, height);
                if !viewport_ready && !modal_owned_frame {
                    self.route_canvas_pointer(ui, &response);
                } else if let Some(error) = input_error {
                    // A successful texture upload clears the previous error,
                    // not an input error reported during this frame.
                    self.last_error = Some(error);
                }
                let canvas_texture_id = self
                    .gl_texture_id
                    .or_else(|| self.texture.as_ref().map(TextureHandle::id));
                if let Some(texture_id) = canvas_texture_id {
                    ui.painter().image(
                        texture_id,
                        response.rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                if let Some(path) = self.runtime.shape_preview() {
                    let points = path
                        .into_iter()
                        .map(|(x, y)| response.rect.min + egui::vec2(x, y) / pixels_per_point)
                        .collect();
                    let settings = self.runtime.brush_settings();
                    let [r, g, b, a] = settings.color;
                    let alpha = (a as f32 * settings.opacity).round() as u8;
                    let color = Color32::from_rgba_unmultiplied(r, g, b, alpha);
                    let width = settings.size * self.runtime.viewport_zoom() / pixels_per_point;
                    ui.painter()
                        .with_clip_rect(response.rect)
                        .add(egui::Shape::line(
                            points,
                            egui::Stroke::new(width.max(0.75), color),
                        ));
                }

                let memory = self.runtime.memory_usage();
                if self.debug_hud {
                    diagnostics::paint_memory_hud(
                        ui,
                        response.rect,
                        self.fps,
                        &memory,
                        self.frame_render_ms,
                        self.frame_copy_ms,
                        self.runtime.presentation_buffer_bytes(),
                    );
                }

                if let Some(error) = &self.last_error {
                    ui.painter().text(
                        response.rect.center(),
                        egui::Align2::CENTER_CENTER,
                        error,
                        egui::FontId::proportional(14.0),
                        Color32::from_rgb(255, 130, 130),
                    );
                }
            });

        if let Some((size, center)) = brush_preview {
            let settings = self.runtime.brush_settings();
            let color = Color32::from_rgba_unmultiplied(
                settings.color[0],
                settings.color[1],
                settings.color[2],
                settings.color[3],
            );
            let preview_painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("dzp-brush-preview"),
            ));
            paint_brush_preview(
                &preview_painter,
                center,
                size,
                self.runtime.viewport_zoom(),
                settings.opacity,
                color,
            );
            // This preview is static; egui input and state changes schedule repaint.
        }

        self.process_autosave(ui.ctx());
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        DzpApp::ui(self, ui, frame);
    }
}
