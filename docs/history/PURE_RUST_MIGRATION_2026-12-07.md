> Historical migration log from 2026-12-07. Its status statements and retirement instructions are superseded by the current document at ../PURE_RUST_MIGRATION.md. This file is retained only for implementation history; do not use it as the current release checklist.

# DZP — Pure Rust Android migration

## Current migration branch status — 2026-12-08

The `pure-rust-only-release` branch makes the Pure Rust ARM64 APK the only Android build path:

- The legacy `app/` Kotlin/Compose project, Gradle wrapper/configuration, duplicate Gradle workflow and duplicate standalone Rust workflow have been removed.
- The legacy `core-ffi` RustBridge JNI crate and Python `scripts/` directory have been removed. The active workspace now builds the shared Rust engine and `dzp-ui-egui`.
- `.github/workflows/pure-rust-android.yml` is the only workflow and builds one `aarch64-linux-android` release APK. The extra x86_64 APK/emulator compilation has been removed to avoid a second APK build.
- `cargo xtask` now owns the offline source scan, APK size/ABI/ELF 16 KiB checks and aapt2 manifest checks. `cargo-deny` owns dependency bans, source and license policy.
- One project-owned Java source remains: `crates/dzp-ui-egui/android/java/.../WolfPaintNativeActivity.java`. It is a platform adapter for SAF result callbacks, MotionEvent metadata and system-window insets, not the old Kotlin UI. It must be replaced before the repository can truthfully claim zero Java files.
- Physical Android 15 stylus, pressure, tilt, palm-rejection and lifecycle acceptance is still pending. Tilt-sensitive brush geometry and custom texture-tip import are not implemented. The supplied `.ipcfg` brush backup has not yet been parsed; wait for the clean-settings comparison sample before defining its binary schema.

This branch is a migration proposal; `main` is unchanged until the branch is merged. The sections below that describe earlier migration snapshots are retained as historical records and do not override this status.

**Target:** Rust UI with egui/eframe, winit, Android NativeActivity and the glow OpenGL ES renderer.  
**Historical base snapshot:** main at `68827d52432aa98f93fe601cede3218d071237de` (2026-12-08).  
**Historical status:** The earlier main snapshot described an active Pure Rust frontend connected to the shared Rust session/raster engine, with gallery/document lifecycle, runtime-backed layers, bounded image import, RPX persistence/recovery, WAL and SAF exchange. Its x86_64 emulator build and legacy-retirement notes are superseded by the current branch status above.

## Architecture boundary

- `core-model`, `core-raster`, `core-brush`, `core-history` and `core-render` remain platform-independent.
- `DrawingSession` lives in the platform-independent `core-session` crate. The legacy `core-ffi` JNI re-export has been removed from this migration branch.
- `dzp-ui-egui` is the only Android application crate and owns the editor UI plus direct `EditorRuntime` connection to `core-session`. The old `app/` project and Gradle build tree have been removed from this branch.
- Platform Android services (raw MotionEvent metadata, system SAF intents and bounded file/image transfer) are isolated in the NativeActivity adapter and Rust UI bridge; the raster core remains platform-independent.
- The CPU compositor remains the pixel-correct reference implementation. A GPU presentation path must be parity-tested against it.

## Previous GameActivity design note (superseded)

This is a historical design note. The current app uses Android NativeActivity through winit and retains one small project-owned Java subclass for SAF, MotionEvent and window-inset callbacks. The legacy Kotlin RustBridge/core-ffi application bridge has been removed.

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
- The Pure Rust app uses the Android framework NativeActivity; the remaining Java SAF/input/insets adapter uses platform APIs only and requires no AndroidX Maven AAR.
- No third-party Maven coordinate is required by `dzp-ui-egui`; cargo-rapk compiles the remaining Java NativeActivity adapter against the pinned Android SDK.
- NativeActivity adapter compilation, APK packaging, manifest/offline checks, ELF 16 KiB alignment and device lifecycle must pass before release acceptance.
- The current UI includes the gallery/editor, runtime-backed layers, five parameter profiles, image picker/transform/Apply and RPX persistence/export. Physical stylus/palm acceptance, tilt-sensitive brush geometry and custom texture-tip import remain incomplete.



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
- The CPU compositor now updates only the requested dirty frame region; the GLES presenter uploads the same region. This is dirty-rectangle frame-region composition, not a tile-local GPU renderer.
- egui Touch force is forwarded when available and multi-touch deltas pan/zoom/rotate. Android ToolType classification, device-specific stylus pressure/tilt/buttons and palm rejection remain unverified/unimplemented in the Pure Rust path.
- Gallery/document lifecycle, lazy thumbnails, runtime-backed layers, bounded SAF image import/transform/Apply and app-private `.rpx` save/reopen are implemented; remaining work is stylus/input parity, user-selected project-file export/import and full device acceptance.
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

- NativeActivity SAF RPX Open/Save As and flattened PNG export are implemented. Flattened JPEG/WebP export and append-only operation/tile journal replay remain pending. Current app-private RPX snapshots persist across process restarts; autosave is not a WAL.
- Android `ToolType::Stylus` classification and verified hardware pressure/tilt/buttons, eraser-tool metadata and palm rejection. Passing egui touch force is not proof of full stylus support.
- Complete pointer-priority routing and exhaustive multitouch conflict behavior on Android hardware.
- R/C/S phase timing HUD; current HUD reports FPS and selected memory categories, not the full requested timing breakdown.
- Tile-local dirty compositing below the frame-region API is a future optimization; the current CPU compositor already recomputes only dirty frame rectangles.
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

## Current persistence and render implementation — 2026-12-08 (PRs #251, #258–#270)

This addendum supersedes earlier statements above that describe the Pure Rust gallery as memory-only, say that Apply or `.rpx` are not implemented, or say that CPU dirty-region composition is pending. The persistence recovery selection syntax is corrected by merged PR #270; document-transition flushing is in merged PR #268. Exact-head CI and physical Android acceptance remain independent gates.

- **Import pipeline:** the Android framework `NativeActivity` adapter launches `ACTION_OPEN_DOCUMENT`. Bounds-first decoding limits the straight-alpha RGBA8 image payload to 64 MiB before Rust preview allocation. The editor supports move, scale/rotate and perspective-corner changes; Cancel is non-destructive.
- **Transactional Apply:** Apply rasterizes into a separate sparse raster layer. `DrawingSession` reserves tile/active-operation memory before publication, rolls back partial pixels/layer on failure, and records one layer+tile history operation.
- **`.rpx` persistence:** `core-model::rpx` uses deterministic versioned ZIP32 stored entries, bounded manifest parsing, canonical tile paths, CRC-32, and exact premultiplied RGBA8 tiles. Saving writes and syncs a same-directory temporary file, verifies it, then atomically renames it. Opening builds an unpublished candidate and charges each tile to the Engine-wide 512 MiB budget.
- **Autosave/recovery:** `EditorRuntime` assigns durable document IDs and writes app-private RPX recovery snapshots after committed edits. The egui event loop schedules a debounced save; startup restores project and recovery snapshots to the gallery and surfaces errors. Explicit Save writes a durable project snapshot.
- **Canvas/render:** new documents accept a validated name and custom dimensions (2048×2048 remains the default). The CPU compositor updates only the accumulated dirty rectangle, and GLES uploads the same area with `glTexSubImage2D`.

### Remaining boundaries

- Current project Save/Open uses app-private storage; PR #289 also connects SAF project Open/Save As and flattened PNG export. JPEG/WebP remain separate work.
- Autosave is triggered after a committed edit and cannot checkpoint an uncommitted pointer stroke.
- RPX v1 is raster-only, stored-only ZIP32. Unsupported ZIP features and non-raster documents are rejected.
- The 512 MiB figure limits Engine tile payloads, not total process RSS.
- Stylus ToolType/tilt/buttons, palm rejection, comprehensive input validation, and physical Android 15 acceptance remain pending.
## Current SAF exchange/export status — main 4fe4f87d3f6e451831d9d42fdea0f280bf03067b (2026-12-08)

PR #289 wires the existing bounded Rust/NativeActivity file bridge to the editor UI. This supersedes earlier addenda that say project-file SAF or all flattened export is pending.

- **Open RPX from device:** NativeActivity launches ACTION_OPEN_DOCUMENT, streams the chosen content URI into a bounded app-private staging file, then Rust validates and opens it through the RPX v1 reader.
- **Save As RPX:** Rust writes and validates a local RPX snapshot first; NativeActivity launches ACTION_CREATE_DOCUMENT and streams the completed file to the selected provider. A canceled or failed copy does not replace the internal canonical project.
- **Export PNG:** Rust renders the full document at document resolution (not the rotated/zoomed editor viewport), encodes a bounded RGBA PNG with the internal streaming encoder, then NativeActivity streams it to the chosen destination.
- **Bridge boundary:** Rust calls the zero-argument Java NativeActivity picker methods; Java owns only system intents and bounded ContentResolver file-copy. Pixel/document rendering and archive validation remain in Rust. This is still a narrow Java/JNI platform shim, not a Kotlin UI or drawing-command bridge.
- **Still pending:** flattened JPEG/WebP, append-only operation/tile WAL, advanced export options, stylus ToolType/tilt/buttons/palm rejection, and physical Android 15 validation. Keep app/ and Gradle fallback until all feature/CI/device gates pass.


## Native stylus input bridge (implemented, device acceptance pending)

The Android NativeActivity adapter mirrors touch and stylus MotionEvent data into a bounded Rust queue before forwarding the original event to the platform. Samples include pointer ID, ToolType, historical and current coordinates/timestamps, pressure, tilt, orientation and button-state bits. The Rust UI consumes this metadata on the egui thread and uses the same One-Euro filter/brush resampler for stylus paths.

The pure-Rust StylusGuard blocks finger drawing while a stylus/eraser is hovering or in contact and for 450 ms after exit/release. Palm tool events are never treated as drawing input. Two-finger navigation remains independent and cancels an in-flight stroke on gesture handoff. Hardware eraser events temporarily enable the engine eraser and restore the previous brush settings on release/cancel.

Still required before deleting legacy Android components: verify ToolType and hover routing on a physical Android 15 device, measure pressure curves across supported pens, exercise palm rejection on real hardware, and decide whether tilt/orientation should drive brush-shape dynamics. The current code captures tilt/orientation and exposes them in the pen status line but does not yet alter brush geometry based on tilt.


## Verified current-main snapshot — PRs #320 and #321 (2026-12-08)

**Main:** `3898ec7a36aef3bec68aea8a0038f5f5490b8adc`.

- **PR #320:** fixed the Pure Rust Android UI compile break by removing the obsolete duplicate SAF export/event path, routing toolbar exports through the current SAF handlers, using the egui 0.38 multi-touch fields and current `EditorRuntime::apply_viewport_gesture` API, restoring import-quad drag/corner editing and implementing the required eframe app trait. Android ARM64 and x86_64 target checks passed.
- **PR #321:** fixed NativeActivity Java compilation by removing duplicate JNI declarations and using an application-private negative palm sentinel that Rust maps to `PointerToolType::Palm`. The real Android MotionEvent tool IDs remain unchanged.
- **APK evidence:** Pure Rust Android APK workflow run [48003531618](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48003531618) passed build, manifest/offline permission, ELF 16 KiB PT_LOAD and APK ZIP alignment checks and uploaded the `dzp-pure-rust-debug-apk` artifact. The exact post-merge main workflow was still running at the time of this addendum.
- **Remaining acceptance:** launch and exercise the Pure Rust APK on an emulator and the owner's physical Android 15 device; verify gallery/editor lifecycle, stylus ToolType/pressure/hover, real palm rejection, cancellation, rotation/resume, sustained drawing and memory. Tilt/orientation are captured but not yet used for brush geometry.
- **Retirement:** `app/`, Gradle and `core-ffi` remain only as the compatibility fallback. Do not remove them until all 12 acceptance gates in this document have passed and replacement CI covers all legacy-only checks.



## Verified main follow-up — PRs #323–#325 (2026-12-08)

**Main:** `68827d52432aa98f93fe601cede3218d071237de`.

- **PR #323:** Pure Rust Android workflow now builds a second x86_64 NativeActivity APK and launches it in an Android 15 API 35 Google APIs emulator. The smoke checks `am start`, process survival after a tap, and absence of fatal Java/native crash signatures. It is a bounded launch/input smoke, not a full gallery/editor or drawing assertion.
- **CI state:** exact-main Pure Rust run [48006360441](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48006360441) was queued at this audit; earlier PR-branch run [48005195716](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48005195716) had passed Rust/Android target/dependency checks and was building the arm64 APK. Record emulator acceptance only after the API 35 step completes green.
- **PR #324:** fixed the last-sample Palm bypass so both historical and current Android MotionEvent samples use `normalizedToolType(event, pointer)`.
- **PR #325:** added Python regression coverage for current/history normalization and app-private Palm sentinel mapping. The PR head host suite passed 176 Python tests with zero failures.
- **Physical Android 15 acceptance remains mandatory:** verify a real stylus's ToolType, pressure curve, hover, hardware eraser, actual palm rejection, stroke cancellation, rotation/resume and sustained drawing/memory. The emulator tap test cannot prove these hardware behaviours.
- **Legacy retirement remains blocked until all acceptance gates pass:** keep `app/`, Gradle/wrapper, `core-ffi` and legacy validation intact. The only Gradle module is the legacy `:app`; `core-ffi` supports that fallback, while the remaining Rust crates are part of the active shared engine/frontend.


## Current UI decomposition follow-up — 2026-12-08

The Android egui shell is now split into dedicated gallery, image-import, input-router, panel, persistence, presentation and diagnostics modules. PR #339 adds reusable mobile-first UI components; PR #340 adds touch ownership and panel-priority handling. The next small structural slice moves the remaining SAF project exchange and project-directory scan into `android/persistence.rs`, and NativeActivity startup/event-loop ownership into `android/lifecycle.rs`.

See [ANDROID_UI_REFACTOR_PLAN.md](ANDROID_UI_REFACTOR_PLAN.md) for the dependency boundaries, R/C/S instrumentation design, tilt-sensitive brush plan, memory accounting rules and parity acceptance sequence. This does not change the fact that R/C/S timings and tilt-driven brush geometry are pending, and physical Android 15 acceptance remains mandatory.


## Mobile-first egui editor layout (2026-12-08)

The Pure Rust editor now uses a single 52 dp top bar, a phone-and-tablet brush rail, compact floating drawers below 600 dp, dockable brush/layer panels from 600 dp, a dedicated color drawer, and an opt-in two-line diagnostics HUD. The existing `CanvasInputGate` and stylus routing remain the pointer-ownership boundary. See [EGUI_MOBILE_FIRST_UI.md](EGUI_MOBILE_FIRST_UI.md).

The HUD reports measured runtime render and GL texture-transfer durations. EGL surface-swap timing is not exposed by the current eframe callback and is shown as unavailable, not zero. Check exact-head CI and physical Android acceptance independently.
