//! Platform-independent drawing session shared by Android UI and host tests.
//!
//! This crate owns transient editor state and coordinates the raster engine.
//! It deliberately has no JNI, Android SDK, windowing or UI dependencies.

use std::sync::{Arc, OnceLock};

use core_brush::{StrokeMemoryBudget, DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES};

pub mod drawing_session;

pub use drawing_session::{DrawingSession, MemoryUsage};

/// One process-wide active-stroke reservation budget shared by every frontend.
static ACTIVE_STROKE_MEMORY_BUDGET: OnceLock<Arc<StrokeMemoryBudget>> = OnceLock::new();

pub fn active_stroke_memory_budget() -> Arc<StrokeMemoryBudget> {
    Arc::clone(ACTIVE_STROKE_MEMORY_BUDGET.get_or_init(|| {
        Arc::new(StrokeMemoryBudget::new(DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES))
    }))
}

/// Construct a DrawingSession against the shared 128 MiB process budget.
/// Aggregate Undo/Redo snapshot bytes retained by every default DrawingSession.
pub fn history_memory_usage_bytes() -> usize {
    core_history::shared_history_memory_budget().used_bytes()
}

/// Process-wide Undo/Redo history reservation limit.
pub fn history_memory_budget_bytes() -> usize {
    core_history::shared_history_memory_budget().budget_bytes()
}

pub fn new_shared_raster_drawing_session(
    canvas_w: u32,
    canvas_h: u32,
) -> DrawingSession {
    DrawingSession::new_with_shared_stroke_budget(
        canvas_w,
        canvas_h,
        active_stroke_memory_budget(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_frontends_share_the_process_wide_stroke_budget() {
        let first_budget = active_stroke_memory_budget();
        let second_budget = active_stroke_memory_budget();

        assert!(Arc::ptr_eq(&first_budget, &second_budget));
        assert_eq!(first_budget.limit_bytes(), DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES);
    }

    #[test]
    fn shared_factory_attaches_the_global_budget() {
        let first = new_shared_raster_drawing_session(256, 256);
        let second = new_shared_raster_drawing_session(256, 256);
        let first_budget = first.active_stroke_memory_budget.as_ref().unwrap();
        let second_budget = second.active_stroke_memory_budget.as_ref().unwrap();

        assert!(Arc::ptr_eq(first_budget, second_budget));
    }
}
