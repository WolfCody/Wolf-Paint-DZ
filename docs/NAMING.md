# Naming

**Product name:** DZP — Dzek Wolf Paint.

| Item | Value |
|---|---|
| Android package ID | `com.dzekiwolf.wolfpaintdz` |
| Launcher label | `DZP — Dzek Wolf Paint` |
| Active application crate | `crates/dzp-ui-egui` |
| Native shared library | `libmain.so` |
| Android activity | `com.dzekiwolf.wolfpaintdz.WolfPaintNativeActivity` |
| Current Java-to-Rust callback prefix | `Java_com_dzekiwolf_wolfpaintdz_WolfPaintNativeActivity_` |

The old Kotlin RustBridge namespace and the `core-ffi` JNI crate have been removed from the Pure Rust migration branch. The callback prefix above belongs only to the remaining NativeActivity platform adapter. Removing that Java adapter requires moving its SAF result, MotionEvent and inset callbacks to a supported Rust-native Android integration before deleting the callback exports.

The Android package ID should remain stable after the first public release because changing it creates a different installed application identity.

## Technical names that intentionally keep "rpx"

`rpx` names the project file format and raster engine, not the product:

- `.rpx` project archive format
- `RpxError` and RPX validation types
- `DZPWAL01` append-only recovery journal
- RPX-specific temporary file names and test fixtures
