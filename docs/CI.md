# CI — Pure Rust Android APK

The repository has one active Android build workflow:
`.github/workflows/pure-rust-android.yml`.

It runs for pushes to `main`, pull requests that touch the workflow, Rust crates, manifests, lockfile, toolchain or documentation, and manual dispatch. It builds one distributable ARM64 APK. It does not build a second x86_64 APK or run an Android emulator.

## Exact workflow

The `pure-rust-android` job performs these steps in order:

1. Check out the repository; install JDK 17 for the CI signing utility only; install pinned Rust 1.99.1 with `aarch64-linux-android`.
2. Run:
   ```bash
   cargo fmt --all -- --check
   cargo test --locked --workspace
   cargo clippy --locked --workspace --all-targets -- -D warnings
   ```
3. Install and verify Android SDK platform `android-37.0`, Build Tools `36.0.0` and NDK `28.2.13676358`. The workflow retries incomplete SDK package installation and verifies the compiler/tool files.
4. Configure the Android ARM64 C/C++ compiler and Rust linker for the app's minimum API 26.
5. Validate the committed dependency graph with `cargo metadata --locked`; fetch only the ARM64 Android dependency graph.
6. Run the Rust-native source and offline-policy gates:
   ```bash
   cargo xtask check-project
   cargo xtask check-offline
   cargo deny check bans licenses sources
   ```
   `check-project` rejects retired Java/Kotlin/Python source and legacy app/Gradle/core-ffi paths, Java-source packaging metadata and any launcher other than the system `android.app.NativeActivity`.
7. Install pinned `cargo-rapk 0.25.1` and create an ephemeral CI-only signing key. JDK 17 is used for `keytool`; no application Java source is compiled.
8. Build the release ARM64 APK with 16 KiB page alignment. The build runs offline after the lockfile has been validated and fetched; `Cargo.lock` is made read-only and its SHA-256 is checked before and after packaging.
9. Store the native library uncompressed in the APK, run `zipalign -P 16`, sign with the temporary CI key and verify the signature.
10. Check the final manifest and APK: ARM64-only native library, no DEX entries, no INTERNET permission, non-debuggable release manifest, APK size limit 48 MiB, ELF `PT_LOAD` alignment and ZIP native-library offset alignment at 16 KiB.
11. Upload `dzp-pure-rust-release-apk`.

The uploaded APK uses an ephemeral CI signing identity. It is suitable for installation and acceptance testing, not for production distribution under the owner's release key.

## Local validation

With Rust 1.99.1, Android SDK platform `android-37.0`, Build Tools 36.0.0, NDK 28.2.13676358 and cargo-deny installed:

```bash
cargo metadata --locked --format-version 1
cargo fetch --locked --target aarch64-linux-android
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask check-project
cargo xtask check-offline
cargo deny check bans licenses sources
```

The release packaging stage additionally uses pinned cargo-rapk, the configured Android NDK toolchain, an ephemeral signing key, 16 KiB zipalign and the `cargo xtask check-manifest/check-apk` validators. Follow the workflow file rather than substituting a generic `cargo build` command for the APK pipeline.

## Android platform boundary

The active application uses the system `android.app.NativeActivity`, Winit's NDK lifecycle/input/inset integration and Rust-owned egui/runtime/document code. The tracked application source tree contains zero Java and zero Kotlin files. There is no custom Java NativeActivity, Activity-result bridge or SAF `ACTION_OPEN_DOCUMENT/ACTION_CREATE_DOCUMENT` flow.

File selection uses the built-in egui browser over app-private and Android-accessible shared-storage locations. Android scoped storage may deny access to third-party RPX files in Documents or Downloads. Project export is streamed to MediaStore Downloads; flattened PNG/JPEG/lossless-WebP export is streamed to MediaStore Pictures. The application does not request `MANAGE_EXTERNAL_STORAGE` or `INTERNET`.

## What CI does not prove

A successful workflow verifies formatting, host tests, strict Clippy, Android ARM64 compilation, dependency/offline policy and release APK packaging. It does not run an Android emulator smoke test or a physical-device test. Separate device acceptance remains required for lifecycle/resume, rotation, IME/cutout/system insets, scoped-storage permissions and unavailable folders, MediaStore failure cleanup, process interruption/recovery, stylus calibration, palm rejection and sustained drawing.