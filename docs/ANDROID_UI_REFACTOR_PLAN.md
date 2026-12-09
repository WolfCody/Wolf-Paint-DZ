# DZP Android UI decomposition and input diagnostics plan

**Status:** historical UI decomposition plan; the initial private-module extractions and zero-Java NativeActivity retirement are integrated.  
**Current source snapshot:** main at the 2026-12-09 zero-Java NativeActivity migration.  
**Scope:** retain this document for the UI decomposition history and diagnostics/device-acceptance checklist. It is not the source of truth for current Android storage/input architecture; see `docs/PURE_RUST_MIGRATION.md` and `docs/ARCHITECTURE.md`.

## Audit findings

The current Android frontend already has meaningful boundaries:
- `runtime.rs` owns document/session operations and delegates pixels, history, persistence and memory accounting to the shared Rust core.
- `android_input.rs` is the bounded Rust pointer queue (512 samples), populated by the Winit Android backend's NDK MotionEvent callback rather than Java JNI exports.
- `android/image_picker.rs` stages and decodes local image files selected by the egui browser; `android/storage.rs` owns MediaStore export and scoped image-permission requests. The former `project_file_picker.rs` SAF bridge has been removed.
- `android.rs` remains the application composition root for gallery/project management, dialogs, import transforms, brush/layer panels, pointer routing, canvas presentation, HUD and NativeActivity startup.

Do not infer implementation from stale historical tables. Native pointer metadata is routed into the Rust stroke path, and Stage 4.5 has implemented validated editable pressure curves, opt-in tilt geometry, all nine procedural brush tip families and Smudge. Physical Android 15 calibration/palm/button/latency acceptance remains outstanding. Render and texture-copy durations are available; EGL swap-completion timing is unavailable through the current eframe callback. Use FUNCTION_IMPLEMENTATION_STATUS.md and STAGE4_5_PLAN.md as current status sources.

## Target module layout

```text
src/
  android.rs                    # app composition and eframe::App adapter
  android/
    mod.rs
    lifecycle.rs                 # android_main, event loop, safe area/insets
    input_router.rs              # stylus/finger arbitration and gesture policy
    canvas.rs                    # canvas interaction and document/screen mapping
    presentation.rs              # CPU frame + Glow texture + dirty uploads
    diagnostics.rs               # R/C/S samples and memory HUD
    brush_panel.rs               # brush controls/profile UI
    layer_panel.rs               # layer dock UI
    gallery.rs                   # welcome/gallery/document screen UI
    persistence.rs               # saved-project list and save/open dialogs
    image_picker.rs              # existing platform bridge (preserve)
    project_file_picker.rs       # existing platform bridge (preserve)
  android_input.rs               # JNI boundary / bounded sample queue
  runtime.rs                     # platform-independent editor facade
```

The initial extraction should be mechanical and preserve the public behaviour. Do not combine a module move with a rendering algorithm change.

## Dependency direction

```text
android.rs (composition root)
  ├── lifecycle
  ├── gallery / persistence
  ├── brush_panel / layer_panel
  ├── input_router -> android_input -> core-brush input types
  └── canvas -> presentation -> runtime -> core-session/core-model
```

Rules:
1. UI state may contain handles, IDs, settings, transient interaction state and GPU texture handles; it must not contain a second editable pixel buffer.
2. `EditorRuntime` / core remains the sole owner of document pixels and history.
3. CPU presentation memory is a separately bounded cache. GPU textures are disposable derived state.
4. Modules receive narrow references or small value objects. Avoid a shared mutable global app singleton.
5. Platform/JNI code must not leak into `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` or `core-session`.

## Concrete extraction pattern

Use a private submodule and narrow methods on `DzpApp` for the first pass. This minimizes churn while retaining a path to later state-ownership cleanup.

In `android.rs`:

```rust
mod diagnostics;
mod input_router;
mod presentation;
mod lifecycle;
mod brush_panel;
mod layer_panel;
mod gallery;
mod persistence;

use diagnostics::FrameDiagnostics;
```

In `android/diagnostics.rs`, keep timing values independent of egui painting:

```rust
use std::time::Duration;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PhaseTimes {
    pub render: Duration,
    pub composite: Duration,
    pub submit: Duration,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct FrameDiagnostics {
    pub phases: PhaseTimes,
    pub enabled: bool,
}

impl FrameDiagnostics {
    pub fn set_phases(
        &mut self,
        render: Duration,
        composite: Duration,
        submit: Duration,
    ) {
        self.phases = PhaseTimes { render, composite, submit };
    }
}
```

The presentation path should measure the real boundaries rather than estimate them:
- **R / Render:** engine render request / dirty-region raster traversal.
- **C / Composite:** CPU composition of the dirty frame region.
- **S / Submit:** GLES texture upload and draw submission. Keep GPU execution time distinct from CPU command-submission time unless a supported GLES timer-query extension is available.

Use `Instant::now()` around the existing calls and store `Duration` samples. Avoid synchronous `glFinish`, which would serialize the GPU and distort normal frame performance. Smooth display values with a bounded rolling window; preserve raw latest values for tests.

The HUD should be optional and must not allocate a second frame or copy tile pixels. Read existing `EditorRuntime::memory_usage()` counters. Show each budget and its scope explicitly:
- unique tile payload: 512 MiB Engine-wide;
- active-stroke reservations: 128 MiB shared, plus 64 MiB per-stroke cap;
- history: 256 MiB shared/default budget and per-session accounting as exposed by runtime;
- presentation frame: 64 MiB logical RGBA8 cap;
- report any additional render workspace only if a real counter exists.

These are logical subsystem budgets, not process RSS. Do not sum them and label the result total RAM.

## Input and tilt follow-up

The NativeActivity adapter supplies historical/current pointer samples with pointer ID, ToolType, pressure, tilt, orientation, button state and event timestamp. The bounded queue overflow contract cancels the live stroke before accepting another path. Stage 4.5 has already connected pressure curves and tilt/orientation through the production high-precision stroke pipeline, with opt-in bounded elliptical dabs and deterministic host regression coverage.

Remaining input work is acceptance-focused:
1. Keep ACTION_POINTER_DOWN/UP action-index mapping and ACTION_CANCEL handling covered by regression tests; confirm interleaved pointer ownership on real hardware.
2. Verify hover enter/move/exit and button press/release on supported physical pens; these events must not accidentally start raster strokes.
3. Confirm stylus/eraser ToolType mapping, pressure range, tilt/orientation convention and palm classification on supported Android 15 devices.
4. Preserve neutral/default brush appearance when tilt dynamics are disabled; future changes must retain the existing core pixel-compatibility tests.
5. Add measured input latency and sustained-stroke observations to the device acceptance record rather than inferring them from host tests.

Do not implement a UI-only ellipse approximation. Geometry must be generated by the shared brush core so previews, committed raster output, Undo/Redo and any future frontends agree.

## Parity audit priorities

The current Pure Rust path already has document/gallery lifecycle, RPX/WAL persistence, image import preview and transactional Apply, runtime-backed layer basics, 64 built-in brush recipes across nine procedural tip families, and SAF RPX/PNG/JPEG/WebP exchange. The remaining work should be tracked against the verified-current-source matrix, not copied from the legacy feature table.

High-priority gaps:
- real Android 15 pressure/tilt/button/palm validation and stylus latency;
- complete R/C/S diagnostics (render/copy are measured; EGL surface completion remains unavailable) and measured performance baseline;
- Android scoped media permission, local image browser and MediaStore error/cleanup acceptance;
- input arbitration edge cases and lifecycle/resume/rotation/IME tests;
- full legacy parity for any feature still marked legacy-only in the current matrix (advanced brush library/texture tips and pressure curves, selection/masks, layer duplicate/merge/clipping/blend modes, shapes/fill/text/filters/materials, customizable HUD/shortcuts/gestures, animation/timelapse, editable vector/SVG).
Do not present planned or placeholder controls as implemented.

For each ported feature require:
- a core unit test for deterministic engine behaviour;
- a runtime integration test proving the UI-facing facade reaches the same core document/session;
- an Android instrumentation/emulator test for platform interactions where applicable;
- an explicit memory/error-path test for bounded allocations and rollback;
- update to `FUNCTION_IMPLEMENTATION_STATUS.md` only after the implementation and tests land.

## Implementation sequence

1. **Mechanical UI extraction:** move one cohesive group at a time (diagnostics, presentation, input router, panels, gallery/persistence, lifecycle); no visual or raster changes.
2. **R/C/S instrumentation:** add timing around existing render/composite/submit boundaries, add optional HUD and tests for disabled/default state and stable formatting.
3. **Input contract:** audit Java and Rust sample mapping, multi-pointer ownership, hover/button semantics and overflow cancellation; add deterministic tests.
4. **Tilt dynamics:** implemented by Stage 4.5; retain disabled-by-default pixel-compatibility tests and complete physical-device pressure/tilt/palm acceptance.
5. **Parity matrix:** turn every current legacy-only row into a tracked issue/PR slice with acceptance tests.
6. **Device acceptance:** Android 15 physical-device testing for stylus, palm, rotation/resume, IME, sustained drawing and memory pressure.
7. **Legacy retirement:** completed at source level. Exact-head CI, APK size/DEX/16 KiB checks, emulator and physical-device acceptance remain independent release gates.

## Required checks per slice

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask check-project
cargo xtask check-offline
cargo deny check bans licenses sources
```

Android release candidate additionally requires ARM64 `aarch64-linux-android`, `CARGO_RAPK_PAGE_SIZE_KB=16`, merged-manifest offline check, ELF PT_LOAD and APK ZIP 16 KiB alignment, and APK size <= 48 MiB. Keep the legacy app and workflows until equivalent Pure Rust acceptance is proven.

## Baseline note

The inspected source at the time of this plan has a main ref `519dbd3ae8ab0509d2d749dcfceea1f19e7be97f`. The current status document names older audit SHAs in its tables; refresh its top-level snapshot and exact CI evidence as a separate documentation update after checking the latest workflow run. Do not silently rewrite historical audit records.

## Progress on PR #336

The first mechanical extraction slice is implemented on `refactor/android-ui-decomposition`:
- the existing memory HUD painter is in `android/diagnostics.rs`;
- brush and layer panel methods are in `android/panels.rs`;
- Welcome and Gallery screen methods are in `android/gallery.rs`;
- `android.rs` declares these private modules and retains the composition root.

No runtime semantics, raster operations, memory limits, dependencies, Android manifest entries or legacy sources were changed. This is an intentionally behaviour-preserving extraction. R/C/S timings are still not implemented; the HUD currently reports the existing FPS/tile/stroke/history counters only. The PR CI must validate the latest branch head before this extraction is considered accepted.

## Follow-up after PRs #339 and #340

PR #336's first extraction is merged. The current mainline also contains the mobile-first presentation primitives from PR #339 (`ui/top_bar.rs`, `ui/side_brush_rail.rs`, `ui/floating_drawers.rs`, `ui/compact_hud.rs`, layout and icon helpers) and the touch-ownership/panel-priority work from PR #340 (`android/touch.rs`, input-router and panel updates). These are now part of the baseline and should not be reimplemented in this follow-up.

This follow-up branch is based on main `422531ee22f5481b64304201e167bf9a66ac766f` and extracts the remaining app-private SAF project exchange/directory scanning into the existing `android/persistence.rs`, plus the NativeActivity entry/event-loop into `android/lifecycle.rs`. The UI composition root keeps the `DzpApp` state and eframe app implementation. No pixel model, input policy, visual design or runtime algorithm is changed.
