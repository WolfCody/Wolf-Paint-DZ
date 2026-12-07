#![cfg(target_os = "android")]

use core_model::{CanvasSize, Document, DocumentMode};
use core_session::DrawingSession;
use eframe::egui::{self, Color32, RichText, Sense, Slider, TextureHandle, TextureOptions};
use winit::event_loop::ControlFlow;
use winit::platform::android::EventLoopBuilderExtAndroid as _;
use winit::platform::android::activity::AndroidApp;

const DEFAULT_PANEL_OPACITY: f32 = 0.82;
const DOCUMENT_WIDTH: u32 = 1024;
const DOCUMENT_HEIGHT: u32 = 1024;

struct DzpApp {
    document: Document,
    session: DrawingSession,
    texture: Option<TextureHandle>,
    render_size: [usize; 2],
    render_buffer: Vec<u8>,
    dirty: bool,
    panel_opacity: f32,
    finger_drawing: bool,
    last_error: Option<String>,
}

impl DzpApp {
    fn new(context: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(25, 30, 37);
        visuals.window_fill = Color32::from_rgb(36, 43, 52);
        visuals.extreme_bg_color = Color32::from_rgb(16, 20, 25);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(31, 38, 47);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 54, 66);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(56, 70, 85);
        visuals.selection.bg_fill = Color32::from_rgb(74, 94, 111);
        context.egui_ctx.set_visuals(visuals);

        let mut style = (*context.egui_ctx.style()).clone();
        style.spacing.interact_size = egui::Vec2::splat(48.0);
        style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        context.egui_ctx.set_style(style);

        let canvas = CanvasSize::new(DOCUMENT_WIDTH, DOCUMENT_HEIGHT)
            .expect("fixed DZP starter canvas must be valid");
        let mut document = Document::new("Untitled", DocumentMode::Raster, canvas)
            .expect("unable to create starter document");
        let layer = document
            .add_layer("Layer 1")
            .expect("unable to create starter layer");
        let mut session = DrawingSession::new(DOCUMENT_WIDTH, DOCUMENT_HEIGHT);
        session.add_layer(layer);

        Self {
            document,
            session,
            texture: None,
            render_size: [0, 0],
            render_buffer: Vec::new(),
            dirty: true,
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: true,
            last_error: None,
        }
    }

    fn render_canvas(&mut self, width: usize, height: usize) {
        let width = width.clamp(1, 2048);
        let height = height.clamp(1, 2048);
        let required = width.saturating_mul(height).saturating_mul(4);
        if required > 64 * 1024 * 1024 {
            self.last_error = Some("Canvas presentation buffer exceeds 64 MiB".into());
            return;
        }
        self.render_size = [width, height];
        self.render_buffer.resize(required, 0);
        self.session
            .prepare_viewport(&self.document, width as u32, height as u32);
        self.session
            .render_editor_frame_to_buffer(&self.document, &mut self.render_buffer);
        self.dirty = false;
    }

    fn upload_texture(&mut self, context: &egui::Context) {
        if !self.dirty || self.render_size[0] == 0 || self.render_size[1] == 0 {
            return;
        }
        let image = egui::ColorImage::from_rgba_unmultiplied(self.render_size, &self.render_buffer);
        if let Some(texture) = &mut self.texture {
            texture.set(image, TextureOptions::LINEAR);
        } else {
            self.texture =
                Some(context.load_texture("dzp-document", image, TextureOptions::LINEAR));
        }
        self.dirty = false;
    }

    fn report_error(&mut self, result: core_model::Result<()>) {
        if let Err(error) = result {
            self.last_error = Some(error.to_string());
        } else {
            self.last_error = None;
            self.dirty = true;
        }
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();

        egui::TopBottomPanel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        RichText::new("DZP")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.label(
                        RichText::new(self.document.name()).color(Color32::from_rgb(151, 168, 183)),
                    );
                    ui.separator();
                    if ui.button("Undo").clicked() {
                        if self.session.undo(&mut self.document) {
                            self.dirty = true;
                        }
                    }
                    if ui.button("Redo").clicked() {
                        if self.session.redo(&mut self.document) {
                            self.dirty = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("OFFLINE · RUST")
                                .small()
                                .color(Color32::from_rgb(132, 157, 176)),
                        );
                    });
                });
            });

        egui::TopBottomPanel::bottom("dzp-tool-options")
            .frame(egui::Frame::default().fill(Color32::from_rgb(25, 30, 37)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Brush");
                    if ui
                        .add(Slider::new(&mut self.session.brush.size, 1.0..=160.0).text("Size"))
                        .changed()
                    {
                        self.dirty = true;
                    }
                    ui.checkbox(&mut self.finger_drawing, "Finger drawing");
                    ui.add(Slider::new(&mut self.panel_opacity, 0.55..=1.0).text("Panels"));
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
                let available = ui.available_size();
                let (rect, response) = ui.allocate_exact_size(available, Sense::drag());
                let pixels_per_point = context.pixels_per_point().max(1.0);
                let width = (rect.width() * pixels_per_point).round().max(1.0) as usize;
                let height = (rect.height() * pixels_per_point).round().max(1.0) as usize;

                if self.render_size != [width.min(2048), height.min(2048)] {
                    self.dirty = true;
                }

                if self.finger_drawing && response.drag_started() {
                    if let Some(position) = response.interact_pointer_pos() {
                        let x = (position.x - rect.left()) * pixels_per_point;
                        let y = (position.y - rect.top()) * pixels_per_point;
                        let result = self.session.stroke_begin(&mut self.document, x, y, 1.0);
                        self.report_error(result);
                    }
                }
                if self.finger_drawing && response.dragged() {
                    if let Some(position) = response.interact_pointer_pos() {
                        let x = (position.x - rect.left()) * pixels_per_point;
                        let y = (position.y - rect.top()) * pixels_per_point;
                        let result = self.session.stroke_move(&mut self.document, x, y, 1.0);
                        self.report_error(result);
                    }
                }
                if response.drag_stopped() {
                    let result = self.session.stroke_end(&mut self.document);
                    self.report_error(result);
                }

                if self.dirty {
                    self.render_canvas(width, height);
                    self.upload_texture(&context);
                }

                ui.painter()
                    .rect_filled(rect, 8.0, Color32::from_rgb(42, 49, 58));
                if let Some(texture) = &self.texture {
                    ui.painter().image(
                        texture.id(),
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                if let Some(error) = &self.last_error {
                    ui.painter().text(
                        rect.left_top() + egui::vec2(12.0, 12.0),
                        egui::Align2::LEFT_TOP,
                        error,
                        egui::FontId::proportional(13.0),
                        Color32::LIGHT_RED,
                    );
                }
                let memory = self.session.memory_usage(&self.document);
                ui.painter().text(
                    rect.left_bottom() + egui::vec2(12.0, -12.0),
                    egui::Align2::LEFT_BOTTOM,
                    format!(
                        "Layers {} · History {} · Workspace {} KiB",
                        self.document.layer_ids().len(),
                        memory.history_snapshot_bytes / 1024,
                        memory.render_workspace_bytes / 1024
                    ),
                    egui::FontId::proportional(11.0),
                    Color32::from_rgb(151, 168, 183),
                );
            });
    }
}

/// GameActivity enters Rust through android-activity. Winit is explicitly put
/// into Wait mode: no frame polling or unconditional repaint loop is used.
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

    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .with_android_app(app.clone())
        .build()
        .expect("failed to create Android GameActivity event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let mut runner = eframe::create_native(
        "DZP — Dzek Wolf Paint",
        options,
        Box::new(|context| Ok(Box::new(DzpApp::new(context)))),
        &event_loop,
    );
    event_loop
        .run_app(&mut runner)
        .expect("DZP egui event loop failed");
}
