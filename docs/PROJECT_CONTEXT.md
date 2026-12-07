# Wolf Paint DZ — Project Context

**Repository:** https://github.com/WolfCody/Wolf-Paint-DZ  
**Application ID:** `com.dzekiwolf.wolfpaintdz`  
**Context refreshed:** 2026-12-07  
**Default branch HEAD checked:** `870089a8354b8f7a459dee1d74cd7591811430f9`  
**Project owner's mark:** 🐾  
**Function catalogue:** [Полный реестр функций DZP](WOLF_PAINT_DZP_FUNCTION_CATALOG.md)  
**Source PDF SHA-256:** `012c52f661f00f91b18a149ee4d43cd99fd58fcb5a01bde8a3ef5a20e4d8e553`

This is the durable project hand-off. Update it when architecture, verified implementation status or development decisions materially change. Source code, CI workflows and focused implementation docs remain authoritative.

## Product and architecture

DZP — Dzek Wolf Paint is a free, offline-first Android graphics editor with raster and vector document modes.

- Kotlin + Jetpack Compose own Android UI, navigation, lifecycle, settings and system file access.
- The Rust workspace is the only graphics/document engine: raster tiles, brush/strokes, compositing, history and future vector/document I/O.
- JNI is a narrow, validated boundary using opaque document handles and caller-owned direct render memory.
- The CPU document and raster data are the source of truth. Android `SurfaceView` and a reusable `Bitmap` are presentation only.
- GPU/`wgpu` is future work and cannot become the default until it passes the CPU pixel-equivalence gate.
- No INTERNET permission, network clients, cloud sync, accounts, ads, analytics, telemetry, subscriptions or runtime network dependencies.

Preserve package/application ID `com.dzekiwolf.wolfpaintdz`, current crate boundaries and offline constraints. Do not duplicate model state in Kotlin or introduce an Android-side drawing engine.

## Verified implementation on main

The repository has progressed well beyond the initial Stage 2.1 baseline.

### Raster model and layers
- Sparse 256 × 256 RGBA8 premultiplied tiles.
- Copy-on-write tile snapshots and transparent-tile pruning.
- Rust `Document` owns layer metadata and pixel stores.
- Layer add/remove, visibility and opacity APIs.

### Brush and history
- Round brush and eraser with hardness, opacity, flow, spacing and pressure interpolation.
- Rust resamples stroke input; MotionEvent historical points are batched and delivered through an ordered background queue.
- High-precision sparse u16 coverage buffer per active stroke. RGBA8 preview stays live; release restores the original COW snapshot and composites coverage once. Brush settings are captured at stroke begin.
- Undo/redo stores tile-level before snapshots; history budget is currently 256 MiB and evicts oldest entries when necessary. This does not yet bound total document or in-progress stroke memory.

### Rendering and input
- Rust CPU compositor and viewport support pan, zoom, rotation and visible-tile windowing.
- Reusable per-session compositor workspace and sparse tile lookups.
- Premultiplied RGBA8 render output is written into caller-owned direct ByteBuffer memory.
- Android `CanvasSurfaceView` reuses a direct frame buffer and Bitmap, calling `Bitmap.copyPixelsFromBuffer`; it does not host drawing logic.
- Editor presentation is separate from transparent document output: `renderToBuffer` remains transparent, while `renderEditorFrameToBuffer` composites the white page and gray workspace without allocating background tiles. The debug-only FPS/frame-time HUD is gated by `BuildConfig.DEBUG`.
- Stylus/eraser priority, finger drawing toggle, single-finger pan and two-finger pan/zoom/rotation.
- Adjacent stroke-sample batches are coalesced before JNI up to the configured per-call limit.

### Merged follow-ups and verified runtime status

- **PR #77:** initial ibis-style editor workspace and white-page presentation baseline.
- **PRs #78–#80:** renderer/UI/R8 follow-ups. Their early CI failures are retained in the original function-catalog PDF as a historical snapshot.
- **PR #81:** fixes the Rust render build by using the `core_model::TileStore` re-export.
- **PR #82:** completes the white-page/editor tool-selector/FPS follow-up.
- **PR #83:** black-surface recovery, bounded render retry, diagnostic preparation/error frame, opaque-frame alpha regression coverage, and routine Android emulator instrumentation. PR #83 was merged into `main` by the repository owner at merge commit `31866f10f9d0209343e4ef03f462460e2c982188`.
- **PR #87:** adds a shared Engine-wide 512 MiB budget for unique live RGBA8 tile payload allocations across documents and shared COW snapshots. It does not bound process RSS or all auxiliary allocations; tile spill/recovery remains future work.
- **PR #89:** adds a production-route SurfaceView first-frame/PixelCopy instrumentation test.
- **PR #90:** fixes a duplicate instrumentation variable that prevented the test source from compiling.
- **PR #91:** fixes premature `CanvasSurfaceView` disposal caused by effects keyed to objects assigned inside `AndroidView.factory`; cleanup is now tied to a stable screen lifetime.
- **PR #92:** reads SurfaceView screen coordinates synchronously on the instrumentation main thread and reconciles the Stage 2.8 memory-budget documentation.

**Current main CI:** Actions run #190 for commit `31866f10` completed successfully. Bootstrap, Rust host tests/Android-target checks, supply-chain checks, Android debug/release APK, APK permission/native alignment/JNI checks, R8 and emulator instrumentation all passed. See [run #190](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47814754134).

**Android runtime regression report:** the API 34 x86_64 emulator run contains **13 tests, 0 failures, 0 skipped** (9.448 s). This includes 12 `RustBridgeInstrumentedTest` tests and one `GalleryScreenTest`. The JNI editor-frame test verifies the white page and `#808080` workspace, while every output pixel is checked for opaque alpha. This confirms the tested JNI/presentation data path on the CI emulator; it does **not** replace acceptance on the owner's Xiaomi Android 15 / API 35 device.

### White-page renderer and black-screen recovery

The editor has two distinct native output paths: the interactive editor receives an opaque white-page/gray-workspace frame, while transparent document output remains transparent for future export. The page backing is presentation-only and does not allocate document raster tiles.

`CanvasSurfaceView` now requests a redraw when the engine or document is attached, displays a preparation/error state instead of silently leaving an uninitialized opaque surface black, and retries transient rendering/surface failures a bounded number of times. The retry budget resets only after `unlockCanvasAndPost` succeeds. The debug FPS/frame-time HUD is excluded from release builds. See `docs/EDITOR_UI_REFERENCE.md`.

The Android 15 physical-device check is still outstanding: verify first-open rendering, background/resume, rotation/resize, repeated document open/close and long drawing sessions on the real device. Capture Logcat if the diagnostic error frame appears.



### Surface presentation regression test

PRs #89–#92 are merged. The first post-merge run #206 exposed a real Compose lifecycle failure: the editor's `CanvasSurfaceView` was destroyed before posting its first frame. PR #91 corrected the cleanup effect, and PR #92 corrected a separate screen-coordinate race in the screenshot assertion. The current base commit `870089a` is being checked by [Actions run #210](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47825585895); it was still in progress when this context was refreshed. Do not report the PixelCopy route as passing until that run finishes successfully. Even a passing emulator run does not replace first-open, rotation/resize and background/resume checks on the developer's Android 15 phone.

## Explicitly unfinished

- Auxiliary-memory pressure policy and tile spill/recovery. The shared 512 MiB Engine-wide unique raster-tile payload budget is implemented; stroke coverage/history have separate per-operation/session limits.
- Local document save/reopen and native `.rpx` format.
- Maintained benchmark report and verified physical-device performance measurements.
- Physical stylus model, supported pressure/tilt axes, ranges and input latency measurements.
- Full editor tools: more brush tips, pressure curves, layer reordering, selection and masks.
- Editable vector scene graph; vector mode is currently a mode flag, not an implemented vector canvas.
- GPU/`wgpu` presenter; retain CPU reference until gate G1 passes.

## Roadmap

1. Stage 2.8: complete auxiliary-memory accounting, deterministic pressure handling and tile spill/recovery beyond the implemented Engine-wide tile-payload budget.
2. Stage 2.9: local save/reopen with atomic writes and the `.rpx` format.
3. Stage 2.10: reproducible performance benchmarks and device measurements.
4. Editor UX completeness; then editable vector model and SVG interoperability.

See `docs/STAGE2_PLAN.md`, `docs/ARCHITECTURE.md`, `docs/CI.md`, `docs/DEVICES.md` and `docs/VERIFICATION.md`.



### Editor workspace reference

The editor's visual target is recorded in `docs/EDITOR_UI_REFERENCE.md`. The owner-supplied reference requires a white square document page on a neutral `#808080` workspace, with brush size/opacity controls above the bottom tool row. The white page backing is display-only and must not allocate dense Rust tiles or leak into future transparent exports. The current new-document default is already 2048 × 2048. The implementation branch adds an editor-only Rust presentation pass and reorganizes the functional Compose controls; physical-device acceptance remains pending.

## Development workflow and Git safety

1. Read the current source, tests, stage plan and ADRs before editing.
2. Identify the exact gap in code, not just an old roadmap checkbox or a UI placeholder.
3. Make one focused, measurable Rust-first change with correctness and regression tests.
4. Run formatting, Rust tests, Clippy, Android target checks, Kotlin tests, APK/R8 checks and applicable runtime tests. Distinguish each result.
5. Update these docs only with facts verified by code or CI.
6. Open a focused PR. The developer reviews and merges PRs personally.

The developer authorizes branches, commits and PR creation but **does not authorize the assistant to merge**. Never push implementation commits directly to `main`, force-push, rewrite shared history or disable CI checks. If main advances during work, reread refs and port changes safely.
