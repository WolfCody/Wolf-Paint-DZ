# Performance diagnostics (Pure Rust Android UI)

This document describes the current Rust/egui renderer. Older notes about the
Kotlin/SurfaceView renderer no longer describe the active application.

## Current frame path

1. Android delivers lifecycle and input events to the Rust `android-activity`
   application. The thin Android activity adapter still handles platform
   integration that is not exposed by the current Rust event path.
2. `eframe` runs the egui UI. The application uses a wait-oriented event loop:
   frames are requested by input or state changes rather than by an unconditional
   per-frame repaint loop.
3. `EditorRuntime::render_frame` asks the Rust compositor to update the CPU
   presentation buffer. The renderer retains its `RenderWorkspace` and tracks
   dirty screen regions.
4. The presentation layer uploads only the dirty rectangle to the GLES texture
   when possible. A new or recreated GL texture receives a full-frame upload,
   because its contents are initially undefined.
5. `eframe` submits the frame after the UI callback returns.

The document model remains sparse and tile-based. A stroke accumulates coverage
in the brush core, updates a live preview, and commits changed tiles to the
document/history model.

## Reading the on-screen diagnostics

The compact HUD reports the following values:

| Value | Meaning | Important limitation |
|---|---|---|
| FPS | `1 / egui stable_dt` | UI frame-interval estimate, not a hardware presentation counter |
| R | Time spent inside `EditorRuntime::render_frame` | CPU composition/update time |
| C | Time spent preparing and updating the presentation texture | Includes dirty/full GLES upload or the egui texture fallback |
| S | Not measured | `eframe` does not expose a per-frame EGL swap-completion callback; the HUD shows a dash |

The FPS estimate is meaningful during active interaction. With the wait-oriented
event loop, an idle editor intentionally does not render continuously, so a low
idle FPS value does not by itself indicate a slow renderer.

Use R and C together:

- High R with low C points toward CPU composition, document sampling, or dirty
  region calculation.
- Low R with high C points toward texture upload, texture recreation, or
  presentation-buffer handling.
- Low R and C with poor active-stroke responsiveness points toward input routing,
  event scheduling, or a measurement issue. The current HUD does not measure
  touch-to-photon latency.

## Existing performance safeguards

- `RenderWorkspace` is retained across frames to reuse compositor scratch storage.
- The compositor updates dirty screen rectangles rather than recompositing the
  full viewport after every small stroke.
- GLES presentation uses the dirty rectangle and row-length unpacking where
  supported; texture/context recreation forces a full upload.
- Brush preset previews outside the visible scroll clip are not painted.
- Static brush-size previews do not request a repaint on every UI frame.
- Pointer samples are buffered in a bounded queue and routed after UI overlays
  have registered their interactions.

## Android validation checklist

CI verifies formatting, workspace tests, Clippy, ARM64 compilation, APK
packaging, 16 KiB ELF alignment, manifest properties, and APK zip alignment.
It does not measure real-device frame pacing or power consumption.

For device profiling, compare the same document and viewport under these cases:

1. Idle editor after all interactions stop.
2. Continuous stylus drawing with short and long strokes.
3. Pan and zoom gestures.
4. Scrolling through the brush preset list.
5. Reopening the editor after Android backgrounds and recreates the EGL surface.
6. A large sparse document with a small dirty region.

Record active-interaction FPS plus R/C median and p95 values. Do not use idle FPS
as a rendering-throughput target when the application is intentionally waiting
for new events.

## Known measurement gaps

- The current UI does not measure EGL swap completion or touch-to-photon latency.
- CI does not run on physical Android hardware and cannot validate stylus latency,
  thermal throttling, or battery use.
- The HSV picker currently builds its color mesh while visible; caching it should
  be considered only after profiling shows that this work is material on target
  devices.
- One Java activity adapter remains for Android-specific integration. The editor
  UI, document model, raster engine, compositor, and brush processing are Rust.
  A zero-Java APK requires replacing those adapter responsibilities before the
  project can be described as literally Rust-only.
