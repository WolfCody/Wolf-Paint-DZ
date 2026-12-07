# DZP — Pure Rust Android migration

**Target:** Rust UI with egui/eframe, winit, Android GameActivity and the glow OpenGL ES renderer.  
**Base snapshot:** main at `d13ec43fd3fc257db2289060d6a41a86d4571a85`.  
**Status:** Iteration 3 is in progress. The egui canvas uses the Rust session directly, retains a GL texture with dirty-rectangle uploads, skips clean CPU composites, and has basic two-touch gesture/cancel routing. The adaptive layer panel is in the UI; full document lifecycle, hardware stylus/palm rejection, image picker/Apply and persistence are still outstanding. This document records actual implementation status, not aspirational feature claims.

## Architecture boundary

- `core-model`, `core-raster`, `core-brush`, `core-history` and `core-render` remain platform-independent.
- `DrawingSession` now lives in the platform-independent `core-session` crate. `core-ffi` temporarily re-exports it for the legacy Kotlin bridge until the final cleanup iteration.
- `dzp-ui-egui` is the active egui application entry point. It owns the editor UI and direct `EditorRuntime` connection to `core-session`. The active Android application crate is `dzp-ui-egui`; the duplicate scaffold `dzp-app` has been removed. The legacy `app/` Android project remains as a temporary fallback until the acceptance gates pass.
- Platform Android services (raw input metadata and the Storage Access Framework picker) will be isolated from the raster core.
- The CPU compositor remains the pixel-correct reference implementation. A GPU presentation path must be parity-tested against it.

## Android GameActivity constraint

The Rust `game-activity` backend uses the AndroidX `GameActivity` class supplied by the pinned 4.4.2 AAR. The Pure Rust manifest selects that activity directly and loads the Rust `android_main` entry point; no project-owned Java/Kotlin launcher or application JNI bridge is part of the Pure Rust app.

## Iterations

1. **Application scaffold:** egui/eframe + glow, GameActivity event loop with `ControlFlow::Wait`, offline manifest, 16 KiB native linker alignment and icon migration — foundation merged.
2. **Engine and presentation:** `DrawingSession` extracted to `core-session`; `EditorRuntime` creates a budgeted sparse document and connects stroke/undo/redo directly. The CPU compositor renders reusable RGBA8 frames; glow uploads conservative dirty rectangles with `glTexSubImage2D`. CPU compositing itself is still full-frame and remains an optimization task.
3. **Input:** pointer/touch pressure is passed when egui supplies it; two-touch pan/zoom/rotation and cancel-on-second-touch are implemented, and PR #195 adds safe release outside the canvas. Android ToolType stylus classification and hardware-specific palm rejection remain outstanding.
4. **Editor/gallery:** the adaptive layer-panel UI has been added; full runtime-backed layer operations, document lifecycle/gallery, lazy thumbnails and brush-profile parity remain.
5. **Platform integration and cleanup:** SAF image picker, remove obsolete Kotlin/Compose/Gradle/JNI files, and replace legacy checks and workflows.

## Performance and memory invariants

The existing raster engine's sparse 256 × 256 premultiplied RGBA8 tiles and limits are retained: 512 MiB for unique tile payloads, 128 MiB aggregate active-stroke reservations, 64 MiB per stroke, and 256 MiB for Undo/Redo history. These limits are not the process RSS limit. The render workspace and platform buffers continue to be reported separately.

## Build policy

- Runtime has no network permission and no network client dependency.
- Cargo dependencies are exactly pinned and resolved into `Cargo.lock`; all CI builds use `--locked`.
- Rust version remains pinned through `rust-toolchain.toml`.
- Android ELF LOAD segments are explicitly aligned to 16 KiB.
- Build tooling may fetch pinned AndroidX GameActivity artifacts, but no network client or permission is shipped in the app.
- The AndroidX GameActivity 4.4.2 coordinate is pinned in `crates/dzp-ui-egui/Cargo.toml` and resolved by cargo-rapk at build time; no separate AAR checksum bootstrap is used.
- GameActivity packaging and AndroidX classpath must pass an APK/manifest/device gate before the bootstrap is considered complete.
- The current UI is a canvas/runtime foundation, not yet the complete gallery/editor. Brush presets/settings, layer dock, image picker and full document lifecycle remain in iterations 4–5.



## Current-main addendum — merged engine connection and retirement policy (2026-12-07)

**Reviewed main:** `d32386f8aa76a186e4a8398fd471435d4acc11bd` (after PRs #182, #188, #190, #195 and #197). Earlier scaffold status below is historical.

### Owner-approved retirement policy

The project owner has approved the **eventual full migration to Pure Rust and retirement of the legacy Kotlin/Jetpack Compose/Gradle/application-JNI path**. This is approval for staged removal after acceptance, not permission to delete the working fallback before the replacement is complete.

Until all gates below pass, retain `app/`, the Gradle project/wrapper, `core-ffi`, the JNI bridge and legacy CI checks. Do not hide regressions by disabling the legacy workflow or replacing existing feature rows with placeholders.

### Verified implementation on main

- The platform-independent raster crates remain: `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render`.
- **PR #178** extracted `DrawingSession` into `core-session`, separating editing state from JNI.
- **PR #180** added `EditorRuntime` under `crates/dzp-ui-egui/src/runtime.rs` and connected the Android egui surface directly to `core-model` and `core-session`.
- The current Rust canvas creates a sparse 2048×2048 raster document and starter layer, routes egui pointer input to the Rust brush/session, and exposes brush-size control, Undo/Redo, finger-draw toggle and memory/FPS HUD.
- The CPU compositor remains the pixel oracle. A retained GL texture is updated with dirty rectangles via `glTexSubImage2D`; clean frames skip CPU compositing. The CPU path still recomputes a full viewport for each dirty update.
- Current input includes egui pointer/touch pressure when available, two-touch camera transforms and cancellation of a live stroke when a second touch begins. PR #195 hardens stroke completion outside the canvas. Android ToolType stylus classification, device-specific pressure/tilt/buttons and palm rejection remain outstanding.
- The new canvas and adaptive layer-panel UI are still an editing slice, not a full gallery/editor. Runtime-backed layer management, persistent gallery/document lifecycle, SAF import/transform/Apply and save/reopen remain to be ported.
- AndroidX GameActivity is supplied by the pinned Maven AAR and selected directly in app metadata; project-owned Java/Kotlin launcher code is not part of the Pure Rust target.
- The old `app/`, Gradle files and `core-ffi`/JNI path remain in main as the compatibility fallback.

### Current work that is not yet accepted

PR #182 (engine connection), #188 (segment-wide dirty rects), #190 (64 MiB frame cap/idle CPU gate), #195 (input router) and #197 (adaptive layer UI) are merged. Their merges do not constitute physical-device acceptance.

### Acceptance gates before legacy removal

1. **Documents/gallery:** real create/list/select/open/close lifecycle and lazy thumbnails, owned by the Rust document engine rather than placeholder UI state.
2. **Raster editing:** preserve the current brush/eraser, COW history, viewport, sparse tiles and error semantics; prove that the new UI uses the same engine, with no duplicate document pixel model.
3. **Input:** stylus tool type and pressure, configurable finger mode, panel-priority routing, palm rejection, cancel-on-second-contact, and two-finger pan/zoom/rotation.
4. **Layers:** complete runtime-backed add/remove/select/rename/reorder, visibility, opacity and lock, including live-stroke rollback and rejection of writes to locked layers. The adaptive panel is present; runtime binding is still being completed.
5. **Presentation:** CPU compositor remains the pixel oracle. Dirty-rectangle GL texture updates are implemented; finish UI/CPU parity coverage and, later, incremental tile-local CPU composition.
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
