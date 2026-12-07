# Rust / Android application toolchain

**Reviewed:** 2026-12-07  
**Migration branch:** `feat/pure-rust-egui`

| Component | Pin | Reason |
|---|---:|---|
| Rust toolchain | 1.99.1 | Exact version in `rust-toolchain.toml`; rustfmt and Clippy installed. |
| Cargo edition / workspace MSRV | 2024 / 1.95 | Existing workspace contract; compiler pin is newer. |
| egui / eframe | 0.38.0 | Current stable egui release; `eframe` uses the glow renderer and native winit integration. |
| winit | 0.30.13 | Android GameActivity backend and modern event-loop API. |
| android-activity | 0.6.x (via winit) | GameActivity backend; selected by winit's `android-game-activity` feature. |
| AndroidX games-activity | 4.4.2 | Current stable GameActivity AAR for the minimal Java launcher subclass. |
| Android NDK | 28.2.13676358 | Existing project pin; r28+ supports 16 KiB ELF segment alignment. |
| Android SDK | API 37 | Target API retained from current project configuration. |
| cargo-apk2 | 1.5.0 | Candidate Cargo-native APK packager; supports Java bootstrap sources. |
| cargo-deny | 0.20.2 | Existing supply-chain policy checker. |

## Linker and offline policy

All supported Android triples receive:

```text
-C link-arg=-Wl,-z,max-page-size=16384
```

The Android manifest deliberately declares no permissions. In particular, `android.permission.INTERNET` is forbidden. Build-time retrieval of the pinned AndroidX GameActivity AAR does not grant runtime network access.

## Verification status

The versions above are resolved as exact direct dependencies in the application manifest except for android-activity, whose semver selection is controlled by winit. The AndroidX AAR is pinned by SHA-256 after its one-time bootstrap. Full APK packaging, ELF alignment and Android-device launch still require CI validation; a Cargo manifest alone does not establish that the launcher class is present or that the APK starts on-device.
