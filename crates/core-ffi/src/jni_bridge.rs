#![allow(non_snake_case)]

use std::cell::RefCell;

// JNI stroke batches arrive frequently. Reuse one temporary buffer per calling thread
// instead of allocating a new Vec<f32> for every MotionEvent batch.
std::thread_local! {
    static STROKE_POINT_SCRATCH: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}
use jni::objects::{JByteBuffer, JClass, JFloatArray, JString};
use jni::sys::{jboolean, jfloat, jfloatArray, jint, jlong, jlongArray, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use core_model::{CanvasSize, DocumentMode, Handle, RpxError};
use core_brush::BrushKind;
use crate::{
    catch_panic, engine, exception_class, exception_class_for, init_engine,
    new_native_raster_drawing_session, version_string,
};
use crate::drawing_session::DrawingSession;
use crate::session_registry as sessions;

fn with_session_document<T>(
    handle: Handle,
    f: impl FnOnce(&mut DrawingSession, &mut core_model::Document) -> BR<T>,
) -> BR<T> {
    let document = engine()?.document(handle)?;
    let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    sessions::with(handle, |session| f(session, &mut document))
        .unwrap_or_else(|| Err(BE::Rpx(RpxError::InvalidArgument(
            "raster drawing session is unavailable for this document".into(),
        ))))
}

// ── plumbing ──────────────────────────────────────────────────────────────────
enum BE { Rpx(RpxError), Jni(jni::errors::Error) }
impl From<RpxError> for BE { fn from(e: RpxError) -> Self { BE::Rpx(e) } }
impl From<jni::errors::Error> for BE { fn from(e: jni::errors::Error) -> Self { BE::Jni(e) } }
type BR<T> = Result<T, BE>;

fn run<'l, T>(env: &mut JNIEnv<'l>, fb: T, body: impl FnOnce(&mut JNIEnv<'l>) -> BR<T>) -> T {
    match catch_panic(|| body(env)) {
        Ok(Ok(v)) => v,
        Ok(Err(BE::Rpx(e))) => { throw(env, exception_class_for(e.kind()), &e.to_string()); fb }
        Ok(Err(BE::Jni(jni::errors::Error::JavaException))) => fb,
        Ok(Err(BE::Jni(e))) => { throw(env, exception_class::INTERNAL, &e.to_string()); fb }
        Err(m) => { throw(env, exception_class::NATIVE_PANIC, &format!("panic: {m}")); fb }
    }
}
fn throw(env: &mut JNIEnv<'_>, cls: &str, msg: &str) {
    if env.exception_check().unwrap_or(false) { return; }
    let _ = env.throw_new(cls, msg);
}
fn rs(env: &mut JNIEnv<'_>, s: &JString<'_>) -> BR<String> { Ok(env.get_string(s)?.into()) }
fn hnd(raw: jlong) -> BR<Handle> {
    Handle::from_raw(raw as u64).ok_or(BE::Rpx(RpxError::InvalidHandle(raw as u64)))
}

// ── existing methods ──────────────────────────────────────────────────────────
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeInit<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, d: JString<'l>) {
    run(&mut env, (), |e| { init_engine(&rs(e, &d)?)?; sessions::init(); Ok(()) })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeVersion<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    run(&mut env, std::ptr::null_mut(), |e| Ok(e.new_string(version_string())?.into_raw()))
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeCreateDocument<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, name: JString<'l>, mode: jint, w: jint, h: jint) -> jlong {
    run(&mut env, 0, |e| {
        let n = rs(e, &name)?;
        let m = DocumentMode::from_wire(mode)?;
        let c = CanvasSize::from_signed(w, h)?;
        let handle = engine()?.create_document(&n, m, c)?;
        if matches!(m, DocumentMode::Raster) {
            sessions::insert(
                handle,
                new_native_raster_drawing_session(c.width(), c.height()),
            );
        }
        Ok(handle.raw() as jlong)
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeDocumentInfo<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) -> jlongArray {
    run(&mut env, std::ptr::null_mut(), |e| {
        let h = hnd(handle)?;
        let doc = engine()?.document(h)?;
        let wire = {
            let guard = doc.lock().unwrap_or_else(|p| p.into_inner());
            guard.info().to_wire()
        };
        let arr = e.new_long_array(wire.len() as jint)?;
        e.set_long_array_region(&arr, 0, &wire)?;
        Ok(arr.into_raw())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeDocumentName<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) -> jstring {
    run(&mut env, std::ptr::null_mut(), |e| {
        let name = {
            let doc = engine()?.document(hnd(handle)?)?;
            let guard = doc.lock().unwrap_or_else(|p| p.into_inner());
            guard.name().to_owned()
        };
        Ok(e.new_string(name)?.into_raw())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeCloseDocument<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) {
    run(&mut env, (), |_| { let h = hnd(handle)?; sessions::remove(h); engine()?.close_document(h)?; Ok(()) })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeOpenDocuments<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>) -> jlongArray {
    run(&mut env, std::ptr::null_mut(), |e| {
        let v: Vec<jlong> = engine()?.open_documents().into_iter().map(|h| h.raw() as jlong).collect();
        let arr = e.new_long_array(v.len() as jint)?;
        e.set_long_array_region(&arr, 0, &v)?;
        Ok(arr.into_raw())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeDebugPanic<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>) {
    run(&mut env, (), |_| {
        if cfg!(debug_assertions) { panic!("intentional debug panic"); }
        Err(BE::Rpx(RpxError::Unsupported("debug only")))
    })
}

// ── drawing methods ───────────────────────────────────────────────────────────
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeAddLayer<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, name: JString<'l>) -> jlong {
    run(&mut env, -1, |e| {
        let h = hnd(handle)?;
        let name = rs(e, &name)?;
        let layer_id = engine()?.add_layer(h, name)?;
        sessions::with(h, |s| s.add_layer(core_model::raster_layer::LayerId(layer_id)));
        Ok(layer_id as jlong)
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeRemoveLayer<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        engine()?.remove_layer(h, layer_id as u64)?;
        sessions::with(h, |s| s.remove_layer(core_model::raster_layer::LayerId(layer_id as u64)));
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeRenameLayer<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong, name: JString<'l>) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let name = rs(e, &name)?;
        engine()?.rename_layer(h, layer_id as u64, &name)?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeMoveLayer<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong, target_index: jint) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        let target_index = usize::try_from(target_index)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("target layer index must not be negative".into())))?;
        engine()?.move_layer(h, layer_id as u64, target_index)?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeSetActiveLayer<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        with_session_document(h, |session, document| {
            session.set_active_layer(
                document,
                core_model::raster_layer::LayerId(layer_id as u64),
            )?;
            Ok(())
        })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeSetLayerVisible<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong, visible: jboolean) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        let visible = visible == JNI_TRUE;
        engine()?.set_layer_visible(h, layer_id as u64, visible)?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeSetLayerOpacity<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong, opacity: jfloat) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        engine()?.set_layer_opacity(h, layer_id as u64, opacity)?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeSetLayerLocked<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, layer_id: jlong, locked: jboolean) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        let locked = locked == JNI_TRUE;
        with_session_document(h, |session, document| {
            session.set_layer_locked(
                document,
                core_model::raster_layer::LayerId(layer_id as u64),
                locked,
            )?;
            Ok(())
        })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeBrushSet<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>,
    handle: jlong, size: jfloat, hardness: jfloat, opacity: jfloat, flow: jfloat,
    r: jint, g: jint, b: jint, eraser: jboolean) {
    run(&mut env, (), |_| {
        sessions::with(hnd(handle)?, |s| {
            s.brush.size = size; s.brush.hardness = hardness;
            s.brush.opacity = opacity; s.brush.flow = flow;
            s.brush.color = [r as u8, g as u8, b as u8, 255];
            s.brush.kind = if eraser == JNI_TRUE { BrushKind::Eraser } else { BrushKind::Round };
        });
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeStrokeBegin<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, x: jfloat, y: jfloat, pressure: jfloat) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        with_session_document(h, |session, document| {
            session.stroke_begin(document, x, y, pressure)?;
            Ok(())
        })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeStrokePoints<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong, pts: JFloatArray<'l>) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let len = e.get_array_length(&pts)? as usize;
        STROKE_POINT_SCRATCH.with(|scratch| {
            let mut scratch = scratch.borrow_mut();
            scratch.resize(len, 0.0);
            e.get_float_array_region(&pts, 0, scratch.as_mut_slice())?;

            let result = with_session_document(h, |session, document| {
                for point in scratch.as_slice().as_chunks::<3>().0 {
                    session.stroke_move(document, point[0], point[1], point[2])?;
                }
                Ok(())
            });

            // Do not retain an unexpectedly huge buffer for the lifetime of a worker thread.
            if scratch.capacity() > 4096 {
                *scratch = Vec::new();
            }
            result
        })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeStrokeEnd<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        with_session_document(h, |session, document| {
            Ok(session.stroke_end(document)?)
        })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeStrokeCancel<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        with_session_document(h, |session, document| {
            session.stroke_cancel(document);
            Ok(())
        })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeBeginImageImport<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
    width: jint,
    height: jint,
    rgba: JByteBuffer<'l>,
) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let width = u32::try_from(width).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("image width must be greater than zero".into()))
        })?;
        let height = u32::try_from(height).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("image height must be greater than zero".into()))
        })?;
        let requested_bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(BE::Rpx(RpxError::ResourceLimit {
                requested_bytes: usize::MAX,
                budget_bytes: core_render::MAX_IMPORT_SOURCE_BYTES,
            }))?;
        if requested_bytes > core_render::MAX_IMPORT_SOURCE_BYTES as u64 {
            return Err(BE::Rpx(RpxError::ResourceLimit {
                requested_bytes: usize::try_from(requested_bytes).unwrap_or(usize::MAX),
                budget_bytes: core_render::MAX_IMPORT_SOURCE_BYTES,
            }));
        }
        let size = usize::try_from(requested_bytes).map_err(|_| {
            BE::Rpx(RpxError::ResourceLimit {
                requested_bytes: usize::MAX,
                budget_bytes: core_render::MAX_IMPORT_SOURCE_BYTES,
            })
        })?;
        let capacity = e.get_direct_buffer_capacity(&rgba).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("image source must be a direct ByteBuffer".into()))
        })?;
        if capacity < size {
            return Err(BE::Rpx(RpxError::InvalidArgument(format!(
                "image source buffer is too small: {capacity} bytes, need {size}",
            ))));
        }
        let address = e.get_direct_buffer_address(&rgba).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument(
                "image source buffer has no accessible direct memory".into(),
            ))
        })?;
        if address.is_null() {
            return Err(BE::Rpx(RpxError::InvalidArgument(
                "image source buffer has no accessible direct memory".into(),
            )));
        }

        // SAFETY: this direct ByteBuffer is a live JNI local reference for the
        // synchronous call. The checked length fits its capacity; DrawingSession
        // copies the source into bounded Rust-owned storage before returning.
        let source = unsafe { std::slice::from_raw_parts(address, size) };
        with_session_document(h, |session, document| {
            session.begin_image_import(document, width, height, source)?;
            Ok(())
        })?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeGetImageImportQuadScreen<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
) -> jfloatArray {
    run(&mut env, std::ptr::null_mut(), |e| {
        let h = hnd(handle)?;
        let screen_points = with_session_document(h, |session, _document| {
            Ok(session.image_import_quad_screen()?)
        })?;
        let array = e.new_float_array(screen_points.len() as jint)?;
        e.set_float_array_region(&array, 0, &screen_points)?;
        Ok(array.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeUpdateImageImportQuadFromScreen<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
    points: JFloatArray<'l>,
) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let length = e.get_array_length(&points)? as usize;
        if length != 8 {
            return Err(BE::Rpx(RpxError::InvalidArgument(format!(
                "image-import quad requires exactly 8 screen coordinates, got {length}",
            ))));
        }
        let mut screen_points = [0.0_f32; 8];
        e.get_float_array_region(&points, 0, &mut screen_points)?;
        with_session_document(h, |session, _document| {
            session.update_image_import_quad_from_screen(screen_points)?;
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeCancelImageImport<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        with_session_document(h, |session, _document| {
            session.cancel_image_import();
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeUndo<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) -> jboolean {
    run(&mut env, JNI_FALSE, |_| {
        let h = hnd(handle)?;
        let changed = with_session_document(h, |session, document| Ok(session.undo(document)))?;
        Ok(if changed { JNI_TRUE } else { JNI_FALSE })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeRedo<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong) -> jboolean {
    run(&mut env, JNI_FALSE, |_| {
        let h = hnd(handle)?;
        let changed = with_session_document(h, |session, document| Ok(session.redo(document)))?;
        Ok(if changed { JNI_TRUE } else { JNI_FALSE })
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeRenderToBuffer<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
    sw: jint,
    sh: jint,
    buffer: JByteBuffer<'l>,
) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let width = usize::try_from(sw)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("render width must be positive".into())))?;
        let height = usize::try_from(sh)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("render height must be positive".into())))?;
        if width == 0 || height == 0 {
            return Err(BE::Rpx(RpxError::InvalidArgument("render dimensions must be positive".into())));
        }
        let size = width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= 64 * 1024 * 1024)
            .ok_or_else(|| BE::Rpx(RpxError::InvalidArgument("render buffer exceeds 64 MiB".into())))?;
        let capacity = e.get_direct_buffer_capacity(&buffer).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("render buffer must be a direct ByteBuffer".into()))
        })?;
        if capacity < size {
            return Err(BE::Rpx(RpxError::InvalidArgument(format!(
                "render buffer is too small: {capacity} bytes, need {size}",
            ))));
        }
        let address = e.get_direct_buffer_address(&buffer).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("render buffer has no accessible direct memory".into()))
        })?;
        if address.is_null() {
            return Err(BE::Rpx(RpxError::InvalidArgument("render buffer has no accessible direct memory".into())));
        }

        // SAFETY: this ByteBuffer is a live local JNI reference for the synchronous call.
        // Its direct capacity was checked above, size is within that capacity, and the
        // caller must not access the buffer until this method returns.
        let output = unsafe { std::slice::from_raw_parts_mut(address, size) };
        with_session_document(h, |session, document| {
            session.prepare_viewport(document, width as u32, height as u32);
            session.render_to_buffer(document, output);
            Ok(())
        })?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeRenderEditorFrame<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
    sw: jint,
    sh: jint,
    buffer: JByteBuffer<'l>,
    interpolate_when_zooming: jboolean,
    pixelate_small_canvas: jboolean,
) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let width = usize::try_from(sw)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("render width must be positive".into())))?;
        let height = usize::try_from(sh)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("render height must be positive".into())))?;
        if width == 0 || height == 0 {
            return Err(BE::Rpx(RpxError::InvalidArgument("render dimensions must be positive".into())));
        }
        let size = width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= 64 * 1024 * 1024)
            .ok_or_else(|| BE::Rpx(RpxError::InvalidArgument("editor frame buffer exceeds 64 MiB".into())))?;
        let capacity = e.get_direct_buffer_capacity(&buffer).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("render buffer must be a direct ByteBuffer".into()))
        })?;
        if capacity < size {
            return Err(BE::Rpx(RpxError::InvalidArgument(format!(
                "render buffer is too small: {capacity} bytes, need {size}",
            ))));
        }
        let address = e.get_direct_buffer_address(&buffer).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("render buffer has no accessible direct memory".into()))
        })?;
        if address.is_null() {
            return Err(BE::Rpx(RpxError::InvalidArgument("render buffer has no accessible direct memory".into())));
        }

        // SAFETY: this ByteBuffer is a live local JNI reference for the synchronous call.
        // Its direct capacity was checked above, size is within that capacity, and the
        // caller must not access the buffer until this method returns.
        let output = unsafe { std::slice::from_raw_parts_mut(address, size) };
        with_session_document(h, |session, document| {
            session.prepare_viewport(document, width as u32, height as u32);
            let small_canvas = document.canvas().width() <= 512
                && document.canvas().height() <= 512;
            let interpolate = interpolate_when_zooming == JNI_TRUE
                && !(pixelate_small_canvas == JNI_TRUE && small_canvas);
            session.render_editor_frame_to_buffer_with_sampling(document, output, interpolate);
            Ok(())
        })?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeRenderThumbnail<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    handle: jlong,
    width: jint,
    height: jint,
    buffer: JByteBuffer<'l>,
) {
    run(&mut env, (), |e| {
        let h = hnd(handle)?;
        let width = usize::try_from(width)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("thumbnail width must be positive".into())))?;
        let height = usize::try_from(height)
            .map_err(|_| BE::Rpx(RpxError::InvalidArgument("thumbnail height must be positive".into())))?;
        if width == 0 || height == 0 {
            return Err(BE::Rpx(RpxError::InvalidArgument(
                "thumbnail dimensions must be positive".into(),
            )));
        }
        let size = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= 4 * 1024 * 1024)
            .ok_or_else(|| BE::Rpx(RpxError::InvalidArgument(
                "thumbnail buffer exceeds 4 MiB".into(),
            )))?;
        let capacity = e.get_direct_buffer_capacity(&buffer).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("thumbnail buffer must be a direct ByteBuffer".into()))
        })?;
        if capacity < size {
            return Err(BE::Rpx(RpxError::InvalidArgument(format!(
                "thumbnail buffer is too small: {capacity} bytes, need {size}",
            ))));
        }
        let address = e.get_direct_buffer_address(&buffer).map_err(|_| {
            BE::Rpx(RpxError::InvalidArgument("thumbnail buffer has no accessible direct memory".into()))
        })?;
        if address.is_null() {
            return Err(BE::Rpx(RpxError::InvalidArgument(
                "thumbnail buffer has no accessible direct memory".into(),
            )));
        }

        // SAFETY: this live local direct-buffer reference is used only for the
        // synchronous JNI call. Capacity and checked byte length bound the slice.
        let output = unsafe { std::slice::from_raw_parts_mut(address, size) };
        with_session_document(h, |session, document| {
            session.render_thumbnail_to_buffer(
                document,
                width as u32,
                height as u32,
                output,
            );
            Ok(())
        })?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_nativeViewportUpdate<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>,
    handle: jlong, pan_x: jfloat, pan_y: jfloat, zoom: jfloat, rot: jfloat,
    pivot_x: jfloat, pivot_y: jfloat, sw: jint, sh: jint) {
    run(&mut env, (), |_| {
        let h = hnd(handle)?;
        sessions::with(h, |s| {
            s.viewport.apply_pan(pan_x, pan_y);
            if zoom.is_finite() && zoom > 0.0 {
                s.viewport.apply_zoom(zoom, pivot_x, pivot_y);
            }
            if rot.is_finite() {
                s.viewport.apply_rotation_at(rot, pivot_x, pivot_y);
            }
            if sw > 0 { s.viewport.screen_w = sw as u32; }
            if sh > 0 { s.viewport.screen_h = sh as u32; }
        });
        Ok(())
    })
}
