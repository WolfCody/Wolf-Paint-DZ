# Stage 4.5 — Native stylus fidelity and production brush dynamics

**Status:** Stage 4.5 implementation and host regression matrix are present on main at 264fe5de336a51809a7d5d4d6404727ef157830f. Exact-main workflow [#48263224258](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48263224258) has passed formatting, workspace tests, strict Clippy, SDK/NDK setup and ARM64 dependency fetch; Android target compilation was in progress at the last refresh. APK/16 KiB packaging is not yet verified on this exact SHA. Physical Android acceptance and zero-Java retirement remain open.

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

## 4.5.3 Android platform retirement

- [x] Move bounded RPX import and RPX/PNG/JPEG/WebP byte transfer to Rust through detached ParcelFileDescriptor ownership (PRs #604 and #610).
- [ ] Move the remaining bounded Android image decode and display-name metadata lookup to Rust/JNI.
- [ ] Replace or explicitly retain the Activity-result, MotionEvent, focus and inset callbacks; preserve SAF and pen input behaviour with Android instrumentation/device evidence.
- [ ] Add exact-head tests for file import/export, lifecycle, pointer cancellation and Android packaging after any adapter replacement.
- [ ] Remove the final .java source only after the replacement is proven end-to-end and the project's zero-Java gate passes.

**Hard platform constraint:** the current NDK `NativeActivity` callback surface does not provide a direct equivalent of `Activity.onActivityResult`. Deleting the Java adapter before replacing SAF result delivery would break working document workflows. The viable engineering choices are to retain a minimal Activity-result bridge, change the document-picker architecture with an explicitly accepted feature trade-off, or adopt a different Android Activity integration. Do not disguise generated Java glue as a Rust replacement or silently remove SAF functionality.

## Verification gates

- [x] `cargo fmt --all -- --check` on the exact merge candidate (workflow #969).
- [x] `cargo test --locked --workspace` (workflow #969).
- [x] `cargo clippy --locked --workspace --all-targets -- -D warnings` (workflow #969).
- [x] Android ARM64 compile and target dependency policy checks (workflow #969).
- [x] Release APK packaging, native ELF/ZIP 16 KiB alignment and non-debuggable verification (workflow #969).
- [ ] Physical-device acceptance from [STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md](STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md).
- [ ] Zero-Java source scan and end-to-end SAF regression suite before declaring Java retirement complete.

A green host CI run does not prove stylus calibration, palm rejection, perceived latency or lifecycle behaviour on physical Android hardware. Stage 4.5 remains open until the combined regression matrix, device checks and Java retirement gate pass.