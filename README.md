# DZP — Dzek Wolf Paint

DZP is an offline Android raster-painting application. The only supported Android APK build is the Pure Rust application in `crates/dzp-ui-egui`, using egui/eframe, winit, Android NativeActivity and the Glow OpenGL ES renderer.

The Pure Rust application crate `crates/dzp-ui-egui` is connected directly to the shared Rust raster engine and includes app-private RPX projects, crash-recovery autosaves, a multi-document gallery, drawing tools, brush settings, layer controls, dirty-rectangle CPU/GLES presentation, Android image import/transform/transactional Apply, SAF RPX Open/Save As and flattened PNG/JPEG/lossless-WebP export. The Kotlin/Compose app, Gradle project, legacy `core-ffi` bridge and Python `scripts/` tooling have been removed from this migration branch. One Java NativeActivity adapter remains for Android SAF callbacks, MotionEvent metadata and window insets; replacing that final platform adapter is still required before claiming zero Java source.

See [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) for the detailed migration state and retirement gates, and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md) for the feature-by-feature port matrix. The remaining source/CI dependencies are inventoried in [docs/PURE_RUST_RETIREMENT_AUDIT.md](docs/PURE_RUST_RETIREMENT_AUDIT.md).

## Pure Rust status

Reviewed source: `main` at `ec07779c9b459a73e09412896a453cd3f2f996a7` (2026-12-09, after fallible raster/stroke allocation, zoom-aware stroke resampling, 64 brush recipes, HSV field caching, multi-stylus pointer-capture protection and history-budget warnings). The audited main SHA passed the complete `Pure Rust Android APK` workflow in run #742; this PR's exact head still requires its own green run before merge.

| Area | Pure Rust status |
|---|---|
| Android entry | `dzp-ui-egui`, eframe/egui, winit, Android NativeActivity and Glow; idle `ControlFlow::Wait` |
| Raster engine | Reuses `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session`; no duplicate UI pixel model |
| Canvas/presentation | Brush and eraser, Undo/Redo, viewport navigation; retained GLES texture and CPU compositor both update only the accumulated dirty rectangle; GLES uses `glTexSubImage2D` |
| Gallery | Durable local `.rpx` project list plus in-memory open-document sessions; create/list/select/close, custom canvas name/dimensions, lazy visible-row thumbnails and 32-entry texture cache |
| Layers | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock |
| Brushes | 64 built-in recipes in eight categories, nine procedural tip families, editable pressure curves, opt-in stylus tilt shaping, production Smudge colour sampling, editable size/hardness/opacity/flow/colour controls, Brush/Eraser mode |
| Image import | NativeActivity SAF picker, bounded 64 MiB RGBA8 decode, transform preview, corner/move and two-touch transforms, Cancel and transactional Apply to a new raster layer as one Undo/Redo action |
| Input | Finger-drawing toggle, egui touch force when supplied, One-Euro pointer stabilisation, NativeActivity system-bar/cutout/IME insets with a safe-area-aware egui layout and window-space pointer coordinates, historical/current MotionEvent tool metadata, stylus pressure/tilt/buttons, ambiguous-gesture palm classification, two-touch pan/zoom/rotation and focus-loss cancellation; physical Android 15 hardware verification remains pending |
| Persistence | Versioned `.rpx` v1 ZIP32 archive, manifest/tile CRC validation, atomic save/open, debounced full-RPX checkpoints, append-only `DZPWAL01` transaction journal with checkpoint fingerprint/sequence/CRC, torn-tail truncation and corrupt-record fallback; startup recovers the latest valid state |
| Memory | 512 MiB unique tile payload, 128 MiB shared active-stroke reservations, 64 MiB per stroke, 256 MiB shared default Undo/Redo history and 64 MiB CPU presentation frame; these are logical category limits, not a total RSS cap |

### Still incomplete or not accepted

- Physical Android 15 verification of the actual digitizer's `ToolType`, pressure/tilt/buttons, palm-filter accuracy, and broader pointer-priority/multitouch edge cases.
- R/C/S phase timing HUD and full render/presentation memory diagnostics.
- Physical Android 15 acceptance and measured sustained drawing/stylus results.
- Further UI module separation; `android.rs` is still a large UI/controller source file.
- NativeActivity mirrors Android MotionEvent tool type, historical coordinates, pressure, tilt, orientation and button state into a bounded Rust input queue. The Stage 4 implementation routes native axes through the active Rust stroke and offers opt-in tilt-shaped brush footprints; stylus-first pointer suppression/cooldown remains in place. Physical-device verification of tool mapping, pressure accuracy, palm rejection, tilt response and latency on Android 15 is still outstanding. SAF RPX import and raster/project export now transfer bytes in Rust through detached provider file descriptors; Java remains for Activity-result, image decode, MotionEvent and inset callbacks. WAL recovery is implemented and covered by host integration tests.

## Build source of truth

`.github/workflows/pure-rust-android.yml` is the single Android build workflow. It produces one distributable ARM64 Pure Rust APK; it does not build a Gradle APK or a second x86_64 APK. The legacy Android source tree is not an APK build target. The only remaining non-Rust source file is the NativeActivity platform adapter under `crates/dzp-ui-egui/android/java/`; it is not a second app or build target. The remaining Java-to-Rust platform migration is still open.

## Raster engine invariants

- Sparse 256 × 256 RGBA8 premultiplied-alpha tiles; empty canvas regions allocate no tile payload.
- Rust brush sampling/resampling, pressure interpolation, high-precision sparse u16 stroke coverage and commit-on-release compositing.
- Copy-on-write tile snapshots for cancellation, Undo and Redo.
- Raster layer metadata and pixel stores remain owned by the Rust document model.
- Shared logical memory budgets: 512 MiB unique tile payloads; 128 MiB aggregate active-stroke reservations; 64 MiB per stroke; 256 MiB default Undo/Redo history; 64 MiB RGBA8 CPU presentation frame.
- These limits are not a process-RSS cap: allocator/map overhead, temporary objects, render workspace and platform allocations are not all included.

## Offline and reproducible builds

The installed application must not request `android.permission.INTERNET` and must not contain runtime networking clients. The Pure Rust NativeActivity frontend does not require AndroidX Maven AARs; Cargo dependencies are pinned in `Cargo.lock` and built with `--locked`. Build-time dependency retrieval is separate from runtime permissions.

The single Pure Rust Android workflow is `.github/workflows/pure-rust-android.yml`. It validates the committed Cargo lockfile, fetches ARM64 Android dependencies, runs Rust formatting/tests/Clippy, the Rust `cargo xtask` offline and APK validators, checks the ARM64 Android target, runs cargo-deny, builds one size-optimized and symbol-stripped ARM64 release APK with 16 KiB page-size configuration, enforces a 48 MiB size ceiling and ARM64-only packaging, and verifies the manifest, ELF segments and APK zip alignment. The NativeActivity adapter applies Android 15 system-bar, cutout and IME insets to the content container; egui lays out controls inside AndroidApp's content rectangle while mirrored pointer samples remain in full-window physical-pixel coordinates. Insets changes request a repaint. A successful CI smoke test is not a substitute for physical-device stylus and lifecycle acceptance.


### Pure Rust local checks

With Rust 1.99.1, Android SDK platform `android-37.0`, Build Tools 36.0.0 and NDK 28.2.13676358 installed:

```bash
cargo metadata --locked --format-version 1
cargo fetch --locked --target aarch64-linux-android
cargo fmt --package dzp-ui-egui -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo check --package dzp-ui-egui --target aarch64-linux-android --locked
cargo xtask check-offline
cargo deny check bans licenses sources
cargo install cargo-rapk --version 0.25.1 --locked
CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build --package dzp-ui-egui --target aarch64-linux-android --release
```

See [docs/CI.md](docs/CI.md), [docs/VERSIONS.md](docs/VERSIONS.md), [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md).
