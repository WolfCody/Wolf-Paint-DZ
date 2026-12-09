//! Bounded Storage Access Framework bridge for RPX project and raster export files.
//!
//! The Android Activity adapter launches the picker and transfers ownership of the
//! selected ParcelFileDescriptor. All file copying, byte limits and app-private staging
//! are implemented in Rust; Java no longer copies project/export payloads.

use std::fs::File;
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::thread;

use eframe::egui::Context;
use jni::vm::JavaVM;
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JString},
};
use winit::platform::android::activity::AndroidApp;

const REQUEST_OPEN_PROJECT: i32 = 0xD30;
const REQUEST_SAVE_PROJECT: i32 = 0xD31;
const REQUEST_EXPORT_PNG: i32 = 0xD32;
const REQUEST_EXPORT_JPEG: i32 = 0xD33;
const REQUEST_EXPORT_WEBP: i32 = 0xD34;

const MAX_PROJECT_TRANSFER_BYTES: u64 = crate::saf_transfer::MAX_PROJECT_TRANSFER_BYTES;
const MAX_RASTER_EXPORT_BYTES: u64 = crate::saf_transfer::MAX_RASTER_EXPORT_BYTES;

const STAGING_RPX_NAME: &str = ".dzp-saf-export.rpx";
const STAGING_PNG_NAME: &str = ".dzp-saf-export.png";
const STAGING_JPEG_NAME: &str = ".dzp-saf-export.jpg";
const STAGING_WEBP_NAME: &str = ".dzp-saf-export.webp";
const STAGING_IMPORT_NAME: &str = ".dzp-saf-import.rpx";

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

#[derive(Clone, Copy)]
enum ExportKind {
    Rpx,
    Png,
    Jpeg,
    Webp,
}

impl ExportKind {
    fn from_request_code(request_code: i32) -> Option<Self> {
        match request_code {
            REQUEST_SAVE_PROJECT => Some(Self::Rpx),
            REQUEST_EXPORT_PNG => Some(Self::Png),
            REQUEST_EXPORT_JPEG => Some(Self::Jpeg),
            REQUEST_EXPORT_WEBP => Some(Self::Webp),
            _ => None,
        }
    }

    fn staging_name(self) -> &'static str {
        match self {
            Self::Rpx => STAGING_RPX_NAME,
            Self::Png => STAGING_PNG_NAME,
            Self::Jpeg => STAGING_JPEG_NAME,
            Self::Webp => STAGING_WEBP_NAME,
        }
    }

    fn maximum_bytes(self) -> u64 {
        match self {
            Self::Rpx => MAX_PROJECT_TRANSFER_BYTES,
            Self::Png | Self::Jpeg | Self::Webp => MAX_RASTER_EXPORT_BYTES,
        }
    }

    fn success_event(self, display_name: String) -> ProjectFileEvent {
        match self {
            Self::Rpx => ProjectFileEvent::RpxSaved { display_name },
            Self::Png => ProjectFileEvent::PngExported { display_name },
            Self::Jpeg => ProjectFileEvent::JpegExported { display_name },
            Self::Webp => ProjectFileEvent::WebpExported { display_name },
        }
    }
}

static EVENT: OnceLock<Mutex<Option<ProjectFileEvent>>> = OnceLock::new();
static UI_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();
static PROJECT_DIRECTORY: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn event_slot() -> &'static Mutex<Option<ProjectFileEvent>> {
    EVENT.get_or_init(|| Mutex::new(None))
}

fn context_slot() -> &'static Mutex<Option<Context>> {
    UI_CONTEXT.get_or_init(|| Mutex::new(None))
}

fn project_directory_slot() -> &'static Mutex<Option<PathBuf>> {
    PROJECT_DIRECTORY.get_or_init(|| Mutex::new(None))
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

fn project_directory() -> Option<PathBuf> {
    match project_directory_slot().lock() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

pub(crate) fn register_ui_context(context: Context, project_directory: PathBuf) {
    match context_slot().lock() {
        Ok(mut slot) => *slot = Some(context),
        Err(poisoned) => *poisoned.into_inner() = Some(context),
    }
    match project_directory_slot().lock() {
        Ok(mut slot) => *slot = Some(project_directory),
        Err(poisoned) => *poisoned.into_inner() = Some(project_directory),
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

/// Receives a detached SAF read descriptor and stages the RPX file on a Rust worker.
/// The Java bridge transfers descriptor ownership exactly once; File::drop closes it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnProjectPicked<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    descriptor: i32,
    display_name: JString<'local>,
) {
    let mut detached_file = (descriptor >= 0).then(|| {
        // SAFETY: Java calls detachFd before crossing JNI and transfers ownership
        // of this open descriptor to Rust. File closes it on every completion path.
        unsafe { File::from_raw_fd(descriptor) }
    });

    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        let Some(file) = detached_file.take() else {
            set_event(ProjectFileEvent::Failed(
                "Android returned an invalid project file descriptor".to_owned(),
            ));
            return Ok(());
        };
        let Some(directory) = project_directory() else {
            set_event(ProjectFileEvent::Failed(
                "Project staging directory is not initialized".to_owned(),
            ));
            return Ok(());
        };

        let spawn = thread::Builder::new()
            .name("dzp-saf-project-import".to_owned())
            .spawn(move || {
                let destination = directory.join(STAGING_IMPORT_NAME);
                let mut file = file;
                match crate::saf_transfer::stage_bounded(
                    &mut file,
                    &destination,
                    MAX_PROJECT_TRANSFER_BYTES,
                ) {
                    Ok(_) => set_event(ProjectFileEvent::Opened {
                        local_path: destination,
                        display_name,
                    }),
                    Err(error) => {
                        set_event(ProjectFileEvent::Failed(format!("RPX import failed: {error}")))
                    }
                }
            });
        if let Err(error) = spawn {
            set_event(ProjectFileEvent::Failed(format!(
                "Unable to start RPX import: {error}"
            )));
        }
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// Receives a detached SAF write descriptor and streams the prepared Rust export into it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnFileExportDestination<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    request_code: i32,
    descriptor: i32,
    display_name: JString<'local>,
) {
    let mut detached_file = (descriptor >= 0).then(|| {
        // SAFETY: Java calls detachFd before crossing JNI and transfers ownership
        // of this open SAF output descriptor to Rust.
        unsafe { File::from_raw_fd(descriptor) }
    });

    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        let Some(kind) = ExportKind::from_request_code(request_code) else {
            set_event(ProjectFileEvent::Failed(
                "Android returned an unknown export request".to_owned(),
            ));
            return Ok(());
        };
        let Some(file) = detached_file.take() else {
            set_event(ProjectFileEvent::Failed(
                "Android returned an invalid export file descriptor".to_owned(),
            ));
            return Ok(());
        };
        let Some(directory) = project_directory() else {
            set_event(ProjectFileEvent::Failed(
                "Project staging directory is not initialized".to_owned(),
            ));
            return Ok(());
        };

        let spawn = thread::Builder::new()
            .name("dzp-saf-export".to_owned())
            .spawn(move || {
                let source = directory.join(kind.staging_name());
                let mut file = file;
                match crate::saf_transfer::copy_path_to_writer(
                    &source,
                    &mut file,
                    kind.maximum_bytes(),
                ) {
                    Ok(_) => set_event(kind.success_event(display_name)),
                    Err(error) => {
                        set_event(ProjectFileEvent::Failed(format!("Android file export failed: {error}")))
                    }
                }
            });
        if let Err(error) = spawn {
            set_event(ProjectFileEvent::Failed(format!(
                "Unable to start Android file export: {error}"
            )));
        }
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
