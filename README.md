# DZP — Dzek Wolf Paint

DZP is an offline Android raster-painting application. Its active migration target is a Pure Rust UI built with egui/eframe, winit, Android NativeActivity and the Glow OpenGL ES renderer.

The repository is in a **staged migration**. The Pure Rust application crate `crates/dzp-ui-egui` is connected directly to the shared Rust raster engine and includes app-private RPX projects, crash-recovery autosaves, a multi-document gallery, drawing tools, brush settings, layer controls, dirty-rectangle CPU/GLES presentation, Android image import/transform/transactional Apply, SAF RPX Open/Save As and flattened PNG/JPEG/lossless-WebP export. The legacy Kotlin/Jetpack Compose/Gradle/JNI application remains a fallback until stylus/input parity, complete export parity, packaging/CI and physical-device acceptance are complete.

See [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) for the detailed migration state and retirement gates, and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md) for the feature-by-feature port matrix. The remaining source/CI dependencies are inventoried in [docs/PURE_RUST_RETIREMENT_AUDIT.md](docs/PURE_RUST_RETIREMENT_AUDIT.md).

## Pure Rust status

Reviewed source: `main` at `6ea21d3f8a5d9f0c78c6ab66979d365519c560bd` (2026-12-08, after One-Euro input stabilisation, canvas pointer ownership, JPEG/WebP SAF export and WAL recovery integration tests). Current CI status must be checked against the exact head.

| Area | Pure Rust status |
|---|---|
| Android entry | `dzp-ui-egui`, eframe/egui, winit, Android NativeActivity and Glow; idle `ControlFlow::Wait` |
| Raster engine | Reuses `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session`; no duplicate UI pixel model |
| Canvas/presentation | Brush and eraser, Undo/Redo, viewport navigation; retained GLES texture and CPU compositor both update only the accumulated dirty rectangle; GLES uses `glTexSubImage2D` |
| Gallery | Durable local `.rpx` project list plus in-memory open-document sessions; create/list/select/close, custom canvas name/dimensions, lazy visible-row thumbnails and 32-entry texture cache |
| Layers | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock |
| Brushes | Five parameter profiles, size/hardness/opacity/flow/colour controls, Brush/Eraser mode |
| Image import | NativeActivity SAF picker, bounded 64 MiB RGBA8 decode, transform preview, corner/move and two-touch transforms, Cancel and transactional Apply to a new raster layer as one Undo/Redo action |
| Input | Finger-drawing toggle, egui touch force when supplied, One-Euro pointer stabilisation, NativeActivity system-bar/cutout/IME insets with a safe-area-aware egui layout and window-space pointer coordinates, historical/current MotionEvent tool metadata, stylus pressure/tilt/buttons, ambiguous-gesture palm classification, two-touch pan/zoom/rotation and focus-loss cancellation; physical Android 15 hardware verification remains pending |
| Persistence | Versioned `.rpx` v1 ZIP32 archive, manifest/tile CRC validation, atomic save/open, debounced full-RPX checkpoints, append-only `DZPWAL01` transaction journal with checkpoint fingerprint/sequence/CRC, torn-tail truncation and corrupt-record fallback; startup recovers the latest valid state |
| Memory | 512 MiB unique tile payload, 128 MiB shared active-stroke reservations, 64 MiB per stroke, 256 MiB shared default Undo/Redo history and 64 MiB CPU presentation frame; these are logical category limits, not a total RSS cap |

### Still incomplete or not accepted

- Physical Android 15 verification of the actual digitizer's `ToolType`, pressure/tilt/buttons, palm-filter accuracy, and broader pointer-priority/multitouch edge cases.
- R/C/S phase timing HUD and full render/presentation memory diagnostics.
- Physical Android 15 acceptance and measured sustained drawing/stylus results.
- Further UI module separation; `android.rs` is still a large UI/controller source file.
- NativeActivity now mirrors Android MotionEvent tool type, historical coordinates, pressure, tilt, orientation and button state into a bounded Rust input queue; Rust routes pen samples and suppresses finger strokes during pen hover/contact plus a 450 ms cooldown. Physical-device verification of tool mapping, pressure accuracy and palm rejection on Android 15 remains outstanding; tilt-sensitive brush geometry is not yet implemented. RPX SAF Open/Save As and flattened PNG/JPEG/lossless-WebP exports are connected through NativeActivity; WAL recovery is implemented and covered by host integration tests.

## Legacy Android fallback (preserved, not yet retired)

The old `app/` project still contains the Kotlin/Jetpack Compose UI, the legacy JNI engine adapter, lifecycle and original SurfaceView/Bitmap presenter. It remains a working fallback while Pure Rust parity and device acceptance are completed. A legacy-only feature is not considered ported until an equivalent Pure Rust path is connected to the shared engine and covered by meaningful tests.

## Raster engine invariants

- Sparse 256 × 256 RGBA8 premultiplied-alpha tiles; empty canvas regions allocate no tile payload.
- Rust brush sampling/resampling, pressure interpolation, high-precision sparse u16 stroke coverage and commit-on-release compositing.
- Copy-on-write tile snapshots for cancellation, Undo and Redo.
- Raster layer metadata and pixel stores remain owned by the Rust document model.
- Shared logical memory budgets: 512 MiB unique tile payloads; 128 MiB aggregate active-stroke reservations; 64 MiB per stroke; 256 MiB default Undo/Redo history; 64 MiB RGBA8 CPU presentation frame.
- These limits are not a process-RSS cap: allocator/map overhead, temporary objects, render workspace and platform allocations are not all included.

## Offline and reproducible builds

The installed application must not request `android.permission.INTERNET` and must not contain runtime networking clients. The Pure Rust NativeActivity frontend does not require AndroidX Maven AARs; Cargo dependencies are pinned in `Cargo.lock` and built with `--locked`. Build-time dependency retrieval is separate from runtime permissions.

The Pure Rust Android workflow is `.github/workflows/pure-rust-android.yml`. It validates the committed Cargo lockfile, fetches Android target dependencies, runs Rust formatting/tests/Clippy and Python policy tests, checks Android targets, runs cargo-deny, builds a size-optimized and symbol-stripped ARM64 release APK with 16 KiB page-size configuration, enforces a 48 MiB size ceiling and ARM64-only packaging, and verifies the manifest, ELF segments and APK zip alignment. A separate x86_64 release APK is used for the API 35 emulator launch/tap/background-resume smoke test. The NativeActivity adapter applies Android 15 system-bar, cutout and IME insets to the content container; egui lays out controls inside AndroidApp's content rectangle while mirrored pointer samples remain in full-window physical-pixel coordinates. Insets changes request a repaint. A successful CI smoke test is not a substitute for physical-device stylus and lifecycle acceptance.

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
cargo install cargo-rapk --version 0.25.1 --locked
CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build --package dzp-ui-egui --target aarch64-linux-android --release
```

The legacy build can still be checked independently:

```bash
python3 scripts/check_project_consistency.py --strict
python3 scripts/check_jni_symbols.py
python3 scripts/check_lock_policy.py --target aarch64-linux-android
./gradlew :app:testDebugUnitTest :app:assembleDebug
```

The legacy commands are fallback checks; they do not validate the Pure Rust APK. See [docs/CI.md](docs/CI.md), [docs/VERSIONS.md](docs/VERSIONS.md), [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md).
