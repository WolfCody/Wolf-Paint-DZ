# Wolf Paint DZ — Project Context

**Repository:** https://github.com/WolfCody/Wolf-Paint-DZ  
**Application ID:** `com.dzekiwolf.wolfpaintdz`  
**Context refreshed:** 2026-12-07  
**Default branch HEAD checked:** `c34309d08941d79bdaa03fe0d7adc2653fa6d5b9`  
**Project owner's mark:** 🐾  
**Function catalogue:** [Wolf Paint DZP function catalogue](WOLF_PAINT_DZP_FUNCTION_CATALOG.md)
**Default branch HEAD checked:** `6aa979d56b3729f3b41c92dee82da999d946dbd7`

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

### Most recent merged work
- **PR #77:** ibis-style editor workspace baseline; merged to `main` at `6aa979d56b3729f3b41c92dee82da999d946dbd7`. It added a display-only white page and `#808080` workspace pass plus the first brush-control layout revision.
- **PR #37:** high-precision per-stroke u16 coverage buffer; merged at `65b6d28af08ece1047e99277d6dc971768e2fadc`.
- **PR #38:** premultiplied Bitmap/direct-buffer presentation path; merged at `4156a6719f0bd967f8a5015a2968094e3603c214`.

For PR #37, CI had completed Bootstrap, Supply Chain, Rust host tests/Clippy and Android-target compilation successfully when this context was refreshed. The Android debug/release APK job was still in progress. PR #38's CI was also still running at refresh time. Do not claim complete APK/R8 or device validation until final workflow results are inspected.



### White-page renderer and black-screen recovery

PRs #78–#81 added the opaque editor-frame JNI path, the white document page on a `#808080` workspace, the functional tool selector/FPS HUD, R8 keep expectations and the Rust `TileStore` dependency repair. On 2026-12-07, Actions run #184 on `main` (`c34309d`) passed the bootstrap, Rust tests/Android target checks, debug APK, release/R8 and supply-chain jobs. The emulator instrumentation step was skipped in that run, so the green build did not yet establish device-level JNI rendering.

The current black-screen recovery follow-up makes the SurfaceView paint an explicit preparation/error frame instead of retaining an uninitialized opaque black buffer, triggers redraw when the renderer/document is bound, and retries transient render failures a limited number of times. The Android JNI editor-frame test now verifies alpha initialization for every output pixel. The CI workflow runs instrumented tests on normal pushes and pull requests; a manual workflow dispatch may still skip them using its checkbox.
The current follow-up branch `fix/white-page-render-and-fps-2026-12-07` gives the editor its own JNI renderer entry point. This is deliberately separate from the transparent renderer so the surface cannot accidentally display transparent pixels as black and future export callers retain alpha. An Android instrumentation test checks the actual JNI frame corners/center for `#808080` / `#FFFFFF`. The bottom tool selector exposes Brush, Eraser and the existing finger draw/pan modes only. FPS/frame-time HUD is shown for `BuildConfig.DEBUG`; release builds omit it. See `docs/EDITOR_UI_REFERENCE.md`.

## Explicitly unfinished

- Global/document memory budget, in-progress stroke memory cap and tile spill/recovery.
- Local document save/reopen and native `.rpx` format.
- Maintained benchmark report and verified physical-device performance measurements.
- Physical stylus model, supported pressure/tilt axes, ranges and input latency measurements.
- Full editor tools: more brush tips, pressure curves, layer reordering, selection and masks.
- Editable vector scene graph; vector mode is currently a mode flag, not an implemented vector canvas.
- GPU/`wgpu` presenter; retain CPU reference until gate G1 passes.

## Roadmap

1. Stage 2.8: memory accounting and safe behavior under stroke/document memory pressure.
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
