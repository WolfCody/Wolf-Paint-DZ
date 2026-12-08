# DZP — Pure Rust Android migration

**Target:** Rust UI with egui/eframe, winit, Android NativeActivity and the glow OpenGL ES renderer.  
**Base snapshot:** main at `d13ec43fd3fc257db2289060d6a41a86d4571a85`.  
**Status:** see the authoritative current-main section immediately below. The older iteration snapshots later in this file are historical implementation notes and must not be read as the latest status.

## Current verified implementation — main `8d9356484bfe424733acfe07cd38162f319fe9aa` (2026-12-08)

This section is the authoritative current-state summary. Older iteration notes and audit matrices below are retained as historical records; where they say a feature is still pending, this section and the current source take precedence.

### Implemented Pure Rust path

- **Application shell:** the single active crate is `crates/dzp-ui-egui`; there is no duplicate `dzp-app`. Android enters through `android_main(AndroidApp)` using winit + framework NativeActivity, eframe/egui and the Glow GLES renderer. Package metadata, SDK levels, wolf icon, launcher declaration and 16 KiB linker flags already exist.
- **Direct raster path:** `EditorRuntime` calls the platform-independent `core-model`/`core-session` APIs. Document pixels, sparse tiles, strokes, history, layers and CPU composition stay in Rust. There is no Kotlin ViewModel command queue or Android Bitmap/SurfaceView canvas-copy path in the new editor.
- **UI:** Welcome, Gallery and Editor screens; multi-document lifecycle, lazy thumbnails, Brush/Eraser, five brush parameter profiles, size/hardness/opacity/flow/colour controls, runtime-backed layer management and configurable graphite-panel opacity.
- **Input:** egui pointer/touch, pressure/force where available, two-contact pan/zoom/rotation and cancellation on recognized second contact. This is not equivalent to Android stylus ToolType classification or verified hardware pressure/tilt/buttons/palm rejection.
- **Image import:** NativeActivity's isolated Java platform subclass launches ACTION_OPEN_DOCUMENT and transfers a bounded decoded direct buffer through a small JNI callback. Rust owns preview/transform and Apply; Apply adds one sparse layer in one Undo/Redo operation. This is not the legacy Kotlin-to-Rust drawing command bridge, but the source tree is not yet literally free of Java/JNI.
- **Projects:** `core-model` owns a bounded, versioned RPX v1 archive codec. The runtime loads managed projects from app-private `projects/`, exposes a Save project action, writes debounced full-RPX recovery snapshots under `autosaves/`, compares modification times on startup and restores the newest valid state (falling back to the saved project if recovery data is invalid). Integration tests cover autosave/restart recovery and manual-save promotion.
- **Important persistence distinction:** recovery uses complete atomic RPX snapshots after a quiet-period debounce. It is not an append-only write-ahead log; incremental operation/tile journaling and replay are still pending. App-private project storage is implemented; user-selected SAF project Open/Save As and flattened export are not.
- **Offline/build:** no INTERNET permission or runtime network client; pinned dependencies and committed Cargo.lock; CI uses `--locked` for Cargo validation/targets; NativeActivity APK uses cargo-rapk 0.24.0. The workflow checks manifest permissions, native ELF PT_LOAD 16 KiB alignment and APK zip alignment.

### Remaining gates

1. Android `ToolType::Stylus`, hardware pressure/tilt/buttons, eraser metadata and palm rejection, plus pointer/panel/multi-contact arbitration.
2. SAF project-file Open/Save As and flattened PNG/JPEG/WebP export, including large-file streaming and failure-safe output handling.
3. Append-only or tile/operation journal, replay/recovery and fault-injection tests if WAL-grade recovery remains a requirement.
4. Incremental tile-local CPU composition and the separate R/C/S phase-timing/memory HUD.
5. NativeActivity lifecycle, keyboard, rotation/resume, sustained drawing and stylus acceptance on emulator and a physical Android 15 device.
6. Feature-by-feature comparison against the legacy app, then a separate retirement PR. Keep `app/`, Gradle, `core-ffi`, JNI compatibility code and their CI until every acceptance gate passes.

**CI qualification:** main's post-merge NativeActivity APK, Rust workspace, and legacy Android workflow runs are being re-triggered after PR #266; do not treat queued/in-progress runs as passed. An Android APK/host CI pass still does not replace physical-device acceptance.

---

## Historical architecture boundary and implementation log

- `core-model`, `core-raster`, `core-brush`, `core-history` and `core-render` remain platform-independent.
- `DrawingSession` now lives in the platform-independent `core-session` crate. `core-ffi` temporarily re-exports it for the legacy Kotlin bridge until the final cleanup iteration.
- `dzp-ui-egui` is the active egui application entry point. It owns the editor UI and direct `EditorRuntime` connection to `core-session`. The active Android application crate is `dzp-ui-egui`; the duplicate scaffold `dzp-app` has been removed. The legacy `app/` Android project remains as a temporary fallback until the acceptance gates pass.
- Platform Android services (raw input metadata and the Storage Access Framework picker) will be isolated from the raster core.
- The CPU compositor remains the pixel-correct reference implementation. A GPU presentation path must be parity-tested against it.

## Previous GameActivity design note (superseded)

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
- The Pure Rust app uses the Android framework NativeActivity; the Java SAF adapter uses platform APIs only and requires no AndroidX Maven AAR.
- No third-party Maven coordinate is required by `dzp-ui-egui`; cargo-rapk compiles the Java NativeActivity shim against the pinned Android SDK.
- NativeActivity Java-shim compilation, APK packaging, manifest/offline checks, ELF 16 KiB alignment and device lifecycle must pass before the bootstrap is accepted.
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
9. **Android acceptance:** NativeActivity lifecycle, soft keyboard, rotation/resume and input must pass emulator tests and be exercised on the owner's Android 15 device.
10. **Offline/reproducible packaging:** committed lockfile and `--locked` build; no INTERNET permission or runtime network client; inspect every packaged native library for 16 KiB ELF alignment and APK zip alignment.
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

- **Application entry:** `dzp-ui-egui` is the active Rust UI crate. Android enters via `android_main` through winit/NativeActivity and uses eframe with the glow renderer. The event loop uses `ControlFlow::Wait` while idle.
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
- `.github/workflows/pure-rust-android.yml` is the new Pure Rust APK gate. PR #222 enabled `push: main` and expanded PR path filters to core crates/build policy. It runs formatting/tests/Clippy, Python checks, Android target checks, cargo-deny, NativeActivity APK build, no-INTERNET inspection, ELF 16 KiB verification and APK zip alignment.
- Do not treat a `startup_failure` without job records as a Rust compile/test failure. Do not claim CI green until a post-merge run for the exact main SHA completes successfully. Physical-device acceptance remains a separate gate.


## Current-source status refresh — 2026-12-08 (PR #247 validation)

This section supersedes earlier status statements in this document where they conflict with the current `main` source at `efbb0e8a63641fce898a4b03704abf6d8640277b`. PR #247 (`fix/android-saf-jni-0224-2026-12-08`) contains the JNI 0.22.4 compatibility fix for the Pure Rust image-picker callback; its Android checks must pass before that fix is considered accepted.

### Implemented in the Pure Rust UI

- `crates/dzp-ui-egui` is the one active Pure Rust application crate. Do not recreate the removed `dzp-app` scaffold.
- Android starts at `android_main(AndroidApp)` through winit/GameActivity. eframe uses the Glow GLES renderer; the event loop enters `ControlFlow::Wait` while idle.
- `EditorRuntime` uses the existing `core-model` and `core-session`; egui does not own a second persistent pixel model. Raster tiles, strokes, undo/redo and layer data remain in the Rust engine.
- Welcome and Gallery screens are wired to a session-local multi-document runtime: create documents with a validated name/width/height, list/select/close them, keep a separate drawing session/history per open document, and lazily render visible thumbnails. The UI caps its gallery texture cache at 32 entries. These documents are in memory only and are not durable across process termination.
- The editor provides Brush/Eraser, five parameter profiles (Soft, Balanced, Crisp, Sketch, Wash), size/hardness/opacity/flow and colour controls, Undo/Redo, finger-drawing toggle, and runtime-backed layer add/select/remove/rename/reorder/visibility/opacity/lock.
- Wide screens use docked brush/layer panels at the 560-point layout threshold; narrow layouts use floating windows. Panel opacity is adjustable from 55% to 100%, default 82%.
- The canvas uses a retained Glow texture and dirty-rectangle GLES `glTexSubImage2D` uploads. The CPU compositor is still a full-viewport recomposite on a dirty frame; dirty rectangles currently reduce GPU transfer, not CPU composition work.
- Basic two-contact pan/zoom/rotation and cancellation of a live stroke when a second contact is recognised are implemented. Touch force is forwarded when egui supplies it; otherwise the input path defaults to full pressure.
- The Android image-import flow is now connected in the Pure Rust UI: the NativeActivity SAF adapter starts `ACTION_OPEN_DOCUMENT`, bounds decoded RGBA8 data at 64 MiB, passes a direct buffer through JNI callbacks, then the egui UI provides a non-destructive transform preview, corner/move manipulation, two-touch transform, Cancel and Apply into a new raster layer/history operation. The Java NativeActivity subclass is an isolated Android platform shim, not a Kotlin UI or ViewModel/JNI command queue. PR #247 updates its Rust side to the typed JNI 0.22.4 string/signature APIs.

### Still incomplete or not accepted

- Native durable `.rpx` save/open, working-copy journal, autosave and crash recovery. The gallery is session-local; unsaved in-memory documents are lost when the process terminates.
- Android `ToolType::Stylus` classification and verified hardware pressure/tilt/buttons, eraser-tool metadata and palm rejection. Passing egui touch force is not proof of full stylus support.
- Complete pointer-priority routing and exhaustive multitouch conflict behavior on Android hardware.
- R/C/S phase timing HUD; current HUD reports FPS and selected memory categories, not the full requested timing breakdown.
- Incremental tile-local CPU compositing. Current dirty-rectangle optimization is on the GPU upload path only.
- Physical Android 15 device acceptance for launch, drawing, stylus, lifecycle, keyboard, rotation/resume and sustained performance.
- A fully modular UI source tree. `android.rs` remains a large app/screen/controller module and should be split before adding more editor features, with UI state kept separate from `EditorRuntime`.

### Android build and offline policy

- Root workspace already includes `crates/dzp-ui-egui`; the crate already has the Android package, NativeActivity, icon, SDK 26/target 37 metadata and `main` cdylib configuration.
- The project currently uses `cargo-rapk 0.24.0` in CI (not cargo-apk2). The Pure Rust workflow sets `CARGO_RAPK_PAGE_SIZE_KB=16`, builds the aarch64 APK, checks the manifest for INTERNET, checks all native ELF PT_LOAD alignments and runs 16 KiB APK zip alignment. aarch64 and x86_64 Rust target checks are included.
- `.cargo/config.toml` includes `-Wl,-z,max-page-size=16384` for aarch64, x86_64 and armv7 Android targets. Cargo commands use the committed lockfile and `--locked`.
- Root `jni = 0.21.1` remains part of the legacy `core-ffi` workspace bridge; `dzp-ui-egui` pins `jni = 0.22.4` for the isolated NativeActivity image-picker bridge. This is a temporary coexistence boundary until legacy retirement.
- The app must remain offline: no INTERNET permission and no runtime networking clients. Build-time dependency retrieval is separate from runtime permissions.

### Legacy retirement gates

Keep `app/`, Gradle/wrapper, `core-ffi`, the legacy JNI bridge and legacy CI. Remove them only in a separate cleanup PR after durable persistence, feature/input parity, Pure Rust APK and all package-policy checks, emulator tests, and physical Android 15 acceptance pass on the exact cleanup candidate. A successful host test or Android cross-target `cargo check` alone is not proof of a launchable/device-accepted APK.


## Current Android backend correction — NativeActivity (2026-12-08)

**This section supersedes the earlier GameActivity choice documented above.** The first Pure Rust APK attempt after merging the JNI 0.22.4 source fix reached Java compilation but failed because the javac classpath contained only the `games-activity:4.4.2` AAR. The compiler could not resolve its AndroidX AppCompat/Core superclass and window-insets interface.

The pinned `cargo-rapk 0.24.0` release documents that every Maven artifact must be listed explicitly (no transitive resolution) and that AARs which require resource/manifest merging are rejected. GameActivity's AndroidX class hierarchy is therefore a poor fit for this Gradle-free packaging path. The UI now uses the framework `android.app.NativeActivity` backend supported by the pinned winit/eframe versions.

- Both eframe and direct winit Android features are `android-native-activity`.
- The launcher activity is `WolfPaintNativeActivity`, a small Java subclass of `android.app.NativeActivity`. It uses only Android framework APIs for SAF and bounded image decoding; no AndroidX Maven AAR is required.
- Rust still enters through `android_main(AndroidApp)`. The `EditorRuntime`, egui screens, Glow canvas presenter, JNI 0.22.4 callbacks, offline/permission policy, `Cargo.lock`, Android target list and 16 KiB linker configuration are retained.
- The activity manifest continues to load native library `main`. The Java code remains a narrow platform adapter, not a Kotlin UI or a replacement for the Rust application.
- The backend change is **not accepted yet**: the NativeActivity APK must pass Java compilation, packaging, merged-manifest/no-INTERNET verification, every ELF 16 KiB check, APK zip alignment and post-merge CI. Emulator and physical Android 15 acceptance remain separate gates.

The former GameActivity section above is historical design context only; it is no longer the active build target.


## NativeActivity dependency cleanup (2026-12-08)

The merged PR #254 changed both eframe and winit to `android-native-activity` and the manifest now launches `WolfPaintNativeActivity`, which subclasses the Android framework `android.app.NativeActivity`. The prior AndroidX GameActivity and AndroidX Core Maven AARs were left in package metadata by the branch's parent PR. They are not part of the NativeActivity class hierarchy and are not required for the SAF shim.

The cleanup removes those two stale `android_libs` entries. The Pure Rust frontend then has no AndroidX GameActivity/Core Maven dependency, while the legacy Kotlin/Compose app continues to keep its own Gradle dependencies. No Cargo dependency or `Cargo.lock` change is expected.
