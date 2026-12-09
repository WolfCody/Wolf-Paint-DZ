//! Android image import bridge for the Pure Rust NativeActivity shell.
//!
//! Rust stages the selected SAF descriptor, validates decoded dimensions, invokes
//! Android's platform BitmapFactory through JNI and converts ARGB rows into an
//! owned, bounded RGBA8 preview buffer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use eframe::egui::Context;
use jni::vm::JavaVM;
use jni::{
    Env,
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JIntArray, JString, JValue},
};
use winit::platform::android::activity::AndroidApp;

use crate::saf_transfer::{
    MAX_IMAGE_DECODED_BYTES, MAX_IMAGE_SOURCE_BYTES, close_owned_fd, stage_from_owned_fd,
};

const MAX_IMAGE_DIMENSION: u32 = 32_768;
const STAGING_IMAGE_NAME: &str = ".dzp-saf-image-import.tmp";

#[derive(Debug)]
pub(crate) enum ImagePickerEvent {
    Picked {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        display_name: String,
    },
    Failed(String),
    Cancelled,
}

#[derive(Debug, PartialEq, Eq)]
struct DecodedImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

static EVENT: OnceLock<Mutex<Option<ImagePickerEvent>>> = OnceLock::new();
static UI_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();
static PROJECT_DIRECTORY: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn event_slot() -> &'static Mutex<Option<ImagePickerEvent>> {
    EVENT.get_or_init(|| Mutex::new(None))
}

fn context_slot() -> &'static Mutex<Option<Context>> {
    UI_CONTEXT.get_or_init(|| Mutex::new(None))
}

fn project_directory_slot() -> &'static Mutex<Option<PathBuf>> {
    PROJECT_DIRECTORY.get_or_init(|| Mutex::new(None))
}

fn set_event(event: ImagePickerEvent) {
    match event_slot().lock() {
        Ok(mut slot) => *slot = Some(event),
        Err(poisoned) => *poisoned.into_inner() = Some(event),
    }
    request_repaint();
}

fn request_repaint() {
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

pub(crate) fn take_event() -> Option<ImagePickerEvent> {
    match event_slot().lock() {
        Ok(mut slot) => slot.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

pub(crate) fn launch(app: &AndroidApp) {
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
            env.call_method(
                activity.as_ref(),
                jni_str!("launchImagePicker"),
                jni_sig!(() -> void),
                &[],
            )?;
            Ok(())
        });
        if let Err(error) = result {
            set_event(ImagePickerEvent::Failed(format!(
                "Unable to open Android image picker: {error}"
            )));
        }
    }));
}

fn argb_row_to_rgba(source: &[i32], destination: &mut [u8]) -> Result<(), &'static str> {
    let expected = source
        .len()
        .checked_mul(4)
        .ok_or("Decoded image row size overflowed")?;
    if destination.len() != expected {
        return Err("Decoded image row buffer has an invalid size");
    }

    for (argb, rgba) in source.iter().zip(destination.chunks_exact_mut(4)) {
        let value = *argb as u32;
        rgba[0] = ((value >> 16) & 0xff) as u8;
        rgba[1] = ((value >> 8) & 0xff) as u8;
        rgba[2] = (value & 0xff) as u8;
        rgba[3] = ((value >> 24) & 0xff) as u8;
    }
    Ok(())
}

/// Uses Android's platform codecs from Rust through JNI. The first decode pass
/// asks BitmapFactory for dimensions only; pixel allocation happens after limits pass.
fn decode_with_android_bitmap_factory(
    env: &mut Env<'_>,
    source_path: &Path,
) -> jni::errors::Result<Result<DecodedImage, String>> {
    let path_text = source_path.to_string_lossy();
    let path = env.new_string(path_text.as_ref())?;
    let bounds_options = env.new_object(
        jni_str!("android/graphics/BitmapFactory$Options"),
        jni_sig!("()V"),
        &[],
    )?;
    env.set_field(
        &bounds_options,
        jni_str!("inJustDecodeBounds"),
        jni_sig!("Z"),
        JValue::Bool(true),
    )?;
    let _ = env.call_static_method(
        jni_str!("android/graphics/BitmapFactory"),
        jni_str!("decodeFile"),
        jni_sig!(
            "(Ljava/lang/String;Landroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;"
        ),
        &[JValue::Object(&path), JValue::Object(&bounds_options)],
    )?;

    let width = env
        .get_field(&bounds_options, jni_str!("outWidth"), jni_sig!("I"))?
        .i()?;
    let height = env
        .get_field(&bounds_options, jni_str!("outHeight"), jni_sig!("I"))?
        .i()?;
    if width <= 0 || height <= 0 {
        return Ok(Err(
            "The selected file is not a supported raster image".to_owned(),
        ));
    }
    let width = width as u32;
    let height = height as u32;
    if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Ok(Err(format!(
            "Image dimensions exceed {MAX_IMAGE_DIMENSION} pixels"
        )));
    }
    let expected_bytes = (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(4));
    let Some(expected_bytes) =
        expected_bytes.filter(|bytes| *bytes > 0 && *bytes <= MAX_IMAGE_DECODED_BYTES)
    else {
        return Ok(Err(format!(
            "Decoded image exceeds the {} MiB import limit",
            MAX_IMAGE_DECODED_BYTES / (1024 * 1024)
        )));
    };
    let expected_bytes = expected_bytes as usize;

    let decode_options = env.new_object(
        jni_str!("android/graphics/BitmapFactory$Options"),
        jni_sig!("()V"),
        &[],
    )?;
    env.set_field(
        &decode_options,
        jni_str!("inJustDecodeBounds"),
        jni_sig!("Z"),
        JValue::Bool(false),
    )?;
    env.set_field(
        &decode_options,
        jni_str!("inScaled"),
        jni_sig!("Z"),
        JValue::Bool(false),
    )?;
    env.set_field(
        &decode_options,
        jni_str!("inSampleSize"),
        jni_sig!("I"),
        JValue::Int(1),
    )?;
    env.set_field(
        &decode_options,
        jni_str!("inPremultiplied"),
        jni_sig!("Z"),
        JValue::Bool(false),
    )?;
    let argb_config = env
        .get_static_field(
            jni_str!("android/graphics/Bitmap$Config"),
            jni_str!("ARGB_8888"),
            jni_sig!("Landroid/graphics/Bitmap$Config;"),
        )?
        .l()?;
    env.set_field(
        &decode_options,
        jni_str!("inPreferredConfig"),
        jni_sig!("Landroid/graphics/Bitmap$Config;"),
        JValue::Object(&argb_config),
    )?;

    let bitmap = env
        .call_static_method(
            jni_str!("android/graphics/BitmapFactory"),
            jni_str!("decodeFile"),
            jni_sig!(
                "(Ljava/lang/String;Landroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;"
            ),
            &[JValue::Object(&path), JValue::Object(&decode_options)],
        )?
        .l()?;
    if bitmap.is_null() {
        return Ok(Err("Android could not decode this image".to_owned()));
    }

    let decoded = (|| -> jni::errors::Result<Result<DecodedImage, String>> {
        let decoded_width = env
            .call_method(&bitmap, jni_str!("getWidth"), jni_sig!("()I"), &[])?
            .i()?;
        let decoded_height = env
            .call_method(&bitmap, jni_str!("getHeight"), jni_sig!("()I"), &[])?
            .i()?;
        let decoded_config = env
            .call_method(
                &bitmap,
                jni_str!("getConfig"),
                jni_sig!("()Landroid/graphics/Bitmap$Config;"),
                &[],
            )?
            .l()?;
        let allocation_bytes = env
            .call_method(
                &bitmap,
                jni_str!("getAllocationByteCount"),
                jni_sig!("()I"),
                &[],
            )?
            .i()?;
        let config_matches = if decoded_config.is_null() {
            false
        } else {
            env.call_method(
                &decoded_config,
                jni_str!("equals"),
                jni_sig!("(Ljava/lang/Object;)Z"),
                &[JValue::Object(&argb_config)],
            )?
            .z()?
        };
        if decoded_width != width as i32
            || decoded_height != height as i32
            || !config_matches
            || allocation_bytes <= 0
            || allocation_bytes as u64 > MAX_IMAGE_DECODED_BYTES
        {
            return Ok(Err(
                "Decoded image does not fit the bounded ARGB_8888 format".to_owned(),
            ));
        }

        let mut rgba = Vec::new();
        if rgba.try_reserve_exact(expected_bytes).is_err() {
            return Ok(Err(
                "Not enough memory to transfer decoded pixels into Rust".to_owned(),
            ));
        }
        rgba.resize(expected_bytes, 0);

        let mut row_pixels = Vec::new();
        if row_pixels.try_reserve_exact(width as usize).is_err() {
            return Ok(Err(
                "Not enough memory to decode the image row into Rust".to_owned(),
            ));
        }
        row_pixels.resize(width as usize, 0_i32);
        let row_array = JIntArray::new(env, width as usize)?;
        let mut row_rgba = Vec::new();
        if row_rgba.try_reserve_exact(width as usize * 4).is_err() {
            return Ok(Err(
                "Not enough memory to convert the decoded image row".to_owned(),
            ));
        }
        row_rgba.resize(width as usize * 4, 0_u8);

        for y in 0..height {
            env.call_method(
                &bitmap,
                jni_str!("getPixels"),
                jni_sig!("([IIIIIII)V"),
                &[
                    JValue::Object(&row_array),
                    JValue::Int(0),
                    JValue::Int(width as i32),
                    JValue::Int(0),
                    JValue::Int(y as i32),
                    JValue::Int(width as i32),
                    JValue::Int(1),
                ],
            )?;
            row_array.get_region(env, 0, &mut row_pixels)?;
            if let Err(message) = argb_row_to_rgba(&row_pixels, &mut row_rgba) {
                return Ok(Err(message.to_owned()));
            }
            let row_start = y as usize * width as usize * 4;
            rgba[row_start..row_start + row_rgba.len()].copy_from_slice(&row_rgba);
        }

        Ok(Ok(DecodedImage {
            width,
            height,
            rgba,
        }))
    })();

    let recycle = env.call_method(&bitmap, jni_str!("recycle"), jni_sig!("()V"), &[]);
    match decoded {
        Err(error) => {
            let _ = recycle;
            Err(error)
        }
        Ok(result) => {
            recycle?;
            result
        }
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnImageDescriptor<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    descriptor: i32,
    display_name: JString<'local>,
) {
    let mut unclaimed_descriptor = Some(descriptor);
    let mut staging_path: Option<PathBuf> = None;
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let display_name = display_name.try_to_string(env)?;
        let Some(directory) = project_directory() else {
            set_event(ImagePickerEvent::Failed(
                "Image staging directory is not initialized".to_owned(),
            ));
            return Ok(());
        };
        let Some(descriptor) = unclaimed_descriptor.take() else {
            set_event(ImagePickerEvent::Failed(
                "Android returned an invalid image file descriptor".to_owned(),
            ));
            return Ok(());
        };

        let destination = directory.join(STAGING_IMAGE_NAME);
        staging_path = Some(destination.clone());
        if let Err(error) =
            stage_from_owned_fd(descriptor, &destination, MAX_IMAGE_SOURCE_BYTES)
        {
            set_event(ImagePickerEvent::Failed(format!(
                "Image source could not be staged: {error}"
            )));
            return Ok(());
        }

        match decode_with_android_bitmap_factory(env, &destination)? {
            Ok(decoded) => set_event(ImagePickerEvent::Picked {
                width: decoded.width,
                height: decoded.height,
                rgba: decoded.rgba,
                display_name,
            }),
            Err(message) => set_event(ImagePickerEvent::Failed(message)),
        }
        Ok(())
    });

    if let Some(descriptor) = unclaimed_descriptor.take() {
        close_owned_fd(descriptor);
    }
    if let Some(path) = staging_path {
        let _ = fs::remove_file(path);
    }
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnImageFailed<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    message: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let message = message.try_to_string(env)?;
        set_event(ImagePickerEvent::Failed(message));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnImageCancelled(
    _unowned_env: EnvUnowned<'_>,
    _class: JClass<'_>,
) {
    set_event(ImagePickerEvent::Cancelled);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_pixels_are_converted_to_rgba_without_losing_alpha() {
        let source = [0x8040_2010_u32 as i32, 0xFF00_FF7F_u32 as i32];
        let mut output = [0_u8; 8];

        argb_row_to_rgba(&source, &mut output).unwrap();

        assert_eq!(output, [0x40, 0x20, 0x10, 0x80, 0x00, 0xFF, 0x7F, 0xFF]);
    }

    #[test]
    fn argb_conversion_rejects_mismatched_output_lengths() {
        let source = [0xFF00_0000_u32 as i32];
        let mut output = [0_u8; 3];

        assert!(argb_row_to_rgba(&source, &mut output).is_err());
    }
}
