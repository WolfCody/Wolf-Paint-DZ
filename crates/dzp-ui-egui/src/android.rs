#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::android_input::{self, NativePointerSample};
use core_brush::OneEuroFilter2D;
use core_brush::stylus_guard::{PointerAction, PointerToolType, StylusGuard};
use eframe::egui::{self, Color32, RichText, Sense, TextureHandle, TextureOptions};
use eframe::glow::{self, HasContext, PixelUnpackData};
use winit::event_loop::ControlFlow;
use winit::platform::android::EventLoopBuilderExtAndroid as _;
use winit::platform::android::activity::AndroidApp;

mod image_picker;
mod project_file_picker;
mod touch;

use crate::image_export::{write_rgba_jpeg_atomic, write_rgba_webp_atomic};
use crate::png_export::write_rgba_png_atomic;
use crate::project_paths::safe_project_stem;
use crate::runtime::{BrushSettings, EditorRuntime};
use image_picker::ImagePickerEvent;
use project_file_picker::ProjectFileEvent;

const DEFAULT_PANEL_OPACITY: f32 = 0.82;
const MAX_SAVED_PROJECTS: usize = 64;
const MAX_PROJECT_DIRECTORY_ENTRIES_TO_SCAN: usize = 512;
const SAF_RPX_STAGING_NAME: &str = ".dzp-saf-export.rpx";
const SAF_PNG_STAGING_NAME: &str = ".dzp-saf-export.png";
const SAF_JPEG_STAGING_NAME: &str = ".dzp-saf-export.jpg";
const SAF_WEBP_STAGING_NAME: &str = ".dzp-saf-export.webp";

#[derive(Debug, Clone)]
struct SavedProject {
    path: PathBuf,
    name: String,
    size_bytes: u64,
}

fn is_internal_project_snapshot_name(stem: &str) -> bool {
    stem.strip_prefix("project-")
        .and_then(|id| id.parse::<u64>().ok())
        .is_some_and(|id| id > 0)
}

fn list_saved_projects(
    directory: &Path,
    legacy_internal_directory: &Path,
) -> std::io::Result<Vec<SavedProject>> {
    let mut projects = Vec::new();
    for (candidate_directory, is_legacy) in [(directory, false), (legacy_internal_directory, true)]
    {
        let entries = match std::fs::read_dir(candidate_directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };

        for entry in entries.take(MAX_PROJECT_DIRECTORY_ENTRIES_TO_SCAN) {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let path = entry.path();
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("rpx"))
            {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Untitled project")
                .to_owned();
            // Hidden staging files are transient SAF export buffers, not user projects.
            if name.starts_with('.') {
                continue;
            }
            // Older app-private saves lived beside internal project-{id}.rpx
            // recovery snapshots. Keep legacy user files visible without
            // exposing the runtime's canonical snapshots as duplicate cards.
            if is_legacy && is_internal_project_snapshot_name(&name) {
                continue;
            }
            let metadata = entry.metadata()?;
            projects.push(SavedProject {
                path,
                name,
                size_bytes: metadata.len(),
            });
        }
    }

    projects.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
    });
    projects.truncate(MAX_SAVED_PROJECTS);
    Ok(projects)
}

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
    stroke_filter: OneEuroFilter2D,
    stylus_guard: StylusGuard,
    active_pointer_tool: Option<PointerToolType>,
    active_native_pointer_id: Option<i32>,
    last_native_pointer_time_ns: Option<i64>,
    hardware_eraser_restore: Option<BrushSettings>,
    fps: f32,
    last_error: Option<String>,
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
    last_status: Option<String>,
    import_preview_active: bool,
    import_display_name: String,
    import_layer_name: String,
    import_drag: Option<ImportDragState>,
    canvas_input_gate: touch::CanvasInputGate,
    focus_restore: Option<(bool, bool)>,
    left_handed: bool,
    brush_preview_active: bool,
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
            stroke_filter: OneEuroFilter2D::default(),
            stylus_guard: StylusGuard::default(),
            active_pointer_tool: None,
            active_native_pointer_id: None,
            last_native_pointer_time_ns: None,
            hardware_eraser_restore: None,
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
            android_app,
            file_transfer_in_progress: false,
            last_status: None,
            import_preview_active: false,
            import_display_name: String::new(),
            import_layer_name: String::new(),
            import_drag: None,
            canvas_input_gate: touch::CanvasInputGate::default(),
            focus_restore: None,
            left_handed: false,
            brush_preview_active: false,
        })
    }

    fn process_autosave(&mut self, context: &egui::Context) {
        if let Err(error) = self.runtime.autosave_if_due() {
            self.last_error = Some(format!("Autosave failed: {error}"));
        }
        if let Some(warning) = self.runtime.take_persistence_warning() {
            self.last_error = Some(warning);
        }
        if let Some(delay) = self.runtime.autosave_delay() {
            context.request_repaint_after(delay.max(std::time::Duration::from_millis(16)));
        }
    }

    fn render_save_dialog(&mut self, context: &egui::Context) {
        if !self.show_save_dialog {
            return;
        }

        let mut window_open = self.show_save_dialog;
        let mut save_requested = false;
        let mut cancel_requested = false;
        egui::Window::new("Save project")
            .id(egui::Id::unique("dzp-save-project-dialog"))
            .collapsible(false)
            .resizable(false)
            .open(&mut window_open)
            .show(context, |ui| {
                ui.label("Project filename (saved as .rpx)");
                ui.text_edit_singleline(&mut self.save_file_name);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_requested = true;
                    }
                });
            });
        self.show_save_dialog = window_open && !cancel_requested;

        if !save_requested {
            return;
        }

        let stem = safe_project_stem(&self.save_file_name);
        let destination = self.project_dir.join(format!("{stem}.rpx"));
        let handle = self.runtime.active_document_handle().raw();
        let is_current_file = self
            .project_paths
            .get(&handle)
            .is_some_and(|current| current == &destination);
        if destination.exists() && !is_current_file {
            self.last_error =
                Some("A saved project already uses that filename. Choose another name.".to_owned());
            self.show_save_dialog = true;
            return;
        }

        match self.runtime.save_active_document_rpx(&destination) {
            Ok(()) => {
                self.project_paths.insert(handle, destination);
                self.thumbnail_cache.clear();
                self.last_error = None;
                self.show_save_dialog = false;
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                self.show_save_dialog = true;
            }
        }
    }

    fn show_saved_projects_window(&mut self, context: &egui::Context) {
        if !self.show_saved_projects {
            return;
        }

        let projects = match list_saved_projects(&self.project_dir, &self.legacy_project_dir) {
            Ok(projects) => projects,
            Err(error) => {
                self.last_error = Some(format!("Unable to list saved projects: {error}"));
                Vec::new()
            }
        };
        let mut window_open = self.show_saved_projects;
        let mut selected_project = None;
        let mut open_from_device = false;

        egui::Window::new("Saved .rpx projects")
            .id(egui::Id::unique("dzp-saved-projects-window"))
            .collapsible(false)
            .resizable(true)
            .default_width(360.0)
            .open(&mut window_open)
            .show(context, |ui| {
                if ui
                    .add_enabled(
                        !self.file_transfer_in_progress,
                        egui::Button::new("Open .rpx from device…"),
                    )
                    .clicked()
                {
                    open_from_device = true;
                }
                ui.separator();
                if projects.is_empty() {
                    ui.label("No saved projects yet. Save a canvas from the editor.");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for project in &projects {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.strong(&project.name);
                                        ui.label(format!(
                                            "{} KiB",
                                            project.size_bytes.div_ceil(1024)
                                        ));
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button("Open").clicked() {
                                                selected_project = Some(project.path.clone());
                                            }
                                        },
                                    );
                                });
                                ui.separator();
                            }
                        });
                }
            });
        self.show_saved_projects = window_open;
        if open_from_device {
            self.show_saved_projects = false;
            self.begin_open_project_from_device();
        }

        if let Some(path) = selected_project {
            match self.runtime.open_document_rpx(&path) {
                Ok(handle) => {
                    self.project_paths.insert(handle.raw(), path);
                    self.thumbnail_cache.clear();
                    self.last_error = None;
                    self.show_saved_projects = false;
                    self.screen = AppScreen::Editor;
                }
                Err(error) => {
                    self.last_error = Some(format!("Unable to open RPX project: {error}"));
                }
            }
        }
    }

    fn poll_image_picker_events(&mut self) {
        if let Some(event) = image_picker::take_event() {
            match event {
                ImagePickerEvent::Picked {
                    width,
                    height,
                    rgba,
                    display_name,
                } => match self.runtime.begin_image_import_owned(width, height, rgba) {
                    Ok(()) => {
                        self.import_display_name = display_name.clone();
                        self.import_layer_name = display_name;
                        self.import_preview_active = true;
                        self.import_drag = None;
                        self.last_error = None;
                    }
                    Err(error) => self.last_error = Some(error.to_string()),
                },
                ImagePickerEvent::Failed(message) => self.last_error = Some(message),
                ImagePickerEvent::Cancelled => {}
            }
        }
    }

    fn saf_rpx_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_RPX_STAGING_NAME)
    }

    fn saf_png_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_PNG_STAGING_NAME)
    }

    fn saf_jpeg_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_JPEG_STAGING_NAME)
    }

    fn saf_webp_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_WEBP_STAGING_NAME)
    }

    fn begin_open_project_from_device(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        self.file_transfer_in_progress = true;
        self.last_error = None;
        self.last_status = Some("Choose an RPX project…".to_owned());
        project_file_picker::launch_open_project(&self.android_app);
    }

    fn export_active_project_to_device(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let destination = self.saf_rpx_staging_path();
        match self.runtime.save_active_document_rpx(&destination) {
            Ok(()) => {
                self.file_transfer_in_progress = true;
                self.last_error = None;
                self.last_status = Some("Choose where to save the RPX project…".to_owned());
                project_file_picker::launch_save_project(&self.android_app);
            }
            Err(error) => {
                let _ = std::fs::remove_file(destination);
                self.last_error = Some(format!("Unable to prepare RPX export: {error}"));
            }
        }
    }

    fn export_active_canvas_as_png(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let (width, height, pixels) = match self.runtime.render_flattened_rgba() {
            Ok(image) => image,
            Err(error) => {
                self.last_error = Some(format!("Unable to render PNG export: {error}"));
                return;
            }
        };
        let destination = self.saf_png_staging_path();
        if let Err(error) = write_rgba_png_atomic(&destination, width, height, &pixels) {
            self.last_error = Some(format!("Unable to prepare PNG export: {error}"));
            return;
        }

        self.file_transfer_in_progress = true;
        self.last_error = None;
        self.last_status = Some("Choose where to save the PNG image…".to_owned());
        project_file_picker::launch_png_export(&self.android_app);
    }

    fn export_active_canvas_as_jpeg(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let (width, height, mut pixels) = match self.runtime.render_flattened_rgba() {
            Ok(image) => image,
            Err(error) => {
                self.last_error = Some(format!("Unable to render JPEG export: {error}"));
                return;
            }
        };
        let destination = self.saf_jpeg_staging_path();
        if let Err(error) = write_rgba_jpeg_atomic(&destination, width, height, &mut pixels) {
            let _ = std::fs::remove_file(destination);
            self.last_error = Some(format!("Unable to prepare JPEG export: {error}"));
            return;
        }

        self.file_transfer_in_progress = true;
        self.last_error = None;
        self.last_status = Some("Choose where to save the JPEG image…".to_owned());
        project_file_picker::launch_jpeg_export(&self.android_app);
    }

    fn export_active_canvas_as_webp(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let (width, height, mut pixels) = match self.runtime.render_flattened_rgba() {
            Ok(image) => image,
            Err(error) => {
                self.last_error = Some(format!("Unable to render WebP export: {error}"));
                return;
            }
        };
        let destination = self.saf_webp_staging_path();
        if let Err(error) = write_rgba_webp_atomic(&destination, width, height, &mut pixels) {
            let _ = std::fs::remove_file(destination);
            self.last_error = Some(format!("Unable to prepare WebP export: {error}"));
            return;
        }

        self.file_transfer_in_progress = true;
        self.last_error = None;
        self.last_status = Some("Choose where to save the lossless WebP image…".to_owned());
        project_file_picker::launch_webp_export(&self.android_app);
    }

    fn poll_project_file_events(&mut self) {
        let Some(event) = project_file_picker::take_event() else {
            return;
        };

        match event {
            ProjectFileEvent::Opened {
                local_path,
                display_name,
            } => {
                let opened = self.runtime.open_document_rpx(&local_path);
                let _ = std::fs::remove_file(&local_path);
                self.file_transfer_in_progress = false;
                match opened {
                    Ok(handle) => {
                        self.project_paths.remove(&handle.raw());
                        self.thumbnail_cache.clear();
                        self.last_error = None;
                        self.last_status = Some(format!("Opened {display_name}"));
                        self.screen = AppScreen::Editor;
                    }
                    Err(error) => {
                        self.last_error = Some(format!("Unable to open RPX project: {error}"));
                        self.last_status = None;
                    }
                }
            }
            ProjectFileEvent::RpxSaved { display_name } => {
                let _ = std::fs::remove_file(self.saf_rpx_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
                self.thumbnail_cache.clear();
            }
            ProjectFileEvent::PngExported { display_name } => {
                let _ = std::fs::remove_file(self.saf_png_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
            }
            ProjectFileEvent::JpegExported { display_name } => {
                let _ = std::fs::remove_file(self.saf_jpeg_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
            }
            ProjectFileEvent::WebpExported { display_name } => {
                let _ = std::fs::remove_file(self.saf_webp_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
            }
            ProjectFileEvent::Failed(message) => {
                let _ = std::fs::remove_file(self.saf_rpx_staging_path());
                let _ = std::fs::remove_file(self.saf_png_staging_path());
                let _ = std::fs::remove_file(self.saf_jpeg_staging_path());
                let _ = std::fs::remove_file(self.saf_webp_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = Some(message);
                self.last_status = None;
            }
            ProjectFileEvent::Cancelled => {
                let _ = std::fs::remove_file(self.saf_rpx_staging_path());
                let _ = std::fs::remove_file(self.saf_png_staging_path());
                let _ = std::fs::remove_file(self.saf_jpeg_staging_path());
                let _ = std::fs::remove_file(self.saf_webp_staging_path());
                self.file_transfer_in_progress = false;
                self.last_status = None;
            }
        }
    }

    fn show_import_preview_panel(&mut self, ctx: &egui::Context) {
        if !self.import_preview_active {
            return;
        }
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("Import image")
            .id(egui::Id::unique("dzp-image-import-panel"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::LEFT_TOP, [12.0, 72.0])
            .show(ctx, |ui| {
                ui.label(&self.import_display_name);
                ui.label("Drag the image to move it. Drag a corner handle to change perspective.");
                ui.label("Two fingers move, scale and rotate the preview.");
                ui.separator();
                ui.label("New raster layer name");
                ui.text_edit_singleline(&mut self.import_layer_name);
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.runtime.cancel_image_import();
            self.import_preview_active = false;
            self.import_drag = None;
            self.last_error = None;
        } else if apply {
            match self.runtime.apply_image_import(&self.import_layer_name) {
                Ok(_) => {
                    self.import_preview_active = false;
                    self.import_drag = None;
                    self.show_layers = true;
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
    }

    fn update_import_quad(&mut self, points: [f32; 8]) {
        match self.runtime.update_image_import_quad_from_screen(points) {
            Ok(()) => self.last_error = None,
            Err(error) => self.last_error = Some(error.to_string()),
        }
    }

    fn update_canvas_texture(
        &mut self,
        ctx: &egui::Context,
        frame: &mut eframe::Frame,
        width: u32,
        height: u32,
    ) {
        if let Err(error) = self.runtime.render_frame(width, height) {
            self.last_error = Some(error.to_string());
            return;
        }

        // Android may destroy/recreate the EGL context while the Activity is
        // backgrounded or its surface is replaced. A glow texture name belongs
        // to one GL context only; never reuse it with a different context.
        let current_gl = frame.gl().cloned();
        let context_changed = match (&self.gl_context, &current_gl) {
            (Some(previous), Some(current)) => !Arc::ptr_eq(previous, current),
            (None, Some(_)) | (Some(_), None) => true,
            (None, None) => false,
        };
        if context_changed {
            self.gl_texture = None;
            self.gl_texture_id = None;
            self.gl_texture_size = [0, 0];
        }
        self.gl_context = current_gl.clone();

        let dirty = self.runtime.take_dirty_rect();
        let has_dirty = dirty.is_some();
        let pixels = self.runtime.frame_rgba();

        if let Some(gl) = current_gl {
            unsafe {
                if self.gl_texture.is_none() {
                    match gl.create_texture() {
                        Ok(texture) => {
                            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_MIN_FILTER,
                                glow::LINEAR as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_MAG_FILTER,
                                glow::LINEAR as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_WRAP_S,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_WRAP_T,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                            gl.tex_image_2d(
                                glow::TEXTURE_2D,
                                0,
                                glow::RGBA8 as i32,
                                width as i32,
                                height as i32,
                                0,
                                glow::RGBA,
                                glow::UNSIGNED_BYTE,
                                PixelUnpackData::Slice(None),
                            );
                            self.gl_texture_id = Some(frame.register_native_glow_texture(texture));
                            self.gl_texture = Some(texture);
                            self.gl_texture_size = [width, height];
                        }
                        Err(error) => {
                            self.last_error =
                                Some(format!("OpenGL texture creation failed: {error}"));
                            return;
                        }
                    }
                } else if self.gl_texture_size != [width, height] {
                    gl.bind_texture(glow::TEXTURE_2D, self.gl_texture);
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        width as i32,
                        height as i32,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(None),
                    );
                    self.gl_texture_size = [width, height];
                }

                // A newly-created texture has undefined contents. Upload the
                // whole cached CPU frame after a context switch, even when no
                // document pixels changed while Android was paused.
                let upload_rect = if context_changed {
                    Some((0, 0, width, height))
                } else {
                    dirty.map(|rect| (rect.x, rect.y, rect.width, rect.height))
                };
                if let (Some(texture), Some((x, y, rect_width, rect_height))) =
                    (self.gl_texture, upload_rect)
                {
                    let x = x.min(width);
                    let y = y.min(height);
                    let rect_width = rect_width.min(width.saturating_sub(x));
                    let rect_height = rect_height.min(height.saturating_sub(y));
                    if rect_width > 0 && rect_height > 0 {
                        let offset = (y as usize * width as usize + x as usize) * 4;
                        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                        // GLES 3 row length lets us upload a sub-rectangle directly
                        // from the full CPU frame without allocating a packed staging buffer.
                        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, width as i32);
                        gl.tex_sub_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            x as i32,
                            y as i32,
                            rect_width as i32,
                            rect_height as i32,
                            glow::RGBA,
                            glow::UNSIGNED_BYTE,
                            PixelUnpackData::Slice(Some(&pixels[offset..])),
                        );
                        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                    }
                }
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.last_error = None;
        } else if context_changed || has_dirty {
            // Host/headless fallback: egui owns the texture if no native GL context exists.
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], pixels);
            if let Some(texture) = self.texture.as_mut() {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("dzp-canvas-fallback", image, TextureOptions::LINEAR));
            }
        }
    }

    fn show_welcome(&mut self, ui: &mut egui::Ui) {
        let mut next_screen = None;
        let mut open_external = false;
        egui::Panel::top("dzp-welcome-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong());
                    ui.label("Dzek Wolf Paint");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("OFFLINE")
                                .small()
                                .color(Color32::from_rgb(132, 157, 176)),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.16).max(32.0));
                    ui.label(
                        RichText::new("DZP")
                            .size(54.0)
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.label(
                        RichText::new("Dzek Wolf Paint")
                            .size(22.0)
                            .color(Color32::from_rgb(151, 168, 183)),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("A quiet, offline raster studio.")
                            .color(Color32::from_rgb(132, 146, 160)),
                    );
                    ui.add_space(28.0);
                    if ui.button("Start drawing").clicked() {
                        next_screen = Some(AppScreen::Editor);
                    }
                    if ui.button("Open gallery").clicked() {
                        next_screen = Some(AppScreen::Gallery);
                    }
                    if ui
                        .add_enabled(
                            !self.file_transfer_in_progress,
                            egui::Button::new("Open .rpx project…"),
                        )
                        .clicked()
                    {
                        open_external = true;
                    }
                });
            });
        if let Some(screen) = next_screen {
            self.screen = screen;
        }
        if open_external {
            self.begin_open_project_from_device();
        }
    }

    #[rustfmt::skip]
    fn show_gallery(&mut self, ui: &mut egui::Ui) {
        let documents = match self.runtime.documents() {
            Ok(documents) => documents,
            Err(error) => {
                self.last_error = Some(error.to_string());
                Vec::new()
            }
        };
        self.thumbnail_cache
            .retain(|key, _| documents.iter().any(|document| document.handle.raw() == *key));

        let mut create_new = false;
        let mut open_document = None;
        let mut close_document = None;
        let mut open_external = false;

        egui::Panel::top("dzp-gallery-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                // Keep gallery actions reachable on narrow portrait displays.
                ui.horizontal_wrapped(|ui| {
                    ui.heading(
                        RichText::new("Your documents")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("+ New document").clicked() {
                            create_new = true;
                        }
                        if ui.button("Saved projects").clicked() {
                            self.show_saved_projects = true;
                        }
                        if ui
                            .add_enabled(
                                !self.file_transfer_in_progress,
                                egui::Button::new("Open from device"),
                            )
                            .clicked()
                        {
                            open_external = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                if documents.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.heading("No documents yet");
                        if ui.button("Create your first canvas").clicked() {
                            create_new = true;
                        }
                    });
                    return;
                }

                ui.label(
                    RichText::new("Open documents in this session")
                        .small()
                        .color(Color32::from_rgb(132, 146, 160)),
                );
                if let Some(error) = &self.last_error {
                    ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                }
                ui.label(
                    RichText::new("Projects are restored automatically from app storage")
                        .small()
                        .color(Color32::from_rgb(132, 146, 160)),
                );
                ui.add_space(8.0);
                let columns = if ui.available_width() >= 900.0 {
                    3
                } else if ui.available_width() >= 560.0 {
                    2
                } else {
                    1
                };
                let row_count = documents.len().div_ceil(columns);
                let runtime = &mut self.runtime;
                let cache = &mut self.thumbnail_cache;
                let last_error = &mut self.last_error;

                egui::ScrollArea::vertical().show_rows(
                    ui,
                    236.0,
                    row_count,
                    |ui, visible_rows| {
                        for row in visible_rows {
                            ui.columns(columns, |column_uis| {
                                for column in 0..columns {
                                    let index = row * columns + column;
                                    let Some(document) = documents.get(index) else {
                                        continue;
                                    };
                                    let card_ui = &mut column_uis[column];
                                    card_ui.group(|ui| {
                                        let key = document.handle.raw();
                                        let texture = if let Some(texture) = cache.get(&key) {
                                            Some(texture.clone())
                                        } else {
                                            match runtime.thumbnail_rgba(
                                                document.handle,
                                                176,
                                                132,
                                            ) {
                                                Ok(pixels) => {
                                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                                        [176, 132],
                                                        &pixels,
                                                    );
                                                    let texture = ui.ctx().load_texture(
                                                        format!("dzp-document-{key}"),
                                                        image,
                                                        TextureOptions::LINEAR,
                                                    );
                                                    cache.insert(key, texture.clone());
                                                    // Keep gallery GPU memory bounded even after browsing many documents.
                                                    if cache.len() > 32 {
                                                        if let Some(evict) = cache.keys().copied().find(|candidate| *candidate != key) {
                                                            cache.remove(&evict);
                                                        }
                                                    }
                                                    Some(texture)
                                                }
                                                Err(error) => {
                                                    *last_error = Some(error.to_string());
                                                    None
                                                }
                                            }
                                        };

                                        if let Some(texture) = texture {
                                            ui.image((texture.id(), egui::vec2(176.0, 132.0)));
                                        } else {
                                            ui.allocate_ui(egui::vec2(176.0, 132.0), |ui| {
                                                ui.centered_and_justified(|ui| {
                                                    ui.label("Preview unavailable");
                                                });
                                            });
                                        }
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.strong(&document.name);
                                            if document.active {
                                                ui.label(
                                                    RichText::new("ACTIVE")
                                                        .small()
                                                        .color(Color32::from_rgb(132, 177, 153)),
                                                );
                                            }
                                            if document.recovered {
                                                ui.label(
                                                    RichText::new("RECOVERED")
                                                        .small()
                                                        .color(Color32::from_rgb(234, 185, 104)),
                                                );
                                            } else if document.saved {
                                                ui.label(
                                                    RichText::new("SAVED")
                                                        .small()
                                                        .color(Color32::from_rgb(132, 177, 153)),
                                                );
                                            }
                                        });
                                        ui.label(format!(
                                            "{} × {}  ·  {} layers",
                                            document.width, document.height, document.layer_count
                                        ));
                                        ui.horizontal(|ui| {
                                            if ui.button("Open").clicked() {
                                                open_document = Some(document.handle);
                                            }
                                            if ui.button("Close").clicked() {
                                                close_document = Some(document.handle);
                                            }
                                        });
                                    });
                                }
                            });
                        }
                    },
                );
            });

        self.show_saved_projects_window(ui.ctx());

        if open_external {
            self.begin_open_project_from_device();
        }

        if create_new {
            self.new_document_name = format!("Untitled {}", documents.len() + 1);
            self.new_canvas_width = "2048".to_owned();
            self.new_canvas_height = "2048".to_owned();
            self.show_new_document_dialog = true;
        }

        let mut dialog_open = self.show_new_document_dialog;
        let mut create_request = None;
        let mut create_error = None;
        let mut cancel_dialog = false;
        if dialog_open {
            egui::Window::new("Create canvas")
                .id(egui::Id::unique("dzp-create-canvas-dialog"))
                .collapsible(false)
                .resizable(false)
                .open(&mut dialog_open)
                .show(ui.ctx(), |ui| {
                    ui.label("Document name");
                    ui.text_edit_singleline(&mut self.new_document_name);
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.add(egui::TextEdit::singleline(&mut self.new_canvas_width).desired_width(88.0));
                        ui.label("Height");
                        ui.add(egui::TextEdit::singleline(&mut self.new_canvas_height).desired_width(88.0));
                    });
                    ui.label("Canvas dimensions are validated by the document engine.");
                    ui.horizontal(|ui| {
                        if ui.button("Create canvas").clicked() {
                            let name = self.new_document_name.trim().to_owned();
                            let width = self.new_canvas_width.trim().parse::<u32>();
                            let height = self.new_canvas_height.trim().parse::<u32>();
                            if name.is_empty() {
                                create_error = Some("Document name must not be empty".to_owned());
                            } else {
                                match (width, height) {
                                    (Ok(width), Ok(height)) => create_request = Some((name, width, height)),
                                    _ => create_error = Some("Canvas width and height must be positive integers".to_owned()),
                                }
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_dialog = true;
                        }
                    });
                });
        }
        if cancel_dialog {
            dialog_open = false;
        }
        self.show_new_document_dialog = dialog_open;
        if let Some(error) = create_error {
            self.last_error = Some(error);
        }
        if let Some((name, width, height)) = create_request {
            match self.runtime.create_document(&name, width, height) {
                Ok(_) => {
                    self.thumbnail_cache.clear();
                    self.last_error = None;
                    self.show_new_document_dialog = false;
                    self.screen = AppScreen::Editor;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
        if let Some(handle) = open_document {
            match self.runtime.select_document(handle) {
                Ok(()) => {
                    self.thumbnail_cache.clear();
                    self.last_error = None;
                    self.screen = AppScreen::Editor;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
        if let Some(handle) = close_document {
            match self.runtime.close_document(handle) {
                Ok(()) => {
                    self.thumbnail_cache.remove(&handle.raw());
                    self.project_paths.remove(&handle.raw());
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
    }

    fn record_result(&mut self, result: core_model::Result<()>) {
        if let Err(error) = result {
            self.last_error = Some(error.to_string());
        } else {
            self.last_error = None;
        }
    }

    fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        const PROFILES: [&str; 6] = ["Soft", "Balanced", "Crisp", "Sketch", "Wash", "Custom"];

        ui.heading("Brush");
        let mut selected = self.brush_profile.min(PROFILES.len() - 1);
        egui::ComboBox::from_id_salt("dzp-brush-profile")
            .selected_text(PROFILES[selected])
            .show_ui(ui, |ui| {
                for (index, name) in PROFILES.iter().enumerate() {
                    ui.selectable_value(&mut selected, index, *name);
                }
            });
        if selected != self.brush_profile {
            self.brush_profile = selected;
            if selected < 5 {
                if let Err(error) = self.runtime.apply_brush_profile(selected) {
                    self.last_error = Some(error.to_string());
                }
            }
        }

        let mut settings = self.runtime.brush_settings();
        ui.label(if settings.eraser {
            "Eraser mode"
        } else {
            "Brush mode"
        });
        let mut changed = false;
        changed |= ui
            .add(egui::Slider::new(&mut settings.size, 1.0..=512.0).text("Size"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut settings.hardness, 0.0..=1.0).text("Hardness"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut settings.opacity, 0.0..=1.0).text("Opacity"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut settings.flow, 0.0..=1.0).text("Flow"))
            .changed();

        let mut color = Color32::from_rgba_unmultiplied(
            settings.color[0],
            settings.color[1],
            settings.color[2],
            settings.color[3],
        );
        ui.horizontal(|ui| {
            ui.label("Color");
            if ui.color_edit_button_srgba(&mut color).changed() {
                settings.color = color.to_array();
                changed = true;
            }
        });

        if changed {
            self.brush_profile = 5;
            if let Err(error) = self.runtime.set_brush_settings(settings) {
                self.last_error = Some(error.to_string());
            }
        }
    }

    fn show_layer_panel(&mut self, ui: &mut egui::Ui) {
        let layers = self.runtime.layers();
        let mut add_layer = false;
        let mut remove_layer = None;
        let mut activate_layer = None;
        let mut visibility_change = None;
        let mut lock_change = None;
        let mut opacity_change = None;
        let mut rename_start = None;
        let mut rename_commit = None;
        let mut finish_rename = false;
        let mut reorder = None;

        ui.horizontal(|ui| {
            ui.heading("Layers");
            if ui.button("+").on_hover_text("Add layer").clicked() {
                add_layer = true;
            }
        });
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (display_index, layer) in layers.iter().enumerate() {
                let target_index = layers.len().saturating_sub(display_index + 1);
                let frame = egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(
                        42,
                        51,
                        63,
                        (self.panel_opacity * 255.0).round() as u8,
                    ))
                    .inner_margin(egui::Margin::same(4));
                let (_, dropped) = ui.dnd_drop_zone::<u64, _>(frame, |ui| {
                    ui.dnd_drag_source(
                        egui::Id::unique(("dzp-layer-row", layer.id)),
                        layer.id,
                        |ui| {
                            ui.horizontal(|ui| {
                                let mut visible = layer.visible;
                                if ui.checkbox(&mut visible, "").changed() {
                                    visibility_change = Some((layer.id, visible));
                                }
                                if ui.selectable_label(layer.active, &layer.name).clicked() {
                                    activate_layer = Some(layer.id);
                                }
                                if ui
                                    .button(if layer.locked { "🔒" } else { "🔓" })
                                    .on_hover_text("Toggle layer lock")
                                    .clicked()
                                {
                                    lock_change = Some((layer.id, !layer.locked));
                                }
                                if ui.button("✎").on_hover_text("Rename").clicked() {
                                    rename_start = Some((layer.id, layer.name.clone()));
                                }
                                if ui
                                    .add_enabled(layers.len() > 1, egui::Button::new("×"))
                                    .on_hover_text("Remove layer")
                                    .clicked()
                                {
                                    remove_layer = Some(layer.id);
                                }
                            });
                            let mut opacity = layer.opacity;
                            if ui
                                .add(
                                    egui::Slider::new(&mut opacity, 0.0..=1.0)
                                        .show_value(false)
                                        .text("Opacity"),
                                )
                                .changed()
                            {
                                opacity_change = Some((layer.id, opacity));
                            }
                        },
                    );
                });
                if let Some(dragged_id) = dropped {
                    reorder = Some((*dragged_id, target_index));
                }
            }
        });

        if let Some((layer_id, name)) = &mut self.rename_layer {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Rename");
                ui.text_edit_singleline(name);
                if ui.button("Save").clicked() {
                    rename_commit = Some((*layer_id, name.clone()));
                    finish_rename = true;
                }
                if ui.button("Cancel").clicked() {
                    finish_rename = true;
                }
            });
        }
        if finish_rename {
            self.rename_layer = None;
        }

        if add_layer {
            let name = format!("Layer {}", layers.len() + 1);
            match self.runtime.add_layer(&name) {
                Ok(_) => self.last_error = None,
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
        if let Some(id) = activate_layer {
            let result = self.runtime.set_active_layer(id);
            self.record_result(result);
        }
        if let Some((id, visible)) = visibility_change {
            let result = self.runtime.set_layer_visible(id, visible);
            self.record_result(result);
        }
        if let Some((id, locked)) = lock_change {
            let result = self.runtime.set_layer_locked(id, locked);
            self.record_result(result);
        }
        if let Some((id, opacity)) = opacity_change {
            let result = self.runtime.set_layer_opacity(id, opacity);
            self.record_result(result);
        }
        if let Some((id, name)) = rename_commit {
            let result = self.runtime.rename_layer(id, &name);
            self.record_result(result);
        }
        if let Some((id, name)) = rename_start {
            self.rename_layer = Some((id, name));
        }
        if let Some(id) = remove_layer {
            let result = self.runtime.remove_layer(id);
            self.record_result(result);
        }
        if let Some((id, target_index)) = reorder {
            let result = self.runtime.move_layer(id, target_index);
            self.record_result(result);
        }
    }

    fn restore_hardware_eraser(&mut self) {
        if let Some(settings) = self.hardware_eraser_restore.take() {
            let _ = self.runtime.set_brush_settings(settings);
        }
    }

    fn enter_canvas_focus(&mut self) {
        if self.focus_restore.is_none() {
            self.focus_restore = Some((self.show_layers, self.show_brush));
            self.show_layers = false;
            self.show_brush = false;
        }
    }

    fn leave_canvas_focus(&mut self) {
        if let Some((show_layers, show_brush)) = self.focus_restore.take() {
            self.show_layers = show_layers;
            self.show_brush = show_brush;
        }
    }

    fn cancel_canvas_pointer_stroke(&mut self) {
        if self.runtime.has_active_stroke() {
            self.runtime.stroke_cancel();
        }
        self.active_pointer_tool = None;
        self.active_native_pointer_id = None;
        self.last_native_pointer_time_ns = None;
        self.stroke_filter.reset();
        self.restore_hardware_eraser();
        self.canvas_input_gate.finish();
        self.leave_canvas_focus();
    }

    fn native_pointer_dt(&mut self, event_time_nanos: i64) -> f32 {
        let dt = self
            .last_native_pointer_time_ns
            .map_or(1.0 / 120.0, |previous| {
                (event_time_nanos.saturating_sub(previous) as f32) / 1_000_000_000.0
            });
        self.last_native_pointer_time_ns = Some(event_time_nanos);
        dt
    }

    fn route_native_stylus_sample(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        sample: NativePointerSample,
        pixels_per_point: f32,
    ) {
        if !sample.tool.is_stylus() {
            return;
        }

        self.last_status = Some(format!(
            "Pen · {:.0}% · tilt {:.0}° · orientation {:.0}° · buttons 0x{:x}",
            sample.pressure * 100.0,
            sample.tilt.to_degrees(),
            sample.orientation.to_degrees(),
            sample.button_state
        ));

        let pointer_position = egui::pos2(sample.x / pixels_per_point, sample.y / pixels_per_point);
        let inside_canvas = response.rect.contains(pointer_position);
        let canvas_x = sample.x - response.rect.min.x * pixels_per_point;
        let canvas_y = sample.y - response.rect.min.y * pixels_per_point;
        let pressure = sample.pressure.clamp(0.05, 1.0);

        match sample.action {
            PointerAction::Down => {
                let started_on_canvas = inside_canvas
                    && !touch::started_over_widget(ui.ctx(), pointer_position, response.layer_id);
                if !self.canvas_input_gate.begin(started_on_canvas) {
                    return;
                }
                if self.import_preview_active {
                    self.canvas_input_gate.finish();
                    return;
                }
                if self.runtime.has_active_stroke() {
                    self.cancel_canvas_pointer_stroke();
                }

                if sample.tool == PointerToolType::Eraser {
                    self.hardware_eraser_restore = Some(self.runtime.brush_settings().clone());
                    let _ = self.runtime.set_eraser_enabled(true);
                }

                self.stroke_filter.reset();
                let dt = self.native_pointer_dt(sample.event_time_nanos);
                let _ = self.stroke_filter.filter([canvas_x, canvas_y], dt);
                match self.runtime.stroke_begin(canvas_x, canvas_y, pressure) {
                    Ok(()) => {
                        self.active_pointer_tool = Some(sample.tool);
                        self.active_native_pointer_id = Some(sample.pointer_id);
                        self.enter_canvas_focus();
                        ui.ctx().request_repaint();
                    }
                    Err(error) => {
                        self.last_error = Some(error.to_string());
                        self.restore_hardware_eraser();
                        self.stroke_filter.reset();
                    }
                }
            }
            PointerAction::Move => {
                if !self.canvas_input_gate.owns_canvas()
                    || self.active_native_pointer_id != Some(sample.pointer_id)
                {
                    return;
                }
                if !inside_canvas {
                    self.cancel_canvas_pointer_stroke();
                    ui.ctx().request_repaint();
                    return;
                }
                let dt = self.native_pointer_dt(sample.event_time_nanos);
                let result = self
                    .stroke_filter
                    .filter([canvas_x, canvas_y], dt)
                    .map_or(Ok(()), |[x, y]| self.runtime.stroke_move(x, y, pressure));
                if let Err(error) = result {
                    self.last_error = Some(error.to_string());
                    self.cancel_canvas_pointer_stroke();
                } else {
                    ui.ctx().request_repaint();
                }
            }
            PointerAction::Up => {
                if !self.canvas_input_gate.owns_canvas()
                    || self.active_native_pointer_id != Some(sample.pointer_id)
                {
                    self.canvas_input_gate.finish();
                    return;
                }
                let result = if inside_canvas {
                    let dt = self.native_pointer_dt(sample.event_time_nanos);
                    let finish_sample = self
                        .stroke_filter
                        .filter([canvas_x, canvas_y], dt)
                        .map_or(Ok(()), |[x, y]| self.runtime.stroke_move(x, y, pressure));
                    finish_sample.and_then(|()| self.runtime.stroke_end())
                } else {
                    self.runtime.stroke_cancel();
                    Ok(())
                };
                self.active_pointer_tool = None;
                self.active_native_pointer_id = None;
                self.last_native_pointer_time_ns = None;
                self.stroke_filter.reset();
                self.restore_hardware_eraser();
                self.canvas_input_gate.finish();
                self.leave_canvas_focus();
                if let Err(error) = result {
                    self.last_error = Some(error.to_string());
                }
                ui.ctx().request_repaint();
            }
            PointerAction::Cancel | PointerAction::HoverExit => {
                if sample.action == PointerAction::Cancel
                    || self.active_native_pointer_id == Some(sample.pointer_id)
                {
                    self.cancel_canvas_pointer_stroke();
                    ui.ctx().request_repaint();
                } else if sample.action == PointerAction::Cancel {
                    self.canvas_input_gate.finish();
                }
            }
            PointerAction::HoverEnter
            | PointerAction::HoverMove
            | PointerAction::ButtonPress
            | PointerAction::ButtonRelease => {}
        }
    }

    fn route_canvas_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let pixels_per_point = ui.ctx().pixels_per_point().max(f32::EPSILON);
        let (overflowed, native_samples) = android_input::take_samples();
        let now = Instant::now();
        let mut palm_seen = false;

        for sample in native_samples {
            self.stylus_guard
                .observe(sample.pointer_id, sample.tool, sample.action, now);
            if sample.tool.is_palm() {
                palm_seen = true;
                if self.active_pointer_tool == Some(PointerToolType::Finger) {
                    self.cancel_canvas_pointer_stroke();
                }
            }
            if sample.tool.is_stylus() && !self.import_preview_active {
                self.route_native_stylus_sample(ui, response, sample, pixels_per_point);
            } else if sample.action == PointerAction::Cancel
                && self.active_native_pointer_id.is_some()
            {
                self.cancel_canvas_pointer_stroke();
            }
        }

        if overflowed {
            self.cancel_canvas_pointer_stroke();
            self.stylus_guard.cancel_all();
            self.last_error = Some(
                "Native pointer queue overflowed; the active stroke was safely cancelled"
                    .to_owned(),
            );
            ui.ctx().request_repaint();
            return;
        }

        let finger_blocked = palm_seen || self.stylus_guard.blocks_finger_drawing(Instant::now());
        if finger_blocked && self.active_pointer_tool == Some(PointerToolType::Finger) {
            self.cancel_canvas_pointer_stroke();
        }

        let import_active = self.import_preview_active;
        if let Some(gesture) = ui.input(|input| input.multi_touch()) {
            // A second contact takes ownership from the brush before navigation
            // or image-preview transforms are applied.
            if self.runtime.has_active_stroke() {
                self.cancel_canvas_pointer_stroke();
            }
            if response.rect.contains(gesture.center_pos) {
                let pivot = (gesture.center_pos - response.rect.min) * pixels_per_point;
                let pan = gesture.translation_delta * pixels_per_point;
                let zoom = if gesture.zoom_delta.is_finite() {
                    gesture.zoom_delta.clamp(0.1, 16.0)
                } else {
                    1.0
                };
                let rotation = if gesture.rotation_delta.is_finite() {
                    gesture.rotation_delta
                } else {
                    0.0
                };

                if import_active {
                    match self.runtime.image_import_quad_screen() {
                        Ok(mut points) => {
                            let (sin, cos) = rotation.sin_cos();
                            for corner in 0..4 {
                                let offset = corner * 2;
                                let relative_x = (points[offset] - pivot.x) * zoom;
                                let relative_y = (points[offset + 1] - pivot.y) * zoom;
                                points[offset] =
                                    pivot.x + relative_x * cos - relative_y * sin + pan.x;
                                points[offset + 1] =
                                    pivot.y + relative_x * sin + relative_y * cos + pan.y;
                            }
                            self.update_import_quad(points);
                        }
                        Err(error) => self.last_error = Some(error.to_string()),
                    }
                } else {
                    self.runtime
                        .apply_viewport_gesture(pan.x, pan.y, zoom, rotation, pivot.x, pivot.y);
                }
                ui.ctx().request_repaint();
            }
            return;
        }

        // Native pen samples already own the active stroke. Do not feed the same
        // physical input through egui's reduced pointer representation a second time.
        if self.active_native_pointer_id.is_some() || finger_blocked {
            return;
        }

        let active_stroke = self.runtime.has_active_stroke();
        let (position, pressed, down, released, pressure) = ui.input(|input| {
            let pressure = input
                .events
                .iter()
                .rev()
                .find_map(|event| match event {
                    egui::Event::Touch {
                        force: Some(force), ..
                    } => Some(*force),
                    _ => None,
                })
                .unwrap_or(1.0)
                .clamp(0.05, 1.0);
            (
                input.pointer.interact_pos(),
                input.pointer.button_pressed(egui::PointerButton::Primary),
                input.pointer.button_down(egui::PointerButton::Primary),
                input.pointer.button_released(egui::PointerButton::Primary),
                pressure,
            )
        });
        let Some(position) = position else {
            if released {
                self.canvas_input_gate.finish();
            }
            if released && active_stroke {
                if let Err(error) = self.runtime.stroke_end() {
                    self.last_error = Some(error.to_string());
                }
                self.active_pointer_tool = None;
                self.stroke_filter.reset();
                self.leave_canvas_focus();
                ui.ctx().request_repaint();
            } else if active_stroke {
                self.cancel_canvas_pointer_stroke();
            }
            if released {
                self.import_drag = None;
                self.stroke_filter.reset();
            }
            return;
        };

        if pressed {
            let started_on_canvas = response.rect.contains(position)
                && !touch::started_over_widget(ui.ctx(), position, response.layer_id);
            if !self.canvas_input_gate.begin(started_on_canvas) {
                if released {
                    self.canvas_input_gate.finish();
                }
                return;
            }
        }
        if !self.canvas_input_gate.owns_canvas() {
            if released {
                self.canvas_input_gate.finish();
            }
            return;
        }

        let x = (position.x - response.rect.min.x) * pixels_per_point;
        let y = (position.y - response.rect.min.y) * pixels_per_point;

        if active_stroke && !response.hovered() {
            self.cancel_canvas_pointer_stroke();
            ui.ctx().request_repaint();
            return;
        }

        if !response.hovered() {
            if import_active && self.import_drag.is_some() {
                self.import_drag = None;
                ui.ctx().request_repaint();
            }
            return;
        }

        if import_active {
            if pressed {
                match self.runtime.image_import_quad_screen() {
                    Ok(base_quad) => {
                        let corner_radius = 32.0 * pixels_per_point;
                        let mut selected_corner = None;
                        let mut nearest_distance = corner_radius * corner_radius;
                        let mut min_x = f32::INFINITY;
                        let mut max_x = f32::NEG_INFINITY;
                        let mut min_y = f32::INFINITY;
                        let mut max_y = f32::NEG_INFINITY;

                        for corner in 0..4 {
                            let offset = corner * 2;
                            let corner_x = base_quad[offset];
                            let corner_y = base_quad[offset + 1];
                            min_x = min_x.min(corner_x);
                            max_x = max_x.max(corner_x);
                            min_y = min_y.min(corner_y);
                            max_y = max_y.max(corner_y);
                            let dx = corner_x - x;
                            let dy = corner_y - y;
                            let distance = dx * dx + dy * dy;
                            if distance <= nearest_distance {
                                nearest_distance = distance;
                                selected_corner = Some(corner);
                            }
                        }

                        let inside_preview_bounds =
                            x >= min_x && x <= max_x && y >= min_y && y <= max_y;
                        if selected_corner.is_some() || inside_preview_bounds {
                            self.import_drag = Some(ImportDragState {
                                pointer_start: [x, y],
                                base_quad,
                                corner: selected_corner,
                            });
                        } else {
                            self.import_drag = None;
                        }
                    }
                    Err(error) => {
                        self.import_drag = None;
                        self.last_error = Some(error.to_string());
                    }
                }
            } else if down {
                if let Some(drag) = self.import_drag {
                    let delta_x = x - drag.pointer_start[0];
                    let delta_y = y - drag.pointer_start[1];
                    let mut updated = drag.base_quad;
                    if let Some(corner) = drag.corner {
                        let offset = corner * 2;
                        updated[offset] += delta_x;
                        updated[offset + 1] += delta_y;
                    } else {
                        for corner in 0..4 {
                            let offset = corner * 2;
                            updated[offset] += delta_x;
                            updated[offset + 1] += delta_y;
                        }
                    }
                    self.update_import_quad(updated);
                    ui.ctx().request_repaint();
                }
            } else if released {
                self.import_drag = None;
            }
            return;
        }

        if !self.finger_drawing && !active_stroke {
            return;
        }

        let dt = ui.input(|input| input.stable_dt);
        let result = if pressed {
            self.stroke_filter.reset();
            let _ = self.stroke_filter.filter([x, y], dt);
            let result = self.runtime.stroke_begin(x, y, pressure);
            if result.is_ok() {
                self.active_pointer_tool = Some(PointerToolType::Finger);
                self.enter_canvas_focus();
            }
            result
        } else if down {
            match self.stroke_filter.filter([x, y], dt) {
                Some([filtered_x, filtered_y]) => {
                    self.runtime.stroke_move(filtered_x, filtered_y, pressure)
                }
                None => Ok(()),
            }
        } else if released {
            let finish = if active_stroke {
                match self.stroke_filter.filter([x, y], dt) {
                    Some([filtered_x, filtered_y]) => self
                        .runtime
                        .stroke_move(filtered_x, filtered_y, pressure)
                        .and_then(|()| self.runtime.stroke_end()),
                    None => self.runtime.stroke_end(),
                }
            } else {
                self.runtime.stroke_end()
            };
            self.active_pointer_tool = None;
            self.stroke_filter.reset();
            self.canvas_input_gate.finish();
            self.leave_canvas_focus();
            finish
        } else {
            return;
        };
        if let Err(error) = result {
            self.cancel_canvas_pointer_stroke();
            self.last_error = Some(error.to_string());
        } else {
            ui.ctx().request_repaint();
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
        touch::apply_touch_style(ui.ctx(), ui.available_width());
        self.poll_image_picker_events();
        self.poll_project_file_events();
        self.process_autosave(ui.ctx());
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
        let mut export_png = false;
        egui::Panel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                // A single horizontal row overflowed the viewport on phones:
                // the canvas was drawn below it but most editor controls were
                // clipped off-screen. Wrap controls into as many rows as needed.
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Gallery").clicked() {
                        return_to_gallery = true;
                    }
                    ui.heading(
                        RichText::new("DZP")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.label(
                        RichText::new(self.runtime.document_name())
                            .color(Color32::from_rgb(151, 168, 183)),
                    );
                    if ui
                        .add_enabled(!self.import_preview_active, egui::Button::new("Save .rpx"))
                        .clicked()
                    {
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
                    ui.menu_button("File", |ui| {
                        let enabled =
                            !self.import_preview_active && !self.file_transfer_in_progress;
                        if ui
                            .add_enabled(enabled, egui::Button::new("Open RPX from device…"))
                            .clicked()
                        {
                            self.begin_open_project_from_device();
                            ui.close();
                        }
                        if ui
                            .add_enabled(enabled, egui::Button::new("Export project as RPX…"))
                            .clicked()
                        {
                            self.export_active_project_to_device();
                            ui.close();
                        }
                        if ui
                            .add_enabled(enabled, egui::Button::new("Export flattened PNG…"))
                            .clicked()
                        {
                            self.export_active_canvas_as_png();
                            ui.close();
                        }
                        if ui
                            .add_enabled(enabled, egui::Button::new("Export flattened JPEG…"))
                            .clicked()
                        {
                            self.export_active_canvas_as_jpeg();
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::new("Export flattened WebP (lossless)…"),
                            )
                            .clicked()
                        {
                            self.export_active_canvas_as_webp();
                            ui.close();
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
                        && ui.button(if self.left_handed { "Right-handed" } else { "Left-handed" }).clicked()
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
                if zoom_changed {
                    self.runtime.set_viewport_zoom(zoom);
                    ui.ctx().request_repaint();
                }
            });

        if export_rpx {
            self.export_active_project_to_device();
        }
        if export_png {
            self.export_active_canvas_as_png();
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

        if self.show_brush && ui.available_width() >= 560.0 {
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
                .default_width(250.0)
                .resizable(true)
                .show(ui.ctx(), |ui| self.show_brush_panel(ui));
            if let Some(window_response) = window_response {
                let outside_tap = ui.ctx().input(|input| {
                    input.pointer.button_clicked(egui::PointerButton::Primary)
                        && input.pointer.interact_pos().is_some_and(|position| {
                            !window_response.response.rect.contains(position)
                        })
                });
                if outside_tap { open = false; }
            }
            self.show_brush = open;
        }

        if self.show_layers && ui.available_width() >= 560.0 {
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
            let mut open = self.show_layers;
            let window_response = egui::Window::new("Layers")
                .open(&mut open)
                .default_width(250.0)
                .resizable(true)
                .show(ui.ctx(), |ui| self.show_layer_panel(ui));
            if let Some(window_response) = window_response {
                let outside_tap = ui.ctx().input(|input| {
                    input.pointer.button_clicked(egui::PointerButton::Primary)
                        && input.pointer.interact_pos().is_some_and(|position| {
                            !window_response.response.rect.contains(position)
                        })
                });
                if outside_tap { open = false; }
            }
            self.show_layers = open;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                let available = ui.available_size().max(egui::Vec2::splat(1.0));
                let response = ui.allocate_response(available, Sense::drag());
                let pixels_per_point = ui.ctx().pixels_per_point().max(f32::EPSILON);
                let width = (response.rect.width() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;
                let height = (response.rect.height() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;

                self.route_canvas_pointer(ui, &response);
                self.update_canvas_texture(ui.ctx(), frame, width, height);
                let canvas_texture_id = self.gl_texture_id.or_else(|| self.texture.as_ref().map(TextureHandle::id));
                if let Some(texture_id) = canvas_texture_id {
                    ui.painter().image(
                        texture_id,
                        response.rect,
                        egui::Rect::from_min_max(
                            egui::Pos2::ZERO,
                            egui::pos2(1.0, 1.0),
                        ),
                        Color32::WHITE,
                    );
                }

                let memory = self.runtime.memory_usage();
                let hud = format!(
                    "FPS {:.0}  |  Tiles {} / 512 MiB  |  Stroke {} / 128 MiB  |  History {} / 256 MiB",
                    self.fps,
                    memory.engine_tile_payload_bytes / (1024 * 1024),
                    memory.engine_active_stroke_bytes / (1024 * 1024),
                    memory.history_snapshot_bytes / (1024 * 1024),
                );
                let hud_rect = egui::Rect::from_min_size(
                    response.rect.left_bottom() - egui::vec2(0.0, 30.0),
                    egui::vec2(response.rect.width(), 30.0),
                );
                ui.painter().rect_filled(
                    hud_rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(
                        20,
                        25,
                        32,
                        (self.panel_opacity * 255.0).round() as u8,
                    ),
                );
                ui.painter().text(
                    hud_rect.left_center() + egui::vec2(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    hud,
                    egui::FontId::monospace(11.0),
                    Color32::from_rgb(175, 190, 204),
                );

                if response.rect.width() >= 600.0 {
                    let mut settings = self.runtime.brush_settings();
                    let mut settings_changed = false;
                    let mut dragging = false;
                    let anchor = if self.left_handed { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER };
                    let offset = if self.left_handed { egui::vec2(8.0, 0.0) } else { egui::vec2(-8.0, 0.0) };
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
                                    settings_changed = size_response.changed() || opacity_response.changed();
                                    dragging = size_response.dragged() || opacity_response.dragged();
                                });
                        });
                    self.brush_preview_active = dragging;
                    if settings_changed {
                        self.brush_profile = 5;
                        if let Err(error) = self.runtime.set_brush_settings(settings.clone()) {
                            self.last_error = Some(error.to_string());
                        }
                    }
                    if dragging {
                        let radius = (settings.size * self.runtime.viewport_zoom() * 0.5).clamp(2.0, 120.0);
                        ui.painter().circle_stroke(
                            response.rect.center(),
                            radius,
                            egui::Stroke::new(1.5, Color32::WHITE),
                        );
                        ui.ctx().request_repaint();
                    }
                } else {
                    self.brush_preview_active = false;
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
        self.process_autosave(ui.ctx());
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        DzpApp::ui(self, ui, frame);
    }
}

/// NativeActivity enters Rust through android-activity. Winit is explicitly put
/// into Wait mode so the UI thread sleeps while the canvas is idle.
#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(if cfg!(debug_assertions) {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Info
            })
            .with_tag("DZP"),
    );

    // Never allow an unwinding Rust panic to cross the NativeActivity entry
    // boundary. The panic hook still writes the backtrace/message to logcat.
    if let Err(payload) =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| android_main_inner(app)))
    {
        let message = payload
            .downcast_ref::<&'static str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string Rust panic payload");
        log::error!("Unhandled Rust panic in DZP NativeActivity: {message}");
    }
}

fn android_main_inner(app: AndroidApp) {
    // NativeActivity's internalDataPath is the same app-private files
    // directory exposed by Context.getFilesDir() to the SAF Java shim.
    // Never silently fall back to a different directory: project staging and
    // exported RPX/PNG files must be visible to both Rust and the platform
    // adapter, and user projects must survive process restarts.
    let Some(work_dir) = app.internal_data_path() else {
        log::error!(
            "Android NativeActivity did not provide internalDataPath; refusing an unsafe data-directory fallback"
        );
        return;
    };

    let event_loop = match winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .with_android_app(app.clone())
        .build()
    {
        Ok(event_loop) => event_loop,
        Err(error) => {
            log::error!("Failed to create Android NativeActivity event loop: {error}");
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);

    let app_for_ui = app.clone();
    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let mut runner = eframe::create_native(
        "DZP — Dzek Wolf Paint",
        options,
        Box::new(move |context| {
            DzpApp::new(context, work_dir.clone(), app_for_ui.clone())
                .map(|app| Box::new(app) as Box<dyn eframe::App>)
                .map_err(|error| {
                    Box::new(std::io::Error::other(format!(
                        "failed to initialize DZP raster runtime: {error}"
                    ))) as Box<dyn std::error::Error + Send + Sync>
                })
        }),
        &event_loop,
    );

    if let Err(error) = event_loop.run_app(&mut runner) {
        log::error!("DZP egui event loop exited with an error: {error}");
    }
}
