//! Bounded Storage Access Framework bridge for RPX project and raster file exchange.
//!
//! The Java NativeActivity shim launches platform document intents and detaches
//! ParcelFileDescriptors. Rust owns bounded transfer to/from app-private staging,
//! RPX parsing, raster encoding and editor state.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::saf_transfer::{
    copy_path_to_owned_fd, stage_from_owned_fd, MAX_PROJECT_TRANSFER_BYTES,
    MAX_RASTER_EXPORT_BYTES,
};

use eframe::egui::Context;
use jni::vm::JavaVM;
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JString},
};
use winit::platform::android::activity::AndroidApp;

const EXPORT_FORMAT_RPX: i32 = 0;
const EXPORT_FORMAT_PNG: i32 = 1;
const EXPORT_FORMAT_JPEG: i32 = 2;
const EXPORT_FORMAT_WEBP: i32 = 3;

#[derive(Clone, Copy)]
enum ExportFormat {
    Rpx,
    Png,
    Jpeg,
    Webp,
}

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

#[cfg(unix)]
fn close_unclaimed_descriptor(fd: i32) {
    if fd >= 0 {
        use std::os::fd::FromRawFd;
        // SAFETY: this helper is called only for a detached descriptor whose ownership
        // has not yet been transferred into the SAF helper.
        drop(unsafe { std::fs::File::from_raw_fd(fd) });
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnProjectDescriptor<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    descriptor: i32,
    staging_path: JString<'local>,
    display_name: JString<'local>,
) {
    let mut unclaimed_descriptor = Some(descriptor);
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let staging_path = staging_path.try_to_string(env)?;
        let display_name = display_name.try_to_string(env)?;
        if staging_path.is_empty() {
            set_event(ProjectFileEvent::Failed(
                "Android returned an empty project staging path".to_owned(),
            ));
            return Ok(());
        }

        let Some(descriptor) = unclaimed_descriptor.take() else {
            set_event(ProjectFileEvent::Failed(
                "Android project descriptor ownership was already consumed".to_owned(),
            ));
            return Ok(());
        };
        match stage_from_owned_fd(
            descriptor,
            Path::new(&staging_path),
            MAX_PROJECT_TRANSFER_BYTES,
        ) {
            Ok(_) => set_event(ProjectFileEvent::Opened {
                local_path: PathBuf::from(staging_path),
                display_name,
            }),
            Err(error) => set_event(ProjectFileEvent::Failed(format!(
                "RPX import failed: {error}"
            ))),
        }
        Ok(())
    });
    if let Some(descriptor) = unclaimed_descriptor.take() {
        close_unclaimed_descriptor(descriptor);
    }
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnExportDescriptor<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    descriptor: i32,
    source_path: JString<'local>,
    format: i32,
    display_name: JString<'local>,
) {
    let mut unclaimed_descriptor = Some(descriptor);
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let source_path = source_path.try_to_string(env)?;
        let display_name = display_name.try_to_string(env)?;
        let (maximum_bytes, export_format) = match format {
            EXPORT_FORMAT_RPX => (MAX_PROJECT_TRANSFER_BYTES, ExportFormat::Rpx),
            EXPORT_FORMAT_PNG => (MAX_RASTER_EXPORT_BYTES, ExportFormat::Png),
            EXPORT_FORMAT_JPEG => (MAX_RASTER_EXPORT_BYTES, ExportFormat::Jpeg),
            EXPORT_FORMAT_WEBP => (MAX_RASTER_EXPORT_BYTES, ExportFormat::Webp),
            _ => {
                set_event(ProjectFileEvent::Failed(
                    "Android requested an unknown export format".to_owned(),
                ));
                return Ok(());
            }
        };
        if source_path.is_empty() {
            set_event(ProjectFileEvent::Failed(
                "Android returned an empty export staging path".to_owned(),
            ));
            return Ok(());
        }

        let Some(descriptor) = unclaimed_descriptor.take() else {
            set_event(ProjectFileEvent::Failed(
                "Android export descriptor ownership was already consumed".to_owned(),
            ));
            return Ok(());
        };
        match copy_path_to_owned_fd(
            Path::new(&source_path),
            descriptor,
            maximum_bytes,
        ) {
            Ok(_) => {
                let _ = fs::remove_file(&source_path);
                set_event(match export_format {
                    ExportFormat::Rpx => ProjectFileEvent::RpxSaved { display_name },
                    ExportFormat::Png => ProjectFileEvent::PngExported { display_name },
                    ExportFormat::Jpeg => ProjectFileEvent::JpegExported { display_name },
                    ExportFormat::Webp => ProjectFileEvent::WebpExported { display_name },
                });
            }
            Err(error) => set_event(ProjectFileEvent::Failed(format!(
                "Android file export failed: {error}"
            ))),
        }
        Ok(())
    });
    if let Some(descriptor) = unclaimed_descriptor.take() {
        close_unclaimed_descriptor(descriptor);
    }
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
