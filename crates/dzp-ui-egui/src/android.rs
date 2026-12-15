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

mod color_picker;
mod diagnostics;
mod gallery;
mod image_import;
mod image_picker;
mod input_router;
mod lifecycle;
mod panels;
mod persistence;
mod preferences;
mod presentation;
mod storage;
use crate::touch;

use crate::image_export::{write_rgba_jpeg_atomic, write_rgba_webp_atomic};
use crate::png_export::write_rgba_png_atomic;
use crate::project_paths::safe_project_stem;
use crate::runtime::{BrushSettings, EditorRuntime};
use crate::ui::brush_preview::paint_brush_preview;
use image_picker::ImagePickerEvent;

const DEFAULT_PANEL_OPACITY: f32 = 0.82;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    Welcome,
    Gallery,
    Editor,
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
    show_save_dialog: bool,
    save_file_name: String,
    screen: AppScreen,
    thumbnail_cache: HashMap<u64, TextureHandle>,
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
    show_settings: bool,
    show_brush_rail: bool,
    brush_profile: usize,
    show_new_document_dialog: bool,
    new_document_name: String,
    new_canvas_width: String,
    new_canvas_height: String,
    android_app: AndroidApp,
    file_transfer_in_progress: bool,
    file_browser: Option<FileBrowserState>,
    import_preview_active: bool,
    import_display_name: String,
    import_layer_name: String,
    import_drag: Option<ImportDragState>,
    canvas_input_gate: touch::CanvasInputGate,
    multi_touch_active: bool,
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
        let runtime = EditorRuntime::new(work_dir)?;
        let startup_warning = runtime.startup_warning().map(str::to_owned);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(25, 30, 37);
        visuals.window_fill = Color32::from_rgb(36, 43, 52);
        visuals.extreme_bg_color = Color32::from_rgb(16, 20, 25);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(31, 38, 47);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 54, 66);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(56, 70, 85);
        visuals.selection.bg_fill = Color32::from_rgb(74, 94, 111);
        context.egui_ctx.set_visuals(visuals);

        context.egui_ctx.global_style_mut(|style| {
            style.spacing.interact_size = egui::Vec2::splat(48.0);
            style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        });

        image_picker::register_ui_context(context.egui_ctx.clone(), project_dir.clone());
        storage::register_ui_context(context.egui_ctx.clone());
        android_input::register_ui_context(context.egui_ctx.clone());
        let previous_color = runtime.brush_settings().color;
        Ok(Self {
            runtime,
            project_dir,
            window_layout_path,
            editor_preferences_path,
            legacy_project_dir,
            project_paths: HashMap::new(),
            show_saved_projects: false,
            show_save_dialog: false,
            save_file_name: "Untitled".to_owned(),
            screen: AppScreen::Welcome,
            thumbnail_cache: HashMap::new(),
            texture: None,
            gl_texture: None,
            gl_texture_id: None,
            gl_context: None,
            gl_texture_size: [0, 0],
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: true,
            quick_eyedropper_enabled: editor_preferences.quick_eyedropper_enabled,
            quick_eyedropper_delay_ms: editor_preferences.quick_eyedropper_delay_ms,
            quick_eyedropper_press: None,
            show_color_picker: false,
            previous_color,
            floating_windows: None,
            window_layout_last_saved: String::new(),
            window_layout_pending: None,
            window_layout_dirty_since: None,
            frame_render_ms: 0.0,
            frame_copy_ms: 0.0,
            stroke_filter: OneEuroFilter2D::default(),
            stabilizer_level: 0,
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
            show_settings: false,
            show_brush_rail: true,
            brush_profile: 1,
            show_new_document_dialog: false,
            new_document_name: "Untitled".to_owned(),
            new_canvas_width: "2048".to_owned(),
            new_canvas_height: "2048".to_owned(),
            android_app,
            file_transfer_in_progress: false,
            file_browser: None,
            import_preview_active: false,
            import_display_name: String::new(),
            import_layer_name: String::new(),
            import_drag: None,
            canvas_input_gate: touch::CanvasInputGate::default(),
            multi_touch_active: false,
            last_gesture_pivot: None,
            focus_restore: None,
            left_handed: false,
            touch_style_phone: None,
            debug_hud: false,
            fullscreen: false,
        })
    }

    fn dismiss_drawer_after_outside_tap(&mut self) {
        self.show_layers = false;
        self.show_brush = false;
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

    fn apply_builtin_brush_preset(&mut self, index: usize) {
        let Some(preset) = core_brush::BUILTIN_BRUSH_PRESETS.get(index).copied() else {
            return;
        };
        let mut settings = self.runtime.brush_settings();
        settings.tip = preset.tip;
        settings.hardness = preset.hardness;
        settings.flow = preset.flow;
        settings.opacity = preset.opacity;
        settings.angle_degrees = preset.angle_degrees;
        settings.eraser = false;
        let result = self.runtime.set_brush_settings(settings);
        self.record_result(result);
        self.brush_profile = index;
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

    fn ui_in_safe_area(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let safe_area_rect = ui.max_rect();
        let viewport = crate::floating_windows::WindowRect {
            x: safe_area_rect.min.x,
            y: safe_area_rect.min.y,
            width: safe_area_rect.width(),
            height: safe_area_rect.height(),
        };
        if let Some(windows) = &mut self.floating_windows {
            windows.set_viewport(viewport);
        } else {
            let mut windows = crate::floating_windows::FloatingWindowManager::new(viewport);
            self.restore_floating_window_layout(&mut windows);
            self.floating_windows = Some(windows);
        }
        let phone_layout = ui.available_width() < 600.0;
        let compact_mobile_layout = ui.available_width() < 720.0;
        if self.touch_style_phone != Some(phone_layout) {
            touch::apply_touch_style(ui.ctx(), ui.available_width());
            self.touch_style_phone = Some(phone_layout);
        }
        self.poll_image_picker_events();
        self.poll_export_events();
        self.process_autosave(ui.ctx());

        if let Some(status) = self.last_status.as_deref() {
            egui::Area::new(egui::Id::new("dzp-status-toast"))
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
                self.process_autosave(ui.ctx());
                return;
            }
            AppScreen::Gallery => {
                self.show_gallery(ui);
                self.show_file_browser_window(ui.ctx());
                self.process_autosave(ui.ctx());
                return;
            }
            AppScreen::Editor => {}
        }

        let mut return_to_gallery = false;
        let mut export_rpx = false;

        egui::Panel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                ui.set_min_height(52.0);
                let actions = crate::ui::top_bar::show_top_bar(
                    ui,
                    crate::ui::top_bar::TopBarState {
                        can_edit: !self.import_preview_active && !self.file_transfer_in_progress,
                        can_undo: self.runtime.can_undo(),
                        can_redo: self.runtime.can_redo(),
                        settings_open: self.show_settings,
                        compact_phone: compact_mobile_layout,
                    },
                );

                use crate::ui::top_bar::TopBarAction as Action;
                for action in actions {
                    match action {
                        Action::Gallery => return_to_gallery = true,
                        Action::Save => {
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
                        Action::SaveAs => export_rpx = true,
                        Action::OpenProject => self.begin_open_project_from_device(),
                        Action::ImportImage => self.begin_import_image(),
                        Action::ExportPng => self.export_active_canvas_as_png(),
                        Action::ExportJpeg => self.export_active_canvas_as_jpeg(),
                        Action::ExportWebp => self.export_active_canvas_as_webp(),
                        Action::ResetZoom => {
                            self.runtime.set_viewport_zoom(1.0);
                            ui.ctx().request_repaint();
                        }
                        Action::Undo => {
                            self.runtime.undo();
                            ui.ctx().request_repaint();
                        }
                        Action::Redo => {
                            self.runtime.redo();
                            ui.ctx().request_repaint();
                        }
                        Action::OpenSettings => {
                            self.show_settings = !self.show_settings;
                            if self.show_settings {
                                self.show_brush = false;
                                self.show_layers = false;
                                self.show_color_picker = false;
                                self.quick_eyedropper_press = None;
                                self.canvas_input_gate.finish();
                            }
                        }
                    }
                }
            });

        let dock_layers = self.runtime.layers();
        let active_layer_label = dock_layers
            .iter()
            .position(|layer| layer.active)
            .map(|index| format!("{}/{}", index + 1, dock_layers.len()))
            .unwrap_or_else(|| "—".to_owned());
        let dock_brush = self.runtime.brush_settings();
        let mut dock_actions = Vec::new();

        // Keep the painting tools at the top-right edge, matching the one-hand
        // toolbar pattern used by mobile drawing applications. The old bottom
        // strip consumed valuable canvas height; the left Size/Opacity rail stays
        // independently edge-anchored for the non-dominant hand.
        let tool_strip_width = (safe_area_rect.width() - 16.0).clamp(160.0, 324.0);
        let tool_strip_position = egui::pos2(
            (safe_area_rect.right() - tool_strip_width - 12.0).max(safe_area_rect.left() + 4.0),
            safe_area_rect.top() + 56.0,
        );
        egui::Area::new(egui::Id::new("dzp-top-right-paint-tools"))
            .order(egui::Order::Foreground)
            .fixed_pos(tool_strip_position)
            .show(ui.ctx(), |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgb(19, 24, 31))
                    .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(40)))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_min_width(tool_strip_width);
                        ui.set_max_width(tool_strip_width);
                        dock_actions = crate::ui::bottom_dock::show_bottom_dock(
                            ui,
                            crate::ui::bottom_dock::BottomDockState {
                                brush_active: !dock_brush.eraser
                                    && dock_brush.tip != core_brush::BrushTip::Smudge,
                                smudge_active: !dock_brush.eraser
                                    && dock_brush.tip == core_brush::BrushTip::Smudge,
                                eraser_active: dock_brush.eraser,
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
                                color_panel_open: self.show_color_picker,
                                layers_panel_open: self.show_layers,
                            },
                        );
                    });
            });
        use crate::ui::bottom_dock::BottomDockAction as DockAction;
        for action in dock_actions {
            match action {
                DockAction::OpenBrushLibrary => {
                    let mut settings = self.runtime.brush_settings();
                    if settings.eraser {
                        settings.eraser = false;
                        let result = self.runtime.set_brush_settings(settings);
                        self.record_result(result);
                    }
                    if settings.tip == core_brush::BrushTip::Smudge {
                        let fallback = if self.brush_profile
                            < core_brush::BUILTIN_BRUSH_PRESETS.len()
                            && core_brush::BUILTIN_BRUSH_PRESETS[self.brush_profile].tip
                                != core_brush::BrushTip::Smudge
                        {
                            Some(self.brush_profile)
                        } else {
                            core_brush::BUILTIN_BRUSH_PRESETS
                                .iter()
                                .position(|preset| preset.tip == core_brush::BrushTip::Round)
                        };
                        if let Some(index) = fallback {
                            self.apply_builtin_brush_preset(index);
                        }
                    }
                    self.show_settings = false;
                    let open = !self.show_brush;
                    self.show_brush = open;
                    if open {
                        self.show_layers = false;
                        self.show_color_picker = false;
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
                    self.show_settings = false;
                    self.show_brush = false;
                    self.show_layers = false;
                    self.show_color_picker = false;
                }
                DockAction::SelectEraser => {
                    self.runtime.set_eraser_enabled(true);
                    self.show_settings = false;
                    self.show_brush = false;
                    self.show_layers = false;
                    self.show_color_picker = false;
                }
                DockAction::OpenColorPicker => {
                    self.show_settings = false;
                    self.show_color_picker = !self.show_color_picker;
                    if self.show_color_picker {
                        self.show_brush = false;
                        self.show_layers = false;
                    }
                }
                DockAction::ToggleLayers => {
                    self.show_settings = false;
                    self.show_layers = !self.show_layers;
                    if self.show_layers {
                        self.show_brush = false;
                        self.show_color_picker = false;
                    }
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
            self.screen = AppScreen::Gallery;
            self.thumbnail_cache.clear();
            self.process_autosave(ui.ctx());
            return;
        }

        self.render_save_dialog(ui.ctx());
        self.show_file_browser_window(ui.ctx());
        self.show_import_preview_panel(ui.ctx());

        if let Some(windows) = &mut self.floating_windows {
            windows.set_visible(
                crate::floating_windows::FloatingWindowKind::BrushSettings,
                self.show_brush,
            );
            windows.set_visible(
                crate::floating_windows::FloatingWindowKind::Layers,
                self.show_layers,
            );
            windows.set_visible(
                crate::floating_windows::FloatingWindowKind::Color,
                self.show_color_picker,
            );
        }

        // Keep phone drawer sizing independent of saved/rendered window geometry.
        // This prevents a short first-frame drawer from shrinking its own content.
        let (phone_drawer_width, rotated_drawer_width, phone_drawer_height) =
            crate::floating_windows::phone_drawer_dimensions(crate::floating_windows::WindowRect {
                x: safe_area_rect.min.x,
                y: safe_area_rect.min.y,
                width: safe_area_rect.width(),
                height: safe_area_rect.height(),
            });

        // All three tool windows are independent. egui owns their interactive
        // chrome; the platform-independent model supplies tested geometry and
        // keeps the hit-test/z-order contract aligned with canvas input routing.
        if self.show_brush {
            let mut open = self.show_brush;
            let kind = crate::floating_windows::FloatingWindowKind::BrushSettings;
            let state = self
                .floating_windows
                .as_ref()
                .and_then(|windows| windows.window(kind))
                .copied();
            if phone_layout {
                let collapsed = state.is_some_and(|window| window.collapsed);
                let drawer_width = state
                    .filter(|window| window.rotated)
                    .map_or(phone_drawer_width, |_| rotated_drawer_width);
                let drawer_height = phone_drawer_height;
                let (rect, action) = crate::ui::floating_drawers::show_floating_drawer(
                    ui.ctx(),
                    safe_area_rect,
                    "dzp-brush-window",
                    "Brush settings",
                    state.map_or_else(
                        || {
                            egui::pos2(
                                if self.left_handed {
                                    safe_area_rect.right() - drawer_width - 8.0
                                } else {
                                    safe_area_rect.left() + 8.0
                                },
                                safe_area_rect.top() + 60.0,
                            )
                        },
                        |window| egui::pos2(window.rect.x, window.rect.y),
                    ),
                    drawer_width,
                    drawer_height,
                    collapsed,
                    |ui| self.show_brush_panel(ui),
                );
                self.apply_drawer_result(kind, rect, action, &mut open);
            } else {
                let default_pos = state.map_or_else(
                    || egui::pos2(safe_area_rect.left() + 8.0, safe_area_rect.top() + 60.0),
                    |window| egui::pos2(window.rect.x, window.rect.y),
                );
                let default_size = state.map_or(egui::vec2(220.0, 320.0), |window| {
                    egui::vec2(window.rect.width, window.rect.height)
                });
                let response = egui::Window::new("Brush settings")
                    .id(egui::Id::new("dzp-brush-window"))
                    .open(&mut open)
                    .default_pos(default_pos)
                    .default_size(default_size)
                    .min_size(egui::vec2(180.0, 120.0))
                    .max_size(egui::vec2(420.0, 640.0))
                    .constrain_to(safe_area_rect)
                    .resizable(true)
                    .collapsible(true)
                    .show(ui.ctx(), |ui| self.show_brush_panel(ui));
                if let Some(response) = response {
                    self.sync_window_rect(kind, response.response.rect);
                }
            }
            self.show_brush = open;
        }

        if self.show_layers {
            let mut open = self.show_layers;
            let kind = crate::floating_windows::FloatingWindowKind::Layers;
            let state = self
                .floating_windows
                .as_ref()
                .and_then(|windows| windows.window(kind))
                .copied();
            if phone_layout {
                let collapsed = state.is_some_and(|window| window.collapsed);
                let drawer_width = state
                    .filter(|window| window.rotated)
                    .map_or(phone_drawer_width, |_| rotated_drawer_width);
                let drawer_height = phone_drawer_height;
                let (rect, action) = crate::ui::floating_drawers::show_floating_drawer(
                    ui.ctx(),
                    safe_area_rect,
                    "dzp-layers-window",
                    "Layers",
                    state.map_or_else(
                        || {
                            egui::pos2(
                                if self.left_handed {
                                    safe_area_rect.right() - drawer_width - 8.0
                                } else {
                                    safe_area_rect.left() + 8.0
                                },
                                (safe_area_rect.bottom() - phone_drawer_height - 80.0)
                                    .max(safe_area_rect.top() + 56.0),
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
                            (safe_area_rect.right() - 228.0).max(safe_area_rect.left()),
                            safe_area_rect.top() + 60.0,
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
                    .constrain_to(safe_area_rect)
                    .resizable(true)
                    .collapsible(true)
                    .show(ui.ctx(), |ui| self.show_layer_panel(ui));
                if let Some(response) = response {
                    self.sync_window_rect(kind, response.response.rect);
                }
            }
            self.show_layers = open;
        }

        if self.show_color_picker {
            let mut open = self.show_color_picker;
            let mut settings = self.runtime.brush_settings();
            let mut color = settings.color;
            let mut changed = false;
            let kind = crate::floating_windows::FloatingWindowKind::Color;
            let state = self
                .floating_windows
                .as_ref()
                .and_then(|windows| windows.window(kind))
                .copied();
            if phone_layout {
                let collapsed = state.is_some_and(|window| window.collapsed);
                let drawer_width = state
                    .filter(|window| window.rotated)
                    .map_or(phone_drawer_width, |_| rotated_drawer_width);
                let drawer_height = phone_drawer_height;
                let (rect, action) = crate::ui::floating_drawers::show_floating_drawer(
                    ui.ctx(),
                    safe_area_rect,
                    "dzp-color-window",
                    "Color",
                    state.map_or_else(
                        || {
                            egui::pos2(
                                if self.left_handed {
                                    safe_area_rect.right() - drawer_width - 8.0
                                } else {
                                    safe_area_rect.left() + 8.0
                                },
                                (safe_area_rect.bottom() - phone_drawer_height - 80.0)
                                    .max(safe_area_rect.top() + 56.0),
                            )
                        },
                        |window| egui::pos2(window.rect.x, window.rect.y),
                    ),
                    drawer_width,
                    drawer_height,
                    collapsed,
                    |ui| {
                        changed = color_picker::show(ui, &mut color, self.previous_color);
                    },
                );
                self.apply_drawer_result(kind, rect, action, &mut open);
            } else {
                let default_pos = state.map_or_else(
                    || {
                        egui::pos2(
                            (safe_area_rect.right() - 228.0).max(safe_area_rect.left()),
                            (safe_area_rect.bottom() - 420.0).max(safe_area_rect.top()),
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
                    .constrain_to(safe_area_rect)
                    .resizable(true)
                    .collapsible(true)
                    .show(ui.ctx(), |ui| {
                        changed = color_picker::show(ui, &mut color, self.previous_color);
                    });
                if let Some(response) = response {
                    self.sync_window_rect(kind, response.response.rect);
                }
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

        if self.show_settings {
            let mut reset_panel_layout = false;
            let close_requested =
                crate::ui::floating_drawers::show_settings_sheet(ui.ctx(), safe_area_rect, |ui| {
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
                    crate::ui::floating_drawers::reset_floating_drawer_positions(ui.ctx());
                    self.window_layout_pending = None;
                    self.window_layout_dirty_since = Some(Instant::now());
                    ui.ctx().request_repaint();
                }
            }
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
                safe_area_rect.shrink2(egui::vec2(0.0, 68.0)),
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
                    }
                    crate::ui::side_brush_rail::RailAction::ResetZoom => {
                        self.runtime.set_viewport_zoom(1.0);
                        ui.ctx().request_repaint();
                    }
                }
            }
            rail_preview_size = rail.preview_size;
        }

        // Draw this after movable floating controls so the Settings shortcut remains
        // reachable even when a user drags the Size/Opacity shelf near the top edge.
        if compact_mobile_layout
            && !self.show_settings
            && crate::ui::top_bar::show_compact_settings_button(
                ui.ctx(),
                safe_area_rect,
                self.show_settings,
            )
        {
            self.show_settings = !self.show_settings;
            if self.show_settings {
                self.show_brush = false;
                self.show_layers = false;
                self.show_color_picker = false;
                self.quick_eyedropper_press = None;
                self.canvas_input_gate.finish();
            }
        }

        let mut brush_preview: Option<(f32, egui::Pos2)> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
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
                let input_error = if viewport_ready {
                    let previous_error = self.last_error.take();
                    self.route_canvas_pointer(ui, &response);
                    std::mem::replace(&mut self.last_error, previous_error)
                } else {
                    None
                };
                self.update_canvas_texture(ui.ctx(), frame, width, height);
                if !viewport_ready {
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
