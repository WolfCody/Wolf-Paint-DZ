#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::android_input::{self, NativePointerSample};
use core_brush::OneEuroFilter2D;
use core_brush::stylus_guard::{PointerAction, PointerToolType, StylusGuard};
use eframe::egui::{self, Color32, RichText, Sense, TextureHandle, TextureOptions};
use eframe::glow::{self, HasContext, PixelUnpackData};
use winit::platform::android::activity::AndroidApp;

mod diagnostics;
mod gallery;
mod image_import;
mod image_picker;
mod input_router;
mod lifecycle;
mod panels;
mod persistence;
mod presentation;
mod project_file_picker;
use crate::touch;

use crate::image_export::{write_rgba_jpeg_atomic, write_rgba_webp_atomic};
use crate::png_export::write_rgba_png_atomic;
use crate::project_paths::safe_project_stem;
use crate::runtime::{BrushSettings, EditorRuntime};
use crate::ui::brush_preview::paint_brush_preview;
use image_picker::ImagePickerEvent;
use project_file_picker::ProjectFileEvent;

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
    runtime: EditorRuntime,
    project_dir: PathBuf,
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
    frame_render_ms: f32,
    frame_copy_ms: f32,
    stroke_filter: OneEuroFilter2D,
    stylus_guard: StylusGuard,
    active_pointer_tool: Option<PointerToolType>,
    active_native_pointer_id: Option<i32>,
    last_native_pointer_time_ns: Option<i64>,
    hardware_eraser_restore: Option<BrushSettings>,
    fps: f32,
    last_error: Option<String>,
    last_status: Option<String>,
    show_layers: bool,
    rename_layer: Option<(u64, String)>,
    show_brush: bool,
    brush_profile: usize,
    show_new_document_dialog: bool,
    new_document_name: String,
    new_canvas_width: String,
    new_canvas_height: String,
    android_app: AndroidApp,
    file_transfer_in_progress: bool,
    import_preview_active: bool,
    import_display_name: String,
    import_layer_name: String,
    import_drag: Option<ImportDragState>,
    canvas_input_gate: touch::CanvasInputGate,
    focus_restore: Option<(bool, bool, bool)>,
    left_handed: bool,
    touch_style_phone: Option<bool>,
    debug_hud: bool,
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
        android_input::register_ui_context(context.egui_ctx.clone());
        Ok(Self {
            runtime,
            project_dir,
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
            show_color_picker: false,
            frame_render_ms: 0.0,
            frame_copy_ms: 0.0,
            stroke_filter: OneEuroFilter2D::default(),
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
            brush_profile: 1,
            show_new_document_dialog: false,
            new_document_name: "Untitled".to_owned(),
            new_canvas_width: "2048".to_owned(),
            new_canvas_height: "2048".to_owned(),
            android_app,
            file_transfer_in_progress: false,
            import_preview_active: false,
            import_display_name: String::new(),
            import_layer_name: String::new(),
            import_drag: None,
            canvas_input_gate: touch::CanvasInputGate::default(),
            focus_restore: None,
            left_handed: false,
            touch_style_phone: None,
            debug_hud: false,
        })
    }

    fn dismiss_drawer_after_outside_tap(&mut self) {
        self.show_layers = false;
        self.show_brush = false;
        self.show_color_picker = false;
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
        if self.touch_style_phone != Some(phone_layout) {
            touch::apply_touch_style(ui.ctx(), ui.available_width());
            self.touch_style_phone = Some(phone_layout);
        }
        self.poll_image_picker_events();
        self.poll_project_file_events();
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
                        can_edit: !self.import_preview_active && !self.file_transfer_in_progress,
                        eraser_active: brush.eraser,
                        can_undo: true,
                        can_redo: true,
                        debug_hud: self.debug_hud,
                        left_handed: self.left_handed,
                        color: Color32::from_rgba_unmultiplied(
                            brush.color[0],
                            brush.color[1],
                            brush.color[2],
                            brush.color[3],
                        ),
                    },
                );
                for action in actions {
                    use crate::ui::top_bar::TopBarAction as Action;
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
                        Action::ImportImage => image_picker::launch(&self.android_app),
                        Action::ExportPng => self.export_active_canvas_as_png(),
                        Action::ExportJpeg => self.export_active_canvas_as_jpeg(),
                        Action::ExportWebp => self.export_active_canvas_as_webp(),
                        Action::ToggleDebugHud => self.debug_hud = !self.debug_hud,
                        Action::ToggleHandedness => self.left_handed = !self.left_handed,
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
                            self.show_brush = false;
                            self.show_layers = false;
                            self.show_color_picker = false;
                        }
                        Action::Eraser => {
                            self.runtime.set_eraser_enabled(true);
                            self.show_brush = false;
                            self.show_layers = false;
                            self.show_color_picker = false;
                        }
                        Action::ToggleBrushSettings => {
                            self.show_brush = !self.show_brush;
                            if self.show_brush {
                                self.show_layers = false;
                                self.show_color_picker = false;
                            }
                        }
                        Action::ToggleLayers => {
                            self.show_layers = !self.show_layers;
                            if self.show_layers {
                                self.show_brush = false;
                                self.show_color_picker = false;
                            }
                        }
                        Action::OpenColorPicker => {
                            self.show_color_picker = !self.show_color_picker;
                            if self.show_color_picker {
                                self.show_brush = false;
                                self.show_layers = false;
                            }
                        }
                    });
                    if let Some(status) = &self.last_status {
                        ui.label(RichText::new(status).color(Color32::from_rgb(144, 177, 191)));
                    }
                    if ui
                        .add_enabled(
                            !self.import_preview_active,
                            egui::Button::new("Export .rpx"),
                        )
                        .clicked()
                    {
                        export_rpx = true;
                    }
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Export PNG"))
                        .clicked()
                    {
                        export_png = true;
                    }
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Undo"))
                        .clicked()
                    {
                        self.runtime.undo();
                        ui.ctx().request_repaint();
                    }
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Redo"))
                        .clicked()
                    {
                        self.runtime.redo();
                        ui.ctx().request_repaint();
                    }
                    if !self.import_preview_active && ui.button("Import image").clicked() {
                        image_picker::launch(&self.android_app);
                    }
                    ui.checkbox(&mut self.finger_drawing, "Draw with finger");
                    if ui.available_width() >= 600.0
                        && ui
                            .button(if self.left_handed {
                                "Right-handed"
                            } else {
                                "Left-handed"
                            })
                            .clicked()
                    {
                        self.left_handed = !self.left_handed;
                    }
                    if ui.button("Brush").clicked() {
                        self.runtime.set_eraser_enabled(false);
                        self.show_brush = true;
                    }
                    if ui.button("Eraser").clicked() {
                        self.runtime.set_eraser_enabled(true);
                        self.show_brush = true;
                    }
                    if ui.button("Brush settings").clicked() {
                        self.show_brush = !self.show_brush;
                    }
                    if ui.button("Layers").clicked() {
                        self.show_layers = !self.show_layers;
                    }
                    ui.add(egui::Slider::new(&mut self.panel_opacity, 0.55..=1.0).text("Panel"));
                });

                // Keep the zoom control separate from drawing tools so it stays easy to reach
                // on narrow phones. It edits the same Rust viewport used by pinch gestures.
                ui.separator();
                let mut zoom = self.runtime.viewport_zoom();
                let mut zoom_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("ZOOM")
                            .strong()
                            .color(Color32::from_rgb(232, 82, 91)),
                    );

                    if ui.small_button("−").clicked() {
                        zoom = (zoom / 1.2).clamp(1.0 / 1024.0, 64.0);
                        zoom_changed = true;
                    }

                    let zoom_slider = ui
                        .scope(|ui| {
                            let visuals = ui.visuals_mut();
                            visuals.selection.bg_fill = Color32::from_rgb(198, 37, 47);
                            visuals.widgets.inactive.bg_fill = Color32::from_rgb(45, 23, 28);
                            visuals.widgets.hovered.bg_fill = Color32::from_rgb(88, 29, 38);
                            visuals.widgets.active.bg_fill = Color32::from_rgb(153, 32, 43);
                            ui.add_sized(
                                egui::vec2(132.0, 24.0),
                                egui::Slider::new(&mut zoom, (1.0 / 1024.0)..=64.0)
                                    .logarithmic(true)
                                    .show_value(false)
                                    .trailing_fill(true),
                            )
                        })
                        .inner;
                    zoom_changed |= zoom_slider.changed();

                    if ui.small_button("+").clicked() {
                        zoom = (zoom * 1.2).clamp(1.0 / 1024.0, 64.0);
                        zoom_changed = true;
                    }

                    ui.label(
                        RichText::new(format!("{:.0}%", zoom * 100.0))
                            .monospace()
                            .color(Color32::from_rgb(191, 201, 211)),
                    );

                    if ui.small_button("100%").clicked() {
                        zoom = 1.0;
                        zoom_changed = true;
                    }
                    if ui
                        .add_enabled(
                            !self.import_preview_active,
                            egui::Button::new("Export .rpx"),
                        )
                        .clicked()
                    {
                        export_rpx = true;
                    }
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Export PNG"))
                        .clicked()
                    {
                        export_png = true;
                    }
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Undo"))
                        .clicked()
                    {
                        self.runtime.undo();
                        ui.ctx().request_repaint();
                    }
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Redo"))
                        .clicked()
                    {
                        self.runtime.redo();
                        ui.ctx().request_repaint();
                    }
                    if !self.import_preview_active && ui.button("Import image").clicked() {
                        image_picker::launch(&self.android_app);
                    }
                    ui.checkbox(&mut self.finger_drawing, "Draw with finger");
                    if ui.available_width() >= 600.0
                        && ui
                            .button(if self.left_handed {
                                "Right-handed"
                            } else {
                                "Left-handed"
                            })
                            .clicked()
                    {
                        self.left_handed = !self.left_handed;
                    }
                    if ui.button("Brush").clicked() {
                        self.runtime.set_eraser_enabled(false);
                        self.show_brush = true;
                    }
                    if ui.button("Eraser").clicked() {
                        self.runtime.set_eraser_enabled(true);
                        self.show_brush = true;
                    }
                    if ui.button("Brush settings").clicked() {
                        self.show_brush = !self.show_brush;
                    }
                    if ui.button("Layers").clicked() {
                        self.show_layers = !self.show_layers;
                    }
                    ui.add(egui::Slider::new(&mut self.panel_opacity, 0.55..=1.0).text("Panel"));
                });

                // Keep the zoom control separate from drawing tools so it stays easy to reach
                // on narrow phones. It edits the same Rust viewport used by pinch gestures.
                ui.separator();
                let mut zoom = self.runtime.viewport_zoom();
                let mut zoom_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("ZOOM")
                            .strong()
                            .color(Color32::from_rgb(232, 82, 91)),
                    );

                    if ui.small_button("−").clicked() {
                        zoom = (zoom / 1.2).clamp(1.0 / 1024.0, 64.0);
                        zoom_changed = true;
                    }

                    let zoom_slider = ui
                        .scope(|ui| {
                            let visuals = ui.visuals_mut();
                            visuals.selection.bg_fill = Color32::from_rgb(198, 37, 47);
                            visuals.widgets.inactive.bg_fill = Color32::from_rgb(45, 23, 28);
                            visuals.widgets.hovered.bg_fill = Color32::from_rgb(88, 29, 38);
                            visuals.widgets.active.bg_fill = Color32::from_rgb(153, 32, 43);
                            ui.add_sized(
                                egui::vec2(132.0, 24.0),
                                egui::Slider::new(&mut zoom, (1.0 / 1024.0)..=64.0)
                                    .logarithmic(true)
                                    .show_value(false)
                                    .trailing_fill(true),
                            )
                        })
                        .inner;
                    zoom_changed |= zoom_slider.changed();

                    if ui.small_button("+").clicked() {
                        zoom = (zoom * 1.2).clamp(1.0 / 1024.0, 64.0);
                        zoom_changed = true;
                    }

                    ui.label(
                        RichText::new(format!("{:.0}%", zoom * 100.0))
                            .monospace()
                            .color(Color32::from_rgb(191, 201, 211)),
                    );

                    if ui.small_button("100%").clicked() {
                        zoom = 1.0;
                        zoom_changed = true;
                    }
                });
            });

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
        self.show_import_preview_panel(ui.ctx());

        if self.show_brush && ui.available_width() >= 600.0 {
            egui::Panel::left("dzp-brush-settings")
                .default_size(230.0)
                .min_size(190.0)
                .resizable(true)
                .frame(egui::Frame::default().fill(Color32::from_rgba_unmultiplied(
                    25,
                    30,
                    37,
                    (self.panel_opacity * 255.0).round() as u8,
                )))
                .show(ui, |ui| self.show_brush_panel(ui));
        } else if self.show_brush {
            let mut open = self.show_brush;
            let window_response = egui::Window::new("Brush")
                .open(&mut open)
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
                .default_width((ui.available_width() - 24.0).min(460.0))
                .resizable(true)
                .show(ui.ctx(), |ui| self.show_brush_panel(ui));
            if let Some(window_response) = window_response {
                let outside_tap = ui.ctx().input(|input| {
                    input.pointer.button_clicked(egui::PointerButton::Primary)
                        && input.pointer.interact_pos().is_some_and(|position| {
                            !window_response.response.rect.contains(position)
                        })
                });
                if outside_tap {
                    open = false;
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
                    self.show_brush = false;
                } else if position.is_some_and(|position| position.y < safe_area_rect.top() + 52.0)
                    && !ui.ctx().is_pointer_over_egui()
                {
                    self.dismiss_drawer_after_outside_tap();
                }
            }
        }

        if self.show_layers && ui.available_width() >= 600.0 {
            egui::Panel::right("dzp-layers")
                .default_size(240.0)
                .min_size(190.0)
                .resizable(true)
                .frame(egui::Frame::default().fill(Color32::from_rgba_unmultiplied(
                    25,
                    30,
                    37,
                    (self.panel_opacity * 255.0).round() as u8,
                )))
                .show(ui, |ui| self.show_layer_panel(ui));
        } else if self.show_layers {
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
                    self.show_layers = false;
                } else if position.is_some_and(|position| position.y < safe_area_rect.top() + 52.0)
                    && !ui.ctx().is_pointer_over_egui()
                {
                    self.dismiss_drawer_after_outside_tap();
                }
            }
        }

        if self.show_color_picker {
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

                    // Keep the legacy editor's twelve quick-pick colors available
                    // alongside the full RGBA picker.
                    const PALETTE: [[u8; 3]; 12] = [
                        [0, 0, 0],
                        [255, 255, 255],
                        [220, 38, 38],
                        [249, 115, 22],
                        [234, 179, 8],
                        [34, 197, 94],
                        [6, 182, 212],
                        [59, 130, 246],
                        [139, 92, 246],
                        [236, 72, 153],
                        [120, 80, 55],
                        [128, 128, 128],
                    ];
                    ui.horizontal_wrapped(|ui| {
                        for [red, green, blue] in PALETTE {
                            let swatch = Color32::from_rgb(red, green, blue);
                            let button = egui::Button::new("")
                                .fill(swatch)
                                .stroke(egui::Stroke::new(1.0, Color32::WHITE));
                            if ui.add_sized(egui::vec2(26.0, 26.0), button).clicked() {
                                color = swatch;
                                changed = true;
                            }
                        }
                    });

                    ui.label(format!(
                        "#{:02X}{:02X}{:02X}",
                        color.r(),
                        color.g(),
                        color.b()
                    ));
                },
            );
            if changed {
                settings.color = color.to_array();
                if let Err(error) = self.runtime.set_brush_settings(settings) {
                    self.last_error = Some(error.to_string());
                }
            }
            if close {
                let position = ui.ctx().input(|input| input.pointer.interact_pos());
                if position.is_some_and(|position| drawer_rect.contains(position)) {
                    self.show_color_picker = false;
                } else if position.is_some_and(|position| position.y < safe_area_rect.top() + 52.0)
                    && !ui.ctx().is_pointer_over_egui()
                {
                    self.dismiss_drawer_after_outside_tap();
                }
            }
        }

        let mut brush_preview: Option<(f32, egui::Pos2)> = None;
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
                    );
                }
                if !self.runtime.has_active_stroke()
                    && !self.show_brush
                    && !self.show_layers
                    && !self.show_color_picker
                {
                    let mut settings = self.runtime.brush_settings();
                    let mut settings_changed = false;
                    let mut dragging = false;
                    let anchor = if self.left_handed {
                        egui::Align2::LEFT_CENTER
                    } else {
                        egui::Align2::RIGHT_CENTER
                    };
                    let offset = if self.left_handed {
                        egui::vec2(8.0, 0.0)
                    } else {
                        egui::vec2(-8.0, 0.0)
                    };
                    egui::Area::new(egui::Id::new("dzp-edge-brush-controls"))
                        .order(egui::Order::Foreground)
                        .anchor(anchor, offset)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::default()
                                .fill(Color32::from_rgba_unmultiplied(25, 30, 37, 225))
                                .corner_radius(egui::CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_min_width(48.0);
                                    ui.label("SIZE");
                                    let size_response = ui.add_sized(
                                        egui::vec2(36.0, 142.0),
                                        egui::Slider::new(&mut settings.size, 1.0..=512.0)
                                            .vertical()
                                            .show_value(false),
                                    );
                                    ui.label("ALPHA");
                                    let opacity_response = ui.add_sized(
                                        egui::vec2(36.0, 112.0),
                                        egui::Slider::new(&mut settings.opacity, 0.0..=1.0)
                                            .vertical()
                                            .show_value(false),
                                    );
                                    settings_changed =
                                        size_response.changed() || opacity_response.changed();
                                    dragging =
                                        size_response.dragged() || opacity_response.dragged();
                                });
                        });
                    self.brush_preview_active = dragging;
                    if settings_changed {
                    let mut rail_state = crate::ui::side_brush_rail::RailState {
                        brush_size: settings.size,
                        opacity: settings.opacity,
                        zoom: self.runtime.viewport_zoom(),
                        finger_drawing: self.finger_drawing,
                        left_side: !self.left_handed,
                    };
                    let rail_result = crate::ui::side_brush_rail::show_side_brush_rail(
                        ui.ctx(),
                        safe_area_rect,
                        &mut rail_state,
                    );
                    crate::ui::side_brush_rail::apply_rail_to_brush(&mut settings, &rail_state);
                    if rail_result.size_changed || rail_result.opacity_changed {
                        self.brush_profile = 5;
                        if let Err(error) = self.runtime.set_brush_settings(settings) {
                            self.last_error = Some(error.to_string());
                        }
                    }
                    if dragging {
                        let radius =
                            (settings.size * self.runtime.viewport_zoom() * 0.5).clamp(2.0, 120.0);
                        ui.painter().circle_stroke(
                            response.rect.center(),
                            radius,
                            egui::Stroke::new(1.5, Color32::WHITE),
                        );
                        ui.ctx().request_repaint();
                    brush_preview = rail_result
                        .preview_size
                        .map(|size| (size, response.rect.center()));
                    match rail_result.action {
                        Some(crate::ui::side_brush_rail::RailAction::ToggleFingerDrawing) => {
                            self.finger_drawing = !self.finger_drawing;
                        }
                        Some(crate::ui::side_brush_rail::RailAction::ResetZoom) => {
                            self.runtime.set_viewport_zoom(1.0);
                            ui.ctx().request_repaint();
                        }
                        None => {}
                    }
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
            ui.ctx().request_repaint();
        }
        self.process_autosave(ui.ctx());
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        DzpApp::ui(self, ui, frame);
    }
}
