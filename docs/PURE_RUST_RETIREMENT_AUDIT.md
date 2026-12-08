# Pure Rust retirement audit

**Audit branch:** `migration/pure-rust-cleanup`  
**Audited baseline:** `main` at the start of this migration branch  
**Status:** inventory and dependency audit; no legacy files have been deleted.

This document records what must be replaced before the repository can honestly claim a source-only Pure Rust Android build. A successful Rust APK build is not, by itself, proof that the remaining Android and CI support code is redundant.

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

The project has an active Rust Android frontend and Rust-owned editing engine, but the repository is not yet a source-only Pure Rust migration: active CI still executes Python and compiles a Java Android framework bridge, and the legacy Gradle/Kotlin project remains. This audit intentionally does not delete those dependencies or claim that their responsibilities have already been ported.
