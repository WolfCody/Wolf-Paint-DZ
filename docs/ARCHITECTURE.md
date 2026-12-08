# Wolf Paint DZ architecture (stage 1)

## Decisions

1. **Truth lives in Rust.** Document model, tiles, brushes, history and project I/O are Rust. Kotlin is UI, lifecycle, SAF, settings.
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

## JNI contract (implemented)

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

Real error-path code: `run`, `report`, `throw` in `crates/core-ffi/src/jni_bridge.rs`.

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

The earlier stage-1 entries above document the original Kotlin/JNI baseline and are retained as historical context. They do **not** describe the active Pure Rust frontend.

- **Application crate:** `crates/dzp-ui-egui` is the only current egui application crate. The earlier duplicate `dzp-app` scaffold was removed.
- **Entry and window:** Android NativeActivity loads the Rust `android_main(AndroidApp)` entry through winit. eframe/egui uses the Glow GLES renderer and `ControlFlow::Wait` while idle.
- **UI/runtime boundary:** `src/android.rs` currently contains the Android app, screens and editor UI; `src/runtime.rs` is the platform-independent `EditorRuntime` adapter over `core-model` and `core-session`. The UI calls Rust directly; there is no Kotlin ViewModel command queue or Bitmap/SurfaceView canvas bridge on this path.
- **CPU/GPU ownership:** `Document`, sparse raster tiles, active strokes and history remain CPU/Rust-owned. A retained Glow texture presents the CPU-composited frame. The runtime passes the accumulated dirty frame rectangle to the CPU compositor and uploads that same rectangle to the retained GLES texture; viewport resize or explicit full invalidation expands the region to the full frame. GPU textures are presentation cache, never the source of truth.
- **Android platform shim:** `android/java/.../WolfPaintNativeActivity.java` subclasses the pinned Android framework NativeActivity and currently hosts the SAF system-picker and bounded image decode bridge. It is not the legacy Compose UI. Rust UI picker callbacks use the UI crate's pinned JNI 0.22.4 API; the legacy `core-ffi` still uses the workspace JNI 0.21.1 dependency until cleanup.
- **Offline/reproducible packaging:** installed app has no INTERNET permission/runtime networking; Cargo dependencies are locked and built with `--locked`; Android linker flags request 16 KiB maximum page size. CI verifies APK manifest, ELF PT_LOAD alignment and APK zip alignment.
- **Current functional boundaries:** the egui frontend now persists editable RPX projects and restores the newest valid app-private recovery snapshot on startup. The current Save action writes to app-managed project storage; user-selected SAF project import/export and flattened PNG/JPEG/WebP export are still pending. Android ToolType stylus classification, verified pressure/tilt/buttons and palm rejection are not yet accepted. Details and exact gates are tracked in `docs/PURE_RUST_MIGRATION.md`.

### Planned source decomposition

Before growing the UI further, split the current large `src/android.rs` into cohesive modules while keeping `EditorRuntime` as the only UI-facing raster adapter:

```text
crates/dzp-ui-egui/
├── Cargo.toml
├── android/
│   ├── java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java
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

The Android package metadata is already in `crates/dzp-ui-egui/Cargo.toml`: package id `com.dzekiwolf.wolfpaintdz`, NativeActivity, launcher icon, min SDK 26, target SDK 37, aarch64/x86_64 build targets and `main` cdylib. The workspace already lists the crate. No new workspace member or duplicate application crate is needed.

The current build uses cargo-rapk 0.24.0 in CI rather than cargo-apk2. Preserve this working packaging path unless a concrete build blocker justifies migration. The root `.cargo/config.toml` already requests `-Wl,-z,max-page-size=16384` for Android targets; the CI adds APK-level ELF and zip-alignment checks.

The legacy Kotlin/Compose/Gradle/adapter section above remains relevant only to the compatibility fallback and must not be removed until the separate retirement gates in `docs/PURE_RUST_MIGRATION.md` pass.
## Durable raster state and Android file exchange — current implementation (2026-12-08)

- `core-model` provides the bounded RPX v1 archive codec. It preserves document dimensions/name, ordered layer metadata and sparse premultiplied RGBA8 tiles. Reads validate the manifest, canonical archive member paths, archive bounds and tile CRCs before publishing a document; writes use a same-directory temporary archive and validate it before replacement.
- `EditorRuntime` keeps a per-document internal recovery snapshot in `autosaves/` and a canonical project in `projects/project-<id>.rpx`. Recovery compares modification times, prefers the newest valid snapshot, falls back to the last canonical project when the newer autosave is corrupt, reports a startup warning and clears the corrupt autosave. Debounced recovery writes are full atomic RPX snapshots, **not an append-only write-ahead log (WAL)**.
- Every committed document mutation (stroke, image Apply, Undo/Redo and layer metadata/order changes) marks the document dirty; created/opened documents receive persistent IDs; closing a document flushes its pending snapshot; the egui loop wakes at the autosave deadline.
- The egui gallery provides app-private named `.rpx` Save/Open under `saved-projects/` and reads older user saves from `projects/` while filtering numeric runtime snapshots. Explicit Android SAF actions are also available through the NativeActivity platform shim: `ACTION_OPEN_DOCUMENT` for RPX, `ACTION_CREATE_DOCUMENT` for RPX Save and flattened PNG export. The Java class only launches intents and streams file data in bounded chunks to/from app-private staging files; RPX decoding, document registration, compositing and PNG encoding remain Rust-owned.
- Flattened PNG export renders the document at its native canvas dimensions through a temporary identity viewport with transparent background, independent of editor pan/zoom/rotation. The dependency-free PNG encoder converts premultiplied RGBA8 to straight alpha scanline-wise, writes bounded DEFLATE stored blocks and IDAT chunks, syncs a temporary file and atomically replaces the staging output. The flattened RGBA buffer is capped at 256 MiB.
- Android hardware stylus classification, pen tilt/buttons, palm rejection, strict pointer-vs-panel priority tests, R/C/S phase timing and further tile-local CPU/GPU upload optimization remain outstanding. The current input path uses the pressure available through egui touch events and basic egui multi-touch gestures; it is not yet full hardware-stylus support.
- Physical Android 15 testing has **not** been completed by CI. APK build, manifest checks, ELF 16 KiB load-segment alignment and APK zip alignment are necessary but do not replace running and drawing on a physical Android 15 device. Do not remove `app/`, Gradle or `core-ffi` until that acceptance gate passes.
