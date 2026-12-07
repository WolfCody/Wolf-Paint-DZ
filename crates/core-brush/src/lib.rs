pub mod brush;
pub mod dab;
pub mod stroke;
pub(crate) mod stroke_buffer;

pub use brush::{Brush, BrushKind};
pub use stroke::StrokeState;

/// The pre-stroke tile value retained for one tile touched by an active stroke.
/// A missing tile is represented by `before: None`.
pub struct StrokeTileSnapshot {
    pub coord: core_raster::TileCoord,
    pub before: Option<std::sync::Arc<core_raster::Tile>>,
}


/// Maximum temporary memory reserved for one active raster stroke.
pub const DEFAULT_STROKE_MEMORY_BUDGET_BYTES: usize = 64 * 1024 * 1024;

/// A recoverable failure while accumulating an active stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeError {
    MemoryBudgetExceeded {
        budget_bytes: usize,
        reserved_bytes: usize,
        requested_bytes: usize,
    },
    AllocationFailed,
}

impl std::fmt::Display for StrokeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MemoryBudgetExceeded { budget_bytes, reserved_bytes, requested_bytes } => write!(
                f,
                "active stroke memory budget exceeded: {reserved_bytes} + {requested_bytes} > {budget_bytes} bytes"
            ),
            Self::AllocationFailed => write!(f, "unable to reserve memory for the active stroke"),
        }
    }
}

impl std::error::Error for StrokeError {}
