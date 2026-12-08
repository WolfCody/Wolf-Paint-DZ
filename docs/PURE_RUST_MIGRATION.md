# DZP — Pure Rust Android migration

**Target:** Rust UI with egui/eframe, winit, Android GameActivity and the glow OpenGL ES renderer.  
**Base snapshot:** main at a726ab1a3a75ea1cc80d14c028db5c499584e71a (2026-12-08).  
**Status:** the Pure Rust dzp-ui-egui application is already the active new UI crate. It has a GameActivity/eframe/Glow entry point, direct Rust raster/session integration, an in-memory Welcome/Gallery/Editor flow, runtime-backed layers and brush controls, touch-camera gestures, and a connected bounded image-import flow through Apply/Cancel. Persistent .rpx save/open, autosave/recovery, flattened export, hardware stylus classification/palm rejection and physical Android 15 acceptance remain outstanding. The legacy Kotlin/Compose/Gradle/JNI application is retained as a fallback until all retirement gates pass.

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


## Verified current-main addendum — PRs #197, #199, #201, #202, #204, #206 and #208 (2026-12-07)

**Reviewed main:** `a2920810fae39141559fba97b3547e37d29929f0`.

### Current Pure Rust editor capabilities

- **Document/session foundation:** `core-session` owns platform-independent `DrawingSession`; the egui runtime uses the same shared raster-session factory as the legacy JNI adapter.
- **Canvas:** sparse 2048×2048 starter raster document and layer; drawing/eraser, Undo/Redo, basic viewport navigation, panel opacity, finger mode, FPS/memory HUD.
- **Input:** egui multi-touch pan/zoom/rotation and cancellation of a live stroke on a recognized second-contact gesture; a stroke that leaves the canvas can still be ended/cancelled.
- **GPU transfer:** persistent Glow texture and dirty-rectangle `glTexSubImage2D` uploads, with row length read directly from the CPU frame. PR #188 expands dirty bounds to cover the entire segment between pointer samples, and flushes dirty stroke bounds after commit/cancel. The CPU compositor still recomposites the full viewport on a dirty frame.
- **Layers:** adaptive panel with runtime-backed add, select, remove, rename, reorder, visibility, opacity and lock; PR #201 adds regression coverage for metadata/order/removal. Locking or changing the active layer is intended to cancel an in-progress stroke before the operation.
- **Brushes:** five built-in parameter profiles (Soft, Balanced, Crisp, Sketch, Wash), editable size/hardness/opacity/flow and colour, plus Brush/Eraser mode. These profiles configure the existing brush model; they are not custom texture tips or an imported brush library.
- **Shared memory accounting:** tile payloads share the existing 512 MiB Engine budget; active strokes share a 128 MiB `core-session` budget (PRs #199/#202); each stroke still has its 64 MiB local cap; default Undo/Redo histories now share a 256 MiB process-wide budget (PR #208) while each history retains its own 256 MiB cap; CPU RGBA8 presentation frames are separately capped at 64 MiB (PR #190). These logical budgets are not a total process-RSS limit.
- **Build hygiene:** PR #204 removed the unused duplicate early `crates/dzp-app` scaffold and obsolete first-iteration APK helper scripts, and aligned the Pure Rust packaging workflow to SDK platform `android-37.0`. It did **not** delete the real legacy `app/`, Gradle project, Kotlin/Compose UI or `core-ffi`/JNI adapter.

### Still not ported or not accepted

- Complete gallery and multiple-document lifecycle, lazy thumbnails and persistent document index.
- Exact Android ToolType stylus/finger classification, verified hardware pressure/tilt/buttons, device-tested palm rejection.
- Full multi-contact gesture conflict policy, including guaranteed cancellation when additional fingers interact with UI chrome.
- Full brush-library/texture-tip/preset editing and pressure curves.
- SAF image picker inside the egui app, transform preview, transactional Apply into a layer/one Undo unit.
- Durable `.rpx` save/reopen, autosave and crash recovery.
- Incremental tile-local CPU compositing; current dirty rectangles reduce GPU upload size only.
- Physical Android 15 launch/input/rotation/resume/performance acceptance.

### Legacy retirement remains conditional

The owner has approved eventual removal of the legacy Kotlin/Compose/Gradle/application-JNI implementation. The approval is conditional: keep the fallback and its validation until the new app has feature parity for every required legacy feature, a reproducible Pure Rust APK passes offline/manifest/ELF/zip-alignment checks, emulator tests pass, and the owner’s Android 15 device has been exercised. Perform deletion only in a separate cleanup PR that simultaneously replaces every legacy-only check with Pure Rust verification.

### Current CI qualification

The post-PR #208 main Actions runs were queued when this addendum was prepared. Do not mark main CI-green from a successful local/host test or an earlier PR run. Recheck the exact current-main push run and report physical-device acceptance separately.


## Current-main addendum — Welcome and in-memory gallery UI (PR #213, 2026-12-07)

**Reviewed main:** `beb088db05c70002573721e17842c6f4c00cbcdd`.

- **PR #210/#212** added the multi-document runtime: create, list, select and close documents, preserve a separate DrawingSession/Undo history per open document, and render bounded thumbnails on demand.
- **PR #213** added the visible egui Welcome and Gallery screens. The Welcome screen offers “Start drawing” and “Open gallery”; the editor can return to Gallery.
- Gallery rows are virtualized; only visible rows request thumbnails. GPU thumbnail textures are cached with a 32-entry cap and evicted while browsing. Each document card shows its name, dimensions, layer count and active state, with Open and Close actions.
- “New document” creates an in-memory 2048×2048 canvas. Custom canvas dimensions/name editing are not exposed yet in this first gallery UI.
- Multiple documents and thumbnails exist only for the current app process. There is still no durable document store, `.rpx` save/open, autosave or crash recovery. Do not imply that documents survive process termination.
- The current gallery UI uses the same EditorRuntime/Engine, not a parallel UI-owned document model. PR #213 does not change the legacy app or retire its fallback.

### Next gallery/storage gates

1. Add validated custom canvas name/width/height controls without bypassing `CanvasSize` validation or the Engine memory budget.
2. Keep thumbnail generation lazy and bounded; preserve the 32-texture cache limit or another documented upper bound.
3. Add SAF `.rpx` save/open and crash-safe persistence separately. Do not present the in-memory gallery as a project library until that stage lands.
4. Add tests for switching between several documents, active document close, last-document replacement, per-document undo history and thumbnail cache invalidation after edits.

The owner-approved legacy retirement gates remain unchanged: keep the old app/Gradle/JNI path until the Pure Rust replacement achieves feature parity, passing CI/packaging checks and physical-device acceptance.


## Current-main addendum — PR #222 and feature-port audit (2026-12-08)

**Reviewed main:** `3f024a3ab76030995527a37903bdb707369b1ee5` (PR #222 merge).

### What is connected to the Pure Rust UI

- **Application entry:** `dzp-ui-egui` is the active Rust UI crate. Android enters via `android_main` through winit/GameActivity and uses eframe with the glow renderer. The event loop uses `ControlFlow::Wait` while idle.
- **Shared engine:** `EditorRuntime` uses `core-model` and the platform-independent `core-session`; raster pixels and session/history state are not duplicated in egui.
- **Canvas:** starter sparse raster document/layer; Brush and Eraser strokes; cancel, Undo/Redo and viewport navigation.
- **GPU presentation:** a retained Glow texture is updated with dirty-rectangle GLES `glTexSubImage2D` uploads using row length into the full CPU frame. Clean frames skip CPU compositing. The CPU compositor still recomputes the full viewport on a dirty frame.
- **Welcome and Gallery:** in-memory multi-document list/create/open/close, per-document session/history, virtualized visible-row thumbnails and a bounded 32-entry texture cache. New canvases currently default to 2048×2048.
- **Brush controls:** five parameter profiles (Soft, Balanced, Crisp, Sketch, Wash), size/hardness/opacity/flow/colour settings and Brush/Eraser mode.
- **Layers:** runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock.
- **Input:** finger-drawing toggle; egui touch force is forwarded when supplied, otherwise pressure defaults to 1.0; basic two-touch pan/zoom/rotation and live-stroke cancellation when a second contact is recognised.
- **Memory:** the Rust runtime retains 512 MiB unique tile payload, 128 MiB shared active-stroke reservation, 64 MiB per-stroke, 256 MiB shared default history and 64 MiB CPU presentation-frame logical caps. These are separate categories, not a process-RSS guarantee.

### Features not yet ported or accepted

| Feature | Pure Rust status |
|---|---|
| Android ToolType::Stylus classification | Not implemented in the egui router |
| Device pressure/tilt/buttons and palm rejection | Not measured/implemented on target Android hardware |
| Raw pointer panel-priority routing | Not complete across all Android tool types |
| Full multitouch conflict handling | Basic two-touch camera and cancel-on-second-contact exist; edge cases remain |
| R/C/S phase timing HUD | Not implemented in the egui UI |
| System image picker and 64 MiB decode-to-preview flow | Not connected end-to-end to the egui UI |
| Transform handles and transactional Apply | Not ported; one-layer/one-Undo atomic commit remains pending |
| Native `.rpx`, autosave and crash recovery | Not implemented |
| Custom canvas dimensions/name | Not implemented; current create action is fixed at 2048×2048 |
| Incremental CPU tile compositing | Not implemented; dirty rectangles only constrain GPU upload |
| Physical Android 15 acceptance | Pending |

The reusable `ImageImportSession` in `core-session` is an engine API, not a complete UI import feature. Likewise, legacy Kotlin/Compose image picking and stylus input do not count as completed Pure Rust ports.

### Owner-approved legacy retirement

The owner has approved eventual retirement of Kotlin/Jetpack Compose/Gradle/application-JNI. This is approval for a staged migration, **not** immediate deletion.

Until feature parity and acceptance are proven, retain `app/`, Gradle files/wrapper, `core-ffi` and the JNI bridge as fallback. Do not weaken or remove their checks merely to make a Pure Rust workflow green. Remove legacy files only in a separate cleanup PR after:
1. Pure Rust parity for canvas, brush/eraser, history, full runtime-backed layers, document/gallery lifecycle and image import/Apply.
2. Android stylus ToolType/pressure/palm rejection and multitouch edge cases have tests.
3. Durable save/reopen, `.rpx`, autosave and recovery exist.
4. A Pure Rust APK builds from the committed lockfile with `--locked`, contains no INTERNET permission and passes 16 KiB ELF plus APK zip-alignment checks.
5. Rust tests, Clippy, Python tests, cargo-deny and the Pure Rust APK workflow pass on the exact cleanup candidate.
6. Emulator tests and the owner's Android 15 device tests cover lifecycle, keyboard, rotation/resume and sustained drawing.

Only after those gates pass should a separate cleanup PR remove legacy Kotlin/Compose/Gradle/JNI paths and replace each legacy-only checker/workflow with equivalent Pure Rust validation.

### CI workflow split

- `.github/workflows/android.yml` still validates the legacy Kotlin/Compose/JNI fallback.
- `.github/workflows/pure-rust-android.yml` is the new Pure Rust APK gate. PR #222 enabled `push: main` and expanded PR path filters to core crates/build policy. It runs formatting/tests/Clippy, Python checks, Android target checks, cargo-deny, GameActivity APK build, no-INTERNET inspection, ELF 16 KiB verification and APK zip alignment.
- Do not treat a `startup_failure` without job records as a Rust compile/test failure. Do not claim CI green until a post-merge run for the exact main SHA completes successfully. Physical-device acceptance remains a separate gate.


## Current-main audit — Pure Rust application through PR #247 (2026-12-08)

**Reviewed main:** a726ab1a3a75ea1cc80d14c028db5c499584e71a. This addendum supersedes earlier current-state statements in this document where they conflict; older entries remain historical audit notes.

### Application scaffold and build

- crates/dzp-ui-egui is already the active Pure Rust application crate. Do not recreate it or add a duplicate dzp-app.
- android_main(AndroidApp) enters through winit/Android GameActivity and creates the eframe application with the Glow GLES renderer.
- Android package metadata, the GameActivity 4.4.2 dependency, the wolf icon, minSdk 26, targetSdk 37 and the Android package/activity declaration are already in crates/dzp-ui-egui/Cargo.toml.
- .cargo/config.toml already applies the 16 KiB linker maximum-page-size argument to the Android targets.
- The Pure Rust workflow builds the APK with pinned cargo-rapk 0.24.0 and checks no-INTERNET manifest policy, ELF PT_LOAD alignment and APK zip alignment. The exact main SHA must still have its own successful Actions runs before CI is called green.

### Features verified in the current source

- **Direct drawing path:** egui calls EditorRuntime, which connects the current document to core-model and core-session; brush/eraser operations, layer controls and Undo/Redo do not cross the legacy JNI command bridge.
- **Presentation:** CPU compositor output is shown through a retained Glow texture; only GPU upload is dirty-rectangle partial. The CPU compositor still recomputes the viewport for a dirty frame.
- **Gallery:** Welcome/Gallery/Editor navigation, in-memory multi-document create/list/select/close, per-document edit sessions and lazy bounded thumbnails are connected to the Rust runtime. This is not durable storage.
- **Editor:** five built-in brush parameter profiles; brush size/hardness/opacity/flow/colour; Brush/Eraser; runtime-backed layer add/remove/select/rename/reorder/visibility/opacity/lock; configurable panel alpha from 55% to 100% (default 82%).
- **Input:** egui touch force is forwarded when provided, with pressure fallback 1.0; two-touch pan/zoom/rotation and second-contact stroke cancellation are implemented at the current UI level.
- **Image import:** system ACTION_OPEN_DOCUMENT picker, bounded decode/direct-buffer handoff, Rust preview, move, perspective-corner drag, two-finger scale/rotate and Apply/Cancel are connected. Apply creates a new sparse raster layer with one history entry; allocation failures are designed to roll back.
- **Memory:** 512 MiB unique Engine tile payloads, 128 MiB shared active-stroke reservations, 64 MiB per active stroke, 256 MiB shared default Undo/Redo history, 64 MiB CPU presentation frame and 64 MiB decoded import source are independently accounted logical limits, not a total RSS cap.

### Changes immediately preceding this audit

- **PR #243:** implemented atomic Apply of a transformed image into a new raster layer with a single Undo/Redo history operation.
- **PR #244:** repaired formatting and a valid two-tile history-budget regression test; prevents Apply without a preview from cancelling unrelated drawing.
- **PR #245:** repaired Rust compilation for created-layer history and optional dirty-region compositor API.
- **PR #246:** made tile/layer snapshots fallible so allocation failures return before partially changing the document/history transition; added regression coverage and refreshed the lockfile.
- **PR #247:** migrated the Pure Rust picker bridge to the pinned JNI 0.22.4 typed string/signature APIs.

### Remaining gaps — do not overstate completion

- Android ToolType stylus classification, hardware pressure/tilt/buttons and palm rejection are not implemented/verified in the egui router.
- Full pointer-vs-panel and multi-contact conflict handling still needs tests on real Android input.
- Native .rpx save/open, autosave/recovery and PNG/JPEG/WebP export are not implemented.
- Custom canvas dimensions/name are not exposed in the gallery flow; new canvases use the current default dimensions.
- CPU incremental tile composition and the separate R/C/S phase-timing HUD are not yet part of the Pure Rust UI.
- Physical Android 15 lifecycle, rotation/resume, keyboard, stylus and sustained-performance acceptance remains outstanding.

### Java/JNI boundary clarification

The new drawing/rendering path is direct Rust and does not use core-ffi or the old Kotlin ViewModel/JNI command bridge. However, the current Android image picker still has a small project-owned Java WolfPaintGameActivity subclass and JNI callbacks under crates/dzp-ui-egui/src/android/image_picker.rs. It launches ACTION_OPEN_DOCUMENT and transfers a bounded direct ByteBuffer. Therefore the repository is not yet literally free of project-owned Java/JNI code. Keep this isolated from the core and treat its final replacement/removal as a distinct platform-integration task.

### Current CI status at this audit

At the time of this audit, main commit a726ab1a3a75ea1cc80d14c028db5c499584e71a had three post-merge workflows in progress: legacy application CI, Pure Rust Android APK CI and Rust workspace checks. The host Rust formatting/tests/Clippy job had completed successfully; cargo-deny and Android build/package jobs were still running. This is not a green-CI claim. Recheck the exact commit's Actions runs before describing them as passed.

### Next work order

1. Keep the existing UI crate and validate the full APK workflow on the latest main SHA.
2. Finish stylus/tool-type and pointer arbitration, then exercise it on Android hardware.
3. Implement durable .rpx save/open and crash recovery, followed by flattened export.
4. Add an end-to-end Android acceptance matrix for lifecycle, image import, layer/history rollback and sustained drawing.
5. Only then plan the separate legacy retirement PR. Keep app/, Gradle, core-ffi and legacy CI until the complete retirement gates earlier in this document pass.
