#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::path::PathBuf;

use crate::input::{self, NativePointerSample};
use eframe::egui::{self, Color32, RichText, Sense};
use winit::platform::android::activity::AndroidApp;

#[path = "ui/diagnostics.rs"]
mod diagnostics;
#[path = "ui/gallery.rs"]
mod gallery;
#[path = "ui/image_import.rs"]
mod image_import;
#[path = "input/router.rs"]
mod input_router;
#[path = "platform/activity.rs"]
mod lifecycle;
#[path = "ui/panels.rs"]
mod panels;
#[path = "ui/persistence.rs"]
mod persistence;
#[path = "render/canvas_texture.rs"]
mod presentation;
#[path = "input/state.rs"]
mod input_state;
#[path = "ui/state.rs"]
mod ui_state;
use crate::touch;

use crate::image_export::{write_rgba_jpeg_atomic, write_rgba_webp_atomic};
use crate::png_export::write_rgba_png_atomic;
use crate::project_paths::safe_project_stem;
use crate::runtime::EditorRuntime;
use crate::ui::brush_preview::paint_brush_preview;
use crate::ui::compact_hud::{paint_compact_hud, FrameTimings, MemorySummary};
use crate::ui::floating_drawers::{is_phone, show_floating_drawer};
use crate::ui::side_brush_rail::{
    apply_rail_to_brush, show_side_brush_rail, RailAction, RailState,
};
use crate::ui::top_bar::{show_top_bar, TopBarAction, TopBarState};
use crate::platform::image_picker;
use crate::platform::image_picker::ImagePickerEvent;
use crate::platform::project_file_picker;
use crate::platform::project_file_picker::ProjectFileEvent;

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

struct DzpApp {
    ui: ui_state::UiState,
    input: input_state::InputState,
    render: presentation::RenderState,
    runtime: EditorRuntime,
    project_dir: PathBuf,
    legacy_project_dir: PathBuf,
    project_paths: HashMap<u64, PathBuf>,
    android_app: AndroidApp,
}

impl DzpApp {
    fn new(
        context: &eframe::CreationContext<'_>,
        work_dir: PathBuf,
        android_app: AndroidApp,
    ) -> Result<Self, core_model::RpxError> {
        let legacy_project_dir = work_dir.join("projects");
        let project_dir = work_dir.join("saved-projects");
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

        image_picker::register_ui_context(context.egui_ctx.clone());
        project_file_picker::register_ui_context(context.egui_ctx.clone());
        input::register_ui_context(context.egui_ctx.clone());
        Ok(Self {
            ui: ui_state::UiState {
                show_saved_projects: false,
                show_save_dialog: false,
                save_file_name: "Untitled".to_owned(),
                screen: AppScreen::Welcome,
                thumbnail_cache: HashMap::new(),
                texture: None,
                panel_opacity: DEFAULT_PANEL_OPACITY,
                finger_drawing: true,
                show_debug_hud: false,
                brush_rail_left: true,
                show_color_picker: false,
                drawer_restore: None,
                fps: 0.0,
                last_error: startup_warning,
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
                focus_restore: None,
                left_handed: false,
                touch_style_phone: None,
                debug_hud: false,
            },
            input: input_state::InputState::default(),
            render: presentation::RenderState::default(),
            runtime,
            project_dir,
            legacy_project_dir,
            project_paths: HashMap::new(),
            android_app,
        })
    }

    fn dismiss_drawer_after_outside_tap(
        &mut self,
        context: &egui::Context,
        safe_rect: egui::Rect,
        drawer_rect: egui::Rect,
    ) {
        let position = context.input(|input| input.pointer.interact_pos());
        let outside = position.is_some_and(|position| !drawer_rect.contains(position));
        let left_inset = if self.ui.left_handed { 8.0 } else { 64.0 };
        let right_inset = if self.ui.left_handed { 64.0 } else { 8.0 };
        let canvas_tap = outside
            && position.is_some_and(|position| {
                position.y >= safe_rect.top() + 52.0
                    && position.y <= safe_rect.bottom()
                    && position.x >= safe_rect.left() + left_inset
                    && position.x <= safe_rect.right() - right_inset
            });
        if canvas_tap && !self.ui.import_preview_active && self.ui.focus_restore.is_none() {
            self.ui.focus_restore = Some((self.ui.show_layers, self.ui.show_brush, self.ui.show_color_picker));
        }
        self.ui.show_layers = false;
        self.ui.show_brush = false;
        self.ui.show_color_picker = false;
    }

    fn record_result(&mut self, result: core_model::Result<()>) {
        if let Err(error) = result {
            self.ui.last_error = Some(error.to_string());
        } else {
            self.ui.last_error = None;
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

        // An empty content rect can be reported during initial Activity startup.
        // Fall back to the full window until NativeActivity publishes its layout.
        if right_px <= left_px || bottom_px <= top_px {
            return screen_rect;
        }

        egui::Rect::from_min_max(
            screen_rect.min + egui::vec2(left_px / pixels_per_point, top_px / pixels_per_point),
            screen_rect.min + egui::vec2(right_px / pixels_per_point, bottom_px / pixels_per_point),
        )
    }

    fn ui_in_safe_area(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let safe_area_rect = ui.max_rect();
        let phone_layout = ui.available_width() < 600.0;
        if self.ui.touch_style_phone != Some(phone_layout) {
            touch::apply_touch_style(ui.ctx(), ui.available_width());
            self.ui.touch_style_phone = Some(phone_layout);
        }
        self.poll_image_picker_events();
        self.poll_project_file_events();
        self.process_autosave(ui.ctx());
        let dt = ui.input(|input| input.stable_dt);
        if dt.is_finite() && dt > 0.0 {
            self.ui.fps = 1.0 / dt;
        }

        match self.ui.screen {
            AppScreen::Welcome => {
                self.show_welcome(ui);
                self.process_autosave(ui.ctx());
                return;
            }
            AppScreen::Gallery => {
                self.show_gallery(ui);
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
                ui.set_max_height(52.0);
                let brush = self.runtime.brush_settings();
                let actions = crate::ui::top_bar::show_top_bar(
                    ui,
                    crate::ui::top_bar::TopBarState {
                        can_edit: !self.ui.import_preview_active && !self.ui.file_transfer_in_progress,
                        eraser_active: brush.eraser,
                        can_undo: true,
                        can_redo: true,
                        debug_hud: self.ui.debug_hud,
                        left_handed: self.ui.left_handed,
                        color: Color32::from_rgba_unmultiplied(
                            brush.color[0], brush.color[1], brush.color[2], brush.color[3],
                        ),
                    },
                );
                for action in actions {
                    use crate::ui::top_bar::TopBarAction as Action;
                    match action {
                        Action::Gallery => return_to_gallery = true,
                        Action::Save => {
                            let handle = self.runtime.active_document_handle().raw();
                            self.ui.save_file_name = self
                                .project_paths
                                .get(&handle)
                                .and_then(|path| path.file_stem())
                                .and_then(|stem| stem.to_str())
                                .map(str::to_owned)
                                .unwrap_or_else(|| self.runtime.suggested_project_file_name());
                            self.ui.show_save_dialog = true;
                        }
                        Action::SaveAs => export_rpx = true,
                        Action::OpenProject => self.begin_open_project_from_device(),
                        Action::ImportImage => image_picker::launch(&self.android_app),
                        Action::ExportPng => self.export_active_canvas_as_png(),
                        Action::ExportJpeg => self.export_active_canvas_as_jpeg(),
                        Action::ExportWebp => self.export_active_canvas_as_webp(),
                        Action::ToggleDebugHud => self.ui.debug_hud = !self.ui.debug_hud,
                        Action::ToggleHandedness => self.ui.left_handed = !self.ui.left_handed,
                        Action::Undo => {
                            self.runtime.undo();
                            ui.ctx().request_repaint();
                        }
                        Action::Redo => {
                            self.runtime.redo();
                            ui.ctx().request_repaint();
                        }
                        Action::Brush => {
                            self.runtime.set_eraser_enabled(false);
                            self.ui.show_brush = false;
                            self.ui.show_layers = false;
                            self.ui.show_color_picker = false;
                        }
                        Action::Eraser => {
                            self.runtime.set_eraser_enabled(true);
                            self.ui.show_brush = false;
                            self.ui.show_layers = false;
                            self.ui.show_color_picker = false;
                        }
                        Action::ToggleBrushSettings => {
                            self.ui.show_brush = !self.ui.show_brush;
                            if self.ui.show_brush {
                                self.ui.show_layers = false;
                                self.ui.show_color_picker = false;
                            }
                        }
                        Action::ToggleLayers => {
                            self.ui.show_layers = !self.ui.show_layers;
                            if self.ui.show_layers {
                                self.ui.show_brush = false;
                                self.ui.show_color_picker = false;
                            }
                        }
                        Action::OpenColorPicker => {
                            self.ui.show_color_picker = !self.ui.show_color_picker;
                            if self.ui.show_color_picker {
                                self.ui.show_brush = false;
                                self.ui.show_layers = false;
                            }
                        }
                    }
                }
            });

        if export_rpx {
            self.export_active_project_to_device();
        }

        if return_to_gallery {
            if self.ui.import_preview_active {
                self.runtime.cancel_image_import();
                self.ui.import_preview_active = false;
                self.ui.import_drag = None;
            }
            self.ui.screen = AppScreen::Gallery;
            self.ui.thumbnail_cache.clear();
            self.process_autosave(ui.ctx());
            return;
        }

        self.render_save_dialog(ui.ctx());
        self.show_import_preview_panel(ui.ctx());

        if self.ui.show_brush && ui.available_width() >= 600.0 {
            egui::Panel::left("dzp-brush-settings")
                .default_size(230.0)
                .min_size(190.0)
                .resizable(true)
                .frame(egui::Frame::default().fill(Color32::from_rgba_unmultiplied(
                    25,
                    30,
                    37,
                    (self.ui.panel_opacity * 255.0).round() as u8,
                )))
                .show(ui, |ui| self.show_brush_panel(ui));
        } else if self.ui.show_brush {
            let (drawer_rect, close) = crate::ui::floating_drawers::show_floating_drawer(
                ui.ctx(),
                safe_area_rect,
                "dzp-brush-drawer",
                "Brush settings",
                egui::Align2::RIGHT_TOP,
                egui::vec2(-12.0, 62.0),
                (safe_area_rect.width() - 24.0).min(260.0),
                |ui| self.show_brush_panel(ui),
            );
            if close {
                let position = ui.ctx().input(|input| input.pointer.interact_pos());
                if position.is_some_and(|position| drawer_rect.contains(position)) {
                    self.ui.show_brush = false;
                } else {
                    self.dismiss_drawer_after_outside_tap(ui.ctx(), safe_area_rect, drawer_rect);
                }
            }
        }

        if self.ui.show_layers && ui.available_width() >= 600.0 {
            egui::Panel::right("dzp-layers")
                .default_size(240.0)
                .min_size(190.0)
                .resizable(true)
                .frame(egui::Frame::default().fill(Color32::from_rgba_unmultiplied(
                    25,
                    30,
                    37,
                    (self.ui.panel_opacity * 255.0).round() as u8,
                )))
                .show(ui, |ui| self.show_layer_panel(ui));
        } else if self.ui.show_layers {
            let (drawer_rect, close) = crate::ui::floating_drawers::show_floating_drawer(
                ui.ctx(),
                safe_area_rect,
                "dzp-layers-drawer",
                "Layers",
                egui::Align2::RIGHT_TOP,
                egui::vec2(-12.0, 62.0),
                (safe_area_rect.width() - 24.0).min(260.0),
                |ui| self.show_layer_panel(ui),
            );
            if close {
                let position = ui.ctx().input(|input| input.pointer.interact_pos());
                if position.is_some_and(|position| drawer_rect.contains(position)) {
                    self.ui.show_layers = false;
                } else {
                    self.dismiss_drawer_after_outside_tap(ui.ctx(), safe_area_rect, drawer_rect);
                }
            }
        }

        if self.ui.show_color_picker {
            let mut settings = self.runtime.brush_settings();
            let mut color = Color32::from_rgba_unmultiplied(
                settings.color[0],
                settings.color[1],
                settings.color[2],
                settings.color[3],
            );
            let mut changed = false;
            let (drawer_rect, close) = crate::ui::floating_drawers::show_floating_drawer(
                ui.ctx(),
                safe_area_rect,
                "dzp-color-picker-drawer",
                "Color",
                egui::Align2::RIGHT_TOP,
                egui::vec2(-12.0, 62.0),
                (safe_area_rect.width() - 24.0).min(260.0),
                |ui| {
                    changed = ui.color_edit_button_srgba(&mut color).changed();
                    ui.label(format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b()));
                },
            );
            if changed {
                settings.color = color.to_array();
                if let Err(error) = self.runtime.set_brush_settings(settings) {
                    self.ui.last_error = Some(error.to_string());
                }
            }
            if close {
                let position = ui.ctx().input(|input| input.pointer.interact_pos());
                if position.is_some_and(|position| drawer_rect.contains(position)) {
                    self.ui.show_color_picker = false;
                } else {
                    self.dismiss_drawer_after_outside_tap(ui.ctx(), safe_area_rect, drawer_rect);
                }
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                let available = ui.available_size().max(egui::Vec2::splat(1.0));
                let response = ui.allocate_response(available, Sense::hover());
                let pixels_per_point = ui.ctx().pixels_per_point().max(f32::EPSILON);
                let width = (response.rect.width() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;
                let height = (response.rect.height() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;

                self.route_canvas_pointer(ui, &response);
                self.update_canvas_texture(ui.ctx(), frame, width, height);
                let canvas_texture_id = self
                    .gl_texture_id
                    .or_else(|| self.ui.texture.as_ref().map(TextureHandle::id));
                if let Some(texture_id) = canvas_texture_id {
                    ui.painter().image(
                        texture_id,
                        response.rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                let memory = self.runtime.memory_usage();
                if self.ui.debug_hud {
                    diagnostics::paint_memory_hud(
                        ui,
                        response.rect,
                        self.ui.fps,
                        &memory,
                        self.render.frame_render_ms,
                        self.render.frame_copy_ms,
                    );
                }
                if !self.runtime.has_active_stroke() {
                    let mut settings = self.runtime.brush_settings();
                    let mut rail_state = crate::ui::side_brush_rail::RailState {
                        brush_size: settings.size,
                        opacity: settings.opacity,
                        zoom: self.runtime.viewport_zoom(),
                        finger_drawing: self.ui.finger_drawing,
                        left_side: !self.ui.left_handed,
                    };
                    let rail_result = crate::ui::side_brush_rail::show_side_brush_rail(
                        ui.ctx(),
                        safe_area_rect,
                        &mut rail_state,
                    );
                    crate::ui::side_brush_rail::apply_rail_to_brush(&mut settings, &rail_state);
                    if rail_result.size_changed || rail_result.opacity_changed {
                        self.ui.brush_profile = 5;
                        if let Err(error) = self.runtime.set_brush_settings(settings) {
                            self.ui.last_error = Some(error.to_string());
                        }
                    }
                    if let Some(size) = rail_result.preview_size {
                        let preview_settings = self.runtime.brush_settings();
                        let color = Color32::from_rgba_unmultiplied(
                            preview_settings.color[0],
                            preview_settings.color[1],
                            preview_settings.color[2],
                            preview_settings.color[3],
                        );
                        crate::ui::brush_preview::paint_brush_preview(
                            ui.painter(),
                            response.rect.center(),
                            size,
                            self.runtime.viewport_zoom(),
                            preview_settings.opacity,
                            color,
                        );
                        ui.ctx().request_repaint();
                    }
                    match rail_result.action {
                        Some(crate::ui::side_brush_rail::RailAction::ToggleFingerDrawing) => {
                            self.ui.finger_drawing = !self.ui.finger_drawing;
                        }
                        Some(crate::ui::side_brush_rail::RailAction::ResetZoom) => {
                            self.runtime.set_viewport_zoom(1.0);
                            ui.ctx().request_repaint();
                        }
                        None => {}
                    }
                }

                if let Some(error) = &self.ui.last_error {
                    ui.painter().text(
                        response.rect.center(),
                        egui::Align2::CENTER_CENTER,
                        error,
                        egui::FontId::proportional(14.0),
                        Color32::from_rgb(255, 130, 130),
                    );
                }
            });
        if let Some((size, opacity)) = rail_result.preview {
            let settings = self.runtime.brush_settings();
            let color = Color32::from_rgba_unmultiplied(
                settings.color[0],
                settings.color[1],
                settings.color[2],
                settings.color[3],
            );
            paint_brush_preview(
                ui.ctx(),
                size,
                self.runtime.viewport_zoom(),
                opacity,
                color,
            );
        }
        self.process_autosave(ui.ctx());
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        DzpApp::ui(self, ui, frame);
    }
}

