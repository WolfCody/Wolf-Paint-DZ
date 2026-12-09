# Stage 4.5 — Native stylus fidelity and production brush dynamics

**Status:** source implementation is being completed in the current Rust integration branch; exact-head CI and physical Android acceptance are still required. This is an owner-requested extension because the existing roadmap does not define a Stage 4.5.

## Scope

Stage 4.5 closes the gap between receiving native stylus metadata and using it in the actual raster output, while ensuring that the advertised brush types work in the production high-precision stroke path.

### 4.5.1 Native stylus pipeline

- [ ] Preserve Android pressure, tilt, orientation, pointer identity, tool type, buttons and event time in the bounded Rust input queue.
- [ ] Pass stylus input through the Android router, EditorRuntime, DrawingSession, StrokeState and StrokeBuffer.
- [ ] Interpolate tilt and orientation with resampled position/pressure; use shortest-arc interpolation for orientation.
- [ ] Preserve existing touch behaviour and pointer ownership when tilt dynamics are disabled.
- [ ] Keep malformed terminal events from leaving pointer capture latched.

### 4.5.2 Production brush dynamics

- [x] Apply editable monotonic pressure response curves in the production stroke path.
- [x] Route the eight shape/coverage-based procedural tips through the high-precision stroke buffer.
- [ ] Complete Smudge source-colour accumulation per covered pixel, with preview/commit parity and memory-budget rollback.
- [ ] Verify that brush presets, eraser mode, pressure, tilt and orientation compose without changing unrelated brush settings.

### 4.5.3 Android platform retirement

- [ ] Replace the final Java NativeActivity adapter without losing SAF open/save, URI permission persistence, MotionEvent metadata or system inset delivery.
- [ ] Add exact-head tests for file import/export, lifecycle, pointer cancellation and Android packaging after the replacement.
- [ ] Remove the final .java source only after the replacement is proven end-to-end and the project's zero-Java gate passes.

**Hard constraint:** the current NDK NativeActivity callback surface does not provide a direct equivalent of Activity.onActivityResult. Deleting the existing Java adapter before replacing SAF result delivery would break working document workflows. This is a real platform integration blocker, not permission to silently remove file features. See PURE_RUST_MIGRATION.md.

## Verification gates

1. cargo fmt --all -- --check.
2. cargo test --locked --workspace.
3. cargo clippy --locked --workspace --all-targets -- -D warnings.
4. Android ARM64 compile, dependency/offline checks, release APK packaging and 16 KiB alignment checks.
5. Physical-device acceptance from STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md.
6. Zero-Java source scan and end-to-end SAF regression suite before declaring Java retirement complete.

A green host CI run does not prove stylus calibration, palm rejection, perceived latency or lifecycle behaviour on physical Android hardware. Stage 4.5 must remain open until the relevant device checks and the Java retirement gate pass.