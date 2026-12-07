# DZP — Pure Rust UI migration

## Architecture decision

The native application shell is introduced as crates/dzp-app: eframe owns the
window and event loop, egui owns every application surface, and glow is the
selected renderer. The workspace raster engine remains the source of truth for
pixels and documents:

- core-model: document model, handles, layers and shared tile-memory budget.
- core-raster: sparse 256 × 256 RGBA8 premultiplied-alpha tile storage.
- core-brush: pressure-aware sampling, dab generation and sparse stroke coverage.
- core-history: bounded copy-on-write undo/redo snapshots.
- core-render: viewport transforms, image import and CPU compositing.
- core-ffi: transitional legacy surface; it is intentionally not a dependency
  of the new dzp-app crate and is removed in the final cleanup iteration.

The Java source under crates/dzp-app/android/java is a lifecycle/bootstrap shim
only: it subclasses Android GameActivity and loads libdzp_app.so. It contains no
UI, document model, drawing tools, Kotlin, or application JNI bridge.

## Iteration plan

1. Native shell and APK: pin eframe/winit, add android_main, configure
   GameActivity, preserve the wolf icon, disable INTERNET permission and force
   16 KB ELF load-segment alignment.
2. Raster bridge: move the reusable drawing-session state out of the JNI
   surface, connect egui input to the existing Rust engine, and update a retained
   GL texture by dirty rectangle rather than copying full frames.
3. Input routing: prioritize egui controls, route stylus pressure, reject
   palm contacts, cancel a one-finger stroke when a second contact begins, and
   transform the camera with two fingers.
4. Editor UI: restore the graphite gallery/editor, brush presets and controls,
   adaptive layer dock, image-import handles and performance/memory HUD.
5. Native integration cleanup: add the system document picker from Rust,
   remove the old app/, Gradle, Kotlin and JNI surfaces, and replace legacy
   checks/workflows with Cargo-only validation.

## Event-loop and battery policy

The new shell uses eframe::run_native; it does not schedule unconditional
repaints. In eframe 0.38, the Winit integration selects ControlFlow::Wait
when no repaint is pending, and WaitUntil only when a timed repaint is due.
This leaves the event thread asleep while the UI is idle.

## GameActivity packaging

Winit's android-game-activity backend needs the Android GameActivity Java
classes in addition to the Rust native library. The build script stages the
versioned androidx.games:games-activity:4.4.2 AAR classes into cargo-apk2's
classes directory before its Java compilation and DEX packaging step. This
keeps Gradle out of the build while preserving GameActivity's Android input and
text-input behavior.

The APK remains offline-only: no Internet permission or runtime networking
client is part of the target design. Maven access is a build-time artifact fetch,
not an application capability. The AAR version is pinned in
scripts/prepare_game_activity.sh; the downloaded archive is ZIP-validated and
its expected GameActivity class is checked before packaging.

## Validation gates

- cargo fmt --all --check
- cargo metadata --locked --format-version 1
- cargo test --workspace --locked
- cargo clippy --workspace --all-targets --locked
- cargo deny check bans licenses sources
- scripts/check_pure_rust_apk.py checks the packaged native ABIs, 16 KB ELF
  segment alignment, DEX presence and absence of INTERNET permission.

The repository currently has a Gradle-based workflow and JNI-specific consistency
checks. They remain untouched during the staged migration so the existing app
continues to be verifiable until the final replacement iteration.
