//! NativeActivity focus-loss and window-insets callbacks.

use core_brush::{PointerAction, PointerToolType};
use jni::{EnvUnowned, objects::JClass};

use crate::input::{self, NativePointerSample};

/// Cancels all tracked stylus pointers when Android removes window focus.
/// The synthetic sample is handled on the normal egui thread with other input.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_nativeOnPointerFocusLost<
    'local,
>(
    _unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    input::enqueue(NativePointerSample {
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
    input::request_repaint();
}
