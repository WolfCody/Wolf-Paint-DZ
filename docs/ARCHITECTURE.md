# Wolf Paint DZ — architecture (Pure Rust Android migration)

**Audited main:** a726ab1a3a75ea1cc80d14c028db5c499584e71a (2026-12-08, after PR #247).  
**Target:** one Rust-owned editor UI built with egui/eframe + winit + Android GameActivity, using the existing Rust raster engine.  
**Migration state:** the Pure Rust application crate and APK workflow already exist. The legacy Kotlin/Compose application is retained as a fallback until feature, CI, packaging and physical-device acceptance gates pass.

This file describes the implementation currently in the repository. It does not treat a feature in the legacy app as a completed Pure Rust port.

## Architecture boundaries

1. **Document truth stays in Rust.** core-model owns documents, layer metadata, handles and the Engine. core-raster owns sparse tile storage. core-brush owns brush/stroke rasterization. core-history owns bounded Undo/Redo snapshots. core-render owns CPU composition, viewport geometry, projective transforms and bounded image-import sources.
2. **The UI does not own a second pixel model.** The egui application calls EditorRuntime, which connects the active document and DrawingSession directly to the core crates. The canvas is presented from the core compositor's RGBA8 output.
3. **CPU composition is the correctness reference.** The current Android presenter uses eframe's Glow/OpenGL ES renderer and a retained native GL texture. Dirty regions are uploaded with glTexSubImage2D; a dirty frame still requires CPU viewport composition. This is not incremental tile-local CPU composition.
4. **Platform APIs stay outside the raster core.** Android entry/lifecycle is hosted by winit + android-activity's GameActivity integration. The current image picker is isolated under the UI crate's Android platform module and Android GameActivity subclass.
5. **The legacy bridge is a fallback, not the new drawing path.** core-ffi and its JNI adapter remain for the old app/ project. They are not used to submit brush strokes or render the Pure Rust canvas.

## Workspace and crate responsibilities

| Crate | Responsibility |
|---|---|
| core-raster | Sparse 256 × 256 RGBA8 premultiplied-alpha tiles, tile coordinates, allocation leases and copy-on-write tile storage |
| core-model | Canvas/document model, layer metadata, Engine, generational handles and typed errors |
| core-brush | Brush profiles, dabs, pressure resampling and active-stroke coverage |
| core-history | Tile snapshots and bounded Undo/Redo history, including created-layer history entries |
| core-render | CPU compositor, viewport conversion, projective transform and bounded image-import sampling |
| core-session | Platform-independent DrawingSession, per-document edit state and shared active-stroke/history budgets |
| dzp-ui-egui | Pure Rust UI shell, EditorRuntime, Android entry point, GLES presentation and Android picker integration |
| core-ffi | Legacy compatibility adapter for the Kotlin/Compose application; keep until the retirement gates pass |

The intended dependency direction is from the UI/runtime toward the platform-independent core. Android, egui, JNI and window-system dependencies must not leak into core-model, core-raster, core-brush, core-history, core-render or core-session.

## Current Pure Rust crate layout

The new application crate already exists; do not create a duplicate dzp-app crate.

    crates/
      core-raster/
      core-model/
      core-brush/
      core-history/
      core-render/
      core-session/
      core-ffi/                 # legacy fallback only
      dzp-ui-egui/
        Cargo.toml
        android/
          java/com/dzekiwolf/wolfpaintdz/
            WolfPaintGameActivity.java
          res/drawable-nodpi/
            ic_launcher_wolf.webp
        src/
          lib.rs
          runtime.rs
          android.rs
          android/
            image_picker.rs

The Android UI implementation is currently concentrated in src/android.rs; runtime.rs is platform-independent. A future maintainability refactor can split the large Android module into app, screens/{welcome,gallery,editor}, editor/{canvas,input,brush_panel,layers_panel,image_import} and platform/android/image_picker. That is an internal code-organization proposal, not a claim that those files already exist; avoid mixing a large file move with behavioral migration work.

## Android entry and UI lifecycle

The current entry point is android_main(AndroidApp) in crates/dzp-ui-egui/src/android.rs:

- winit creates an Android event loop with the supplied AndroidApp.
- eframe uses Renderer::Glow and its Android GameActivity support.
- The event loop uses ControlFlow::Wait while idle.
- Android package metadata selects com.dzekiwolf.wolfpaintdz.WolfPaintGameActivity, which extends AndroidX GameActivity 4.4.2.
- The app's UI, document interactions and canvas renderer are Rust/egui. The project-owned Java subclass exists to invoke Android's ACTION_OPEN_DOCUMENT picker; it is not a Kotlin/Compose UI.

The current entry point initializes logging and obtains an app-private work directory. A persistent project format and recovery store have not yet been implemented, so the in-memory gallery must not be described as durable storage.

## Editor data and rendering path

    Android GameActivity / winit
              |
              v
           eframe
              |
              v
           egui::App
              |
              v
         EditorRuntime
           /       \\
          v         v
    Engine + Document   DrawingSession
          \\         /
           v       v
       core-model / core-session
                 |
                 v
    core-raster + core-brush + core-history
                 |
                 v
             core-render
                 |
          CPU RGBA8 frame
                 |
                 v
       retained Glow GLES texture
          (dirty-rect uploads)
                 |
                 v
             egui canvas

The simplified graph above shows ownership and direction, not a separate copy of document pixels in the UI. The Rust runtime directly handles:

- sparse documents and per-document in-memory sessions;
- Brush/Eraser strokes, Undo/Redo and viewport changes;
- five built-in brush parameter profiles and editable size, hardness, opacity, flow and colour;
- runtime-backed layer add/remove/select/rename/reorder/visibility/opacity/lock;
- Welcome → Gallery → Editor navigation, in-memory multi-document lifecycle and virtualized lazy thumbnails;
- a bounded reusable RGBA8 editor presentation frame and dirty-rectangle GPU uploads.

Current logical memory limits are separate accounting categories, not a total process-RSS guarantee:

| Category | Limit |
|---|---:|
| Unique Engine tile payloads | 512 MiB |
| Shared active-stroke reservations | 128 MiB |
| One active stroke | 64 MiB |
| Shared default Undo/Redo history | 256 MiB |
| CPU editor presentation frame | 64 MiB |
| Decoded image-import source | 64 MiB |

The CPU compositor still recomputes the affected viewport for a dirty frame; only the upload to the retained GL texture is partial. Do not describe this as a wgpu renderer or as incremental CPU tile composition.

## Input and image import

egui receives pointer and touch input. When a touch event provides force, the current input route forwards it as pressure; otherwise it falls back to 1.0. Two-contact gestures support canvas pan/zoom/rotation and cancel a live stroke when the second contact is recognized. In image-preview mode they transform the preview quadrilateral; single-pointer drags move the image or adjust a perspective corner.

The Pure Rust UI does **not** yet have verified Android ToolType::STYLUS classification, hardware pressure/tilt/button support, robust palm rejection or complete panel-priority handling. Emulator/source-level gesture support is not physical-device acceptance.

The current local-image import pipeline is:

1. Rust asks the GameActivity subclass to launch Android ACTION_OPEN_DOCUMENT for image/*.
2. Java decodes on a worker thread after bounds/dimension/64 MiB validation, then passes a top-down straight-alpha RGBA8 direct ByteBuffer.
3. A narrow JNI callback in android/image_picker.rs validates the direct buffer and copies it once into a bounded Rust-owned source buffer.
4. DrawingSession owns the temporary projective preview; the egui canvas displays it through the Rust compositor.
5. Move, two-finger scale/rotate and perspective-corner editing update the Rust-owned transform.
6. Apply writes the result into a new sparse raster layer as one history operation; Cancel drops the preview without changing the document.

This picker currently has a small Java + JNI platform callback. That is distinct from the retired-from-new-drawing-path legacy command bridge, but it means the repository is not yet literally free of project-owned Java/JNI code.

## Cargo and Android build configuration

The root Cargo.toml already registers the Pure Rust application as a workspace member and centralizes the shared core/UI dependencies. The relevant current configuration is:

    [workspace]
    resolver = "3"
    members = [
      "crates/core-model",
      "crates/core-raster",
      "crates/core-brush",
      "crates/core-history",
      "crates/core-render",
      "crates/core-session",
      "crates/core-ffi",       # retained for the legacy app fallback
      "crates/dzp-ui-egui",
    ]

    [workspace.package]
    version = "0.1.0"
    edition = "2024"
    rust-version = "1.95"
    publish = false

    [workspace.dependencies]
    core-model   = { path = "crates/core-model" }
    core-raster  = { path = "crates/core-raster" }
    core-brush   = { path = "crates/core-brush" }
    core-history = { path = "crates/core-history" }
    core-render  = { path = "crates/core-render" }
    core-session = { path = "crates/core-session" }
    # jni = 0.21.1 stays for the legacy core-ffi adapter.
    jni = "0.21.1"
    log = "0.4"
    android_logger = "0.15"

    eframe = { version = "=0.38.0", default-features = false, features = ["default_fonts", "glow"] }
    winit = { version = "=0.30.13", default-features = false }

The current crates/dzp-ui-egui/Cargo.toml adds the Android-specific features and metadata:

    [package]
    name = "dzp-ui-egui"
    description = "Pure Rust Android UI shell for DZP, built with egui/eframe"
    version.workspace = true
    edition.workspace = true
    rust-version = "1.95"
    publish.workspace = true

    [dependencies]
    core-brush.workspace = true
    core-model.workspace = true
    core-session.workspace = true

    [lib]
    name = "main"
    crate-type = ["cdylib", "rlib"]

    [target.'cfg(target_os = "android")'.dependencies]
    android_logger.workspace = true
    eframe = { version = "=0.38.0", default-features = false, features = [
        "default_fonts", "glow", "android-game-activity",
    ] }
    log.workspace = true
    jni = { version = "=0.22.4", default-features = false }
    winit = { version = "=0.30.13", default-features = false, features = [
        "android-game-activity",
    ] }

    [package.metadata.android]
    java_sources = "android/java"
    package = "com.dzekiwolf.wolfpaintdz"
    build_targets = ["aarch64-linux-android", "x86_64-linux-android"]
    resources = "android/res"
    android_libs = "androidx.games:games-activity:4.4.2"

    [package.metadata.android.sdk]
    min_sdk_version = 26
    target_sdk_version = 37

    [package.metadata.android.application]
    label = "DZP — Dzek Wolf Paint"
    icon = "@drawable/ic_launcher_wolf"

    [[package.metadata.android.application.activity]]
    name = "com.dzekiwolf.wolfpaintdz.WolfPaintGameActivity"
    exported = true
    config_changes = "orientation|keyboardHidden|screenSize|screenLayout|uiMode"
    launch_mode = "singleTop"

    [[package.metadata.android.application.activity.meta_data]]
    name = "android.app.lib_name"
    value = "main"

The root jni = "0.21.1" and the Pure Rust crate's target-specific jni = "=0.22.4" are intentionally not collapsed into one dependency while the legacy and new Android adapters coexist. They serve different source adapters and API versions.

## Offline, reproducible and 16 KiB policies

- Cargo.lock is committed. CI runs lock-aware metadata/fetch/check/test/lint and supply-chain validation with --locked.
- The shipped app must not declare android.permission.INTERNET and must not include a runtime network client. A build-time Maven fetch for the pinned AndroidX GameActivity AAR is build tooling, not runtime networking.
- .cargo/config.toml sets -C link-arg=-Wl,-z,max-page-size=16384 for aarch64-linux-android, x86_64-linux-android and armv7-linux-androideabi.
- .github/workflows/pure-rust-android.yml pins the Rust toolchain, Android SDK/NDK, cargo-rapk and cargo-deny. It checks Rust formatting/tests/Clippy, Android target compilation, dependency policy and the APK.
- scripts/verify-apk-permissions.sh checks the packaged manifest. scripts/check_pure_rust_apk.py checks the native ELF PT_LOAD alignment. CI also runs zipalign -c -P 16 over the APK.

The pinned cargo-rapk 0.24.0 build subcommand does not accept --locked; the workflow validates the committed lockfile and fetches the target dependencies with --locked before invoking the pinned APK builder.

Representative commands:

    cargo metadata --locked --format-version 1
    cargo fetch --locked --target aarch64-linux-android
    cargo test --locked --workspace
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo check --package dzp-ui-egui --target aarch64-linux-android --locked
    cargo check --package dzp-ui-egui --target x86_64-linux-android --locked
    cargo rapk build --package dzp-ui-egui --target aarch64-linux-android

## Remaining acceptance gates

The Pure Rust application is an active implementation, not yet an accepted replacement for the old app. Keep app/, Gradle, core-ffi, JNI legacy symbols and the legacy workflow until all of the following are proven on the exact cleanup candidate:

1. Android stylus ToolType classification, device pressure/tilt/buttons, palm rejection and pointer/panel conflict handling.
2. Lifecycle/rotation/resume/soft-keyboard and sustained drawing acceptance on emulator and the owner's Android 15 device.
3. Durable .rpx save/open, autosave/recovery and flattened export, with transactional failure handling.
4. Pure Rust host tests, strict Clippy, Python policy tests, cargo-deny, Android target builds and the actual APK workflow passing.
5. APK manifest without INTERNET, all native ELF LOAD segments aligned to 16 KiB, and APK zip alignment verified.
6. A feature-by-feature audit proving the Pure Rust UI uses the shared Rust engine and does not lose required functionality.

Legacy retirement belongs in a separate PR only after these gates. Never weaken a legacy-only check to make a transition workflow green, and never treat an in-memory gallery as persistent project storage.
