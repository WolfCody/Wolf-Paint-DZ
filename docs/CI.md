# CI — Pure Rust Android APK

The repository has one active Android build workflow:
`.github/workflows/pure-rust-android.yml`.

The retired Gradle workflow (`android.yml`) and the duplicate standalone Rust workflow (`pure-rust.yml`) have been removed from this migration branch. New pushes and pull requests are intended to run one workflow and produce one distributable ARM64 APK. The workflow no longer compiles a second x86_64 APK or starts a separate emulator build.

## Single workflow

The `pure-rust-android` job performs these steps in order:

1. Checks out the repository and installs the pinned Rust toolchain, Android SDK platform 37, Build Tools 36.0.0 and NDK 28.2.13676358. SDK installation is bounded to three attempts; each attempt verifies the platform JAR, required Build Tools executables, exact NDK revision and ARM64 clang/clang++ toolchain. Only the pinned incomplete package directories and SDK temporary directories are cleared between attempts. License acceptance errors fail immediately.
2. Installs only the `aarch64-linux-android` Rust target and configures the Android NDK ARM64 linker.
3. Requires the committed lockfile using `cargo metadata --locked` and fetches the ARM64 dependency graph.
4. Runs `cargo fmt`, `cargo test --locked --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.
5. Runs `cargo xtask check-offline`; repository and APK validation is implemented in the Rust `xtask` crate, not Python.
6. Runs `cargo check --package dzp-ui-egui --target aarch64-linux-android --locked` and checks the Android dependency graph with `cargo-deny`.
7. Installs the pinned `cargo-rapk` version and creates an ephemeral CI signing key. The key is not a production signing identity.
8. Builds exactly one distributable APK:
   ```bash
   CARGO_RAPK_PAGE_SIZE_KB=16 \
     cargo rapk build --package dzp-ui-egui \
       --target aarch64-linux-android --release
   ```
9. Verifies that the final APK exists, is ARM64-only and is no larger than 48 MiB; verifies the manifest has no `android.permission.INTERNET`; checks ELF `PT_LOAD` alignment and APK ZIP alignment at 16 KiB; rejects a debuggable release manifest.
10. Uploads `dzp-pure-rust-release-apk`.

## Why the lockfile is protected

`cargo-rapk 0.25.1` does not expose Cargo's `--locked` option. The workflow validates the committed lockfile with `cargo metadata --locked`, fetches the Android target graph, then builds offline with `CARGO_NET_OFFLINE=true`. It makes `Cargo.lock` read-only during packaging and compares its SHA-256 before and after the build.

## Local validation

With Rust 1.99.1, Android SDK platform `android-37.0`, Build Tools 36.0.0, NDK 28.2.13676358 and cargo-deny installed:

```bash
cargo metadata --locked --format-version 1
cargo fetch --locked --target aarch64-linux-android
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask check-offline
cargo check --package dzp-ui-egui --target aarch64-linux-android --locked
cargo deny check bans licenses sources
cargo xtask check-offline
CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build \
  --package dzp-ui-egui --target aarch64-linux-android --release
```

The Python `scripts/` directory and the old `core-ffi` JNI bridge have been removed. Their active lock/dependency policy is enforced by `cargo-deny`; offline source, APK ELF/ABI/size and manifest validation is implemented by `cargo xtask`. The repository still contains one Java NativeActivity adapter used for Android SAF, MotionEvent metadata and window-inset callbacks. It is not a second app or Gradle target, but it must be replaced before claiming a repository with zero Java source files. The Rust `check-project` gate is intentionally not enabled until that last adapter is ported.

## Release acceptance

A successful build is not enough by itself. The uploaded APK must pass all manifest, ABI, size, ELF and ZIP alignment checks on the same commit. Physical Android 15 checks for stylus pressure/tilt, palm rejection, lifecycle/resume and sustained drawing remain separate device-acceptance requirements.
