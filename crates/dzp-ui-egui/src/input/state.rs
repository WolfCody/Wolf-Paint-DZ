//! Transient pointer, stylus and gesture state; never owns document pixels.

use core_brush::OneEuroFilter2D;
use core_brush::stylus_guard::{PointerToolType, StylusGuard};

use crate::runtime::BrushSettings;
use crate::touch::CanvasInputGate;

pub(super) struct InputState {
    pub(super) stroke_filter: OneEuroFilter2D,
    pub(super) stylus_guard: StylusGuard,
    pub(super) active_pointer_tool: Option<PointerToolType>,
    pub(super) active_native_pointer_id: Option<i32>,
    pub(super) last_native_pointer_time_ns: Option<i64>,
    pub(super) hardware_eraser_restore: Option<BrushSettings>,
    pub(super) ui_pointer_captured: bool,
    pub(super) canvas_input_gate: CanvasInputGate,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            stroke_filter: OneEuroFilter2D::default(),
            stylus_guard: StylusGuard::default(),
            active_pointer_tool: None,
            active_native_pointer_id: None,
            last_native_pointer_time_ns: None,
            hardware_eraser_restore: None,
            ui_pointer_captured: false,
            canvas_input_gate: CanvasInputGate::default(),
        }
    }
}
