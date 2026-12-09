//! Android SAF image picker bridge for the Pure Rust NativeActivity shell.
//!
//! Java performs a bounded BitmapFactory decode on a worker thread and passes a
//! direct RGBA8 buffer to this module. Rust copies that buffer exactly once into
//! its own bounded preview allocation; UI state is only touched on the egui thread.

use std::sync::{Mutex, OnceLock};

use eframe::egui::Context;
use jni::vm::JavaVM;
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JByteBuffer, JClass, JString},
};
use winit::platform::android::activity::AndroidApp;

use crate::saf_transfer::MAX_IMAGE_DECODED_BYTES;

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

static EVENT: OnceLock<Mutex<Option<ImagePickerEvent>>> = OnceLock::new();
static UI_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();

fn event_slot() -> &'static Mutex<Option<ImagePickerEvent>> {
    EVENT.get_or_init(|| Mutex::new(None))
}

fn context_slot() -> &'static Mutex<Option<Context>> {
    UI_CONTEXT.get_or_init(|| Mutex::new(None))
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

pub(crate) fn register_ui_context(context: Context) {
    match context_slot().lock() {
        Ok(mut slot) => *slot = Some(context),
        Err(poisoned) => *poisoned.into_inner() = Some(context),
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

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnImagePicked<
    'local,
>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    width: i32,
    height: i32,
    buffer: JByteBuffer<'local>,
    display_name: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        if width <= 0 || height <= 0 {
            set_event(ImagePickerEvent::Failed(
                "Android decoder returned invalid image dimensions".to_owned(),
            ));
            return Ok(());
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        let Some(expected) = expected.filter(|bytes| (*bytes as u64) <= MAX_IMAGE_DECODED_BYTES) else {
            set_event(ImagePickerEvent::Failed(
                "Decoded image exceeds the 64 MiB import limit".to_owned(),
            ));
            return Ok(());
        };
        let capacity = env.get_direct_buffer_capacity(&buffer)?;
        if capacity != expected {
            set_event(ImagePickerEvent::Failed(format!(
                "Android decoder buffer size mismatch: expected {expected} bytes, received {capacity}"
            )));
            return Ok(());
        }
        let address = env.get_direct_buffer_address(&buffer)?;
        if address.is_null() {
            set_event(ImagePickerEvent::Failed(
                "Android decoder returned a non-direct pixel buffer".to_owned(),
            ));
            return Ok(());
        }

        let mut rgba = Vec::new();
        if rgba.try_reserve_exact(expected).is_err() {
            set_event(ImagePickerEvent::Failed(
                "Not enough memory to transfer decoded pixels into Rust".to_owned(),
            ));
            return Ok(());
        }
        // SAFETY: Java passes a live direct ByteBuffer local reference, and its exact
        // capacity was checked above. The bytes are copied before this native call
        // returns, so the Java buffer cannot expire during this copy.
        let source = unsafe { std::slice::from_raw_parts(address, expected) };
        rgba.extend_from_slice(source);
        let display_name = display_name.try_to_string(env)?;

        set_event(ImagePickerEvent::Picked {
            width: width as u32,
            height: height as u32,
            rgba,
            display_name,
        });
        Ok(())
    });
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
