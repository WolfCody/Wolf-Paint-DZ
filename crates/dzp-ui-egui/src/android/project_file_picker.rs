//! Bounded Storage Access Framework bridge for RPX project and PNG file exchange.
//!
//! The Java NativeActivity shim only launches platform document intents and streams
//! files to/from app-private staging paths. RPX parsing and PNG generation remain Rust-owned.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use eframe::egui::Context;
use jni::vm::JavaVM;
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JString},
    JValue,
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
    Failed(String),
    Cancelled,
}

enum Request {
    OpenProject {
        staging_directory: PathBuf,
    },
    SaveProject {
        source_path: PathBuf,
        suggested_name: String,
    },
    ExportPng {
        source_path: PathBuf,
        suggested_name: String,
    },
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
                Request::OpenProject { staging_directory } => {
                    let staging_directory =
                        env.new_string(staging_directory.to_string_lossy().as_ref())?;
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchProjectPicker"),
                        jni_sig!((java.lang.String) -> void),
                        &[JValue::Object(&staging_directory)],
                    )?;
                }
                Request::SaveProject {
                    source_path,
                    suggested_name,
                } => {
                    let source_path = env.new_string(source_path.to_string_lossy().as_ref())?;
                    let suggested_name = env.new_string(suggested_name)?;
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchProjectSavePicker"),
                        jni_sig!((java.lang.String, java.lang.String) -> void),
                        &[
                            JValue::Object(&source_path),
                            JValue::Object(&suggested_name),
                        ],
                    )?;
                }
                Request::ExportPng {
                    source_path,
                    suggested_name,
                } => {
                    let source_path = env.new_string(source_path.to_string_lossy().as_ref())?;
                    let suggested_name = env.new_string(suggested_name)?;
                    env.call_method(
                        activity.as_ref(),
                        jni_str!("launchPngExportPicker"),
                        jni_sig!((java.lang.String, java.lang.String) -> void),
                        &[
                            JValue::Object(&source_path),
                            JValue::Object(&suggested_name),
                        ],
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

pub(crate) fn launch_open_project(app: &AndroidApp, staging_directory: &Path) {
    launch(
        app,
        Request::OpenProject {
            staging_directory: staging_directory.to_path_buf(),
        },
    );
}

pub(crate) fn launch_save_project(
    app: &AndroidApp,
    source_path: &Path,
    suggested_name: &str,
) {
    launch(
        app,
        Request::SaveProject {
            source_path: source_path.to_path_buf(),
            suggested_name: suggested_name.to_owned(),
        },
    );
}

pub(crate) fn launch_png_export(
    app: &AndroidApp,
    source_path: &Path,
    suggested_name: &str,
) {
    launch(
        app,
        Request::ExportPng {
            source_path: source_path.to_path_buf(),
            suggested_name: suggested_name.to_owned(),
        },
    );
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
