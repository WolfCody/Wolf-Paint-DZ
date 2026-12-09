# DZP — Pure Rust Android migration

**Current migration branch:** `pure-rust-only-release`  
**Application crate:** `crates/dzp-ui-egui`  
**Android target:** `aarch64-linux-android`  
**APK pipeline:** `.github/workflows/pure-rust-android.yml`

## Current state

The Pure Rust application is the only Android application build in this branch. The legacy `app/` Kotlin/Compose project, Gradle wrapper/configuration, old `core-ffi` RustBridge crate and Python `scripts/` tooling have been removed.

The workspace contains the shared Rust raster/session crates, `dzp-ui-egui`, and the Rust `xtask` validation tool. The active pipeline builds one ARM64 release APK; it does not build a second x86_64 APK.

**One Java source remains:** `crates/dzp-ui-egui/android/java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java`. It is a narrow Android platform adapter, not a second application or a fallback UI. It currently provides:
- SAF `ACTION_OPEN_DOCUMENT` and `ACTION_CREATE_DOCUMENT` result callbacks for image/project import and project/PNG/JPEG/WebP export;
- bounded file streaming and Android bitmap decode into RGBA8;
- raw MotionEvent samples, including historical samples, tool type, pressure, tilt, orientation and buttons;
- system-bar, display-cutout and IME insets.

Rust owns the editor, raster engine, project format, persistence, image transformation, export encoding, layers, brush state and application UI. The old Kotlin UI and engine JNI bridge are gone.

The remaining Java adapter cannot simply be deleted without losing working SAF result delivery and Android-specific input/inset callbacks. The current NDK NativeActivity callback surface does not provide a direct Rust callback equivalent for `Activity.onActivityResult`. A replacement must be implemented and tested before removing this final source file. The branch therefore does not claim zero Java files yet.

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
| Brushes | 64 built-in recipes in eight categories and nine procedural tip families; size, hardness, opacity, flow, colour and angle controls |
| Gallery/documents | Multi-document gallery, local project list and thumbnails |
| Persistence | Versioned RPX save/open, atomic writes, autosave checkpoints and WAL recovery |
| Image import | SAF selection, bounded decode, transform preview and transactional Apply |
| Export | RPX, PNG, JPEG and lossless WebP via SAF |
| Touch/camera | Finger drawing control and two-touch pan/zoom/rotation |
| Stylus | MotionEvent side-channel and Rust routing; physical Android 15 acceptance pending |
| Tilt-sensitive brush geometry | Implemented in the Rust stroke path; Android hardware acceptance pending |
| Configurable pressure curves | Implemented as an editable monotonic three-anchor curve in the Rust stroke path |
| Custom texture-tip library/import | Not implemented |
| ibisPaint `.ipcfg` import | Not implemented; binary format not yet established |
| Advanced layers (merge, masks, advanced blend modes) | Not implemented |

Do not infer brush file structure from the `.ipcfg` extension or the IPCF header alone. The uploaded backup has not yet been fully decoded. Wait for the clean-settings backup and compare it with the customized backup before implementing a parser.

## Single Android build and release policy

Only `.github/workflows/pure-rust-android.yml` is retained. It produces one distributable ARM64 APK.

The workflow must enforce:

1. `cargo metadata --locked` and ARM64 dependency fetch.
2. `cargo fmt --package dzp-ui-egui -- --check`.
3. `cargo test --locked --workspace`.
4. `cargo clippy --locked --workspace --all-targets -- -D warnings`.
5. `cargo check --package dzp-ui-egui --target aarch64-linux-android --locked`.
6. `cargo deny check bans licenses sources`.
7. Rust `cargo xtask check-offline`, `cargo xtask check-manifest` and `cargo xtask check-apk`.
8. `CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build --package dzp-ui-egui --target aarch64-linux-android --release`.
9. No `android.permission.INTERNET`, ARM64-only packaging, every native ELF `PT_LOAD` segment aligned to at least 16 KiB, APK ZIP alignment at 16 KiB and final APK no larger than 48 MiB.

The Rust `xtask check-project` gate additionally rejects all `.kt`, `.java`, `.py` files and Gradle/app/scripts paths. It is not yet enabled in CI because the final Java platform adapter remains. The Python validation directory has already been removed; dependency policy is enforced by cargo-deny and APK checks are Rust.

## Acceptance gates before calling the migration complete

- [ ] Latest exact branch commit passes the single Pure Rust Android workflow.
- [ ] ARM64 APK is produced and uploaded; measured size is at most 48 MiB.
- [ ] Final APK manifest contains no INTERNET permission and is not debuggable.
- [ ] Every native ELF load segment and ZIP native-library data offset passes 16 KiB checks.
- [ ] Install and launch on Android 15; verify drawing, lifecycle/resume, rotation, storage import/export and sustained rendering.
- [ ] Verify physical stylus pressure, tool type, eraser, buttons, tilt and palm rejection.
- [ ] Replace the Java NativeActivity adapter without losing SAF, input and inset behavior; then enable `cargo xtask check-project` and confirm zero Java/Kotlin/Python/Gradle files.
- [ ] Compare the clean and customized `.ipcfg` backups, define the format from evidence, implement the parser and test imported brush rendering.

The branch is a draft migration candidate, not a release-accepted artifact. Do not merge it to `main` or claim 100% migration until the gates above are satisfied.
