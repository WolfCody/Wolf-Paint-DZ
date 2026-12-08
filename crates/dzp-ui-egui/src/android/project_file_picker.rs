//! Bounded Storage Access Framework bridge for RPX project and PNG file exchange.
//!
//! The Java NativeActivity shim only launches platform document intents and streams
//! files to/from app-private staging paths. RPX parsing and PNG generation remain Rust-owned.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui::Context;
use jni::vm::JavaVM;
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JString},
};
use winit::platform::android::activity::AndroidApp;

#[derive(Debug)]
pub(crate) enum ProjectFileEvent {
    Opened {
        local_path: PathBuf,
        display_name: String,
    },
    RpxSaved {
        display_name: String,
    },
    PngExported {
        display_name: String,
    },
    JpegExported {
        display_name: String,
    },
    WebpExported {
        display_name: String,
    },
    Failed(String),
    Cancelled,
}

enum Request {
    OpenProject,
    SaveProject,
    ExportPng,
    ExportJpeg,
    ExportWebp,
}

static EVENT: OnceLock<Mutex<Option<ProjectFileEvent>>> = OnceLock::new();
static UI_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();

fn event_slot() -> &'static Mutex<Option<ProjectFileEvent>> {
    EVENT.get_or_init(|| Mutex::new(None))
}

fn context_slot() -> &'static Mutex<Option<Context>> {
    UI_CONTEXT.get_or_init(|| Mutex::new(None))
}

fn set_event(event: ProjectFileEvent) {
    match event_slot().lock() {
        Ok(mut slot) => *slot = Some(event),
        Err(poisoned) => *poisoned.into_inner() = Some(event),
    }
    let context = match context_slot().lock() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    if let Some(context) = context {
        context.request_repaint();
    }
}

pub(crate) fn register_ui_context(context: Context) {
    match context_slot().lock() {
        Ok(mut slot) => *slot = Some(context),
        Err(poisoned) => *poisoned.into_inner() = Some(context),
    }
}

pub(crate) fn take_event() -> Option<ProjectFileEvent> {
    match event_slot().lock() {
        Ok(mut slot) => slot.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

fn launch(app: &AndroidApp, request: Request) {
    let app = app.clone();
    app.clone().run_on_java_main_thread(Box::new(move || {
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
        let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            jni::bind_java_type! {
                WolfPaintActivity => "com.dzekiwolf.wolfpaintdz.WolfPaintNativeActivity"
            }
            let activity_raw: jni::sys::jobject = app.activity_as_ptr() as _;
            let activity =
                unsafe { env.as_cast_raw::<jni::refs::Global<WolfPaintActivity>>(&activity_raw)? };
            match request {
                Request::OpenProject => {
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchProjectPicker"),
                        jni_sig!(() -> void),
                        &[],
                    )?;
                }
                Request::SaveProject => {
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchProjectSavePicker"),
                        jni_sig!(() -> void),
                        &[],
                    )?;
                }
                Request::ExportPng => {
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchPngExportPicker"),
                        jni_sig!(() -> void),
                        &[],
                    )?;
                }
                Request::ExportJpeg => {
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchJpegExportPicker"),
                        jni_sig!(() -> void),
                        &[],
                    )?;
                }
                Request::ExportWebp => {
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchWebpExportPicker"),
                        jni_sig!(() -> void),
                        &[],
                    )?;
                }
            }
            Ok(())
        });
        if let Err(error) = result {
            set_event(ProjectFileEvent::Failed(format!(
                "Unable to open Android document picker: {error}"
            )));
        }
    }));
}

pub(crate) fn launch_open_project(app: &AndroidApp) {
    launch(app, Request::OpenProject);
}

pub(crate) fn launch_save_project(app: &AndroidApp) {
    launch(app, Request::SaveProject);
}

pub(crate) fn launch_png_export(app: &AndroidApp) {
    launch(app, Request::ExportPng);
}

pub(crate) fn launch_jpeg_export(app: &AndroidApp) {
    launch(app, Request::ExportJpeg);
}

pub(crate) fn launch_webp_export(app: &AndroidApp) {
    launch(app, Request::ExportWebp);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnProjectOpened<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    local_path: JString<'local>,
    display_name: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let local_path = local_path.try_to_string(env)?;
        let display_name = display_name.try_to_string(env)?;
        if local_path.is_empty() {
            set_event(ProjectFileEvent::Failed(
                "Android returned an empty staged project path".to_owned(),
            ));
        } else {
            set_event(ProjectFileEvent::Opened {
                local_path: PathBuf::from(local_path),
                display_name,
            });
        }
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnProjectSaved<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    display_name: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        set_event(ProjectFileEvent::RpxSaved { display_name });
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnPngExported<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    display_name: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        set_event(ProjectFileEvent::PngExported { display_name });
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnJpegExported<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    display_name: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        set_event(ProjectFileEvent::JpegExported { display_name });
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnWebpExported<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    display_name: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        set_event(ProjectFileEvent::WebpExported { display_name });
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnFileOperationFailed<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    message: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let message = message.try_to_string(env)?;
        set_event(ProjectFileEvent::Failed(message));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnFileOperationCancelled(
    _unowned_env: EnvUnowned<'_>,
    _class: JClass<'_>,
) {
    set_event(ProjectFileEvent::Cancelled);
}
