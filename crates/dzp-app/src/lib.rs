//! DZP's native application entry point and the first Pure Rust egui shell.
//!
//! The Android activity is only a lifecycle/bootstrap adapter. No drawing UI,
//! document logic, or input handling is implemented in Java or Kotlin.

use eframe::egui::{self, Color32, RichText};

struct DzpApp;

impl DzpApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.interact_size = egui::vec2(48.0, 48.0);

        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = Color32::from_rgb(24, 30, 40);
        style.visuals.window_fill = Color32::from_rgba_unmultiplied(32, 42, 55, 209);
        style.visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(29, 37, 49);
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 54, 69);
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(57, 72, 91);
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(69, 88, 110);

        cc.egui_ctx.set_style(style);
        Self
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.22);
            ui.label(
                RichText::new("DZP")
                    .size(42.0)
                    .strong()
                    .color(Color32::from_rgb(177, 194, 214)),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Dzek Wolf Paint")
                    .size(22.0)
                    .strong()
                    .color(Color32::from_rgb(222, 229, 238)),
            );
            ui.add_space(18.0);
            ui.label(
                RichText::new("Pure Rust • egui • OpenGL ES")
                    .size(14.0)
                    .color(Color32::from_rgb(139, 158, 180)),
            );
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [24.0 / 255.0, 30.0 / 255.0, 40.0 / 255.0, 1.0]
    }
}

/// Android entry point required by android-activity/winit.
///
/// eframe owns the Winit event loop and explicitly selects ControlFlow::Wait
/// when no repaint is scheduled, using WaitUntil only for pending repaints.
/// The application does not run a polling render loop.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use android_logger::{Config, init_once};
    use log::LevelFilter;

    init_once(
        Config::default()
            .with_max_level(if cfg!(debug_assertions) {
                LevelFilter::Debug
            } else {
                LevelFilter::Info
            })
            .with_tag("DZP"),
    );

    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    if let Err(error) = eframe::run_native(
        "DZP — Dzek Wolf Paint",
        options,
        Box::new(|cc| Ok(Box::new(DzpApp::new(cc)))),
    ) {
        log::error!("eframe exited with an error: {error}");
    }
}
