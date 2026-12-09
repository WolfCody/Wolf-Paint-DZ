//! Android MediaStore exports backed by bounded Rust file streaming.
//!
//! The exporter writes prepared app-private staging files into MediaStore in
//! fixed-size JNI chunks. It never materializes an entire RPX/image in a Java
//! byte array. Failed or interrupted writes remove the pending MediaStore row.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread;

use eframe::egui::Context;
use jni::objects::{JByteArray, JObject, JValue};
use jni::vm::JavaVM;
use jni::{jni_sig, jni_str};
use winit::platform::android::activity::AndroidApp;

const MEDIASTORE_API_LEVEL: i32 = 29;
const JNI_CHUNK_BYTES: usize = 64 * 1024;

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
    let app = app.clone();
    thread::Builder::new()
        .name("dzp-mediastore-export".to_owned())
        .spawn(move || {
            let result = export_path(
                &app,
                &source_path,
                &display_name,
                &mime_type,
                &relative_path,
                max_bytes,
            );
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
    if !relative_path.starts_with("Pictures/")
        && !relative_path.starts_with("Download/")
    {
        return Err("MediaStore destination must be inside Pictures or Download".to_owned());
    }

    let app = app.clone();
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
    vm.attach_current_thread(|env| -> Result<String, String> {
        jni::bind_java_type! {
            AndroidActivity => "android/app/Activity"
        }
        let activity_raw: jni::sys::jobject = app.activity_as_ptr() as _;
        let activity = unsafe {
            env.as_cast_raw::<jni::refs::Global<AndroidActivity>>(&activity_raw)
                .map_err(|error| error.to_string())?
        };

        let sdk_level = env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )
            .and_then(|value| value.i())
            .map_err(|error| error.to_string())?;
        if sdk_level < MEDIASTORE_API_LEVEL {
            return Err(format!(
                "direct public-folder export requires Android 10 or newer; this device reports API {sdk_level}"
            ));
        }

        let resolver = env
            .call_method(
                activity.as_ref(),
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )
            .and_then(|value| value.l())
            .map_err(|error| error.to_string())?;

        let collection_uri = if mime_type.starts_with("image/") {
            let collection = env
                .find_class(jni_str!("android/provider/MediaStore$Images$Media"))
                .map_err(|error| error.to_string())?;
            env.get_static_field(
                collection,
                jni_str!("EXTERNAL_CONTENT_URI"),
                jni_sig!("Landroid/net/Uri;"),
            )
            .and_then(|value| value.l())
            .map_err(|error| error.to_string())?
        } else {
            let collection = env
                .find_class(jni_str!("android/provider/MediaStore$Downloads"))
                .map_err(|error| error.to_string())?;
            env.get_static_field(
                collection,
                jni_str!("EXTERNAL_CONTENT_URI"),
                jni_sig!("Landroid/net/Uri;"),
            )
            .and_then(|value| value.l())
            .map_err(|error| error.to_string())?
        };

        let values = env
            .new_object(
                jni_str!("android/content/ContentValues"),
                jni_sig!("()V"),
                &[],
            )
            .map_err(|error| error.to_string())?;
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
            .map_err(|error| error.to_string())?;
        if item_uri.is_null() {
            return Err("MediaStore insert returned a null URI".to_owned());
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
                return Err("MediaStore returned a null output stream".to_owned());
            }
            Err(error) => {
                delete_media_row(env, &resolver, &item_uri);
                return Err(error.to_string());
            }
        };

        let write_result = stream_file_to_java(env, &stream, source_path, max_bytes);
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
            error.to_string()
        })?;

        let published_values = env
            .new_object(
                jni_str!("android/content/ContentValues"),
                jni_sig!("()V"),
                &[],
            )
            .map_err(|error| {
                delete_media_row(env, &resolver, &item_uri);
                error.to_string()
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
                error.to_string()
            })?;
        if updated <= 0 {
            delete_media_row(env, &resolver, &item_uri);
            return Err("MediaStore could not publish the completed export".to_owned());
        }

        let uri_object = env
            .call_method(
                &item_uri,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )
            .and_then(|value| value.l())
            .map_err(|error| error.to_string())?;
        let uri_string = jni::objects::JString::from(uri_object)
            .try_to_string(env)
            .map_err(|error| error.to_string())?;
        Ok(uri_string)
    })
}

fn stream_file_to_java(
    env: &mut jni::Env<'_>,
    stream: &JObject<'_>,
    source_path: &Path,
    max_bytes: u64,
) -> Result<(), String> {
    let mut file = File::open(source_path)
        .map_err(|error| format!("cannot open export staging file: {error}"))?;
    let mut buffer = vec![0_u8; JNI_CHUNK_BYTES];
    let mut written = 0_u64;

    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("cannot read export staging file: {error}"))?;
        if count == 0 {
            break;
        }
        written = written
            .checked_add(count as u64)
            .ok_or_else(|| "export byte count overflowed".to_owned())?;
        if written > max_bytes {
            return Err(format!("export exceeds the {max_bytes}-byte limit"));
        }

        let signed: Vec<jni::sys::jbyte> = buffer[..count]
            .iter()
            .map(|byte| *byte as jni::sys::jbyte)
            .collect();
        let chunk = JByteArray::new(env, count).map_err(|error| error.to_string())?;
        chunk
            .set_region(env, 0, &signed)
            .map_err(|error| error.to_string())?;
        env.call_method(
            stream,
            jni_str!("write"),
            jni_sig!("([B)V"),
            &[JValue::Object(chunk.as_ref())],
        )
        .map_err(|error| error.to_string())?;
    }

    env.call_method(stream, jni_str!("flush"), jni_sig!("()V"), &[])
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn put_string(
    env: &mut jni::Env<'_>,
    values: &JObject<'_>,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let key = env.new_string(key).map_err(|error| error.to_string())?;
    let value = env.new_string(value).map_err(|error| error.to_string())?;
    env.call_method(
        values,
        jni_str!("put"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
        &[JValue::Object(&key), JValue::Object(&value)],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn put_integer(
    env: &mut jni::Env<'_>,
    values: &JObject<'_>,
    key: &str,
    value: i32,
) -> Result<(), String> {
    let key = env.new_string(key).map_err(|error| error.to_string())?;
    let boxed = env
        .call_static_method(
            jni_str!("java/lang/Integer"),
            jni_str!("valueOf"),
            jni_sig!("(I)Ljava/lang/Integer;"),
            &[JValue::Int(value)],
        )
        .and_then(|value| value.l())
        .map_err(|error| error.to_string())?;
    env.call_method(
        values,
        jni_str!("put"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/Integer;)V"),
        &[JValue::Object(&key), JValue::Object(&boxed)],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn delete_media_row(
    env: &mut jni::Env<'_>,
    resolver: &JObject<'_>,
    item_uri: &JObject<'_>,
) {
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
