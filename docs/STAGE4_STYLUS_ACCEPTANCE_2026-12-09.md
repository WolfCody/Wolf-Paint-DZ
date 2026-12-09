# Stage 4 — native stylus and brush dynamics

**Implementation branch:** `feat/stage4-stylus-tilt-integration-2026-12-09`  
**Status:** source implementation added; exact-head CI and physical-device acceptance are still required.  
**Scope:** the stylus/input portion of Stage 4 in `docs/UI_MIGRATION_PLAN.md`.

## Implemented in the source

- The existing monotonic `PressureCurve` (light / medium / firm anchors) remains the user-editable pressure response and feeds the production raster dab path.
- Native Android MotionEvent pressure, tilt, orientation, pointer identity, action, tool classification and event time remain in the bounded Rust input queue.
- The native DOWN, MOVE and final UP sample now pass tilt/orientation through the Android router, `EditorRuntime`, `DrawingSession`, `StrokeState` and the production high-precision `StrokeBuffer`.
- Resampled dabs interpolate tilt and the shortest angular path for orientation, including transitions across `-PI / +PI`.
- Optional tilt dynamics narrow a bounded elliptical footprint as the pen approaches flat. Its long axis follows the pen direction in screen coordinates. Android's documented convention is used: tilt is 0 when upright and PI/2 when flat; orientation 0 points up and +PI/2 points right.
- Tilt dynamics are disabled by default. This preserves existing brush coverage when disabled. The default minimum minor-axis ratio is 0.35; valid configured values are 0.2 through 1.0.
- Invalid/non-finite samples are sanitized to neutral input. Invalid tilt-dynamics settings fall back to the existing tip geometry.
- The Brush settings panel exposes the enable switch and minimum footprint-width control. Existing pressure response controls remain available.
- Smudge's current per-pixel colour accumulation remains intact; the tilt geometry changes coverage, not the source-colour accumulation model.
- Existing stylus-first input arbitration, pointer ownership, eraser restoration, cancellation and post-pen finger cooldown remain in place. Hover and button events do not start paint strokes.

## Regression coverage

- Stylus axes are bounded and invalid values degrade to a neutral sample.
- Orientation interpolation follows the shortest angular path across the wrap boundary.
- Tilt dynamics default to disabled and validate the configured minor-axis ratio.
- With tilt dynamics disabled, extreme stylus input produces pixel-identical output to the legacy round dab.
- Maximum tilt creates an ellipse aligned to the reported stylus direction, with a bounded minor axis.
- Invalid tilt configuration falls back to the previous geometry.

The exact-head workflow must pass formatting, the full workspace tests, strict Clippy, Android ARM64 compilation, offline/dependency gates and release APK/16 KiB alignment checks before this source slice is accepted.

## Physical Android acceptance — still required

Run these checks on each supported target stylus device (including Android 15 where supported). Record device model, Android version, stylus model, test build SHA, observed pressure range and results.

- [ ] Verify upright-to-flat tilt coverage and orientation mapping at several screen directions; confirm the ellipse remains stable while rotating the device.
- [ ] Verify pressure response at the light, midpoint and firm anchors, including low-pressure hover/contact transitions; calibrate only from measured device behaviour.
- [ ] Verify pressure and tilt changes at stationary coordinates and during fast strokes; check for gaps, popping, visible axis flips or latency.
- [ ] Verify pen eraser, barrel buttons, hover enter/move/exit, pen-up and ACTION_CANCEL.
- [ ] Verify finger/palm contacts while the pen is hovering, touching or inside the cooldown window; ensure they never create accidental strokes.
- [ ] Verify pointer ownership with a second stylus/pointer and that an unrelated pointer-up cannot finish the captured stroke.
- [ ] Repeat after app pause/resume, screen rotation, panel interaction and long sustained drawing; observe memory, responsiveness and cancellation.
- [ ] Compare tilt dynamics off/on and confirm the disabled setting retains legacy brush appearance.

**Do not mark Stage 4 device-accepted until this checklist has been executed on real supported hardware.** GitHub Actions and host tests cannot validate digitizer calibration, physical palm rejection or perceived stroke latency.
