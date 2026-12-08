# DZP — Dzek Wolf Paint

DZP is an offline Android raster-painting application. Its active migration target is a Pure Rust UI built with egui/eframe, winit, Android NativeActivity and the Glow OpenGL ES renderer.

The repository is in a **staged migration**. The Pure Rust application crate `crates/dzp-ui-egui` is connected directly to the shared Rust raster engine and includes persistent local `.rpx` projects, crash-recovery autosaves, a multi-document gallery, drawing tools, brush settings, layer controls, dirty-rectangle CPU/GLES presentation and the Android image-import/transform/transactional Apply flow. The Kotlin/Jetpack Compose/Gradle/JNI application remains as a fallback until input parity, packaging, CI and physical-device acceptance are complete.

See [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) for the detailed migration state and retirement gates, and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md) for the feature-by-feature port matrix.

## Pure Rust status

Reviewed source: PR #264 head `6648014a4abcbb2485c79a0cce0cc75c5d60b874` on `main` `eb9638262b3d84c42f2cbc724bae7adb5e49fe74`; PR #264 validation remains required before the persistence integration is accepted.

| Area | Pure Rust status |
|---|---|
| Android entry | `dzp-ui-egui`, eframe/egui, winit, Android NativeActivity and Glow; idle `ControlFlow::Wait` |
| Raster engine | Reuses `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session`; no duplicate UI pixel model |
| Canvas/presentation | Brush and eraser, Undo/Redo, viewport navigation; retained GLES texture and CPU compositor both update only the accumulated dirty rectangle; GLES uses `glTexSubImage2D` |
| Gallery | Durable local `.rpx` project list plus in-memory open-document sessions; create/list/select/close, custom canvas name/dimensions, lazy visible-row thumbnails and 32-entry texture cache |
| Layers | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock |
| Brushes | Five parameter profiles, size/hardness/opacity/flow/colour controls, Brush/Eraser mode |
| Image import | NativeActivity SAF picker, bounded 64 MiB RGBA8 decode, transform preview, corner/move and two-touch transforms, Cancel and transactional Apply to a new raster layer as one Undo/Redo action |
| Input | Finger-drawing toggle, egui touch force when supplied, basic two-touch pan/zoom/rotation and cancel on recognised second contact |
| Persistence | Versioned `.rpx` v1 project archive, validated ZIP32 stored entries, manifest/tile CRC checks, atomic save/open, debounced autosave and startup recovery from the newest valid local snapshot |\n| Memory | 512 MiB unique tile payload, 128 MiB shared active-stroke reservations, 64 MiB per stroke, 256 MiB shared default Undo/Redo history and 64 MiB CPU presentation frame; these are logical category limits, not a total RSS cap |

### Still incomplete or not accepted

- Durable `.rpx` save/reopen, autosave, crash recovery and persistent gallery storage. Current open documents exist only in memory and are lost when the process terminates.
- Android `ToolType::Stylus` classification, verified hardware pressure/tilt/buttons and palm rejection; broader pointer-priority and multitouch edge-case handling.
- R/C/S phase timing HUD and full render/presentation memory diagnostics.
- Incremental tile-local CPU compositing. Dirty rectangles currently constrain GPU upload size, not CPU compositor work.
- Physical Android 15 acceptance and measured sustained drawing/stylus results.
- Further UI module separation; `android.rs` is still a large UI/controller source file.\n- SAF export to a user-selected external destination and flattened PNG/JPEG/WebP export; current `.rpx` Save UI writes to app-private project storage.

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
