pub mod brush;
pub mod dab;
pub mod input_filter;
pub mod stroke;
pub(crate) mod stroke_buffer;
pub mod stylus_guard;

pub use brush::{
    BUILTIN_BRUSH_PRESETS, Brush, BrushKind, BrushPreset, BrushTip, MAX_BRUSH_SIZE,
    MAX_STYLUS_TILT_RADIANS, MIN_BRUSH_SIZE, MIN_TILT_MINOR_AXIS_RATIO, PressureCurve, StylusInput,
    TiltDynamics,
};
pub use input_filter::{OneEuroConfig, OneEuroFilter2D};
pub use stroke::StrokeState;
pub use stroke_buffer::{DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES, StrokeMemoryBudget};
pub use stylus_guard::{PointerAction, PointerToolType, StylusGuard};

/// Failure raised when a single active stroke would exceed its reserved-memory budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeError {
    MemoryBudgetExceeded {
        requested_bytes: usize,
        budget_bytes: usize,
    },
    TileMemoryBudgetExceeded {
        requested_bytes: usize,
        budget_bytes: usize,
    },
    EngineMemoryBudgetExceeded {
        requested_bytes: usize,
        budget_bytes: usize,
    },
    AllocationFailed,
    TileStoreInvariantViolation,
}

impl std::fmt::Display for StrokeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MemoryBudgetExceeded {
                requested_bytes,
                budget_bytes,
            } => write!(
                formatter,
                "active stroke requires {requested_bytes} bytes, exceeding its {budget_bytes}-byte reservation budget"
            ),
            Self::TileMemoryBudgetExceeded {
                requested_bytes,
                budget_bytes,
            } => write!(
                formatter,
                "raster tile allocation requires {requested_bytes} bytes, exceeding the shared {budget_bytes}-byte tile budget"
            ),
            Self::EngineMemoryBudgetExceeded {
                requested_bytes,
                budget_bytes,
            } => write!(
                formatter,
                "active stroke reservations require {requested_bytes} bytes, exceeding the engine-wide {budget_bytes}-byte active-stroke budget"
            ),
            Self::AllocationFailed => write!(
                formatter,
                "unable to reserve memory for active stroke bookkeeping"
            ),
            Self::TileStoreInvariantViolation => write!(
                formatter,
                "raster tile store mutable-access invariant was violated"
            ),
        }
    }
}

impl std::error::Error for StrokeError {}

/// The pre-stroke tile value retained for one tile touched by an active stroke.
/// A missing tile is represented by `before: None`.
pub struct StrokeTileSnapshot {
    pub coord: core_raster::TileCoord,
    pub before: Option<std::sync::Arc<core_raster::TileAllocation>>,
}
