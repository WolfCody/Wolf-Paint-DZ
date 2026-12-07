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

## Android input metadata

Winit 0.30.13 currently maps every Android pointer to a normalized force value,
which is not sufficient to distinguish a finger from a stylus or palm. The pinned
Winit patch preserves Android `ToolType` without extending egui's generic event
API: stylus pressure remains 0..1, eraser uses -1, palm uses -2, and finger/mouse
uses `None`. DZP rejects palm contacts and prevents finger contacts from taking
priority over an active stylus. The sentinel encoding is tested in the Rust UI
crate and the Winit source patch has its own Python regression test.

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
