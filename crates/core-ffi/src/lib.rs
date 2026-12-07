#![deny(unsafe_op_in_unsafe_fn)]
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Once, OnceLock};
use core_brush::{StrokeMemoryBudget, DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES};
use core_model::{Engine, EngineConfig, ErrorKind, Result, RpxError};

pub use core_session as drawing_session;
pub mod session_registry;
pub mod jni_bridge;

pub mod exception_class {
    pub const INVALID_ARGUMENT: &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$InvalidArgument";
    pub const CANVAS_TOO_LARGE: &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$CanvasTooLarge";
    pub const INVALID_HANDLE:   &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$InvalidHandle";
    pub const NOT_INITIALIZED:  &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$NotInitialized";
    pub const RESOURCE_LIMIT:   &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$ResourceLimit";
    pub const UNSUPPORTED:      &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$Unsupported";
    pub const IO:               &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$Io";
    pub const INTERNAL:         &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$Internal";
    pub const NATIVE_PANIC:     &str = "com/dzekiwolf/wolfpaintdz/core/RpxNativeException$NativePanic";
}

pub fn exception_class_for(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::InvalidArgument => exception_class::INVALID_ARGUMENT,
        ErrorKind::CanvasTooLarge  => exception_class::CANVAS_TOO_LARGE,
        ErrorKind::InvalidHandle   => exception_class::INVALID_HANDLE,
        ErrorKind::NotInitialized  => exception_class::NOT_INITIALIZED,
        ErrorKind::ResourceLimit   => exception_class::RESOURCE_LIMIT,
        ErrorKind::Unsupported     => exception_class::UNSUPPORTED,
        ErrorKind::Io              => exception_class::IO,
        ErrorKind::Internal        => exception_class::INTERNAL,
    }
}

static ENGINE: OnceLock<Engine> = OnceLock::new();
static ACTIVE_STROKE_MEMORY_BUDGET: OnceLock<Arc<StrokeMemoryBudget>> = OnceLock::new();
static LOGGING: Once = Once::new();
static PANIC_HOOK: Once = Once::new();

pub fn init_engine(work_dir: &str) -> Result<()> {
    init_logging(); install_panic_hook();
    if ENGINE.get().is_some() { return Ok(()); }
    let engine = Engine::new(EngineConfig::new(PathBuf::from(work_dir)))?;
    let _ = ENGINE.set(engine);
    log::info!("engine initialized");
    Ok(())
}

pub fn engine() -> Result<&'static Engine> { ENGINE.get().ok_or(RpxError::NotInitialized) }

/// Shared temporary-stroke reservation budget for all raster documents in this process.
pub fn active_stroke_memory_budget() -> Arc<StrokeMemoryBudget> {
    Arc::clone(ACTIVE_STROKE_MEMORY_BUDGET.get_or_init(|| {
        Arc::new(StrokeMemoryBudget::new(DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES))
    }))
}

/// Creates every JNI raster session with the one process-wide active-stroke budget.
///
/// Keep this factory as the only construction path used by JNI so a document-open
/// refactor cannot silently fall back to the unbudgeted test constructor.
pub(crate) fn new_native_raster_drawing_session(
    canvas_w: u32,
    canvas_h: u32,
) -> drawing_session::DrawingSession {
    drawing_session::DrawingSession::new_with_shared_stroke_budget(
        canvas_w,
        canvas_h,
        active_stroke_memory_budget(),
    )
}

pub fn version_string() -> String {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    format!("{} ({} {}, {}-bit, {} build)", core_model::ENGINE_VERSION,
            std::env::consts::OS, std::env::consts::ARCH, usize::BITS, profile)
}

fn init_logging() {
    LOGGING.call_once(|| {
        #[cfg(target_os = "android")]
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(if cfg!(debug_assertions) { log::LevelFilter::Debug } else { log::LevelFilter::Info })
                .with_tag("rpx-core"),
        );
    });
}

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        panic::set_hook(Box::new(|info| log::error!("rust panic: {info}")));
    });
}

pub fn catch_panic<T>(f: impl FnOnce() -> T) -> std::result::Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(f)).map_err(|payload| {
        payload.downcast_ref::<&str>().map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "non-string panic".into())
    })
}
