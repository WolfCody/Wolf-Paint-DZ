# Stage 4.5 — Native stylus fidelity and production brush dynamics

**Current-main refresh (2026-12-09):** the pressure/tilt production path and combined host regression matrix are present. The Android application has also completed the zero-Java source migration: the tracked tree contains no `.java` or `.kt` files, the launcher is the system `android.app.NativeActivity`, and `cargo xtask check-project` enforces the retired-source/manifest policy in the active workflow. Winit carries NDK pointer, focus and inset events; Android framework calls such as bounded BitmapFactory decode and MediaStore access are invoked through Rust JNI. The former Activity-result/SAF picker was intentionally replaced by the scoped-storage-aware egui file browser and MediaStore export path. See [PURE_RUST_MIGRATION.md](PURE_RUST_MIGRATION.md) and [IMAGE_IMPORT_TRANSFORM_PLAN.md](IMAGE_IMPORT_TRANSFORM_PLAN.md) for the current platform contract.

**CI:** main at `9604cd8ec302c1145e2155900115e60d336c662e` passed the exact post-merge Pure Rust Android workflow [#48298938034](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48298938034), including the ARM64 release APK and 16 KiB checks. The current documentation-only PR is running its own workflow. **Still open:** physical Android-device acceptance. Pressure/tilt calibration, palm rejection, hover/buttons, latency, process resume, rotation, IME/cutouts and scoped-storage/MediaStore failure cases are not proven by host tests or APK packaging alone.

Stage 4.5 is an owner-requested extension; the existing roadmap does not define a Stage 4.5. It closes the gap between receiving native stylus metadata and using it in the actual raster output, while ensuring the advertised brush types work in the production high-precision stroke path.

## 4.5.1 Native stylus pipeline

- [x] Preserve Android pressure, tilt, orientation, pointer identity, tool type, buttons and event time in the bounded Rust input queue.
- [x] Pass stylus input through the Android router, `EditorRuntime`, `DrawingSession`, `StrokeState` and `StrokeBuffer`.
- [x] Interpolate tilt and orientation with resampled position/pressure; use shortest-arc interpolation for orientation.
- [x] Preserve existing touch behaviour and pointer ownership when tilt dynamics are disabled.
- [x] Keep malformed terminal events from leaving pointer capture latched.

## 4.5.2 Production brush dynamics

- [x] Apply editable monotonic pressure response curves in the production stroke path.
- [x] Route all nine procedural tip families through the high-precision stroke buffer.
- [x] Implement Smudge source-colour accumulation per covered pixel, with source-over weighting, preview/commit consistency and memory-budget rollback.
- [x] Validate opt-in tilt geometry, neutral-input compatibility, settings round-trip and invalid-setting fallback.
- [x] Complete a combined regression matrix for brush preset, eraser, pressure, tilt, orientation, undo, redo and cancellation (workspace tests passed on main run #987; matrix landed via PRs #595/#599).

## 4.5.3 Android platform retirement — current status

- [x] Retire the custom `WolfPaintNativeActivity.java` source and all tracked Java/Kotlin application sources. The active manifest launches the system `android.app.NativeActivity`.
- [x] Move lifecycle, focus, pointer metadata, stylus samples and content-rectangle/inset forwarding to the Winit/NDK event path. The existing Winit event loop remains the sole Android input-queue owner.
- [x] Route bounded Android image decoding through Rust JNI and the public BitmapFactory API; keep decoded pixel ownership, transform preview and transactional Apply in Rust.
- [x] Replace the old Activity-result/SAF picker path with the scoped-storage-aware egui file browser and bounded app-private staging. Stream RPX and flattened raster exports through MediaStore.
- [x] Enforce the zero-Java/zero-Kotlin source and system-NativeActivity manifest rules with `cargo xtask check-project` in CI.
- [ ] Complete physical-device acceptance for lifecycle/resume, rotation, system insets/IME/cutouts, MotionEvent/pointer cancellation, stylus/palm behaviour and repeated file import/export.

**Platform decision and limitation:** the standard NDK NativeActivity callback surface does not provide a Java `Activity.onActivityResult` trampoline. The migration therefore did not attempt to preserve the old ACTION_OPEN_DOCUMENT/ACTION_CREATE_DOCUMENT picker. It uses a built-in file browser over Android-accessible locations and MediaStore export instead. Under scoped storage, arbitrary third-party RPX files in Documents/Downloads may remain inaccessible; the app deliberately does not request `MANAGE_EXTERNAL_STORAGE`. This trade-off is documented in [PURE_RUST_MIGRATION.md](PURE_RUST_MIGRATION.md).

## Verification gates — current-main acceptance

- [ ] The exact candidate commit passes `cargo fmt --all -- --check`, `cargo test --locked --workspace` and strict workspace Clippy.
- [ ] The exact candidate passes Android ARM64 dependency/compile checks and offline/dependency policy validation.
- [ ] The release APK is built and passes manifest, DEX-free, ABI/size, native ELF and ZIP 16 KiB alignment checks.
- [x] The tracked application tree has zero Java/Kotlin source files; `cargo xtask check-project` enforces the source and system-NativeActivity manifest policy.
- [ ] Physical-device acceptance from [STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md](STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md), plus rotation/resume, IME/cutout and repeated file import/export checks.

Workflow run #969 is retained as historical evidence for its source snapshot; it is not a substitute for checking the exact current candidate. The authoritative command sequence and APK gates are in [CI.md](CI.md).

A green host CI run does not prove stylus calibration, palm rejection, perceived latency or lifecycle behaviour on physical Android hardware. Stage 4.5 remains open until the current-head CI and physical-device checks pass; the zero-Java source migration is already implemented and enforced separately by CI.