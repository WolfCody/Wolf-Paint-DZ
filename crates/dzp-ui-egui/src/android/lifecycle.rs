//! NativeActivity entry point and winit/eframe lifecycle setup.

use super::*;
use winit::event_loop::ControlFlow;
use winit::platform::android::EventLoopBuilderExtAndroid as _;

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

    // Install the raw NDK MotionEvent side-channel before Winit starts
    // consuming Android's input queue. This preserves pressure, tilt, buttons,
    // tool type and historical samples without a Java dispatchTouchEvent shim.
    if let Err(error) = winit::platform::android::set_native_motion_callback(
        crate::android_input::enqueue_from_winit,
    ) {
        log::error!("Failed to register native Android motion callback: {error}");
        return;
    }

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
