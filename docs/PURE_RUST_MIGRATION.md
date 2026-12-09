# DZP — Pure Rust Android migration

**Audited source:** main at 264fe5de336a51809a7d5d4d6404727ef157830f (2026-12-09).  
**Exact-head Actions:** [Pure Rust Android run #48263224258](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48263224258) is running on this exact SHA. At the last audit, formatting, locked workspace tests, strict Clippy, SDK/NDK setup, ARM64 linker setup and dependency fetch had passed; ARM64 target compilation was in progress. APK packaging and 16 KiB validation had not yet completed.  
**Previous full APK candidate:** [run #969](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48259431394) passed the full release-APK gate on candidate SHA 1d562ae8; that evidence is not a substitute for exact-current-main CI.  
**Application crate:** `crates/dzp-ui-egui`  
**Android target:** `aarch64-linux-android`  
**APK pipeline:** `.github/workflows/pure-rust-android.yml`

## Current state

The Pure Rust application is the only Android application build in this branch. The legacy `app/` Kotlin/Compose project, Gradle wrapper/configuration, old `core-ffi` RustBridge crate and Python `scripts/` tooling have been removed.

The workspace contains the shared Rust raster/session crates, `dzp-ui-egui`, and the Rust `xtask` validation tool. The active pipeline builds one ARM64 release APK; it does not build a second x86_64 APK.

**One Java source remains:** `crates/dzp-ui-egui/android/java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java`. It is a narrow Android framework adapter, not a second application or fallback UI. It currently provides:
- SAF ACTION_OPEN_DOCUMENT / ACTION_CREATE_DOCUMENT launch and Activity-result delivery; it opens selected ParcelFileDescriptors and detaches their file descriptors.
- Android BitmapFactory bounds-first image decoding to bounded straight-alpha RGBA8 (the Rust JNI boundary rechecks dimensions, buffer size and the shared 64 MiB cap).
- Raw MotionEvent samples, including historical samples, pointer identity, tool type, pressure, tilt, orientation, button state and event time.
- System-bar, display-cutout and IME insets plus focus-loss notification.

**SAF byte-transfer ownership has moved to Rust:** saf_transfer.rs owns detached descriptor conversion/closure, bounded RPX staging and RPX/PNG/JPEG/WebP streaming. Java no longer copies full project/export files. PRs #604 and #610 implement and centralize this boundary.

Rust owns the editor, raster engine, project format, persistence, image transformation, export encoding, layers, brush state and application UI. The old Kotlin UI and engine JNI bridge are gone.

The remaining Java adapter cannot simply be deleted without losing working SAF result delivery and Android-specific input/inset callbacks. The current NDK NativeActivity callback surface does not provide a direct Rust callback equivalent for Activity.onActivityResult. Removing the source therefore requires either changing Activity integration or accepting a user-visible file-workflow trade-off. Keep the small Activity-result bridge until a tested replacement exists; this repository does not claim zero Java files yet.

## Active architecture

- `core-raster`: sparse tiled RGBA8 storage and tile budgets.
- `core-model`: documents, layers, RPX archive validation and recovery journal.
- `core-brush`: brush sampling, stamping, pressure interpolation, stylus guard and stroke filtering.
- `core-history`: bounded undo/redo snapshots.
- `core-render`: CPU compositor, viewport and image transform/import operations.
- `core-session`: platform-independent drawing sessions.
- `dzp-ui-egui`: egui/eframe Android application, `EditorRuntime`, NativeActivity integration and GLES presentation.
- `xtask`: Rust-native repository/offline/APK/manifest validation.

The CPU document and raster model remain authoritative. GLES textures are presentation caches only. Android-specific JNI is isolated in the UI crate; the old `core-ffi` application bridge has been removed.

## Functionality status

| Area | Current implementation |
|---|---|
| Raster drawing and eraser | Rust brush/session pipeline |
| Undo/Redo | Rust history/session |
| Layers | Add, remove, select, rename, reorder, visibility, opacity and lock |
| Brushes | 64 built-in recipes in eight categories and nine procedural tip families; size, hardness, opacity, flow, colour, pressure response and angle controls. Production stroke path includes all nine tips, with Smudge sampling source canvas colour per pixel and reserving its auxiliary buffer through stroke/engine memory budgets. |
| Gallery/documents | Multi-document gallery, local project list and thumbnails |
| Persistence | Versioned RPX save/open, atomic writes, autosave checkpoints and WAL recovery |
| Image import | SAF selection, bounded decode, transform preview and transactional Apply |
| Export | RPX, PNG, JPEG and lossless WebP via SAF |
| Touch/camera | Finger drawing control and two-touch pan/zoom/rotation |
| Stylus | Native MotionEvent samples (pressure, tilt, orientation, tool type, buttons and event timing) flow through the Android input router, EditorRuntime, DrawingSession, StrokeState and StrokeBuffer. Physical Android 15 acceptance remains pending. |
| Tilt-sensitive brush geometry | Implemented in the production dab path as opt-in oriented elliptical footprints; invalid tilt settings fall back to neutral/default dynamics. Physical digitizer calibration remains unverified. |
| Configurable pressure curves | Implemented as validated monotonic low/mid/high anchors applied before dab generation; identity response is the default and invalid curves fall back safely. Device calibration remains pending. |
| Smudge | Implemented as source-canvas colour sampling and per-pixel accumulation through the production stroke commit path, with explicit auxiliary-memory reservation and rollback coverage; it is not a wet-pigment/fluid simulation. |
| Custom texture-tip library/import | Not implemented |
| ibisPaint `.ipcfg` import | Not implemented; binary format not yet established |
| Advanced layers (merge, masks, advanced blend modes) | Not implemented |

Do not infer brush file structure from the `.ipcfg` extension or the IPCF header alone. The uploaded backup has not yet been fully decoded. Wait for the clean-settings backup and compare it with the customized backup before implementing a parser.

## Single Android build and release policy

The only distributable Android build pipeline is `.github/workflows/pure-rust-android.yml`; it produces one ARM64 APK. The workflow currently does not build an x86_64 APK or launch an Android emulator. Emulator launch is therefore a separate verification gap; a green ARM64 packaging workflow alone does not prove that the application starts on an emulator. Any restored emulator smoke must use a non-distributable x86_64 test APK and must not change the single ARM64 release artifact.

The workflow must enforce:

1. `cargo metadata --locked` and ARM64 dependency fetch.
2. `cargo fmt --all -- --check`.
3. `cargo test --locked --workspace`.
4. `cargo clippy --locked --workspace --all-targets -- -D warnings`.
5. `cargo check --package dzp-ui-egui --target aarch64-linux-android --locked`.
6. `cargo deny check bans licenses sources`.
7. Rust `cargo xtask check-offline`, `cargo xtask check-manifest` and `cargo xtask check-apk`.
8. `CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build --package dzp-ui-egui --target aarch64-linux-android --release`.
9. No `android.permission.INTERNET`, ARM64-only packaging, every native ELF `PT_LOAD` segment aligned to at least 16 KiB, APK ZIP alignment at 16 KiB and final APK no larger than 48 MiB.

The Rust `xtask check-project` gate additionally rejects all `.kt`, `.java`, `.py` files and Gradle/app/scripts paths. It is not yet enabled in CI because the final Java platform adapter remains. The Python validation directory has already been removed; dependency policy is enforced by cargo-deny and APK checks are Rust.

## Acceptance gates before calling the migration complete

- [ ] Latest exact main commit passes the complete Pure Rust Android workflow, including the ARM64 APK and 16 KiB checks.
- [ ] Add a non-distributable x86_64 Android 15 emulator launch/input smoke test (the current workflow omits it).
- [ ] ARM64 APK is produced and uploaded; measured size is at most 48 MiB.
- [ ] Final APK manifest contains no INTERNET permission and is not debuggable.
- [ ] Every native ELF load segment and ZIP native-library data offset passes 16 KiB checks.
- [ ] Install and launch on Android 15; verify drawing, lifecycle/resume, rotation, storage import/export and sustained rendering.
- [ ] Verify physical stylus pressure, tool type, eraser, buttons, tilt and palm rejection.
- [ ] Replace the Java NativeActivity adapter without losing SAF, input and inset behavior; then enable `cargo xtask check-project` and confirm zero Java/Kotlin/Python/Gradle files.
- [ ] Compare the clean and customized `.ipcfg` backups, define the format from evidence, implement the parser and test imported brush rendering.

The current repository is still not zero-Java: the one remaining `WolfPaintNativeActivity.java` platform adapter must be replaced before claiming 100% Pure Rust source migration. The current `main` APK is not release-accepted until the exact-head Actions run and the physical-device gates above pass.
