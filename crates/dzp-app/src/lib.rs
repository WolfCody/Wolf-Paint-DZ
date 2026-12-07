//! DZP's native egui application shell.
//!
//! The Android UI and editor are Rust. The only Java source is a minimal
//! AndroidX GameActivity launcher subclass required by that Android backend;
//! it contains no UI or editor logic and no application JNI bridge.

use eframe::egui::{self, Color32, RichText, Slider};

const APP_NAME: &str = "Wolf Paint DZ";
const DEFAULT_PANEL_OPACITY: f32 = 0.82;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Welcome,
    Gallery,
}

pub struct DzpApp {
    screen: Screen,
    panel_opacity: f32,
    finger_drawing: bool,
}

impl DzpApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_graphite_theme(&cc.egui_ctx);
        Self {
            screen: Screen::Welcome,
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: false,
        }
    }
}

#[cfg(test)]
fn alpha_byte(alpha: f32) -> u8 {
    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn apply_graphite_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(23, 29, 37);
    visuals.window_fill = Color32::from_rgb(31, 39, 49);
    visuals.extreme_bg_color = Color32::from_rgb(13, 17, 23);
    visuals.faint_bg_color = Color32::from_rgb(38, 47, 59);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(35, 43, 54);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(48, 59, 73);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(64, 79, 97);
    visuals.widgets.active.bg_fill = Color32::from_rgb(78, 99, 121);
    visuals.selection.bg_fill = Color32::from_rgb(86, 112, 139);
    visuals.selection.stroke = egui::Stroke::new(1.0, Color32::from_rgb(188, 205, 223));
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.interact_size = egui::vec2(48.0, 48.0);
    style.spacing.item_spacing = egui::vec2(12.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 10.0);
    ctx.set_style(style);
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("dzp_top_bar")
            .frame(egui::Frame::new().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong().color(Color32::from_rgb(207, 218, 230)));
                    ui.label(RichText::new("Dzek Wolf Paint").color(Color32::from_rgb(144, 160, 178)));
                    ui.label(RichText::new("OFFLINE").small().color(Color32::from_rgb(140, 164, 185)));
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(28, 35, 44)))
            .show_inside(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.12).max(12.0));
                    ui.heading(RichText::new("Wolf Paint DZ").size(30.0).strong());
                    ui.label(RichText::new("A focused raster workspace, built in Rust").color(Color32::from_rgb(157, 173, 191)));
                    ui.add_space(24.0);
                });

                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.heading("Workspace");
                    ui.label("The Pure Rust application shell is active.");
                    ui.label("The existing sparse-tile raster engine is preserved and will be connected in the next migration stage.");
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Create canvas").clicked() {
                            self.screen = Screen::Gallery;
                        }
                        if ui.button("Gallery").clicked() {
                            self.screen = Screen::Gallery;
                        }
                    });

                    match self.screen {
                        Screen::Welcome => {
                            ui.label(RichText::new("Welcome").strong().color(Color32::from_rgb(190, 205, 221)));
                            ui.label("Create a new document or open a recent project.");
                        }
                        Screen::Gallery => {
                            ui.label(RichText::new("Gallery").strong().color(Color32::from_rgb(190, 205, 221)));
                            ui.label("Document cards will be backed by the Rust document engine.");
                        }
                    }
                });

                ui.add_space(14.0);
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.heading("Interface");
                    ui.add(Slider::new(&mut self.panel_opacity, 0.55..=1.0).text("Floating panel opacity"));
                    ui.label(format!("Panel opacity: {:.0}%", self.panel_opacity * 100.0));
                    ui.checkbox(&mut self.finger_drawing, "Draw with one finger");
                });
            });
    }
}

/// Desktop runner is kept for fast host iteration and UI regression tests.
pub fn run_desktop() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(DzpApp::new(cc)))))
}

/// The Android entry point uses winit's GameActivity backend and an external
/// event loop so the idle policy is explicit. ControlFlow::Wait parks the UI
/// thread until input, lifecycle or egui repaint work arrives.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::event_loop::ControlFlow;
    use winit::platform::android::EventLoopBuilderExtAndroid as _;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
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
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(DzpApp::new(cc)))),
        &event_loop,
    );
    event_loop.run_app(&mut runner).expect("egui event loop failed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_byte_clamps_and_rounds() {
        assert_eq!(alpha_byte(-0.1), 0);
        assert_eq!(alpha_byte(0.55), 140);
        assert_eq!(alpha_byte(0.82), 209);
        assert_eq!(alpha_byte(1.2), 255);
    }

    #[test]
    fn default_opacity_is_inside_the_supported_range() {
        assert!((0.55..=1.0).contains(&DEFAULT_PANEL_OPACITY));
    }

    #[test]
    fn app_name_is_the_product_name() {
        assert_eq!(APP_NAME, "Wolf Paint DZ");
    }
}
