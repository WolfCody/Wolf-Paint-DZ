use eframe::{egui, NativeOptions, Renderer};
use winit::platform::android::activity::AndroidApp;

struct DzpApp;

impl DzpApp {
    fn new(context: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*context.egui_ctx.style()).clone();
        style.spacing.interact_size = egui::Vec2::splat(48.0);
        context.egui_ctx.set_style(style);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(25, 30, 37);
        visuals.window_fill = egui::Color32::from_rgb(36, 43, 52);
        visuals.extreme_bg_color = egui::Color32::from_rgb(16, 20, 25);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(31, 38, 47);
        visuals.selection.bg_fill = egui::Color32::from_rgb(74, 94, 111);
        context.egui_ctx.set_visuals(visuals);

        Self
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let top_space = (ui.available_height() * 0.2).max(36.0);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(egui::Color32::from_rgb(21, 26, 33)),
            )
            .show(ui.ctx(), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(top_space);
                    ui.label(
                        egui::RichText::new("DZP")
                            .size(48.0)
                            .strong()
                            .color(egui::Color32::from_rgb(205, 216, 225)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Dzek Wolf Paint")
                            .size(18.0)
                            .color(egui::Color32::from_rgb(151, 168, 183)),
                    );
                    ui.add_space(24.0);
                    ui.label(
                        egui::RichText::new("Pure Rust UI")
                            .strong()
                            .color(egui::Color32::from_rgb(177, 192, 205)),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(
                            "The raster engine will be connected in the next migration stage.",
                        )
                        .color(egui::Color32::from_rgb(132, 146, 160)),
                    );
                });
            });
    }
}

/// Winit's Android glue invokes this symbol for the configured GameActivity.
/// Eframe owns the winit event loop and switches to ControlFlow::Wait while idle.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(if cfg!(debug_assertions) {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Info
            })
            .with_tag("DZP"),
    );

    let options = NativeOptions {
        android_app: Some(app),
        renderer: Renderer::Glow,
        ..Default::default()
    };

    if let Err(error) = eframe::run_native(
        "DZP — Dzek Wolf Paint",
        options,
        Box::new(|context| Ok(Box::new(DzpApp::new(context)))),
    ) {
        log::error!("Pure Rust UI exited with an error: {error}");
    }
}
