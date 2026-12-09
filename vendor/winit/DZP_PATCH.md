# Winit Android backend patch

Vendored from rust-windowing/winit v0.30.13. The upstream Apache-2.0/MIT license is retained.

DZP's narrow backend patch forwards NDK MotionEvent pointer metadata and historical samples through an opt-in Rust callback. It also schedules redraws for NativeActivity content-rectangle and inset changes. No Java Activity subclass is required for this input path.
