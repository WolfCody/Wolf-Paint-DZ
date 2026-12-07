# DZP — Pure Rust Android migration

**Target:** Rust UI with egui/eframe, winit, Android GameActivity and the glow OpenGL ES renderer.  
**Base snapshot:** main at `d13ec43fd3fc257db2289060d6a41a86d4571a85`.  
**Status:** Iteration 2 is integrated: the egui surface uses the Rust session directly, uploads dirty regions into a retained GL texture, skips clean CPU composites and caps the reusable CPU frame buffer at 64 MiB. Full gallery/editor parity, hardware stylus classification, palm rejection and device acceptance remain outstanding. This document records actual implementation status, not aspirational feature claims.

## Architecture boundary

- `core-model`, `core-raster`, `core-brush`, `core-history` and `core-render` remain platform-independent.
- `DrawingSession` now lives in the platform-independent `core-session` crate. `core-ffi` temporarily re-exports it for the legacy Kotlin bridge until the final cleanup iteration.
- `dzp-ui-egui` is the active egui application entry point. It owns the editor UI and direct `EditorRuntime` connection to `core-session`. The active application crate is `dzp-ui-egui`; the older duplicate `dzp-app` bootstrap has been removed. The legacy `app/` Android project remains only as a temporary fallback until the acceptance gates pass.
- Platform Android services (raw input metadata and the Storage Access Framework picker) will be isolated from the raster core.
- The CPU compositor remains the pixel-correct reference implementation. A GPU presentation path must be parity-tested against it.

## Android GameActivity constraint

The Rust `game-activity` backend uses the AndroidX `GameActivity` class supplied by the pinned 4.4.2 AAR and names the Rust `android_main` entry point through the native activity metadata. The Pure Rust UI does not contain a project-owned Java or Kotlin launcher class, application UI, or application JNI bridge.

## Iterations

1. **Application scaffold:** egui/eframe + glow, GameActivity event loop with `ControlFlow::Wait`, offline manifest, 16 KiB native linker alignment and icon migration — foundation merged.
2. **Engine and presentation:** `DrawingSession` extracted to `core-session`; `EditorRuntime` creates a budgeted sparse document and connects stroke/undo/redo directly. The CPU compositor renders into a reusable RGBA8 reference frame only when document pixels or the viewport change; glow uploads the accumulated dirty rectangle with `glTexSubImage2D`. The CPU compositor still recomputes a full frame for each dirty update, so tile-local CPU composition remains a later optimization.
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
- The exact AndroidX GameActivity 4.4.2 coordinate is pinned in `crates/dzp-ui-egui/Cargo.toml`; it is resolved at build time, not shipped as a runtime network capability.
- GameActivity packaging and AndroidX classpath must pass an APK/manifest/device gate before the bootstrap is considered complete.
- The current UI is a canvas/runtime foundation, not yet the complete gallery/editor. Brush presets/settings, layer dock, image picker and full document lifecycle remain in iterations 4–5.



## Current-main addendum — merged engine connection and retirement policy (2026-12-07)

**Reviewed main:** `be7fce59dbf991fcc0d92267461c28890b061a37` (after the Rust session/runtime and GL dirty-upload integrations). Earlier scaffold status below is historical.

### Owner-approved retirement policy

The project owner has approved the **eventual full migration to Pure Rust and retirement of the legacy Kotlin/Jetpack Compose/Gradle/application-JNI path**. This is approval for staged removal after acceptance, not permission to delete the working fallback before the replacement is complete.

Until all gates below pass, retain `app/`, the Gradle project/wrapper, `core-ffi`, the JNI bridge and legacy CI checks. Do not hide regressions by disabling the legacy workflow or replacing existing feature rows with placeholders.

### Verified implementation on main

- The platform-independent raster crates remain: `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render`.
- **PR #178** extracted `DrawingSession` into `core-session`, separating editing state from JNI.
- **PR #180** added `EditorRuntime` under `crates/dzp-ui-egui/src/runtime.rs` and connected the Android egui surface directly to `core-model` and `core-session`.
- The current Rust canvas creates one sparse 2048×2048 raster document and a starter layer, routes egui pointer input to the Rust brush/session, exposes brush-size control, Undo/Redo, finger-draw toggle and a memory/FPS HUD. The active-stroke reservation budget is centralized in `core-session` for all Rust frontends.
- The CPU compositor remains the pixel oracle. The egui surface retains a native GL texture and updates it with `glTexSubImage2D` over the dirty rectangle. It skips clean composites, limits the retained CPU presentation frame to 64 MiB and keeps the full-frame CPU composition for dirty updates as the current reference path.
- Current input supports egui pointer/touch pressure when the backend exposes it, two-or-more-touch camera pan/zoom/rotation and cancellation of an active stroke when a camera gesture starts. Android `ToolType::Stylus` classification and hardware-specific palm rejection still need a native input adapter.
- The new canvas is a first editing slice, not a full gallery or editor. Persistent gallery/document management, full layers UI, SAF import/transform/Apply, save/reopen, and the original editor controls remain to be ported.
- The Android launcher shim is a minimal Java GameActivity subclass. It is permitted as platform bootstrap only; it must not contain application UI, drawing logic or an application JNI bridge.
- The old `app/`, Gradle files and `core-ffi`/JNI path remain in main as the compatibility fallback.

### Current work that is not yet accepted

PR #182 and PR #188 are merged. Their merge does not constitute physical-device acceptance; the Rust path still has outstanding acceptance gates listed below.

### Acceptance gates before legacy removal

1. **Documents/gallery:** real create/list/select/open/close lifecycle and lazy thumbnails, owned by the Rust document engine rather than placeholder UI state.
2. **Raster editing:** preserve the current brush/eraser, COW history, viewport, sparse tiles and error semantics; prove that the new UI uses the same engine, with no duplicate document pixel model.
3. **Input:** stylus tool type and pressure, configurable finger mode, panel-priority routing, palm rejection, cancel-on-second-contact, and two-finger pan/zoom/rotation.
4. **Layers:** add/remove/select/rename/reorder, visibility, opacity and lock, including live-stroke rollback and rejection of writes to locked layers.
5. **Presentation:** CPU compositor remains the pixel oracle. The GL path now uploads dirty rectangles to a retained texture; complete pixel-parity coverage and tile-local CPU recomposition remain before claiming the presentation path is fully optimized.
6. **Image import:** Rust-owned bounded RGBA8 source (64 MiB maximum), system picker, non-destructive preview/Cancel, move/scale/rotate/perspective handles and atomic Apply to one raster layer and one history entry.
7. **Memory:** preserve 512 MiB unique tile payloads, 128 MiB shared active-stroke reservations, 64 MiB per-stroke limit and 256 MiB per-session history; report render/presentation buffers separately.
8. **Persistence:** native save/reopen, versioned `.rpx`, safe writes and recovery must exist before claiming the app can preserve user work across process termination.
9. **Android acceptance:** GameActivity lifecycle, soft keyboard, rotation/resume and input must pass emulator tests and be exercised on the owner's Android 15 device.
10. **Offline/reproducible packaging:** committed lockfile and `--locked` build; no INTERNET permission or runtime network client; pinned/checksummed GameActivity build artifact; inspect every packaged native library for 16 KiB ELF alignment and APK zip alignment.
11. **CI replacement:** Rust host/Android tests, formatting, Clippy, Python policy tests, cargo-deny, APK manifest/ELF checks and relevant instrumented tests must pass on the exact cleanup candidate. The legacy workflow remains active until its checks have equivalent Pure Rust replacements; physical-device acceptance is tracked separately.
12. **Retirement:** only after the above gates pass, make a separate cleanup PR removing legacy Kotlin/Compose/Gradle/JNI code and replacing every legacy-only checker/workflow with equivalent Pure Rust validation.

### Reporting rules

- “Preserved in the old implementation” is not the same as “ported to Pure Rust”.
- A PR branch, host test, or successful `cargo check` does not prove a launchable Android APK.
- Do not claim stylus/palm/multitouch, full gallery/layers, import/Apply, dirty-rect GPU updates, persistence or physical-device acceptance without direct implementation and test evidence.
- When a gate fails, keep the legacy fallback and fix the Pure Rust path; do not weaken or remove a legacy test to hide the gap.
