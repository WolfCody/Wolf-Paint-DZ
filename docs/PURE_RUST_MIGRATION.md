# Pure Rust UI migration

## Status

The migration is in progress. The existing app directory, Kotlin/Compose
application, Gradle build and JNI engine remain the production path until a
separate Pure Rust APK is built, inspected on Android and accepted by CI. Do
not delete legacy files as part of the initial scaffold.

The first implementation branch adds an Android-only dzp-ui-egui crate. It is
intentionally a shell: it proves the Android entry point and renderer selection
before the existing raster session is moved out of core-ffi.

## Stage 1 scaffold

- UI framework: eframe 0.38.0, with default-features disabled and only
  default_fonts, glow and android-game-activity enabled.
- Android glue: the AndroidApp type is imported through
  winit::platform::android::activity so the app uses Winit's pinned
  android-activity implementation without a second glue version.
- Winit: 0.30.13.
- Activity: AndroidX GameActivity 4.4.0, resolved from Google's Maven
  repository by the pinned cargo-rapk tool. No project Kotlin/Java source or
  Gradle project is required for this AAR-only integration.
- APK tool: cargo-rapk 0.24.0 is pinned in the Pure Rust CI workflow because
  its Maven AAR support is required for the GameActivity backend. It is a
  build-time tool, not an installed-app dependency.
- Package: com.dzekiwolf.wolfpaintdz, min SDK 26, target SDK 36.
- The existing wolf launcher artwork is copied into the Rust crate's Android
  resources; the original app resource remains untouched.
- Android linker flags request 16 KiB maximum page size for the three pinned
  Android targets. CI checks every native ELF in the APK and verifies APK
  zip alignment.
- The app manifest is generated without any declared permissions; the CI
  gate rejects android.permission.INTERNET.

Eframe owns the Winit event loop. Eframe's native runner switches to
ControlFlow::Wait when there is no pending repaint and uses WaitUntil only
when a future repaint has been scheduled. This keeps the idle UI from spinning
a continuous render loop.

## Why cargo-rapk rather than cargo-apk2

The winit android-game-activity backend needs the AndroidX GameActivity AAR
and its classes in the packaged APK. cargo-apk2 does not document first-class
Maven AAR resolution in its manifest options. cargo-rapk is a reproducible
fork that resolves pinned Maven coordinates, merges the AAR's manifest,
resources, DEX and native libraries, and supports 16 KiB APK alignment.
This changes only the APK packaging tool; the application UI and editor remain
Rust. If this packaging path fails its CI checks, stop before deleting any
legacy Android code.

## Preserved engine boundaries

The raster engine remains authoritative and is not rewritten as part of this
UI migration. Sparse 256 x 256 premultiplied RGBA8 tiles, brush sampling,
pressure interpolation, layers, copy-on-write history and current memory
budgets must remain covered by their existing tests.

DrawingSession currently lives in core-ffi; this is a migration blocker
for direct Rust UI integration. The next engine step must move that session
and shared stroke-budget ownership into an FFI-independent crate. The JNI
crate should then become a thin compatibility adapter until the final
retirement stage.

The CPU compositor does not yet expose the dirty-rectangle contract required
by the new GPU presenter. Add and test that API before relying on partial
glTexSubImage2D uploads. A full-frame upload is an acceptable temporary
parity baseline, not the final performance path.

## Build prerequisites and local commands

Use the exact toolchain in rust-toolchain.toml, Android NDK
28.2.13676358, Android platform 36 and Build Tools 36.0.0.

~~~
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-rapk --version 0.24.0 --locked
cargo rapk build --package dzp-ui-egui --target aarch64-linux-android --locked
~~~

The CI workflow also runs host tests, Android target checking, cargo-deny,
APK permission inspection, ELF PT_LOAD alignment checks and zipalign -P 16.

## Exit criteria before legacy cleanup

1. A signed or debug Pure Rust APK builds from the committed lockfile.
2. CI proves no INTERNET permission and 16 KiB alignment for every native
   library, including GameActivity's bundled native components.
3. The APK launches on a physical Android device and supports the Android
   soft keyboard.
4. Canvas, stylus pressure, two-finger navigation, image import, layer actions,
   gallery behaviour and undo/redo have parity acceptance tests.
5. The old app can be removed only after all preceding gates pass.
