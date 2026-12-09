# Wolf Paint DZ — Project Context

> **Current source snapshot (2026-12-09):** main at 264fe5de336a51809a7d5d4d6404727ef157830f. The architecture/status summary below is authoritative. The detailed PR chronology retained later in this file is a historical 2026-12-07 migration baseline; do not treat it as current implementation state. See [FUNCTION_IMPLEMENTATION_STATUS.md](FUNCTION_IMPLEMENTATION_STATUS.md), [PURE_RUST_MIGRATION.md](PURE_RUST_MIGRATION.md), [CI.md](CI.md) and [CURRENT_IMPLEMENTATION_CHECKLIST_2026-12-09.md](CURRENT_IMPLEMENTATION_CHECKLIST_2026-12-09.md).

**Repository:** https://github.com/WolfCody/Wolf-Paint-DZ  
**Application ID:** `com.dzekiwolf.wolfpaintdz`  
**Context refreshed:** 2026-12-09  
**Default branch HEAD checked:** `264fe5de336a51809a7d5d4d6404727ef157830f`  
**Project owner's mark:** 🐾  
**Function catalogue:** [Полный реестр функций DZP](WOLF_PAINT_DZP_FUNCTION_CATALOG.md)  
**Source PDF:** 13-page owner-supplied original; SHA-256 `012c52f661f00f91b18a149ee4d43cd99fd58fcb5a01bde8a3ef5a20e4d8e553` (source PDF is preserved in this chat; repository contains the complete searchable Markdown transcription, not the binary PDF).

This is the durable project hand-off. Update it when architecture, verified implementation status or development decisions materially change. Source code, CI workflows and focused implementation docs remain authoritative.

## Product and architecture

DZP — Dzek Wolf Paint is a free, offline-first Android raster editor with an evolving Rust-owned vector core. Current main uses crates/dzp-ui-egui (egui/eframe + framework android.app.NativeActivity + Glow GLES). The old Kotlin/Jetpack Compose application, app/, Gradle project, Kotlin sources, custom Java Activity and core-ffi bridge have been retired.

- Rust owns the editor UI, EditorRuntime, documents, sparse raster tiles, brush/stroke pipeline, history, project I/O, autosave/WAL recovery, vector model primitives and export encoders.
- Android platform input is handled by the pinned Winit Android backend: it forwards NDK MotionEvent pointer metadata and historical samples from Winit's single input queue into Rust. egui uses NativeActivity's content rectangle for safe-area layout. RPX/image opening uses the egui browser over OS-accessible folders; RPX and raster export use bounded MediaStore streaming. No Java Activity or Java/Kotlin source remains.
- CPU document/raster state is authoritative. Glow GLES textures are presentation caches only; the CPU compositor remains the pixel-correct reference. Production wgpu is not enabled.
- Offline policy remains strict: no android.permission.INTERNET, network clients, cloud sync, accounts, ads, analytics, telemetry, subscriptions or runtime network dependency.

**Verified implementation at this snapshot:** sparse 256×256 premultiplied RGBA8 tiles; scoped 512 MiB unique-tile, 128 MiB shared active-stroke, 64 MiB per-stroke and 256 MiB per-session history budgets (not a total RSS cap); 64 built-in brush recipes and nine procedural tips; editable pressure response curves; opt-in tilt-shaped dabs; per-pixel Smudge accumulation; raster layers and history; RPX v1, atomic autosave/recovery plus WAL; MediaStore RPX/PNG/JPEG/lossless-WebP export; bounded local image import with transform/Apply/Undo; and mobile-first egui panels.

**Known acceptance limits:** exact-head Android ARM64 compile/APK CI and DEX-free artifact validation must pass; physical Android 15 stylus/palm/lifecycle/IME/MediaStore acceptance is not established by host CI; the current CI does not run an emulator smoke test; vector editing is an incomplete core, not a complete vector workspace. Android scoped storage may deny third-party RPX files in Downloads/Documents; the browser does not request all-files access. The exact current-main CI state is tracked in CI.md and the implementation checklist.

Preserve package/application ID com.dzekiwolf.wolfpaintdz, current crate boundaries and offline constraints. Keep document/pixel authority in Rust and do not introduce an Android-side drawing engine.

## Historical migration baseline — 2026-12-07 (superseded)

The repository has progressed well beyond the initial Stage 2.1 baseline.

### Raster model and layers
- Sparse 256 × 256 RGBA8 premultiplied tiles.
- Copy-on-write tile snapshots and transparent-tile pruning.
- Rust `Document` owns layer metadata and pixel stores.
- Layer add/remove, active selection, visibility and opacity APIs.
- Layer rename and bottom-to-top stack reorder are implemented end-to-end; changing order preserves layer IDs and tile stores. A fixed 256-layer cap has been removed; layer metadata collection allocations are fallible and layer IDs are checked for overflow.
- `LayerMeta` contains a `locked` field, but lock editing and lock enforcement are not wired through Document/Engine/JNI/UI yet.
- Layer add/remove, rename, stable-ID stack reorder, visibility and opacity APIs are implemented end-to-end. An arbitrary 256-layer cap was removed; metadata/order allocation is fallible.
- Layer duplicate/lock/merge, clipping, masks and advanced blend modes remain unimplemented.

### Brush and history
- Round brush and eraser with hardness, opacity, flow, spacing and pressure interpolation.
- Rust resamples stroke input; MotionEvent historical points are batched and delivered through an ordered background queue.
- High-precision sparse u16 coverage buffer per active stroke. RGBA8 preview stays live; release restores the original COW snapshot and composites coverage once. Brush settings are captured at stroke begin.
- Undo/redo stores tile-level before snapshots; history budget is currently 256 MiB per session and evicts oldest entries when necessary.
- Replacement StrokeBegin cancels an older live stroke in Rust; Undo/Redo commands are serialized through the same FIFO input queue as stroke samples.

### Rendering and input
- Rust CPU compositor and viewport support pan, zoom, rotation and visible-tile windowing.
- Reusable per-session compositor workspace and sparse tile lookups.
- Premultiplied RGBA8 render output is written into caller-owned direct ByteBuffer memory.
- Android `CanvasSurfaceView` reuses a direct frame buffer and Bitmap, calling `Bitmap.copyPixelsFromBuffer`; it does not host drawing logic.
- Editor presentation is separate from transparent document output: `renderToBuffer` remains transparent, while `renderEditorFrameToBuffer` composites the white page and gray workspace without allocating background tiles. The debug-only FPS/frame-time HUD is gated by `BuildConfig.DEBUG`.
- Stylus/eraser priority, finger drawing toggle, single-finger pan and two-finger pan/zoom/rotation.
- Adjacent stroke-sample batches are coalesced before JNI up to the configured per-call limit.
- Starting a replacement stroke cancels any unfinished Rust preview first; touch dispatch is gated until the initial document layer is ready.
- The editor now has a compact, functional Brush/Eraser rail plus an editor top-bar redesign under review. The rail does not yet expose shapes, fill, selection or other unimplemented tools.

### Merged follow-ups and verified runtime status

- **PR #77:** initial editor workspace, white-page presentation and brush controls.
- **PRs #78–#80:** renderer/UI/R8 follow-ups. The original PDF retains their early CI failures as a historical snapshot.
- **PR #81:** fixes the Rust render build by using the `core_model::TileStore` re-export.
- **PR #82:** completes the white-page/editor tool-selector/FPS follow-up.
- **PR #83:** black-surface recovery, bounded render retry, diagnostic preparation/error frame and opaque-frame alpha regression coverage.
- **PR #87:** Engine-wide default **512 MiB budget for unique live RGBA8 tile payload allocations**, shared across open documents and COW/history snapshots through Arc/RAII allocation leases. It is not a process-RSS cap; auxiliary memory and spill/recovery remain unfinished.
- **PR #88:** adds render-phase diagnostics to `CanvasSurfaceView`.
- **PR #89:** adds production Compose navigation and `SurfaceView` first-frame/PixelCopy diagnostics.
- **PR #90:** fixes a duplicate local variable in the PixelCopy instrumentation test.
- **PR #91:** fixes premature disposal in `EditorScreen`: cleanup now uses a stable `DisposableEffect(Unit)` and `rememberUpdatedState` so the AndroidView-created SurfaceView survives until the editor leaves composition.
- **PR #92:** fixes a PixelCopy test race by reading `getLocationOnScreen()` via `Instrumentation.runOnMainSync`.
- **PR #93:** reconciles Stage 2.8 memory-accounting and verification documentation.
- **PR #94:** adds editor-reference documentation and the source-backed function implementation audit. The binary images were not included in that PR's changed-file set; this follow-up adds and verifies the actual WebP assets under `docs/assets/`.
- **PR #95/#96:** permit small color-space rounding in PixelCopy readback only; native Rust/JNI pixel checks remain exact.
- **PR #97:** refreshes the function catalogue, project hand-off, stage plan and verification log. It was a documentation-only merge.
- **PR #99:** repairs the PixelCopy assertion helper after the first production display-test compile attempt.
- **PR #100:** adds the owner-supplied editor reference WebP assets and refreshes the source-backed audit.
- **PR #101:** adds the production Compose-navigation/SurfaceView presentation test with PixelCopy and full-display screenshot validation.
- **PR #102:** keys EditorViewModel instances to the generational document handle.
- **PR #103:** validates and selects the active layer atomically while holding the document/session locks.
- **PR #104:** cancels an unfinished stroke preview before Undo/Redo, with regression tests.
- **PR #105:** removes tracked Python bytecode and ignores interpreter cache files.
- **PR #106:** routes Undo/Redo through the same FIFO queue as stylus samples, preserving command order.
- **PR #107:** refreshes the source-backed implementation audit and hand-off docs through the preceding work.
- **PR #108:** repairs the malformed production PixelCopy instrumentation test; Actions #242 passes the 14-test emulator suite, 0 failures/0 skipped.
- **PR #109:** cancels an unfinished Rust stroke before a replacement stroke begins.
- **PR #110:** gates editor input until the initial layer is created and selected.
- **PR #111:** implements layer rename/reorder and removes the fixed 256-layer count cap with fallible metadata reservation.
- **PR #112:** adds a shared 128 MiB active-stroke reservation budget across JNI raster sessions, in addition to the 64 MiB per-stroke, 512 MiB tile-payload and 256 MiB per-session history limits.
- **PRs #113/#114:** add the compact Brush/Eraser canvas tool rail and improve touch targets.
- **PR #116:** editor top-bar/chrome redesign; adds a Compose padding compile fix after Actions #254 exposed incompatible named arguments.
- **PR #117:** fixes an Engine regression test that passed `u64` instead of `LayerId`; Rust host and Android-target checks passed in Actions #261, full Android build still in progress at this refresh.

- **PR #95:** permits small color-space rounding in PixelCopy readback only; native Rust/JNI pixel checks remain exact.

**Memory accounting boundary:** the Engine has a 512 MiB cap for unique live RGBA tile payloads and a separate 128 MiB atomic reservation cap for active strokes across JNI-created raster documents; each stroke retains a 64 MiB local limit. History is still 256 MiB per session. These are not process-RSS caps: map/allocator metadata, history metadata, render workspaces, JNI buffers and Android Bitmaps are not all covered. Tile spill/eviction, crash-safe recovery and an overall auxiliary-memory pressure policy remain incomplete. See `docs/STAGE2_PLAN.md`.

**Current main at this refresh:** `35b496617896c6a1d8fcb6755a3f262c9444a88a` (PR #114 merge). [Actions run #258](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47834449223) is red due a Rust test type mismatch and a Compose padding overload error. PR #117's Rust/Android target checks passed in Actions #261; full Android build is still running. PR #116 contains the Compose fix and its updated run #262 is pending. PR #108 Actions #242 passed the production emulator PixelCopy test, but current-main CI must pass after these fixes are integrated, and physical Android 15 acceptance remains separate.

**Earlier failure kept for traceability:** run #210 reached the real PixelCopy readback but failed because API 34 returned `#848284` for a nominal `#808080` neutral workspace pixel. PR #95/#96 narrow the correction to a ±6/channel PixelCopy readback tolerance plus a neutrality check. JNI/Rust renderer tests continue to assert exact buffer values.

**Last fully verified Android JNI baseline:** Actions run #190 on commit `31866f10` passed. The API 34 x86_64 emulator report contained **13 tests, 0 failures, 0 skipped** (9.448 s), including 12 `RustBridgeInstrumentedTest` cases and one `GalleryScreenTest`. That baseline verifies the JNI editor-frame buffer, opaque alpha and gallery path; it predates the later production SurfaceView/PixelCopy end-to-end test.

### White-page renderer and black-screen recovery

The editor has two native output paths: an opaque white-page/gray-workspace frame for interactive presentation and a transparent renderer for future export. The page backing is presentation-only and does not allocate document raster tiles.

`CanvasSurfaceView` requests redraw when the engine or document is attached, draws an explicit preparation/error state instead of leaving an uninitialized opaque buffer black, and retries transient failures a bounded number of times. Its debug state records surface creation/change, render phase, failure, retry count and the last frame-posted timestamp. Release builds omit the FPS/frame-time HUD.

**Physical-device acceptance still required on the owner's Xiaomi Android 15 / API 35:** first-open rendering, background/resume, rotation/resize, repeated document open/close, sustained drawing, PixelCopy/visible display capture and memory behaviour near the 512 MiB tile cap.
### Surface presentation regression test

PR work on branch `test/surfaceview-pixelcopy-render-path-2026-12-07` adds an Android presentation test beyond the JNI buffer assertions. It waits until `CanvasSurfaceView` has successfully posted a frame, captures the actual SurfaceView buffer with PixelCopy, then captures the actual display with `UiAutomation.takeScreenshot()` (including SurfaceFlinger layers) and verifies `#808080` around the white `#FFFFFF` document. This is intended to isolate any failure between native frame generation and the Android window compositor. CI and physical-device results are pending; do not treat this test as passed until the Actions run reports it.
PRs #89–#97 are merged. The production test first exposed a premature Compose lifecycle disposal (fixed by PR #91), then a main-thread screen-coordinate race (PR #92), then API 34 colour-space rounding in PixelCopy (PR #95/#96). Run #221 is the current CI check on main. The native renderer/JNI assertions remain exact; only colour-managed PixelCopy readback uses the small tolerance. Physical Android 15 first-open, rotation/resize, background/resume and sustained drawing checks remain required.

## Explicitly unfinished in the 2026-12-07 historical baseline (superseded)

The checklist below belongs to the earlier Kotlin/JNI milestone and is retained for history. Use the current-source implementation matrix linked at the top for present feature status.

- Auxiliary-memory pressure policy and tile spill/recovery. The shared 512 MiB Engine-wide unique raster-tile payload budget is implemented; stroke coverage/history have separate per-operation/session limits.
- Local document save/reopen and native `.rpx` format.
- Maintained benchmark report and verified physical-device performance measurements.
- Physical stylus model, supported pressure/tilt axes, ranges and input latency measurements.
- Full editor tools: more brush tips, pressure curves, functional layer locking, duplication/merge/clipping, selection and masks.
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

## Historical development workflow and Git safety (2026-12-07)

1. Read the current source, tests, stage plan and ADRs before editing.
2. Identify the exact gap in code, not just an old roadmap checkbox or a UI placeholder.
3. Make one focused, measurable Rust-first change with correctness and regression tests.
4. Run formatting, Rust tests, Clippy, Android target checks, Kotlin tests, APK/R8 checks and applicable runtime tests. Distinguish each result.
5. Update these docs only with facts verified by code or CI.
6. Open a focused PR. The developer reviews and merges PRs personally.

For this autonomous maintenance task, work through focused branches and PRs, merge only after the required PR checks pass and the diff has been re-reviewed against the latest `main`. Never push implementation commits directly to `main`, force-push, rewrite shared history or disable CI checks. If `main` advances during work, reread refs and port changes safely.


**Recent merged housekeeping and sequencing:** PR #105 removes tracked Python bytecode and ignores interpreter caches; PR #106 orders Undo/Redo through the stroke input queue; PR #107 updates the implementation audit. Historical red runs on earlier commits are not evidence that a feature has been deleted; the implementation matrix remains the source of truth for what is and is not implemented.


**Active-stroke budget extension (this branch):** the JNI layer supplies a shared 128 MiB StrokeMemoryBudget to every raster DrawingSession. Every newly touched stroke tile acquires an atomic RAII reservation in addition to the existing 64 MiB per-stroke cap. Commit, cancel, failed allocation and session destruction release those leases. MemoryUsage includes the aggregate active-stroke bytes and configured cap. The feature is covered by cross-document contention, cancellation/commit release and concurrent overbooking tests. CI for this branch is pending; do not mark it accepted until the PR workflow passes.

## Merged follow-ups through PR #114

- **PR #91/#92:** fix premature Compose disposal of the SurfaceView and synchronize PixelCopy screen-coordinate sampling.
- **PR #99/#101:** repair the instrumentation assertion and add the production navigation → Editor → SurfaceView / PixelCopy / display-capture test.
- **PR #102/#103/#104:** scope editor ViewModel to document handles, make active-layer selection atomic, and prevent live stroke previews from overwriting Undo/Redo.
- **PR #105/#106/#107:** remove tracked Python bytecode, serialize Undo/Redo with input, and refresh the source-backed audit.
- **PR #108/#109/#110:** repair the emulator SurfaceView test path, cancel a previous Rust stroke on replacement, and gate input until the initial layer exists.
- **PR #111:** implement layer rename and stack reorder in Rust/JNI/Kotlin; remove arbitrary 256-layer ceiling and add a 300-layer test.
- **PR #112:** add a shared 128 MiB active-stroke reservation budget across JNI raster sessions. Combined with the existing 512 MiB unique tile payload budget, 64 MiB per-stroke cap and 256 MiB per-session history budget, this is still not a total process-RSS limit.
- **PR #113/#114:** add/refine a compact 48 dp tool rail; only brush and eraser are active tools on it today.

## Current CI and next fix

Actions #242 passed the repaired production SurfaceView/PixelCopy emulator test path. Latest main Actions #258 is red in two compilation steps: Rust E0308 in the rename/reorder regression test (u64 versus LayerId) and Compose padding named arguments in EditorScreen. PR #118 now contains both test/UI compile corrections. Its full Actions result is pending. Do not treat main as green until the combined post-fix workflow passes. Physical Android 15 testing is still outstanding.


## Current editor performance and image-import refresh — 2026-12-07

- PRs #152–#153 connect the local SAF picker and bounded decoder to the Rust-owned temporary image preview/Cancel flow.
- PR #154 exposes debug-only Rust render / Bitmap copy / Surface present timing (R/C/S); PR #155 reduces redundant frame compositing work; PR #157 removes the redundant full Surface clear; PR #159 bypasses Compose recomposition for each high-frequency native canvas input update.
- Main Actions #357 passed all four CI job groups. Physical Android 15 performance and stylus acceptance are still required; do not claim a device FPS improvement based only on CI.
- `docs/PERF.md` defines the R/C/S timings and device measurement procedure. `docs/IMAGE_IMPORT_TRANSFORM_PLAN.md` tracks the active image-import work.


## Image transform verification follow-up — 2026-12-07

PR #162 sets the viewport screen-coordinate round-trip comparison to 0.001 document-coordinate tolerance. PR #163 fixes the snackbar padding overload used after the editor overlays were rearranged, and adds queue test handling for the transform commands. A second test issue remained: the invalid-quad transaction assertion must compare against the most recently accepted quad after the valid f32 round trip, not the earlier pre-round-trip f64 input. PR #165 updates that expected value only. No pixel or transform production logic is changed.
