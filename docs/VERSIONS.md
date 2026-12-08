# Toolchain versions (compatibility reviewed 2026-12-06; unchanged entries carried forward from 2026-10-29)

| Component | Version | Why / source |
|---|---|---|
| Android Gradle Plugin | 9.3.2 | Stable 9.3 line (AGP release notes). Requires Gradle >= 9.5.0, JDK 17, supports up to API 37. |
| Gradle | 9.5.0 | Minimum and default for AGP 9.3. Kotlin 2.5.0 supports Gradle 8.14–9.8.1 and AGP 8.8.2–9.4.1, so the pinned Gradle 9.5.0 / AGP 9.3.2 pair is inside the published compatibility range. |
| Kotlin / Compose compiler plugin | 2.5.0 | Released 2026-12-02. The Compose compiler plugin and Kotlin Gradle plugin use the same version; Kotlin 2.5.0 fully supports Gradle 8.14–9.8.1 and AGP 8.8.2–9.4.1, including this project's Gradle 9.5.0 / AGP 9.3.2 pair. The root Compose plugin declaration also aligns AGP's built-in KGP to 2.5.0. |
| Kotlin plugin for Android | not applied | AGP 9 has built-in Kotlin; applying `org.jetbrains.kotlin.android` is an error. |
| compileSdk / targetSdk / minSdk | 37.0 / 37 / 26 | Compose 1.12+ (BOM 2026.09.00) requires compileSdk 37; official Compose docs: "starting with Compose 1.12.0 projects must use compileSdk 37 and AGP 9". AGP 9.3 supports up to API 37, the minimum AGP for API 37.0 is 9.1.1, so AGP 9.3.2 / Gradle 9.5.0 / JDK 17 need no change. targetSdk and minSdk are unchanged (compileSdk is independent of targetSdk). |
| Android SDK platform package | `platforms;android-37.0` (directory `platforms/android-37.0`) | Since API 37 `sdkmanager` publishes platforms only with the minor version; `platforms;android-37` does not exist and `sdkmanager` then prints "Warning: Failed to find package" but still exits with 0 (that is why CI now checks the log and `--list_installed`). In Gradle: `compileSdk { version = release(37) { minorApiLevel = 0 } }`. If a future dependency demands 37.1, change `minorApiLevel` and `PLATFORM` to `android-37.1` together; `check_project_consistency.py` derives the expected package from `build.gradle.kts`. |
| Build Tools | 36.0.0 | AGP 9.3 default (also listed as the minimum for AGP 9.3). |
| NDK | 28.2.13676358 | AGP default. r28+ aligns ELF segments to 16 KB (cargo-ndk also passes `max-page-size=16384`). |
| JDK | 17 | AGP minimum; bytecode target 17. |
| Compose BOM | 2026.09.00 | Latest BOM I could confirm in the official docs. |
| activity-compose | 1.13.0 | Latest stable on the AndroidX release page. |
| lifecycle (viewmodel-compose, runtime-compose) | 2.10.0 | Version used by the official Compose setup docs. |
| kotlinx-coroutines | 1.11.0 | Latest stable (May 2026). |
| androidx.test ext-junit / runner | 1.3.0 / 1.7.0 | AndroidX test release page. |
| JUnit | 4.13.2 | |
| eframe / egui | 0.38.0 | Pinned exact in the Android UI crate; Rust 1.95 MSRV, compatible with the repository's Rust 1.99.1 toolchain. Features are limited to default_fonts, glow and android-game-activity. |
| winit | 0.30.13 | Exact direct pin for the AndroidApp re-export and GameActivity glue; matches egui-winit 0.38.0. |
| android-activity | 0.6.x (resolved by winit) | Do not add directly: use Winit's re-export so only one Android entry-point glue implementation is linked. |
| AndroidX GameActivity | 4.4.2 | Pinned Maven AAR required by the android-activity game-activity backend; resolved without a Gradle project or project Kotlin source. |
| AndroidX Core | 1.19.1 | Explicit stable AAR required by the GameActivity Java superclass (`androidx.core.view.OnApplyWindowInsetsListener`); GameActivity 4.4.2's published POM declares no transitive dependencies. |
| cargo-rapk | 0.25.1 | Pinned Gradle-free APK packager with AAR resource/manifest merging, Maven dependency resolution and 16 KiB alignment; build-time only. MSRV 1.88. |
| Rust | 1.99.1 (edition 2024, workspace MSRV 1.95) | 1.99.0 had a C-ABI return-value bug on some x86-64 targets, fixed in 1.99.1. |
| cargo-ndk | 4.1.2 | MSRV 1.86 (fine with 1.99.1). Flags used: `-t`, `-P`, `-o`; passes `--locked` through to cargo. |
| jni crate | 0.21.1 | 0.22.x is current but is a breaking redesign (`EnvUnowned`/`Env`, new class-loading rules on Android). I verified the 0.21 API (`throw_new` signature) and the 0.22 migration is a planned task, not a hidden assumption. |
| log / android_logger | 0.4 / 0.15 | android_logger 0.15.1 API (`init_once`, `Config::with_max_level`, `with_tag`) checked. |

## Compatibility notes

* Rust's platform-support page says Rust supports "the most recent LTS NDK". AGP's default NDK (r28c, used here) is not necessarily the LTS; r28+ is what gives 16 KB alignment by default. If CI shows a linker problem with r28, the first fallback is the NDK r27 line (`rpxNdkVersion` in `app/build.gradle.kts` and `NDK_VERSION` in the workflow).
* `wgpu` and `tiny-skia` are **not dependencies in stage 1**, so their compatibility with Rust 1.99.1 / NDK 28 is not claimed. It is checked in stage 2 when they are added (pinned versions, `cargo ndk` build on CI).
* `jni` 0.21.1 has a tiny MSRV and no native code; `log` and `android_logger` 0.15 are pure Rust plus the Android log library from the NDK.

## CI action versions (GitHub Actions)

GitHub-owned actions use release tags: checkout v7, setup-java v5, upload-artifact v7, download-artifact v8, cache v6.

Third-party actions are pinned to full commit SHAs (policy and the way to update them: `docs/CI.md`):

| Action | Release | Commit SHA | Where the SHA comes from |
|---|---|---|---|
| gradle/actions/setup-gradle | v6.1.0 | `50e97c2cd7a37755bbfafc9c5b7cafaece252f6e` | pinned in a merged public pull request (apache/grails-forge-ui #115); **not** resolved against GitHub by the author. CI verifies it with `git ls-remote` in the bootstrap job |
| reactivecircus/android-emulator-runner | v2.34.0 | `1dcd0090116d15e7c562f8db72807de5e036a4ed` | Dependabot bump commit in getsentry/sentry-java (#4301); same CI verification |

`setup-gradle` v6 changed its default cache to a proprietary component with separate terms of use; the project uses `cache-provider: basic` (MIT-licensed, built on `@actions/cache`) everywhere.

## Supply-chain and APK tooling

| Tool | Version | Notes |
|---|---|---|
| cargo-deny | 0.20.2 | Installed with `cargo install cargo-deny --version 0.20.2 --locked`; command `cargo deny check bans licenses sources` (the 0.20.0 CLI cleanup removed deprecated options and flags, none of which is used). Why not 0.19.x: 0.20.2 is the newest release seen in the upstream release notes and in the maintainers' action (cargo-deny-action v2.1.1 ships 0.20.2); 0.20.0 added the `bans.std-replacements` lint whose **built-in level is `deny`**, so `deny.toml` sets `[bans.std-replacements] level = "warn"` explicitly (otherwise `once_cell`, pulled in by `android_logger`, could fail the gate). 0.20.1 and 0.20.2 only fixed publishing of the Windows release binaries. Policy file: `deny.toml`, field names checked against the 0.20 documentation page for `bans` (`deny[].crate/reason`, `wildcards`, `allow-wildcard-paths`, `std-replacements.level`), `graph.targets`, `licenses.allow/private`, `sources`; `licenses.private` and `licenses.confidence-threshold` were not visible on the 0.20 pages and rely on the 0.19 documentation and on the 0.20 changelog listing no removal. Rust: cargo-deny 0.20.2 was released in July 2026 (Rust 1.97/1.98 era), so the project toolchain 1.99.1 is newer than anything it needs (inference; its exact MSRV was not looked up). **cargo-deny was not executed by the author**: neither the install nor the configuration is confirmed until the first CI run. The advisories check stays informational |
| zipalign (Build Tools 36.0.0) | `-c -P 16 -v 4` | Official 16 KB alignment check (`-P` accepts 4, 16, 64) |
| aapt2 (Build Tools 36.0.0) | `dump badging`, `dump permissions` | Read by `scripts/verify-apk-permissions.sh` |
| 16 KB page size | Google Play: apps targeting API 35+ must support it on 64-bit devices; updates that do not are blocked from 2027-02-01 | `check_apk_native.py` checks ELF `PT_LOAD` alignment and zip alignment of `librpx_core.so` |

## Build status

These versions have **not been proven to build together** by a command run in the authoring environment (no Gradle, SDK, Rust or network there). The CI workflow is the first real test.

## Pure Rust Android migration pins (2026-12)

| Component | Pin | Purpose |
|---|---:|---|
| Rust toolchain | 1.99.1 | Reuses the exact workspace toolchain |
| eframe / egui | 0.38.0 | Rust UI/runtime; default features disabled, glow selected |
| winit | 0.30.13 | Android windowing and android-activity 0.6 glue |
| Android GameActivity | androidx.games:games-activity 4.4.2 | Thin Android activity/bootstrap and text-input support |
| AndroidX Core | androidx.core:core 1.19.1 | Explicit compile/dex dependency required by the GameActivity superclass; pinned because GameActivity's POM omits it. |
| cargo-rapk | 0.25.1 | Pinned Gradle-free APK packager with AAR resource merging and transitive Maven resolution. |
| Android SDK platform | android-37.0 | Target SDK 37 |
| Build Tools | 36.0.0 | AAPT2 and APK packaging |
| Android NDK | 28.2.13676358 | Native cross-compilation and 16 KB page-size support |

The AndroidX GameActivity 4.4.2 and AndroidX Core 1.19.1 artifacts are resolved by the pinned cargo-rapk build tooling from `crates/dzp-ui-egui/Cargo.toml`. Core is listed explicitly because GameActivity 4.4.2's published POM has no dependency entries even though its Java superclass references `androidx.core.view.OnApplyWindowInsetsListener`. The workflow pins `cargo-rapk 0.25.1`: unlike 0.24.0, it supports AAR resource/manifest merging and Maven POM/Gradle Module Metadata dependency resolution, which are required for AndroidX Core. The Android platform remains `android-37.0`; the earlier `cargo-apk2` bootstrap is obsolete. These are build-time dependencies only; the installed application remains offline and declares no INTERNET permission.
