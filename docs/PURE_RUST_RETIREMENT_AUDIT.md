# Pure Rust source-retirement audit

**Audit date:** 2026-12-09  
**Scope:** current `feat/zero-java-native-retirement` branch  
**Android launcher:** framework `android.app.NativeActivity`

## Current source inventory

The migration branch removes the last custom Android Java Activity and the SAF Activity-result bridge.

| Inventory item | Current branch |
|---|---:|
| Java source (`.java`) | 0 |
| Kotlin source (`.kt`) | 0 |
| Gradle application/wrapper paths | 0 |
| Custom NativeActivity subclass | 0 |
| Java source directory in Cargo metadata | 0 |
| Framework launcher Activity | `android.app.NativeActivity` |
| Android distributable target | ARM64 / `aarch64-linux-android` |

The legacy Kotlin/Compose `app/` project, Gradle wrapper/configuration, old `core-ffi` bridge and Python `scripts/` tooling were retired earlier. The source gate in `cargo xtask check-project` rejects Java/Kotlin/Python files and legacy Gradle/application paths, and now also verifies that the Android package does not declare `java_sources` or the removed custom Activity and that the launcher names the framework NativeActivity.

The APK validator rejects DEX entries (including `classes.dex` and multidex variants). This is a build-time acceptance condition; it must be verified against the exact final APK rather than inferred from the source inventory.

## Replaced Android framework glue

### Entry and lifecycle

`android.app.NativeActivity` is provided by the Android framework and is declared directly in Cargo Android application metadata. The Rust `android_main` entry and Winit event loop own the application lifecycle. There is no custom Activity class or application Java source.

### Window insets and focus

The app computes its safe area from `AndroidApp::content_rect()`. The pinned Winit Android backend now requests a redraw when NativeActivity content-rectangle or inset events are received; egui samples the updated native content rectangle on the next frame. Lost focus cancels active pointer input. This replaces the Java `WindowInsets` listener and focus callback.

The implementation uses Android's NDK NativeActivity content-rect/inset events, not a custom Java listener or a JNI `getRootWindowInsets` callback. Physical Android 15 testing is still required for IME, status/navigation bars, cutouts and orientation changes.

### MotionEvent and stylus input

Winit already owns Android's input queue. The vendored Winit 0.30.13 patch exposes an opt-in Rust callback that receives NDK MotionEvent data during Winit's existing queue dispatch. It forwards pointer ID, action, tool type, coordinates, pressure, tilt, orientation, button state, event time and historical samples into the existing bounded Rust pointer queue. It does not read the queue a second time.

The existing Rust pointer router, stylus guard, pressure/tilt shaping, stroke state and focus-loss cancellation remain responsible for app behavior. Physical digitizer calibration and palm/latency acceptance remain open.

### Open/import and export

SAF was removed because standard NativeActivity does not expose the Java Activity-result trampoline required by `ACTION_OPEN_DOCUMENT` and `ACTION_CREATE_DOCUMENT`.

The replacement workflow is:

- The built-in egui browser navigates app-private projects and shared-storage folders that Android exposes. RPX files are opened through the existing Rust validator. Images are copied to bounded app-private staging and decoded via Android's platform BitmapFactory API called from Rust JNI; transform preview and transactional Apply remain in Rust.
- RPX exports are prepared through the existing atomic RPX save path and streamed to MediaStore Downloads at `Download/WolfPaint`.
- PNG/JPEG/lossless-WebP exports use the existing Rust atomic encoders and are streamed to MediaStore Images at `Pictures/WolfPaint`.
- MediaStore items remain pending during write. JNI streaming uses fixed-size reusable chunks, validates the byte count and deletes incomplete rows on failure.

Android scoped storage is an intentional product constraint. Image media permissions do not grant unrestricted read access to arbitrary RPX documents created by other apps in Downloads/Documents. The browser reports inaccessible paths; DZP does not request `MANAGE_EXTERNAL_STORAGE`. Public MediaStore export requires Android 10/API 29 or newer; app-private project save remains available.

## Offline and artifact policy

The APK must not request `android.permission.INTERNET` and runtime code must not use networking clients. Cargo dependencies are pinned and built with `--locked`. JDK 17 remains installed in CI for `keytool` signing utilities only; it is not used to compile app Java source.

The single Android workflow must enforce:

1. Formatting, workspace tests and strict Clippy.
2. `cargo xtask check-project` and `cargo xtask check-offline`.
3. ARM64 Android target compilation and `cargo deny check bans licenses sources`.
4. Release APK build through cargo-rapk with 16 KiB page-size configuration.
5. Manifest checks for the framework NativeActivity launcher, absence of INTERNET and non-debuggable release.
6. APK checks for no DEX entries, ARM64-only native code, ELF PT_LOAD alignment, ZIP alignment and the 48 MiB size ceiling.

## Remaining acceptance gates

- [ ] Exact current branch head passes the complete Android workflow.
- [ ] Final APK is generated and the DEX scan confirms no `classes*.dex` entries.
- [ ] ARM64 ELF PT_LOAD segments and APK ZIP native-library offsets pass 16 KiB checks.
- [ ] Install and launch on Android 15; verify orientation, resume/suspend, edge-to-edge insets, IME and sustained drawing.
- [ ] Verify physical stylus tool type, pressure, tilt, eraser, buttons, pointer priority, palm rejection and latency.
- [ ] Verify MediaStore exports, scoped image permission behavior and bounded local image import.
- [ ] Verify RPX manifest/tile CRC validation, atomic save/open and WAL recovery on device.
- [ ] Add an Android 15 emulator smoke test; current workflow builds only the distributable ARM64 target.

## Audit conclusion

The source-level Java retirement is implemented on this branch: zero Java/Kotlin source files, no custom Activity, no SAF Activity-result bridge, and a framework NativeActivity launcher. The build now contains explicit source-tree and DEX rejection gates. **This is not yet a release acceptance claim:** exact-head CI, final APK inspection and physical Android 15 testing must pass before the migration can be marked complete.
