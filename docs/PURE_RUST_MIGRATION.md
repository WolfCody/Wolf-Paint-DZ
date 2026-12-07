# DZP — Pure Rust Android migration

**Target:** Rust UI with egui/eframe, winit, Android GameActivity and the glow OpenGL ES renderer.  
**Base snapshot:** main at `d13ec43fd3fc257db2289060d6a41a86d4571a85`.  
**Status:** Iteration 2 runtime integration is in progress; egui is connected to the Rust session and basic touch-pressure/multi-touch routing is present. This document records actual implementation status, not aspirational feature claims.

## Architecture boundary

- `core-model`, `core-raster`, `core-brush`, `core-history` and `core-render` remain platform-independent.
- `DrawingSession` now lives in the platform-independent `core-session` crate. `core-ffi` temporarily re-exports it for the legacy Kotlin bridge until the final cleanup iteration.
- `dzp-ui-egui` is the active egui application entry point. It owns the editor UI and direct `EditorRuntime` connection to `core-session`. The older duplicate `dzp-app` crate is still present and must be removed after CI/build ownership is consolidated.
- Platform Android services (raw input metadata and the Storage Access Framework picker) will be isolated from the raster core.
- The CPU compositor remains the pixel-correct reference implementation. A GPU presentation path must be parity-tested against it.

## Android GameActivity constraint

The Rust `game-activity` backend requires an AndroidX `GameActivity` launcher class. A small Java subclass is therefore retained solely as a platform bootstrap. It loads the Rust shared library and contains no UI or editing logic. The old Kotlin/Compose interface and its application JNI bridge are not part of the target architecture.

## Iterations

1. **Application scaffold:** egui/eframe + glow, GameActivity event loop with `ControlFlow::Wait`, offline manifest, 16 KiB native linker alignment and icon migration — foundation merged.
2. **Engine and presentation:** `DrawingSession` extracted to `core-session`; `EditorRuntime` creates a budgeted sparse document and connects stroke/undo/redo directly. The CPU compositor renders reusable RGBA8 frames; glow uploads conservative dirty rectangles with `glTexSubImage2D`. CPU compositing itself is still full-frame and remains an optimization task.
3. **Input:** egui Touch pressure is passed to the brush when the backend supplies it; egui multi-touch deltas now pan, zoom and rotate while cancelling a live stroke. Android ToolType classification and hardware-specific palm rejection still require a native input adapter.
4. **Editor/gallery:** document lifecycle, lazy thumbnails, brush profiles, layers, adaptive panels and diagnostics.
5. **Platform integration and cleanup:** SAF image picker, remove obsolete Kotlin/Compose/Gradle/JNI files, and replace legacy checks and workflows.

## Performance and memory invariants

The existing raster engine's sparse 256 × 256 premultiplied RGBA8 tiles and limits are retained: 512 MiB for unique tile payloads, 128 MiB aggregate active-stroke reservations, 64 MiB per stroke, and 256 MiB for Undo/Redo history. These limits are not the process RSS limit. The render workspace and platform buffers continue to be reported separately.

## Build policy

- Runtime has no network permission and no network client dependency.
- Cargo dependencies are exactly pinned and resolved into `Cargo.lock`; all CI builds use `--locked`.
- Rust version remains pinned through `rust-toolchain.toml`.
- Android ELF LOAD segments are explicitly aligned to 16 KiB.
- Build tooling may fetch pinned AndroidX GameActivity artifacts, but no network client or permission is shipped in the app.
- The AndroidX GameActivity AAR is verified against the committed SHA-256. Its one-time checksum bootstrap is kept beside the active `dzp-ui-egui` crate.
- GameActivity packaging and AndroidX classpath must pass an APK/manifest/device gate before the bootstrap is considered complete.
- The current UI is a canvas/runtime foundation, not yet the complete gallery/editor. Brush presets/settings, layer dock, image picker and full document lifecycle remain in iterations 4–5.



## Current-main addendum — merged engine connection and retirement policy (2026-12-07)

**Reviewed main:** `8f7cc57b25e9bb93564aea5f4b172d76e32edfd2` (after PR #180 and PR #181). Earlier scaffold status below is historical.

### Owner-approved retirement policy

The project owner has approved the **eventual full migration to Pure Rust and retirement of the legacy Kotlin/Jetpack Compose/Gradle/application-JNI path**. This is approval for staged removal after acceptance, not permission to delete the working fallback before the replacement is complete.

Until all gates below pass, retain `app/`, the Gradle project/wrapper, `core-ffi`, the JNI bridge and legacy CI checks. Do not hide regressions by disabling the legacy workflow or replacing existing feature rows with placeholders.

### Verified implementation on main

- The platform-independent raster crates remain: `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render`.
- **PR #178** extracted `DrawingSession` into `core-session`, separating editing state from JNI.
- **PR #180** added `EditorRuntime` under `crates/dzp-ui-egui/src/runtime.rs` and connected the Android egui surface directly to `core-model` and `core-session`.
- The current Rust canvas creates one sparse 2048×2048 raster document and a starter layer, routes basic finger drag to the existing Rust brush/session, exposes basic brush-size control, Undo/Redo, finger-draw toggle and a memory/FPS HUD.
- The CPU compositor remains the actual source for canvas pixels. The runtime has a `DirtyRect` accumulator, but the current egui surface still renders a full viewport buffer and replaces the full egui texture when it redraws. **This is not yet a dirty-rectangle GL upload path or a `glTexSubImage2D` implementation.**
- Current input is basic egui primary-pointer/finger input with pressure fixed at `1.0`. Stylus tool classification/real pressure, palm rejection, second-pointer cancellation and multi-touch camera navigation are not yet implemented in the new UI.
- The new canvas is a first editing slice, not a full gallery or editor. Persistent gallery/document management, full layers UI, SAF import/transform/Apply, save/reopen, and the original editor controls remain to be ported.
- The Android launcher shim is a minimal Java GameActivity subclass. It is permitted as platform bootstrap only; it must not contain application UI, drawing logic or an application JNI bridge.
- The old `app/`, Gradle files and `core-ffi`/JNI path remain in main as the compatibility fallback.

### Current work that is not yet accepted

PR #182, “connect the Rust raster engine to the Pure Rust canvas”, is open at this reviewed snapshot. Its work must be assessed on its own head and Actions result; it must not be represented as merged or as physical-device acceptance.

### Acceptance gates before legacy removal

1. **Documents/gallery:** real create/list/select/open/close lifecycle and lazy thumbnails, owned by the Rust document engine rather than placeholder UI state.
2. **Raster editing:** preserve the current brush/eraser, COW history, viewport, sparse tiles and error semantics; prove that the new UI uses the same engine, with no duplicate document pixel model.
3. **Input:** stylus tool type and pressure, configurable finger mode, panel-priority routing, palm rejection, cancel-on-second-contact, and two-finger pan/zoom/rotation.
4. **Layers:** add/remove/select/rename/reorder, visibility, opacity and lock, including live-stroke rollback and rejection of writes to locked layers.
5. **Presentation:** CPU compositor remains the pixel oracle. Prove UI/CPU parity; then implement and test dirty-rectangle uploads to the GL texture. Until then, label full-texture updates as a temporary path.
6. **Image import:** Rust-owned bounded RGBA8 source (64 MiB maximum), system picker, non-destructive preview/Cancel, move/scale/rotate/perspective handles and atomic Apply to one raster layer and one history entry.
7. **Memory:** preserve 512 MiB unique tile payloads, 128 MiB shared active-stroke reservations, 64 MiB per-stroke limit and 256 MiB per-session history; report render/presentation buffers separately.
8. **Persistence:** native save/reopen, versioned `.rpx`, safe writes and recovery must exist before claiming the app can preserve user work across process termination.
9. **Android acceptance:** GameActivity lifecycle, soft keyboard, rotation/resume and input must pass emulator tests and be exercised on the owner's Android 15 device.
10. **Offline/reproducible packaging:** committed lockfile and `--locked` build; no INTERNET permission or runtime network client; pinned/checksummed GameActivity build artifact; inspect every packaged native library for 16 KiB ELF alignment and APK zip alignment.
11. **CI replacement:** Rust host/Android tests, formatting, Clippy, Python policy tests, cargo-deny, APK manifest/ELF checks and relevant instrumented tests must pass on the exact cleanup candidate. Physical-device acceptance is tracked separately.
12. **Retirement:** only after the above gates pass, make a separate cleanup PR removing legacy Kotlin/Compose/Gradle/JNI code and replacing every legacy-only checker/workflow with equivalent Pure Rust validation.

### Reporting rules

- “Preserved in the old implementation” is not the same as “ported to Pure Rust”.
- A PR branch, host test, or successful `cargo check` does not prove a launchable Android APK.
- Do not claim stylus/palm/multitouch, full gallery/layers, import/Apply, dirty-rect GPU updates, persistence or physical-device acceptance without direct implementation and test evidence.
- When a gate fails, keep the legacy fallback and fix the Pure Rust path; do not weaken or remove a legacy test to hide the gap.



## Verified current-main addendum — PRs #182, #188 and #190 (2026-12-07)

**Reviewed main:** `be7fce59dbf991fcc0d92267461c28890b061a37` after PR #190.

- **PR #182:** connects egui directly to the Rust raster engine and `core-session`. The new path now supports a starter sparse document, brush strokes, Undo/Redo, Touch force where available, canvas two-finger gestures and a persistent Glow texture updated by dirty-rectangle `tex_sub_image_2d` transfers.
- **PR #188:** expands dirty rectangles over the full pointer segment between samples and invalidates the complete active-stroke region on cancel. This protects resampled brush dabs from disappearing between GPU uploads.
- **PR #190:** imposes a 64 MiB logical RGBA8 CPU presentation-buffer budget, rejects larger targets before allocation, and skips CPU recompositing when the frame dimensions and dirty state are unchanged.
- The CPU compositor still renders a full viewport for a dirty frame; only the GPU texture transfer is partial. This is not incremental CPU tile compositing.
- egui Touch force is forwarded when available and multi-touch deltas pan/zoom/rotate. Android ToolType classification, device-specific stylus pressure/tilt/buttons and palm rejection remain unverified/unimplemented in the Pure Rust path.
- Gallery/document lifecycle, lazy thumbnails, complete layers UI, brush library/settings parity, SAF import/transform/Apply and persistent `.rpx` save/reopen remain pending.
- The original Kotlin/Compose/Gradle/JNI app remains in main as a compatibility fallback. The owner approved its eventual removal after the complete feature, CI, offline, 16 KiB and physical-device acceptance gates; no legacy deletion has happened.

**Memory qualification:** the presentation-frame cap is 64 MiB of logical RGBA8 data. It is separate from the existing 512 MiB unique tile-payload, 128 MiB shared active-stroke, 64 MiB per-stroke and 256 MiB history budgets. None of these alone is a total process RSS limit.

**CI qualification:** the main push run immediately after PR #190 was still queued at the time of this refresh. Do not call the current main CI-green until the post-merge workflow completes. Physical Android 15 validation is a separate outstanding gate.
