# DZP — Dzek Wolf Paint

DZP is an offline Android raster-painting application. The long-term target is a Pure Rust UI built with egui/eframe, winit, Android GameActivity and the glow OpenGL ES renderer.

The repository is in a **staged migration**. The Pure Rust editor is connected to the shared Rust raster engine and includes a Welcome screen, an in-memory multi-document gallery, basic painting, brush settings, layer controls and partial GL texture uploads. The existing Kotlin/Jetpack Compose/Gradle/JNI application remains in the repository as a compatibility fallback until the Pure Rust replacement passes feature, CI, packaging and physical-device acceptance.

See [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) for the owner-approved retirement policy and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md) for the feature-by-feature port matrix.

## Pure Rust status on main

Reviewed source: `f3b7777b4aa1b8a6f7bc95e6c55767e0c8bbcd65` (PR #240 merge; CI-only correction, feature status unchanged).

| Area | Pure Rust status |
|---|---|
| Android entry | `dzp-ui-egui` with egui/eframe, winit, GameActivity and glow; idle `ControlFlow::Wait` |
| Raster engine | Reuses `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session` |
| Canvas | Starter sparse document/layer; brush/eraser; Undo/Redo; basic viewport navigation |
| GPU presentation | Retained GL texture with dirty-rectangle `glTexSubImage2D`; CPU compositor still renders a full viewport for each dirty frame |
| Gallery | Welcome → in-memory multi-document Gallery → Editor; visible-row thumbnails; bounded 32-entry texture cache; Open/Close |
| Layers | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock |
| Brushes | Five parameter profiles, size/hardness/opacity/flow/colour controls, Brush/Eraser mode |
| Input | Finger-drawing toggle, egui touch force when supplied, two-touch pan/zoom/rotation, cancellation on recognised second contact |
| Memory | 512 MiB tile payload, 128 MiB shared active-stroke reservations, 64 MiB per stroke, 256 MiB shared default Undo/Redo history, 64 MiB CPU presentation-frame cap; these are logical budgets, not a total RSS limit |

### Still missing from the Pure Rust UI

- Android `ToolType::Stylus` classification, verified hardware pressure/tilt/buttons and robust palm rejection.
- Panel-priority routing for every Android pointer/tool event and broader multitouch conflict coverage.
- R/C/S phase timing HUD and complete reporting of render/presentation memory.
- System image picker in the egui app, bounded decode/preview wiring, transform editing and transactional Apply to one layer/one Undo entry. The Rust image-import/session API does not by itself complete this UI flow.
- Native `.rpx` save/reopen, autosave, crash recovery and durable gallery storage. Current documents are lost when the app process terminates.
- Custom document dimensions/name; current new-canvas action creates a 2048×2048 starter document.
- Incremental CPU tile compositing. Dirty rectangles currently reduce GPU transfer size, not CPU compositor work.
- Physical Android 15 acceptance and measured stylus/performance results.

## Legacy Android fallback (preserved, not yet retired)

The old `app/` project still contains Kotlin/Jetpack Compose UI, Android lifecycle and SAF integration, the JNI bridge and the original `SurfaceView`/Bitmap presenter. It retains legacy editor functions such as the old stylus-input path, five parameter presets, image picker and transform preview, editor chrome/settings and R/C/S diagnostics. Some of these capabilities have not yet been ported to the egui UI.

A feature that still exists in Kotlin/Compose is **preserved in the fallback**, not automatically considered ported to Pure Rust. The legacy fallback, its tests and legacy CI remain until the corresponding Pure Rust path is connected to the real engine and has meaningful regression coverage.

## Raster engine invariants

- Sparse 256 × 256 RGBA8 premultiplied-alpha tiles; empty canvas regions allocate no tile payload.
- Rust brush sampling/resampling, pressure interpolation, high-precision sparse u16 stroke coverage and commit-on-release compositing.
- Copy-on-write tile snapshots for cancellation, Undo and Redo.
- Raster layer metadata and pixel stores remain owned by the Rust document model.
- Shared logical memory budgets: 512 MiB unique tile payloads; 128 MiB aggregate active-stroke reservations; 64 MiB per stroke; 256 MiB default Undo/Redo history; 64 MiB RGBA8 CPU presentation frame.
- These limits are not a process-RSS cap: allocator/map overhead, all temporary objects, render workspace and platform allocations are not all included.

## Offline and reproducible builds

The installed application must not request `android.permission.INTERNET` and must not contain runtime networking clients. Build-time retrieval of pinned Cargo/Maven dependencies is not runtime network access.

The Pure Rust Android workflow is `.github/workflows/pure-rust-android.yml`. PR #222 enabled it on pushes to `main` and relevant Rust/build-policy changes. It validates the committed Cargo lockfile, fetches Android target dependencies, runs Rust formatting/tests/Clippy and Python policy tests, checks Android targets, runs cargo-deny, builds a GameActivity APK with 16 KiB page-size configuration, checks the merged manifest/ELF segments and verifies APK zip alignment. A successful host test alone is not an installable APK or physical-device acceptance.

The legacy Android fallback is still checked separately by `.github/workflows/android.yml`. Its Gradle, JNI export, R8 and instrumentation checks remain relevant until the legacy path is removed in a separate acceptance-gated cleanup PR.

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
python3 scripts/check_lock_policy.py --target aarch64-linux-android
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

The legacy commands are fallback checks; they do not validate the Pure Rust APK. See [docs/CI.md](docs/CI.md), [docs/VERSIONS.md](docs/VERSIONS.md), [docs/STATUS_REFRESH_2026-12-07.md](docs/STATUS_REFRESH_2026-12-07.md) and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md).
