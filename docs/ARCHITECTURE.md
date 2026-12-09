# Wolf Paint DZ architecture (stage 1)

## Decisions

1. **Truth lives in Rust.** Document model, tiles, brushes, history, project I/O and the active Android UI are Rust. The earlier Kotlin/JNI notes in this document are historical milestone records only.
2. **CPU model is the source of truth, GPU is a presenter.** Tiles (256x256 RGBA8, premultiplied, sparse map) live in RAM/disk on the CPU side. The GPU (wgpu) uploads visible tiles and composites layers for display. If a GPU context is lost, textures are rebuilt from CPU tiles. Blend math has one CPU reference implementation with golden tests; shaders are checked against it.
3. **Raster brushes: custom CPU stamping engine** (tile-local, multithreaded per tile). General 2D libraries do not give brush-specific accumulation, flow/opacity, smudge.
4. **Vector: own editable scene graph** (`core-vector`, stage 3). Rendering and export rasterization via tiny-skia into tiles. SVG: `roxmltree` + own mapper for the editable model; usvg/resvg only for rendering/validation, because usvg flattens shapes, `use` and styles and therefore cannot be an editing model. Unknown elements are preserved as raw XML.
5. **wgpu enters in stage 2 after a device spike**, not before: pinned version, `ANativeWindow` surface, Vulkan first with GLES fallback, and a CPU presenter (`ANativeWindow_lock`) as a safety net.

## Engine comparison

| Option | For | Against | Role |
|---|---|---|---|
| wgpu | Rust, Vulkan/GLES on Android, compute+render, `AndroidNdkWindowHandle` from `ANativeWindow` | API breaks roughly every release; shaders are WGSL (GLSL only through naga's limited front-end); GPU memory must be managed by us | display + compositing |
| Skia (skia-safe) | Mature paths/text/blend modes/SVG | Large native binary per ABI, C++ build/prebuilt binaries, no tile-aware canvas, adds a second GPU stack | rejected |
| tiny-skia | Pure Rust CPU, small, BSD-3, used by resvg | Whole-`Pixmap` model, no tiling, subset of Skia | per-tile vector/shape rasterization, export |
| Vello | Fast GPU vector scenes | Alpha (README says so), needs compute shaders, not a pixel-painting engine | possible later vector viewport; not on the critical path |
| Custom CPU | Exact brush semantics, deterministic tests | Must be written and optimized | brush engine, filters on tiles |
| GPU shaders | Cheap compositing/filters | Divergence from CPU math if untested | compositing, selected filters |

## Process/thread model

* JNI functions are thread-safe; shared state sits behind a registry mutex, per-document state will use finer locks.
* UI thread never calls heavy operations; the view model dispatches to `Dispatchers.Default`.
* Closing a document removes the handle immediately; running operations keep their `Arc` alive and finish safely.
* Stage 4+ input: pointer events are batched into one `FloatArray` per frame (x, y, pressure, tilt, orientation, time, pointerId, buttons), not one JNI call per event.
* Surface lifecycle (planned for stage 2): `surfaceCreated` -> Rust takes an `ANativeWindow` reference -> wgpu surface; `surfaceChanged` -> resize; `surfaceDestroyed` -> drop the wgpu surface and wait for the render thread **before** releasing the window.

## Legacy JNI contract (historical; core-ffi removed)

| Kotlin (`RustBridge`) | Rust | Notes |
|---|---|---|
| `nativeInit(workDir)` | `init_engine` | idempotent, creates directory |
| `nativeVersion()` | `version_string` | |
| `nativeCreateDocument(name, mode, w, h): Long` | `Engine::create_document` | validated, returns opaque handle |
| `nativeDocumentInfo(h): LongArray` | `DocumentInfo::to_wire` | versioned layout, 10 longs |
| `nativeDocumentName(h)`, `nativeCloseDocument(h)`, `nativeOpenDocuments()` | | |
| `nativeDebugPanic()` | | proves panic containment |

Handles are `(generation << 32) | (slot+1)`, always a positive Java `long`; stale/forged values raise `InvalidHandle`.

Errors: Rust `RpxError` -> `ErrorKind` -> one Kotlin exception class per kind, thrown with `throw_new`. Panics are caught with `catch_unwind` and become `NativePanic`. `panic = "unwind"` is mandatory in Cargo profiles.

The old `RustBridge`/`core-ffi` error bridge has been removed from this migration branch.

## Contradictions found in the spec and how they are resolved

1. **GLSL example vs wgpu.** wgpu's shading language is WGSL. Production shaders are WGSL. A GLSL ES listing may appear in docs as a reference translation only, not compiled into the app (the spec forbids unused demo shaders).
2. **ZIP-based `.rpx` vs incremental autosave.** ZIP is not append-friendly. Plan: working copy is a directory (tile files + change journal); `.rpx` is a verified ZIP snapshot written to a temp file and atomically renamed (through the SAF file descriptor for external files).
3. **Room vs `.rpx` as truth.** `.rpx` manifest is authoritative; Room is a rebuildable index.
4. **Timelapse with layer exclusion vs "no full-size frames in RAM".** History entries must carry stable layer ids and the brush engine must be deterministic (seeded RNG), so a timelapse can be replayed with a participation filter at reduced resolution. Decided in stage 7; constraint recorded now.
5. **No Compose Canvas/Bitmap for the main canvas** vs ZXing needing pixels: QR decoding on a temporary decoded bitmap is not the canvas; allowed.
6. **ibis Paint QR format is undocumented.** Needs real exported QR samples from you before any parser can be claimed.

## Roadmap

2 raster core + wgpu spike + drawing; 3 vector core + SVG; 4 layers/brushes/selection/history; 5 filters (>= 60, each with a test); 6 `.rpx`, Room, DataStore, autosave, gallery, export formats; 7 animation/timelapse; 8 measurements, memory limits, release. HUD customization, hotkeys/gestures, brush import (ABR via `brushkit`, ibis QR) are scheduled with stages 2-6 where their prerequisites exist.


## Active Pure Rust Android frontend (current architecture)

The earlier stage-1 entries above document the original Kotlin/JNI baseline and are retained as historical context. They do **not** describe the active Pure Rust frontend. The active Android application is dzp-ui-egui (egui/eframe + NativeActivity + Glow GLES); there is no Kotlin/Compose app or legacy core-ffi bridge in current main.

- **Application crate:** `crates/dzp-ui-egui` is the only current egui application crate. The earlier duplicate `dzp-app` scaffold was removed.
- **Entry and window:** Android NativeActivity loads the Rust `android_main(AndroidApp)` entry through winit. eframe/egui uses the Glow GLES renderer and `ControlFlow::Wait` while idle.
- **UI/runtime boundary:** `src/android.rs` currently contains the Android app, screens and editor UI; `src/runtime.rs` is the platform-independent `EditorRuntime` adapter over `core-model` and `core-session`. The UI calls Rust directly; there is no Kotlin ViewModel command queue or Bitmap/SurfaceView canvas bridge on this path.
- **CPU/GPU ownership:** `Document`, sparse raster tiles, active strokes and history remain CPU/Rust-owned. A retained Glow texture presents the CPU-composited frame. The runtime passes the accumulated dirty frame rectangle to the CPU compositor and uploads that same rectangle to the retained GLES texture; viewport resize or explicit full invalidation expands the region to the full frame. GPU textures are presentation cache, never the source of truth.
- **Android platform integration:** the launcher is the framework-provided `android.app.NativeActivity`; no custom Java Activity or Java/Kotlin source is packaged. The pinned Winit Android backend forwards NDK MotionEvent metadata from its single input queue into the Rust pointer router and requests redraws on content-rect/inset changes. egui derives its safe area from `AndroidApp::content_rect()`. RPX open and image import use the built-in egui browser over locations exposed by Android; RPX and raster exports stream to MediaStore.
- **Offline/reproducible packaging:** installed app has no INTERNET permission/runtime networking; Cargo dependencies are locked and built with `--locked`; Android linker flags request 16 KiB maximum page size. CI verifies APK manifest, ELF PT_LOAD alignment and APK zip alignment.
- **Current functional boundaries:** the egui frontend persists editable raster RPX projects and restores the newest valid checkpoint plus matching append-only WAL transactions. RPX open/image import use the egui browser; exports use bounded MediaStore streaming. NDK MotionEvent samples, historical points and focus-loss cancellation flow through the Rust input router. Editable pressure curves and opt-in tilt-shaped dabs feed the production brush path. Physical Android 15 digitizer classification, calibration, palm rejection, buttons, IME/insets and latency acceptance remain pending. See `docs/PURE_RUST_MIGRATION.md` for current gates.

### Planned source decomposition

Before growing the UI further, split the current large `src/android.rs` into cohesive modules while keeping `EditorRuntime` as the only UI-facing raster adapter:

```text
crates/dzp-ui-egui/
├── Cargo.toml
├── android/
│   └── res/drawable-nodpi/ic_launcher_wolf.webp
└── src/
    ├── lib.rs
    ├── runtime.rs
    ├── android.rs                 # thin Android bootstrap / app wiring
    ├── app/
    │   ├── mod.rs
    │   └── state.rs
    ├── screens/
    │   ├── mod.rs
    │   ├── welcome.rs
    │   └── gallery.rs
    ├── editor/
    │   ├── mod.rs
    │   ├── canvas.rs
    │   ├── input.rs
    │   ├── top_bar.rs
    │   ├── brush_panel.rs
    │   ├── layer_panel.rs
    │   └── import_panel.rs
    ├── platform/
    │   └── android/
    │       ├── mod.rs
    │       └── image_picker.rs
    └── theme.rs
```

This is a refactoring target, not a claim that these files already exist. Keep platform-specific JNI/Android code out of the raster crates. Do not introduce a second document store, pixel buffer model or UI application crate.

### Android manifest/build metadata

The Android package metadata is already in `crates/dzp-ui-egui/Cargo.toml`: package id `com.dzekiwolf.wolfpaintdz`, NativeActivity, launcher icon, min SDK 26, target SDK 37, aarch64 build target and `main` cdylib. The workspace already lists the crate. No new workspace member or duplicate application crate is needed.

The current build uses cargo-rapk 0.24.0 in CI rather than cargo-apk2. Preserve this working packaging path unless a concrete build blocker justifies migration. The root `.cargo/config.toml` already requests `-Wl,-z,max-page-size=16384` for Android targets; the CI adds APK-level ELF and zip-alignment checks.

The legacy Kotlin/Compose/Gradle sections above describe retired milestones only. The active source tree has no Java/Kotlin application source and uses the framework NativeActivity; remaining release gates are exact-head CI and physical Android 15 acceptance.
## Durable raster project state — current Pure Rust implementation (2026-12-08)

- `core-model` provides the deterministic, bounded RPX v1 archive codec. It preserves document dimensions/name, ordered layer metadata and exact sparse premultiplied RGBA8 tile payloads. Reads validate the manifest, canonical member paths, archive bounds and tile CRCs before publishing a document; writes use a same-directory temporary archive and validate it before replacement.
- The egui UI has app-private named `.rpx` Save/Open flows plus a built-in browser for Android-accessible folders. User-facing named archives live under `saved-projects/`; runtime-owned canonical snapshots live separately under `projects/project-<id>.rpx`, with crash snapshots under `autosaves/`. The gallery reads local saves while filtering runtime-owned snapshots. Export uses Rust encoders and bounded MediaStore streaming to `Download/WolfPaint` (RPX) and `Pictures/WolfPaint` (PNG/JPEG/lossless WebP).
- `EditorRuntime` keeps a per-document internal recovery snapshot under `autosaves/` and a stable internal project path under `projects/project-<id>.rpx`. On startup it compares snapshot modification times, prefers the newest valid state, falls back to an older valid project when recovery data is corrupt, and exposes startup warnings.
- Autosaves are full, atomic RPX checkpoints after a short quiet-period debounce. A separate append-only `DZPWAL01` journal binds each transaction stream to its checkpoint using the RPX byte length and CRC-32 fingerprint. Transactions carry monotonic sequence numbers, bounded tile/metadata deltas, payload/header CRC-32 values and a commit footer; append is synchronously flushed before returning to the Android event loop. Startup first opens the newest valid checkpoint (preferring a newer autosave to the canonical project), then replays only a journal whose fingerprint matches that exact selected checkpoint. A stale journal matching an older checkpoint is archived and never allowed to override a newer valid autosave; a torn final transaction is truncated, while a complete corrupt transaction is rejected and falls back to the selected validated checkpoint.
- WAL snapshots retain only weak tile-allocation identities, so they detect COW tile replacement without pinning old 256×256 payloads or forcing extra copies. Each decoded transaction is applied to a fallible COW document candidate and published atomically. Records are capped at 64 MiB; larger edits are checkpointed to RPX. Manual Save and autosave rebase the journal only after the RPX checkpoint succeeds. Host tests cover incremental tile/layer replay, incomplete-tail truncation, complete-record CRC rejection, checkpoint identity, runtime recovery after process restart before the autosave debounce, fallback to the last valid project checkpoint after a corrupt WAL record, and preservation of a newer valid autosave when a prior project-bound WAL rebase is interrupted.

- Every committed document mutation (stroke, image Apply, Undo/Redo and persisted layer metadata/order changes) enters the dirty queue; created/imported projects receive a storage identity; closing a document flushes its pending snapshot; the egui loop schedules wake-ups for the autosave deadline. Integration tests cover restart recovery and promotion of a manual save to a canonical project.
- Internal Save writes the app-private canonical RPX. Open RPX and import images use the built-in egui file browser, bounded app-private staging, and Android-scoped-storage-accessible folders; no SAF Activity-result picker is used. Image bytes are decoded through the Android BitmapFactory API via Rust JNI, then remain Rust-owned through transform preview and transactional Apply. RPX export streams to MediaStore Downloads; flattened PNG/JPEG/lossless-WebP exports stream to MediaStore Pictures. PNG and lossless WebP preserve alpha; JPEG composites premultiplied pixels over white at quality 90. JPEG/WebP use pure-Rust codecs, bounded same-directory temporary files, `sync_all` and atomic rename before MediaStore streaming. Encoded image output and project transfer remain size-bounded. Scoped storage may deny third-party RPX files in Documents/Downloads; the app does not request `MANAGE_EXTERNAL_STORAGE`.
- Canvas pointer capture is scoped to the CentralPanel response: an active stroke is cancelled when a toolbar, dock or floating egui window becomes the hovered target; loss of `interact_pos` before release rolls back the in-flight preview, while a release without a final coordinate commits only samples already accepted. Image-import dragging is cleared on pointer loss or transfer to another UI target. This prevents canvas gestures from painting or transforming underneath controls or remaining stuck after the OS stops reporting a pointer.
- The Pure Rust pointer path now applies a no-allocation One-Euro filter to egui/winit canvas coordinates before the existing Rust brush resampler.
- The patched Winit Android backend forwards NDK MotionEvent samples to the bounded Rust queue while Winit owns the input event. It preserves pointer ID, ToolType, historical coordinates and timestamps, pressure, tilt, orientation and button-state bits; Winit remains the only reader of the Android input queue. Rust routes stylus/eraser samples through the One-Euro filter, pressure-curve mapping, tilt-aware brush resampler and high-precision stroke buffer; StylusGuard suppresses finger strokes on pen hover/contact and for 450 ms after pen exit/up. Two-finger navigation remains available and cancels an in-flight stroke before taking ownership. Tilt dynamics are opt-in and default off. The filter resets at stroke/gesture boundaries, adapts its cutoff to pointer speed, and the pointer-up coordinate is delivered as a final sample. Host tests cover curve/tilt geometry, wraparound, invalid values, stroke history and cancellation. This does **not** prove real-device ToolType/eraser mapping, pressure calibration, physical palm rejection, hardware buttons or perceived latency; those remain open.
- Physical Android hardware validation of stylus classification, pressure/tilt calibration, buttons and palm rejection remains open, as do full lifecycle/rotation/IME acceptance tests. Render and texture-copy durations are measured; eframe does not expose a completion callback for EGL surface swap, so surface-submit timing remains unavailable rather than estimated. Incremental CPU dirty-region composition and matching GLES dirty-rectangle uploads are implemented and regression-tested. Physical-device acceptance is not implied by host tests or APK packaging.
