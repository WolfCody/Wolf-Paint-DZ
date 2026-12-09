# Pure Rust retirement audit

**Audit branch:** `migration/pure-rust-cleanup`  
**Audited baseline:** `main` at the start of this migration branch  
**Status:** current-main source-retirement audit. The legacy Kotlin/Compose/Gradle/Python app stack is already absent; one Java NativeActivity framework adapter remains.

This document records what must be replaced before the repository can honestly claim a source-only Pure Rust Android build. A successful Rust APK build is not, by itself, proof that the remaining Android and CI support code is redundant.

## Current-main inventory — 2026-12-09

The historical inventory below describes the migration branch before the Pure Rust Android frontend was completed; it is not a count of the current `main` tree. The current source tree has one Java file, no Kotlin source files, no Python source files, and no legacy Gradle application/wrapper paths. The remaining Java source is the NativeActivity framework adapter at `crates/dzp-ui-egui/android/java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java`. Project/export file bytes are transferred in Rust through detached ParcelFileDescriptor ownership; Java still supplies picker result delivery, BitmapFactory image decode, MotionEvent forwarding and insets/focus callbacks.

## Repository inventory

The baseline contains:

- 38 Kotlin source files (`.kt`).
- 1 Java source file (`.java`), located at `crates/dzp-ui-egui/android/java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java`.
- 22 Python files (`.py`), including CI policy checks and their regression tests.
- A legacy Gradle project and wrapper under `app/`, `gradle/`, and the repository root.
- Three workflows: `android.yml`, `pure-rust-android.yml`, and `pure-rust.yml`.

## Active Java bridge: not safe to delete yet

The Java source is part of the current `dzp-ui-egui` Android packaging metadata (`java_sources = "android/java"`) and the declared launcher activity. It is not the old Compose app.

It currently provides Android framework integration used by the Rust UI:

- SAF document picker callbacks for image and RPX open/save, plus PNG/JPEG/WebP export.
- Native callbacks carrying pointer/tool metadata, including stylus-related data.
- System-bar, display-cutout and IME insets.
- Bounded background file transfer and Android document-provider access.

The Rust Android crate calls into this bridge. Removing the source without replacing these callbacks and re-running Android integration tests would remove working user-facing functionality. The bridge must be replaced by a verified Android framework integration design, or explicitly retained as a minimal platform adapter if the product's definition of “Pure Rust” permits framework glue. It must not be misrepresented as obsolete legacy fallback.

## Python checks still used by the active Pure Rust workflow

`.github/workflows/pure-rust-android.yml` currently invokes Python for:

- `scripts/tests` regression tests.
- `scripts/check_lock_policy.py` for both Android target graphs.
- `scripts/check_pure_rust_apk.py` for APK ABI, size and native-library validation.

Other scripts validate the legacy Gradle/JNI/R8 project and its workflows. They cannot all be deleted merely because the Pure Rust APK job passes. Each active check needs a Rust replacement with equivalent assertions and regression coverage before its Python implementation is removed. The active workflow also installs JDK 17 and compiles the Java Android bridge.

## Required migration sequence

1. **Freeze the contract.** List every active workflow command and every assertion performed by each Python script. Separate Pure Rust APK gates from legacy-only gates.
2. **Port active policy checks.** Implement Rust `xtask` commands for Cargo lock/source policy and APK/ELF/ZIP validation. Keep the Python tests until Rust tests cover the same positive and negative cases.
3. **Port workflow validation.** Replace active Python test invocations with `cargo xtask` commands. Keep Android SDK, NDK, signing, emulator, `cargo-rapk`, and `cargo-deny` checks intact.
4. **Resolve Android framework glue.** Design and test replacements for SAF results, lifecycle/insets and pointer/stylus callbacks. Do not remove the Java bridge until all corresponding Android tests pass.
5. **Retire the legacy application.** Only after feature parity and Android acceptance, remove `app/`, Gradle wrapper/configuration, legacy Kotlin sources and legacy-only workflow checks.
6. **Enforce the final repository contract.** Add a Rust-based source-tree audit that fails on unapproved `.kt`, `.java`, `.py`, or Gradle files; run it in CI. Keep explicit allow-list entries only if the project deliberately retains minimal Android framework glue.
7. **Verify before merge.** Require formatting, workspace tests, Clippy, both Android target checks, `cargo deny`, 16 KiB APK build/alignment checks, emulator smoke tests, and physical Android device acceptance for stylus, SAF and lifecycle behavior.

## Current completion statement

The project has an active Rust Android frontend and Rust-owned editing engine. The legacy Kotlin/Compose and Gradle application paths are absent from current main. The repository is not yet a zero-Java-source migration: the remaining NativeActivity adapter still supplies SAF Activity-result delivery, BitmapFactory image decoding, insets and raw stylus MotionEvent metadata. SAF byte streaming and image-import orchestration have moved into Rust. Rust stages the encoded image, applies byte/dimension limits, invokes the Android BitmapFactory codec through JNI and converts ARGB rows into RGBA. The Java source no longer decodes or converts pixels. The remaining Java code supplies Activity-result delivery, SAF intent launch, insets/focus and raw stylus MotionEvent metadata.


## Java adapter method inventory — 2026-12-09

The remaining source is one 519-line file at the start of this audit update. `crates/dzp-ui-egui/android/java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java`. This count is a source snapshot and should be refreshed after adapter changes.

| Java responsibility | Current methods | Rust replacement path | Constraint |
|---|---|---|---|
| Activity bootstrap and insets | `onCreate`, `installSystemBarInsets`, `onWindowFocusChanged` | Investigate NDK NativeActivity lifecycle/content-rect callbacks and the existing Rust Android event loop. | Must preserve Android 15 edge-to-edge, cutouts, IME and focus-loss cancellation. |
| SAF intent launch/result | `launchImagePicker`, `launchProjectPicker`, `launchProjectSavePicker`, export launchers, `onActivityResult` | Intent construction can be moved behind Rust JNI calls; result dispatch needs an Activity callback. | **Hard blocker:** NDK `ANativeActivityCallbacks` has no `onActivityResult` callback. SAF cannot be retained by simply deleting this subclass. |
| SAF byte transfer | `openProjectDescriptor`, `openExportDescriptor` (descriptor hand-off only) | **Moved to Rust:** Java detaches a `ParcelFileDescriptor`; Rust saf_transfer owns fd conversion/closure, byte ceilings, atomic project staging and bounded RPX/PNG/JPEG/WebP output. | Preserve URI grants, descriptor ownership, provider-pipe behaviour, cancellation and error semantics with Android instrumentation/device tests. |
| Image decode and metadata | `decodeAndSend`, `queryDisplayName` | Read the granted URI into a bounded Rust stream, decode supported PNG/JPEG/WebP formats in Rust, and query metadata through JNI. | Preserve the 64 MiB input cap, dimension/pixel caps, alpha and EXIF/orientation behaviour. Verify format parity before deleting Android BitmapFactory code. |
| Raw pointer/stylus side-channel | `dispatchTouchEvent`, `dispatchGenericMotionEvent`, `forwardPointerEvent`, `sendPointerSample`, tool helpers | Candidate: consume NDK `AInputEvent`/AInputQueue data in the Rust Android event loop or extend the winit backend. | Must preserve historical samples, pointer IDs, tool type, pressure, tilt, orientation, buttons, palm classification and terminal-event delivery. Do not remove the current path until parity tests pass. |
| Error formatting | `safeMessage` | Rust error types and bounded user-facing error mapping. | Avoid leaking URI contents or sensitive provider paths into logs/UI. |

### Safe retirement sequence

1. **Completed in source:** port bounded SAF file transfer and image-import orchestration to Rust through detached `ParcelFileDescriptor` ownership. Rust validates image bounds and performs ARGB-to-RGBA conversion; Android BitmapFactory remains the codec called through JNI. Retain the Activity-result trampoline.
2. Port insets/focus and raw stylus input to supported NDK callbacks/input queues; prove parity with Android instrumentation tests.
3. Reduce Java to the minimum launcher/Activity-result bridge and keep it explicitly allow-listed if preserving SAF is a product requirement.
4. If **zero Java source** is non-negotiable, replace in-app SAF Open/Save As with a different product flow (for example external ACTION_VIEW/ACTION_SEND import plus MediaStore/Downloads export) or change the Activity architecture. This is a user-visible file-workflow trade-off and must not be made silently.
5. Only then remove the Java file, enable the zero-Java source gate in CI and run physical-device SAF/lifecycle/input acceptance.

Generated Java/Dex glue is not a genuine Rust replacement and must not be used to make the source scan appear green while preserving the same hidden dependency.
