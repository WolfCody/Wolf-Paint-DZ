//! RPX engine: document model, opaque handles and session state.
//!
//! This crate is deliberately free of `unsafe` and of third-party dependencies, so the
//! whole model can be tested natively with plain `cargo test` (no Android needed).
//! Android integration is kept in the UI crate; this model has no JNI dependency.

pub mod document;
pub mod engine;
pub mod error;
pub mod handle;
pub mod journal;
pub mod raster_layer;
pub mod rpx;

pub use core_raster::{
    Tile, TileAllocation, TileBudgetExceeded, TileCoord, TileMemoryBudget, TileStore,
    TileStoreMutationError,
};
pub use document::{
    BYTES_PER_PIXEL, CanvasSize, Document, DocumentInfo, DocumentLayerSnapshot, DocumentMode,
    MAX_CANVAS_DIMENSION, MAX_CANVAS_PIXELS, MAX_NAME_CHARS, PreparedLayerMerge, TILE_SIZE,
    TileGrid,
};
pub use engine::{DEFAULT_TILE_MEMORY_BUDGET_BYTES, Engine, EngineConfig};
pub use error::{ErrorKind, Result, RpxError};
pub use handle::{Handle, Registry};
pub use journal::{MAX_JOURNAL_RECORD_BYTES, RecoveryJournal, RecoverySnapshot};

/// Crate version, reported to the UI through `nativeVersion`.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use rpx::RPX_FORMAT_VERSION;
