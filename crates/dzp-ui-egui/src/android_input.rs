//! Bounded raw Android pointer side-channel for the egui/winit application.
//!
//! The NativeActivity Java adapter mirrors MotionEvent metadata into this queue
//! before forwarding the original event to Android. It never consumes the event.
//! UI state is only read from the queue on the egui thread.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use core_brush::{PointerAction, PointerToolType};
use eframe::egui::Context;
use jni::{EnvUnowned, objects::JClass};

const MAX_PENDING_SAMPLES: usize = 512;

#[derive(Debug, Clone, Copy)]
pub(crate) struct NativePointerSample {
    pub action: PointerAction,
    pub pointer_id: i32,
    pub tool: PointerToolType,
    /// Android view coordinates in physical pixels.
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    /// Android stylus tilt in radians.
    pub tilt: f32,
    /// Android stylus orientation in radians.
    pub orientation: f32,
    /// MotionEvent button state bitmask.
    pub button_state: i32,
    /// Android uptime timestamp in nanoseconds.
    pub event_time_nanos: i64,
}

#[derive(Default)]
struct PendingSamples {
    samples: VecDeque<NativePointerSample>,
    overflowed: bool,
}

static PENDING: OnceLock<Mutex<PendingSamples>> = OnceLock::new();
static UI_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();

fn pending_slot() -> &'static Mutex<PendingSamples> {
    PENDING.get_or_init(|| {
        Mutex::new(PendingSamples {
            samples: VecDeque::with_capacity(MAX_PENDING_SAMPLES),
            overflowed: false,
        })
    })
}

fn context_slot() -> &'static Mutex<Option<Context>> {
    UI_CONTEXT.get_or_init(|| Mutex::new(None))
}

pub(crate) fn register_ui_context(context: Context) {
    match context_slot().lock() {
        Ok(mut slot) => *slot = Some(context),
        Err(poisoned) => *poisoned.into_inner() = Some(context),
    }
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

fn enqueue(sample: NativePointerSample) {
    match pending_slot().lock() {
        Ok(mut pending) => {
            if !pending.overflowed {
                if pending.samples.len() >= MAX_PENDING_SAMPLES {
                    // Losing a historical sample can make a path discontinuous.
                    // Drop the batch and tell the UI to roll back any active stroke.
                    pending.samples.clear();
                    pending.overflowed = true;
                } else {
                    pending.samples.push_back(sample);
                }
            }
        }
        Err(poisoned) => {
            let mut pending = poisoned.into_inner();
            pending.samples.clear();
            pending.overflowed = true;
        }
    }
    request_repaint();
}

/// Returns queued native samples in original MotionEvent/history order.
/// The overflow flag means an input path was dropped and any active preview must
/// be cancelled before drawing resumes.
pub(crate) fn take_samples() -> (bool, Vec<NativePointerSample>) {
    let mut pending = match pending_slot().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let overflowed = std::mem::take(&mut pending.overflowed);
    let samples = pending.samples.drain(..).collect();
    (overflowed, samples)
}

fn decode_action(action: i32) -> Option<PointerAction> {
    match action {
        0 | 5 => Some(PointerAction::Down),  // ACTION_DOWN / POINTER_DOWN
        1 | 6 => Some(PointerAction::Up),    // ACTION_UP / POINTER_UP
        2 => Some(PointerAction::Move),      // ACTION_MOVE
        3 => Some(PointerAction::Cancel),    // ACTION_CANCEL
        7 => Some(PointerAction::HoverMove), // ACTION_HOVER_MOVE
        9 => Some(PointerAction::HoverEnter), // ACTION_HOVER_ENTER
        10 => Some(PointerAction::HoverExit), // ACTION_HOVER_EXIT
        11 => Some(PointerAction::ButtonPress), // ACTION_BUTTON_PRESS
        12 => Some(PointerAction::ButtonRelease), // ACTION_BUTTON_RELEASE
        _ => None,
    }
}

fn decode_tool(tool_type: i32) -> PointerToolType {
    match tool_type {
        // -1 is the Java adapter's private sentinel for ambiguous palm contacts;
        // it deliberately cannot collide with an Android MotionEvent tool type.
        -1 => PointerToolType::Palm,
        1 => PointerToolType::Finger,
        2 => PointerToolType::Stylus,
        3 => PointerToolType::Mouse,
        4 => PointerToolType::Eraser,
        _ => PointerToolType::Unknown,
    }
}

/// Cancels all tracked stylus pointers when Android removes window focus.
/// The synthetic sample is handled on the normal egui thread with other input.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnPointerFocusLost<
    'local,
>(
    _unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    enqueue(NativePointerSample {
        action: PointerAction::Cancel,
        pointer_id: -1,
        tool: PointerToolType::Stylus,
        x: 0.0,
        y: 0.0,
        pressure: 0.0,
        tilt: 0.0,
        orientation: 0.0,
        button_state: 0,
        event_time_nanos: 0,
    });
}

/// Requests a repaint when NativeActivity's content rect changes after
/// applying system-bar, cutout or IME insets. Winit currently exposes the new
/// content rect but does not turn ContentRectChanged into a window event.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnWindowInsetsChanged<
    'local,
>(
    _unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    request_repaint();
}

fn normalize_pointer_sample(
    action: PointerAction,
    pointer_id: i32,
    tool_type: i32,
    x: f32,
    y: f32,
    pressure: f32,
    tilt: f32,
    orientation: f32,
    button_state: i32,
    event_time_nanos: i64,
) -> Option<NativePointerSample> {
    let valid_metadata = x.is_finite()
        && y.is_finite()
        && pressure.is_finite()
        && tilt.is_finite()
        && orientation.is_finite()
        && event_time_nanos >= 0;
    if !valid_metadata {
        // Never lose a terminal event: a malformed UP/CANCEL/HOVER_EXIT must
        // not leave pointer capture or stylus-priority palm rejection latched.
        // A synthetic stylus Cancel is safe for the UI and clears all stale
        // native pointer ownership without using untrusted coordinates.
        return matches!(
            action,
            PointerAction::Up | PointerAction::Cancel | PointerAction::HoverExit
        )
        .then_some(NativePointerSample {
            action: PointerAction::Cancel,
            pointer_id: -1,
            tool: PointerToolType::Stylus,
            x: 0.0,
            y: 0.0,
            pressure: 0.0,
            tilt: 0.0,
            orientation: 0.0,
            button_state: 0,
            event_time_nanos: 0,
        });
    }

    Some(NativePointerSample {
        action,
        pointer_id,
        tool: decode_tool(tool_type),
        x,
        y,
        pressure: pressure.clamp(0.0, 1.0),
        // Android MotionEvent: tilt is 0 (upright) through PI/2 (flat).
        // Orientation is screen-relative and bounded to [-PI, PI].
        tilt: tilt.clamp(0.0, std::f32::consts::FRAC_PI_2),
        orientation: orientation.clamp(-std::f32::consts::PI, std::f32::consts::PI),
        button_state,
        event_time_nanos,
    })
}

/// Receives one pointer sample from the NativeActivity Java event mirror.
/// Floats are validated at the trust boundary; malformed metadata is dropped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnPointerSample<
    'local,
>(
    _unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    action: i32,
    pointer_id: i32,
    tool_type: i32,
    x: f32,
    y: f32,
    pressure: f32,
    tilt: f32,
    orientation: f32,
    button_state: i32,
    event_time_nanos: i64,
) {
    let Some(action) = decode_action(action) else {
        return;
    };
    if let Some(sample) = normalize_pointer_sample(
        action,
        pointer_id,
        tool_type,
        x,
        y,
        pressure,
        tilt,
        orientation,
        button_state,
        event_time_nanos,
    ) {
        enqueue(sample);
    }
}

#[cfg(test)]
mod sample_validation_tests {
    use super::*;

    #[test]
    fn malformed_pointer_moves_are_dropped() {
        let sample = normalize_pointer_sample(
            PointerAction::Move,
            7,
            2,
            f32::NAN,
            10.0,
            0.5,
            0.0,
            0.0,
            0,
            1,
        );
        assert!(sample.is_none());
    }

    #[test]
    fn malformed_terminal_events_become_a_safe_stylus_cancel() {
        for action in [
            PointerAction::Up,
            PointerAction::Cancel,
            PointerAction::HoverExit,
        ] {
            let sample = normalize_pointer_sample(
                action,
                7,
                2,
                f32::NAN,
                f32::INFINITY,
                f32::NAN,
                0.0,
                0.0,
                0,
                -1,
            )
            .expect("terminal pointer events must never be silently dropped");
            assert_eq!(sample.action, PointerAction::Cancel);
            assert_eq!(sample.pointer_id, -1);
            assert!(sample.tool.is_stylus());
            assert_eq!(
                [
                    sample.x,
                    sample.y,
                    sample.pressure,
                    sample.tilt,
                    sample.orientation
                ],
                [0.0; 5]
            );
            assert_eq!(sample.event_time_nanos, 0);
        }
    }

    #[test]
    fn valid_pointer_metadata_is_clamped_to_supported_ranges() {
        let sample = normalize_pointer_sample(
            PointerAction::Move,
            12,
            2,
            10.0,
            20.0,
            2.0,
            3.0,
            -4.0,
            1,
            123,
        )
        .expect("valid pointer metadata should be preserved");
        assert_eq!(sample.pointer_id, 12);
        assert_eq!(sample.pressure, 1.0);
        assert_eq!(sample.tilt, 1.571);
        assert_eq!(sample.orientation, -3.142);
        assert_eq!(sample.event_time_nanos, 123);
    }
}
