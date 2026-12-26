//! Android MediaStore exports backed by bounded Rust file streaming.
//!
//! The exporter writes prepared app-private staging files into MediaStore in
//! fixed-size JNI chunks. It never materializes an entire RPX/image in a Java
//! byte array. Failed or interrupted writes remove the pending MediaStore row.

use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread;

use eframe::egui::Context;
use jni::objects::{JByteArray, JObject, JObjectArray, JString, JValue};
use jni::vm::JavaVM;
use jni::{jni_sig, jni_str};
use winit::platform::android::activity::AndroidApp;

use crate::bounded_stream::{BoundedCopyError, STREAM_CHUNK_BYTES, copy_bounded};

pub(crate) const MAX_IMAGE_DECODED_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_IMAGE_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_PROJECT_TRANSFER_BYTES: u64 = 640 * 1024 * 1024;
pub(crate) const MAX_RASTER_EXPORT_BYTES: u64 = 272 * 1024 * 1024;

const MEDIASTORE_API_LEVEL: i32 = 29;

#[derive(Debug)]
enum StorageError {
    Jni(jni::errors::Error),
    Io(std::io::Error),
    Message(String),
}

impl From<jni::errors::Error> for StorageError {
    fn from(error: jni::errors::Error) -> Self {
        Self::Jni(error)
    }
}

impl From<std::io::Error> for StorageError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<BoundedCopyError<StorageError>> for StorageError {
    fn from(error: BoundedCopyError<StorageError>) -> Self {
        match error {
            BoundedCopyError::Io(error) => Self::Io(error),
            BoundedCopyError::LimitExceeded {
                expected_bytes,
                max_bytes,
            } => Self::Message(format!(
                "export size {expected_bytes} exceeds the {max_bytes}-byte limit"
            )),
            BoundedCopyError::LengthMismatch {
                expected_bytes,
                actual_bytes,
            } => Self::Message(format!(
                "export staging file changed while streaming: read {actual_bytes} of {expected_bytes} bytes"
            )),
            BoundedCopyError::Sink(error) => error,
            BoundedCopyError::Allocation(message) => Self::Message(format!(
                "unable to reserve bounded export buffer: {message}"
            )),
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Jni(error) => write!(formatter, "JNI operation failed: {error}"),
            Self::Io(error) => write!(formatter, "file operation failed: {error}"),
            Self::Message(message) => formatter.write_str(message),
        }
    }
}

#[derive(Debug)]
pub(crate) enum ExportEvent {
    Completed {
        display_name: String,
        relative_path: String,
    },
    Failed(String),
}

static EVENT: OnceLock<Mutex<Option<ExportEvent>>> = OnceLock::new();
static UI_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();

fn set_event(event: ExportEvent) {
    let slot = EVENT.get_or_init(|| Mutex::new(None));
    match slot.lock() {
        Ok(mut guard) => *guard = Some(event),
        Err(poisoned) => *poisoned.into_inner() = Some(event),
    }
    let context = match UI_CONTEXT.get_or_init(|| Mutex::new(None)).lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    if let Some(context) = context {
        context.request_repaint();
    }
}

pub(crate) fn register_ui_context(context: Context) {
    let slot = UI_CONTEXT.get_or_init(|| Mutex::new(None));
    match slot.lock() {
        Ok(mut guard) => *guard = Some(context),
        Err(poisoned) => *poisoned.into_inner() = Some(context),
    }
}

pub(crate) fn take_event() -> Option<ExportEvent> {
    let slot = EVENT.get_or_init(|| Mutex::new(None));
    match slot.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

/// Requests the narrow media-reading permission needed by the built-in image
/// browser. NativeActivity has no Activity-result callback; the UI retries
/// directory enumeration after Android returns the Activity to the foreground.
pub(crate) fn request_image_permission(app: &AndroidApp) {
    let app = app.clone();
    app.clone().run_on_java_main_thread(Box::new(move || {
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
        let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            jni::bind_java_type! {
                AndroidActivity => "android.app.Activity"
            }
            let activity_raw: jni::sys::jobject = app.activity_as_ptr() as _;
            let activity =
                unsafe { env.as_cast_raw::<jni::refs::Global<AndroidActivity>>(&activity_raw)? };
            let sdk_level = env
                .get_static_field(
                    jni_str!("android/os/Build$VERSION"),
                    jni_str!("SDK_INT"),
                    jni_sig!("I"),
                )?
                .i()?;
            let permissions: &[&str] = if sdk_level >= 34 {
                &[
                    "android.permission.READ_MEDIA_IMAGES",
                    "android.permission.READ_MEDIA_VISUAL_USER_SELECTED",
                ]
            } else if sdk_level >= 33 {
                &["android.permission.READ_MEDIA_IMAGES"]
            } else {
                &["android.permission.READ_EXTERNAL_STORAGE"]
            };

            let initial = env.new_string(permissions[0])?;
            let array = JObjectArray::<JString>::new(env, permissions.len(), &initial)?;
            for (index, permission) in permissions.iter().enumerate() {
                let permission = env.new_string(permission)?;
                array.set_element(env, index, &permission)?;
            }
            env.call_method(
                activity.as_ref(),
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(array.as_ref()), JValue::Int(0xD36)],
            )?;
            Ok(())
        });
        if let Err(error) = result {
            log::error!("Unable to request image-library access: {error}");
        }
    }));
}

/// Starts a bounded MediaStore export on a worker thread. The worker owns the
/// AndroidApp reference and attaches to the VM itself; no JNI local reference
/// crosses threads.
pub(crate) fn launch_export(
    app: &AndroidApp,
    source_path: PathBuf,
    display_name: String,
    mime_type: String,
    relative_path: String,
    max_bytes: u64,
) -> Result<(), String> {
    launch_prepared_export(
        app,
        source_path,
        display_name,
        mime_type,
        relative_path,
        max_bytes,
        |_| Ok(()),
    )
}

/// Prepare the staging file and publish it on the same background worker.
pub(crate) fn launch_prepared_export(
    app: &AndroidApp,
    source_path: PathBuf,
    display_name: String,
    mime_type: String,
    relative_path: String,
    max_bytes: u64,
    prepare: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let app = app.clone();
    thread::Builder::new()
        .name("dzp-mediastore-export".to_owned())
        .spawn(move || {
            let result = prepare(&source_path).and_then(|()| {
                export_path(
                    &app,
                    &source_path,
                    &display_name,
                    &mime_type,
                    &relative_path,
                    max_bytes,
                )
            });
            let _ = std::fs::remove_file(&source_path);
            match result {
                Ok(_) => set_event(ExportEvent::Completed {
                    display_name,
                    relative_path,
                }),
                Err(error) => set_event(ExportEvent::Failed(error)),
            }
        })
        .map_err(|error| format!("unable to start MediaStore export worker: {error}"))?;
    Ok(())
}

pub(crate) fn export_path(
    app: &AndroidApp,
    source_path: &Path,
    display_name: &str,
    mime_type: &str,
    relative_path: &str,
    max_bytes: u64,
) -> Result<String, String> {
    let metadata = std::fs::metadata(source_path)
        .map_err(|error| format!("cannot inspect export staging file: {error}"))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > max_bytes {
        return Err(format!(
            "export size {} is outside the allowed range (1..={max_bytes} bytes)",
            metadata.len()
        ));
    }
    if display_name.is_empty()
        || display_name.contains('/')
        || display_name.contains('\\')
        || display_name == "."
        || display_name == ".."
    {
        return Err("invalid MediaStore display name".to_owned());
    }
    if !relative_path.starts_with("Pictures/") && !relative_path.starts_with("Download/") {
        return Err("MediaStore destination must be inside Pictures or Download".to_owned());
    }

    let app = app.clone();
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
    vm.attach_current_thread(|env| -> Result<String, StorageError> {
        jni::bind_java_type! {
            AndroidActivity => "android.app.Activity"
        }
        let activity_raw: jni::sys::jobject = app.activity_as_ptr() as _;
        let activity = unsafe {
            env.as_cast_raw::<jni::refs::Global<AndroidActivity>>(&activity_raw)
                .map_err(StorageError::from)?
        };

        let sdk_level = env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )
            .and_then(|value| value.i())
            .map_err(StorageError::from)?;
        if sdk_level < MEDIASTORE_API_LEVEL {
            return Err(StorageError::Message(format!(
                "direct public-folder export requires Android 10 or newer; this device reports API {sdk_level}"
            )));
        }

        let resolver = env
            .call_method(
                activity.as_ref(),
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )
            .and_then(|value| value.l())
            .map_err(StorageError::from)?;

        let collection_uri = if relative_path.starts_with("Pictures/") {
            let collection = env
                .find_class(jni_str!("android/provider/MediaStore$Images$Media"))
                .map_err(StorageError::from)?;
            env.get_static_field(
                collection,
                jni_str!("EXTERNAL_CONTENT_URI"),
                jni_sig!("Landroid/net/Uri;"),
            )
            .and_then(|value| value.l())
            .map_err(StorageError::from)?
        } else {
            let collection = env
                .find_class(jni_str!("android/provider/MediaStore$Downloads"))
                .map_err(StorageError::from)?;
            env.get_static_field(
                collection,
                jni_str!("EXTERNAL_CONTENT_URI"),
                jni_sig!("Landroid/net/Uri;"),
            )
            .and_then(|value| value.l())
            .map_err(StorageError::from)?
        };

        let values = env
            .new_object(
                jni_str!("android/content/ContentValues"),
                jni_sig!("()V"),
                &[],
            )
            .map_err(StorageError::from)?;
        put_string(env, &values, "_display_name", display_name)?;
        put_string(env, &values, "mime_type", mime_type)?;
        put_string(env, &values, "relative_path", relative_path)?;
        put_integer(env, &values, "is_pending", 1)?;

        let item_uri = env
            .call_method(
                &resolver,
                jni_str!("insert"),
                jni_sig!("(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;"),
                &[JValue::Object(&collection_uri), JValue::Object(&values)],
            )
            .and_then(|value| value.l())
            .map_err(StorageError::from)?;
        if item_uri.is_null() {
            return Err(StorageError::Message("MediaStore insert returned a null URI".to_owned()));
        }

        let stream = match env
            .call_method(
                &resolver,
                jni_str!("openOutputStream"),
                jni_sig!("(Landroid/net/Uri;)Ljava/io/OutputStream;"),
                &[JValue::Object(&item_uri)],
            )
            .and_then(|value| value.l())
        {
            Ok(stream) if !stream.is_null() => stream,
            Ok(_) => {
                delete_media_row(env, &resolver, &item_uri);
                return Err(StorageError::Message("MediaStore returned a null output stream".to_owned()));
            }
            Err(error) => {
                delete_media_row(env, &resolver, &item_uri);
                return Err(StorageError::from(error));
            }
        };

        let write_result = stream_file_to_java(
            env,
            &stream,
            source_path,
            metadata.len(),
            max_bytes,
        );
        let close_result = env.call_method(
            &stream,
            jni_str!("close"),
            jni_sig!("()V"),
            &[],
        );
        if let Err(error) = write_result {
            let _ = close_result;
            delete_media_row(env, &resolver, &item_uri);
            return Err(error);
        }
        close_result.map_err(|error| {
            delete_media_row(env, &resolver, &item_uri);
            StorageError::from(error)
        })?;

        let published_values = env
            .new_object(
                jni_str!("android/content/ContentValues"),
                jni_sig!("()V"),
                &[],
            )
            .map_err(|error| {
                delete_media_row(env, &resolver, &item_uri);
                StorageError::from(error)
            })?;
        if let Err(error) = put_integer(env, &published_values, "is_pending", 0) {
            delete_media_row(env, &resolver, &item_uri);
            return Err(error);
        }
        let updated = env
            .call_method(
                &resolver,
                jni_str!("update"),
                jni_sig!("(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I"),
                &[
                    JValue::Object(&item_uri),
                    JValue::Object(&published_values),
                    JValue::Object(&JObject::null()),
                    JValue::Object(&JObject::null()),
                ],
            )
            .and_then(|value| value.i())
            .map_err(|error| {
                delete_media_row(env, &resolver, &item_uri);
                StorageError::from(error)
            })?;
        if updated <= 0 {
            delete_media_row(env, &resolver, &item_uri);
            return Err(StorageError::Message("MediaStore could not publish the completed export".to_owned()));
        }

        let uri_object = env
            .call_method(
                &item_uri,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )
            .and_then(|value| value.l())
            .map_err(StorageError::from)?;
        let uri_string = jni::objects::JString::cast_local(env, uri_object)
            .map_err(StorageError::from)?
            .try_to_string(env)
            .map_err(StorageError::from)?;
        Ok(uri_string)
    })
    .map_err(|error| error.to_string())
}

fn stream_file_to_java(
    env: &mut jni::Env<'_>,
    stream: &JObject<'_>,
    source_path: &Path,
    expected_bytes: u64,
    max_bytes: u64,
) -> Result<(), StorageError> {
    let mut file = File::open(source_path)?;
    let chunk = JByteArray::new(env, STREAM_CHUNK_BYTES)?;
    copy_bounded(&mut file, expected_bytes, max_bytes, |bytes| {
        let mut signed = Vec::<jni::sys::jbyte>::new();
        signed.try_reserve_exact(bytes.len()).map_err(|error| {
            StorageError::Message(format!("unable to reserve JNI export chunk: {error}"))
        })?;
        signed.extend(bytes.iter().map(|byte| *byte as jni::sys::jbyte));
        chunk.set_region(env, 0, &signed)?;
        env.call_method(
            stream,
            jni_str!("write"),
            jni_sig!("([BII)V"),
            &[
                JValue::Object(chunk.as_ref()),
                JValue::Int(0),
                JValue::Int(bytes.len() as i32),
            ],
        )?;
        Ok(())
    })
    .map_err(StorageError::from)?;

    env.call_method(stream, jni_str!("flush"), jni_sig!("()V"), &[])?;
    Ok(())
}

fn put_string(
    env: &mut jni::Env<'_>,
    values: &JObject<'_>,
    key: &str,
    value: &str,
) -> Result<(), StorageError> {
    let key = env.new_string(key).map_err(StorageError::from)?;
    let value = env.new_string(value).map_err(StorageError::from)?;
    env.call_method(
        values,
        jni_str!("put"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
        &[JValue::Object(&key), JValue::Object(&value)],
    )
    .map_err(StorageError::from)?;
    Ok(())
}

fn put_integer(
    env: &mut jni::Env<'_>,
    values: &JObject<'_>,
    key: &str,
    value: i32,
) -> Result<(), StorageError> {
    let key = env.new_string(key).map_err(StorageError::from)?;
    let boxed = env
        .call_static_method(
            jni_str!("java/lang/Integer"),
            jni_str!("valueOf"),
            jni_sig!("(I)Ljava/lang/Integer;"),
            &[JValue::Int(value)],
        )
        .and_then(|value| value.l())
        .map_err(StorageError::from)?;
    env.call_method(
        values,
        jni_str!("put"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/Integer;)V"),
        &[JValue::Object(&key), JValue::Object(&boxed)],
    )
    .map_err(StorageError::from)?;
    Ok(())
}

fn delete_media_row(env: &mut jni::Env<'_>, resolver: &JObject<'_>, item_uri: &JObject<'_>) {
    let _ = env.call_method(
        resolver,
        jni_str!("delete"),
        jni_sig!("(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I"),
        &[
            JValue::Object(item_uri),
            JValue::Object(&JObject::null()),
            JValue::Object(&JObject::null()),
        ],
    );
}
