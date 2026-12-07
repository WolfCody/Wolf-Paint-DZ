#![cfg(target_os = "android")]

//! Android-only native UI surface. The host workspace keeps platform SDK and
//! GameActivity dependencies out of desktop test builds.

use eframe::egui::{self, Color32, RichText, Slider};
use winit::event_loop::ControlFlow;
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid as _;

const DEFAULT_PANEL_OPACITY: f32 = 0.82;

struct DzpApp {
    panel_opacity: f32,
    finger_drawing: bool,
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

        Self {
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: false,
        }
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong().color(Color32::from_rgb(205, 216, 225)));
                    ui.label(RichText::new("Dzek Wolf Paint").color(Color32::from_rgb(151, 168, 183)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("OFFLINE").small().color(Color32::from_rgb(132, 157, 176)));
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.12).max(24.0));
                    ui.label(RichText::new("DZP").size(48.0).strong().color(Color32::from_rgb(205, 216, 225)));
                    ui.label(RichText::new("Dzek Wolf Paint").size(20.0).color(Color32::from_rgb(151, 168, 183)));
                    ui.add_space(24.0);
                    ui.label(RichText::new("Pure Rust UI").strong().color(Color32::from_rgb(177, 192, 205)));
                });

                ui.add_space(24.0);
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(38, 47, 59, (self.panel_opacity * 255.0).round() as u8))
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.heading("Interface");
                        ui.add(Slider::new(&mut self.panel_opacity, 0.55..=1.0).text("Floating panel opacity"));
                        ui.label(format!("Panel opacity: {:.0}%", self.panel_opacity * 100.0));
                        ui.checkbox(&mut self.finger_drawing, "Draw with one finger");
                    });
                ui.add_space(12.0);
                ui.label(RichText::new("Raster engine integration is the next stage.").color(Color32::from_rgb(132, 146, 160)));
            });
    }
}

/// GameActivity enters Rust through android-activity. Winit is explicitly put
/// into Wait mode: no frame polling or unconditional repaint loop is used.
#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(if cfg!(debug_assertions) { log::LevelFilter::Debug } else { log::LevelFilter::Info })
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
    event_loop.run_app(&mut runner).expect("DZP egui event loop failed");
}
