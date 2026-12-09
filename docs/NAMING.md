# Naming

**Product name:** DZP — Dzek Wolf Paint.

| Item | Value |
|---|---|
| Android package ID | `com.dzekiwolf.wolfpaintdz` |
| Launcher label | `DZP — Dzek Wolf Paint` |
| Active application crate | `crates/dzp-ui-egui` |
| Native shared library | `libmain.so` |
| Android activity | `android.app.NativeActivity` (framework-provided) |
| Native input callback | Winit Android backend → Rust `NativeMotionSample` callback |

The old Kotlin RustBridge namespace, `core-ffi` JNI crate and custom Java Activity have been removed. Android launches the Rust `android_main(AndroidApp)` entry through the framework NativeActivity. Winit owns the Android input queue and forwards NDK MotionEvent metadata directly to the Rust pointer router. RPX/image opening uses the egui browser for OS-accessible locations; exports use MediaStore. There are no Java-to-Rust callback exports.

The Android package ID should remain stable after the first public release because changing it creates a different installed application identity.

## Technical names that intentionally keep "rpx"

`rpx` names the project file format and raster engine, not the product:

- `.rpx` project archive format
- `RpxError` and RPX validation types
- `DZPWAL01` append-only recovery journal
- RPX-specific temporary file names and test fixtures
