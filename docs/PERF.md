# Editor performance diagnostics and acceptance

**Last updated:** 2026-12-07

## Current diagnostics

The debug-only SurfaceView HUD reports posted-frame throughput and average phase timings:

- **FPS** is the number of successfully posted SurfaceView frames divided by the HUD measurement-window duration. A frame is counted only after `unlockCanvasAndPost` returns. It measures frame-posting throughput, not stylus sampling rate or touch-to-photon latency.
- **Frame ms** is the elapsed time from the beginning of `drawFrame()` to the timestamp after `unlockCanvasAndPost`.
- **R** is the elapsed synchronous call to `NativeEngine.renderEditorFrameToBuffer`, including JNI and Rust editor-frame composition.
- **C** is `Bitmap.copyPixelsFromBuffer`, copying the direct RGBA8 output into the reusable Android Bitmap.
- **S** begins immediately before `lockSurfaceCanvas()` and ends after `unlockCanvasAndPost()`; the presenter first tries `SurfaceHolder.lockHardwareCanvas()` and uses `lockCanvas()` as a stable fallback for that Surface lifetime. S therefore includes hardware/software surface lock wait, bitmap draw, and post. The debug HUD also labels the selected backend as HW or SW.

The values are averaged over a one-second window. They are debug-build diagnostics only. They do not include the time that a command spends waiting in the native input queue before Rust starts executing it, Android display scan-out, or hardware stylus latency.

## Merged source-level optimizations

| PR | Change | Expected effect / limitation |
|---|---|---|
| #154 | Split frame time into R/C/S. | Makes a slow render phase distinguishable from a slow Bitmap copy or Surface post; does not speed up any phase by itself. |
| #155 | Editor compositor initializes an opaque backing and composites into it rather than requiring the normal transparent-output composition path plus a separate complete backing blend. | Removes redundant full-frame work from the editor path while preserving the transparent document renderer. The exact benefit depends on sparse/dense tile coverage and layer count. |
| #157 | Removed a full `drawColor` clear immediately before drawing a full-size opaque Bitmap to the same Surface. | Eliminates a redundant Surface fill; no document pixels or render semantics change. |
| #159 | InputDispatcher requests the SurfaceView redraw directly instead of updating the editor ViewModel for every native input batch. | Avoids high-frequency whole-screen Compose recomposition. SurfaceView frame scheduling still coalesces redraws; input commands remain FIFO. |
| #161 | Adds hardware-Canvas Surface presentation with a stable software fallback, and draws the editor chrome as adjustable translucent overlays above the full-size canvas. | May reduce presentation overhead on devices where the hardware Canvas path is available; no numeric FPS gain is claimed without physical-device measurements. The opacity control is a usability improvement, not a render-speed optimization. |

These are code-path improvements, not measured frame-rate gains. No numeric FPS increase is claimed without the physical-device test below.

## Interpreting a low FPS reading

- High **R** points toward native composition, viewport sampling, layer/tile coverage, or the synchronous JNI render path.
- High **C** points toward full-frame memory bandwidth or Bitmap buffer copying.
- High **S** points toward Surface lock contention, drawing/post overhead, or system compositor pressure.
- Low R/C/S with visibly delayed strokes suggests that the delay may be before the render call: input event delivery, queue backlog, worker scheduling, or stroke rasterization before the next posted frame. The current HUD does not yet expose queue wait or stylus-to-photon latency.
- A low FPS number by itself does not identify the cause. The three phase averages are needed, together with a repeatable scene and device state.

## Repeatable physical-device measurement

Run on the supported Xiaomi Android 15/API 35 device using a debug APK so the HUD is enabled. Keep power mode, screen refresh rate, brightness and background-app load consistent. Use the same brush, brush size and path for each run.

1. Open a blank 2048×2048 raster document; draw continuously for 30 seconds.
2. Repeat with one sparse painted layer.
3. Repeat with several visible layers.
4. Repeat at a zoomed-in view.
5. Repeat with a temporary image preview cancelled before drawing, ensuring no import source is retained.

For every run, record the device model/API, display refresh rate and resolution, canvas size/zoom, visible layer count, brush settings, HUD FPS, Frame ms, R, C and S. Record sustained behavior rather than a single instantaneous reading; compare at least three runs and note both typical and worst visible stutter periods.

Do not infer a particular target FPS from the emulator. Compare the measured frame time with the device's display interval and determine which phase dominates.

## Remaining measurement work

- Add bounded input-queue depth and oldest-command age to distinguish queue backlog from render bottlenecks.
- Measure stroke-command service time separately from render time.
- Record per-frame percentiles (p50/p95/p99), not only one-second averages.
- Validate actual SurfaceView output, background/resume, resize/rotation and sustained drawing on the physical device.
- Keep the CPU renderer as the correctness oracle; a future GPU presenter must pass the existing pixel-equivalence and device acceptance gates before it is considered.

## Current verification state

Main Actions run [#357](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47874397109) passed Bootstrap, supply-chain, Android debug APK/unit tests, and Rust host tests/Android-target checks. This verifies CI correctness only. Physical Android 15 FPS/stylus measurements have not been supplied or recorded yet.


## Latest verification notes

Main has merged PR #162 (f32/f64 round-trip tolerance) and PR #163 (Compose padding overload plus exhaustive queue-test cases). The next Rust run exposed a separate test setup issue: the rejected-quad assertion referenced the original pre-round-trip Quad instead of the last successfully accepted transformed Quad. PR #165 corrects that test oracle without altering production geometry or renderer behavior. Main Actions #367 and PR #165's own CI must complete before marking the current source green.


## Display-level verification note — PR #170 (2026-12-07)

Main run #376 passed Rust, Android target, unit tests and R8 checks but failed one PixelCopy/UiAutomation display assertion. Surface buffer assertions passed. The display capture sampled the SurfaceView's top-left corner, which is covered by the current translucent `EditorTopBar` overlay. PR #170 moves this sample to the left edge at vertical midpoint, an unobstructed workspace point outside the centered document. This is a test-coordinate correction, not evidence of a renderer failure or a measured FPS change.
