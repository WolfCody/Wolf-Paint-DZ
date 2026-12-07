pub mod brush;
pub mod dab;
pub mod stroke;
pub(crate) mod stroke_buffer;

pub use brush::{Brush, BrushKind};
pub use stroke::StrokeState;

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
}

impl std::fmt::Display for StrokeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MemoryBudgetExceeded { requested_bytes, budget_bytes } => write!(
                formatter,
                "active stroke requires {requested_bytes} bytes, exceeding its {budget_bytes}-byte reservation budget"
            ),
            Self::TileMemoryBudgetExceeded { requested_bytes, budget_bytes } => write!(
                formatter,
                "raster tile allocation requires {requested_bytes} bytes, exceeding the shared {budget_bytes}-byte tile budget"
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
