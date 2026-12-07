# DZP — Pure Rust Android migration

**Target:** Rust UI with egui/eframe, winit, Android GameActivity and the glow OpenGL ES renderer.  
**Base snapshot:** main at `d13ec43fd3fc257db2289060d6a41a86d4571a85`.  
**Status:** Iteration 1 foundation in progress; this document records actual implementation status, not aspirational feature claims.

## Architecture boundary

- `core-model`, `core-raster`, `core-brush`, `core-history` and `core-render` remain platform-independent.
- The current `DrawingSession` implementation is still inside `core-ffi`; it must be moved to a new `core-session` crate before the JNI crate can be removed.
- `dzp-app` is the new egui application entry point. It will own the app state, editor panels and GL texture presentation.
- Platform Android services (raw input metadata and the Storage Access Framework picker) will be isolated from the raster core.
- The CPU compositor remains the pixel-correct reference implementation. A GPU presentation path must be parity-tested against it.

## Android GameActivity constraint

The Rust `game-activity` backend requires an AndroidX `GameActivity` launcher class. A small Java subclass is therefore retained solely as a platform bootstrap. It loads the Rust shared library and contains no UI or editing logic. The old Kotlin/Compose interface and its application JNI bridge are not part of the target architecture.

## Iterations

1. **Application scaffold:** egui/eframe + glow, GameActivity event loop with `ControlFlow::Wait`, offline manifest, 16 KiB native linker alignment and icon migration.
2. **Engine and presentation:** move session logic out of JNI, connect documents/brush/history directly, upload changed canvas regions to a GL texture.
3. **Input:** stylus pressure, tool priority, palm rejection and two-finger viewport gestures.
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
- The AndroidX GameActivity AAR is verified against the committed SHA-256. Its one-time checksum bootstrap must be reviewed and committed before APK packaging.
- GameActivity packaging and AndroidX classpath must pass an APK/manifest/device gate before the bootstrap is considered complete.


## Current-main addendum — migration policy and verified hand-off (2026-12-07)

**Reviewed main:** `8f7cc57b25e9bb93564aea5f4b172d76e32edfd2` (PR #178 merge). This addendum is authoritative for the staged Pure Rust transition. Earlier sections describe the initial scaffold and remain historical where their status differs from this addendum.

### Owner-approved retirement policy

The project owner has approved completing the migration to a Pure Rust Android application, including the eventual retirement of the legacy Kotlin/Jetpack Compose/Gradle/application-JNI path. This approval is for a **staged retirement after acceptance gates**, not permission to delete the working legacy path before its replacement is ready.

Until every gate below passes, keep `app/`, the Gradle wrapper/project, `core-ffi`, the current JNI bridge, legacy checks, and their CI workflow available. Do not delete them, disable their validation, or silently replace their function catalogue rows with placeholders merely to make the Pure Rust workflow green.

### Verified state at this main

- The platform-independent raster crates remain in the workspace: `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render`.
- **PR #178** extracted `DrawingSession` into `core-session`. The session now has a platform-independent home; this is a prerequisite for retiring JNI, not proof that JNI is already removable.
- `core-ffi` and its JNI bridge still exist as the legacy Android adapter.
- `crates/dzp-ui-egui` is the Android GameActivity/eframe/egui/Glow application target. Its Android activity shim is Java platform bootstrap only; it must not grow application UI or drawing logic.
- `app/`, Kotlin/Compose sources, Gradle files and the legacy Android workflow remain in the repository as the verified fallback.
- `crates/dzp-app` is an earlier scaffold directory; the current Cargo workspace/Android packaging target is `crates/dzp-ui-egui`. Do not treat the mere presence of either directory as proof of a launchable replacement APK.
- **PR #179 is open, not merged at this snapshot.** Its proposed first integration slice creates a 1024×1024 raster document, attaches a `DrawingSession`, routes basic finger drag to the Rust brush, exposes basic brush size and Undo/Redo, and uploads a full egui texture after dirty changes. Its own description explicitly leaves stylus classification/pressure, palm rejection, multi-touch gestures, dirty-rectangle GPU uploads, layer UI, gallery and SAF import for later. Treat this work as pending until its tests and merge complete.

### Acceptance gates before removing legacy Android code

The final cleanup PR may delete the old application path only after all of these have evidence in the Pure Rust path:

1. **Document lifecycle:** create, list, select, open and close raster documents; show lazy thumbnails in the gallery. No fake gallery cards or UI-only document state.
2. **Raster parity:** connect the existing `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session` behaviours without duplicating document pixels in the UI.
3. **Editing:** brush and eraser settings, pressure-aware stylus strokes, finger-draw mode, pan/zoom/rotation, cancel-on-second-contact, and reliable Undo/Redo ordering.
4. **Layer parity:** add/remove/select/rename/reorder, visibility, opacity and edit lock; locks must cancel/rollback live strokes and reject new writes until unlocked.
5. **Image import:** Rust-owned bounded RGBA8 source (64 MiB limit), platform picker, non-destructive preview/Cancel, transform controls and transactional Apply into exactly one raster layer/one history unit.
6. **Rendering:** CPU compositor remains the pixel-correct oracle. Demonstrate parity before enabling a GPU path. Dirty-region upload via `glTexSubImage2D` is the target; any temporary full-texture fallback must be measured and documented rather than presented as dirty-rect support.
7. **Memory invariants:** retain the existing 512 MiB unique tile-payload budget, 128 MiB shared active-stroke reservation, 64 MiB per-stroke cap and 256 MiB per-session history budget. Report auxiliary buffers separately; these are not a process-RSS guarantee.
8. **Android integration:** GameActivity launch/resume/rotation/soft keyboard and pointer routing pass emulator tests and are exercised on the owner's Android 15 device. The Android entry point may use the minimal Java GameActivity subclass, but no Kotlin UI or application JNI bridge remains in the end state.
9. **Packaging and offline policy:** exact `Cargo.lock`, `--locked` builds, no `android.permission.INTERNET`, no runtime network client, checksummed build-time GameActivity artifact, all packaged native libraries 16 KiB aligned and APK zip alignment verified.
10. **Repository validation:** Pure Rust host tests, Android target checks, Clippy, formatting, Python policy tests, cargo-deny, APK/manifest/ELF inspection and instrumented smoke tests pass on the exact merge candidate. Physical-device acceptance is reported separately from CI.
11. **Recovery and ownership:** retain a reproducible legacy fallback/artifact until the replacement APK has passed the above gates. Remove obsolete workflows/checkers only in the same final cleanup PR that installs equivalent Pure Rust checks.

### Reporting rules

- A feature present in the old Kotlin/JNI app is **preserved in the repository**, not yet **ported to Pure Rust**, until the new path invokes the actual Rust engine and has a meaningful test.
- A PR branch, draft, successful host test or successful Cargo check is not evidence that a release APK launches on Android.
- Do not claim dirty-rectangle updates, full stylus/palm handling, gallery parity, import/Apply parity or physical-device acceptance unless the exact implementation and test evidence exist.
- If a parity gate fails, keep both architectures and fix the new path; do not weaken or delete the legacy test to hide the regression.
