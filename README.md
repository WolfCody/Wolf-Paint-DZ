# DZP — Dzek Wolf Paint

DZP is an offline Android raster-painting application. Its active migration target is a Pure Rust UI built with egui/eframe, winit, Android NativeActivity and the Glow OpenGL ES renderer.

The repository is in a **staged migration**. The Pure Rust application crate `crates/dzp-ui-egui` is connected directly to the shared Rust raster engine and contains the Welcome/Gallery/Editor flow, runtime-backed documents and layers, brush controls, multi-touch viewport gestures, Android image import/transform/Apply, versioned `.rpx` projects and app-private crash-recovery snapshots. The legacy Kotlin/Jetpack Compose/Gradle/JNI application remains as a fallback until input parity, user-selected SAF project import/export, full packaging/CI acceptance and physical-device validation are complete.

See [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) for the detailed migration state and retirement gates, and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md) for the feature-by-feature port matrix.

## Pure Rust status

Reviewed source: `main` at `8d9356484bfe424733acfe07cd38162f319fe9aa` (2026-12-08, after PRs #264–#266). Recheck the exact latest Actions runs before calling CI green.

| Area | Pure Rust status |
|---|---|
| Android entry | `dzp-ui-egui`, eframe/egui, winit, Android NativeActivity and Glow; idle `ControlFlow::Wait` |
| Raster engine | Reuses `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session`; no duplicate UI pixel model |
| Canvas/presentation | Brush and eraser, Undo/Redo, viewport navigation; retained GLES texture with dirty-rectangle `glTexSubImage2D`; CPU still recomposites the full viewport on a dirty frame |
| Gallery | Welcome/Gallery/Editor flow; runtime-backed create/list/select/close, per-document session/history, lazy visible-row thumbnails and a bounded texture cache; saved projects restore from app-private storage |
| Layers | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock |
| Brushes | Five parameter profiles, size/hardness/opacity/flow/colour controls, Brush/Eraser mode |
| Image import | NativeActivity SAF picker shim, bounded 64 MiB RGBA8 decode, Rust-owned transform preview, corner/move and two-touch transforms, Cancel and atomic Apply into one raster-layer/Undo operation |
| Input | Finger-drawing toggle, egui touch force when supplied, basic two-touch pan/zoom/rotation and cancel on recognised second contact |
| Persistence | Versioned RPX v1 save/open, app-private project snapshots, debounced full-RPX autosave and restart recovery; autosave is not an append-only WAL |\n| Memory | 512 MiB unique tile payload, 128 MiB shared active-stroke reservations, 64 MiB per stroke, 256 MiB shared default Undo/Redo history and 64 MiB CPU presentation frame; these are logical category limits, not a total RSS cap |

### Still incomplete or not accepted

- User-selected SAF `.rpx` Open/Save As and flattened PNG/JPEG/WebP export. Current project files and recovery snapshots are app-private.
- Android `ToolType::Stylus` classification, verified hardware pressure/tilt/buttons and palm rejection; broader pointer-priority and multitouch edge-case handling.
- R/C/S phase timing HUD and full render/presentation memory diagnostics.
- Incremental tile-local CPU compositing. Dirty rectangles currently constrain GPU upload size, not CPU compositor work.
- Physical Android 15 acceptance and measured sustained drawing/stylus results.
- Incremental append-only tile/operation WAL and recovery replay; current autosaves are complete atomic RPX snapshots.\n- Further UI module separation; `android.rs` is still a large UI/controller source file.

## Legacy Android fallback (preserved, not yet retired)

The old `app/` project still contains the Kotlin/Jetpack Compose UI, the legacy JNI engine adapter, lifecycle and original SurfaceView/Bitmap presenter. The new NativeActivity app also retains a narrow Java/JNI shim for Android's system image picker; brush, document, layer, history and canvas-rendering operations run directly through Rust. The legacy project remains a fallback while Pure Rust parity and device acceptance are completed. A legacy-only feature is not considered ported until an equivalent Pure Rust path is connected to the shared engine and covered by meaningful tests.

## Raster engine invariants

- Sparse 256 × 256 RGBA8 premultiplied-alpha tiles; empty canvas regions allocate no tile payload.
- Rust brush sampling/resampling, pressure interpolation, high-precision sparse u16 stroke coverage and commit-on-release compositing.
- Copy-on-write tile snapshots for cancellation, Undo and Redo.
- Raster layer metadata and pixel stores remain owned by the Rust document model.
- Shared logical memory budgets: 512 MiB unique tile payloads; 128 MiB aggregate active-stroke reservations; 64 MiB per stroke; 256 MiB default Undo/Redo history; 64 MiB RGBA8 CPU presentation frame.
- These limits are not a process-RSS cap: allocator/map overhead, temporary objects, render workspace and platform allocations are not all included.

## Offline and reproducible builds

The installed application must not request `android.permission.INTERNET` and must not contain runtime networking clients. The Pure Rust NativeActivity frontend does not require AndroidX Maven AARs; Cargo dependencies are pinned in `Cargo.lock` and built with `--locked`. Build-time dependency retrieval is separate from runtime permissions.

The Pure Rust Android workflow is `.github/workflows/pure-rust-android.yml`. It validates the committed Cargo lockfile, fetches Android target dependencies, runs Rust formatting/tests/Clippy and Python policy tests, checks Android targets, runs cargo-deny, builds a NativeActivity APK with 16 KiB page-size configuration, checks the merged manifest/ELF segments and verifies APK zip alignment. A successful host test alone is not an installable APK or physical-device acceptance.

The legacy Android fallback is checked separately by `.github/workflows/android.yml`. Its Gradle, JNI export, R8 and instrumentation checks remain relevant until legacy retirement is approved by all acceptance gates.

### Pure Rust local checks

With Rust 1.99.1, Android SDK platform `android-37.0`, Build Tools 36.0.0 and NDK 28.2.13676358 installed:

```bash
cargo metadata --locked --format-version 1
cargo fetch --locked --target aarch64-linux-android
cargo fmt --package dzp-ui-egui -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
python3 -m unittest discover -s scripts/tests -v
cargo check --package dzp-ui-egui --target aarch64-linux-android --locked
cargo check --package dzp-ui-egui --target x86_64-linux-android --locked
python3 scripts/check_lock_policy.py --target aarch64-linux-android
python3 scripts/check_lock_policy.py --target x86_64-linux-android
cargo deny check bans licenses sources
cargo install cargo-rapk --version 0.24.0 --locked
CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build --package dzp-ui-egui --target aarch64-linux-android
```

The legacy build can still be checked independently:

```bash
python3 scripts/check_project_consistency.py --strict
python3 scripts/check_jni_symbols.py
python3 scripts/check_lock_policy.py --target aarch64-linux-android
./gradlew :app:testDebugUnitTest :app:assembleDebug
```

The legacy commands are fallback checks; they do not validate the Pure Rust APK. See [docs/CI.md](docs/CI.md), [docs/VERSIONS.md](docs/VERSIONS.md), [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md).
