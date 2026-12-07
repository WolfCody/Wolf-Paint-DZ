# Verification log (Stage 2.1a: core-raster + CI hardening after CI runs #6/#7)

Authoring sandbox: Python 3.12, bash, OpenJDK 21 (runtime only), xmllint, PyYAML, zip. Network: only public GitHub pages. **Rust, Gradle, Android SDK/NDK, cargo-deny, aapt2, zipalign, emulator** — not available.

## Real CI artifact analysis (run #7, commit 8e7ce0b, artifacts uploaded by user)

| Artifact | Contents | Findings |
|---|---|---|
| `r8-mapping-release` | `mapping.txt` (5.19 MB, thousands of classes), `seeds.txt`, `usage.txt`, `configuration.txt` | Excerpts with the real R8 9.3.16 output are saved as test fixtures in `scripts/tests/fixtures/r8_real/`. Short class names (Kotlin lambda mangling: `$`, `$$inlined$`, `-O2vRcR0$`) confirmed. R8 writes only renamed/line-numbered members: our native methods are not in `mapping.txt` and that is correct — they are in `seeds.txt`. Constructor style is `ShortName(java.lang.String)` (e.g. `InvalidArgument(java.lang.String)`), not `<init>`. `usage.txt` lists removed members (`$stable`, `INSTANCE`, `<clinit>`) but no native method and no entire JNI class. The checker returned OK on the excerpts |
| `unit-test-reports` | Gradle HTML report, `testDebugUnitTest` | 16 Kotlin tests, 0 failures, 0 skipped, 0.869 s, 100 % successful (Gradle 9.5.0, 2026-11-02) |
| `wolf-paint-dz-debug-apk` | `wolf-paint-dz-debug.apk` (11.3 MB) | 2 of our libraries (`librpx_core.so` for arm64 and x86_64) + 2 third-party (`libandroidx.graphics.path.so`). All 4: stored (not compressed), zip offset 0 mod 16384, min PT_LOAD align 0x4000. JNI exports: all 8 `Java_com_dzekiwolf_wolfpaintdz_core_RustBridge_*` present in `.dynsym` as GLOBAL DEFAULT FUNC defined symbols. INTERNET permission: not present (string pool scan). Package: `com.dzekiwolf.wolfpaintdz`. Launcher label: `Wolf Paint DZ`. Run #6 failure confirmed: CI run #7 (the run after the R8 fix) passed |

## Executed in this round (all in the sandbox)
| Check | Result |
|---|---|
| `python3 scripts/check_project_consistency.py --strict` (simulated placeholder tree) | OK |
| All Python tests: `python3 -m unittest discover -s scripts -p 'test_*.py' -v` | **137 tests OK** |
| `check_r8_keep.py` on the REAL excerpts (`scripts/tests/fixtures/r8_real/`) | OK; prints `R8 keeps OK: … 8 native methods …` |
| `check_apk_native.py` on the real debug APK | OK; also checks `libandroidx.graphics.path.so` |
| Mutation tests: R8 checker (16), APK checker (24), lock-change checker, SDK retry step, consistency script negative tests | every mutation caught by the targeted tests |
| YAML, TOML, XML, `bash -n`, `compileall`, JNI symbols | OK |

## NOT executed
`cargo test --workspace` (no Rust), including `core-raster` host tests. The first CI run with the new `core-raster` crate and the lock-step will reveal whether `cargo update --workspace` leaves the third-party packages identical.

## New this round
* Real R8 test fixtures + 11 `RealArtifactTests` covering the actual CI artifact.
* `check_apk_native.py`: now also checks all third-party native libraries of the 64-bit ABIs (storage, 16 KB alignment).
* `check_lock_change.py`: allows `cargo update --workspace` to touch only workspace crates; tested with a fake `cargo`.
* Bootstrap step `Cargo.lock matches the workspace crates`: detects a stale lock (new workspace member), runs `--workspace`-only update and verifies the diff; tested with `test_workflow_lock_step.py`.
* SDK retry step: retries transient "Error on ZipFile" failures (the actual error of CI run #7) with cleanup of partial downloads; tested with `test_workflow_sdk_step.py`.
* `crates/core-raster`: `Tile`, `TileStore`, geometry helpers — host-only, not wired into the app yet.
* Consistency script: TILE_SIZE parity, crate hygiene, lock-step and SDK-retry guards.

## Stage 2.1 integrated state (this PR)
* `Document` owns the per-layer sparse `TileStore` instances. The JNI drawing session holds only editor state (active layer, brush, viewport and history), not a duplicate raster image.
* Stroke start records a copy-on-write tile snapshot. Stroke completion records changed tiles, cancellation restores the pre-stroke snapshot, and undo/redo operate on the document-owned stores.
* Brush and CPU compositor tests cover premultiplied RGBA blending and layer opacity.
* Android APK/device validation remains dependent on the CI run for this PR; host tests alone are not evidence of device success.


## PR #83 — black-surface recovery and Android JNI runtime gate (2026-12-07)

**Source commit:** `82f96ac4e8e143e0c0f8954e8b296c1fcceca998` (PR branch); **merge on main:** `31866f10f9d0209343e4ef03f462460e2c982188`. PR #83 was merged by the repository owner. The successful main workflow is [Actions run #190](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47814754134).

| Check | Run #190 result |
|---|---|
| Bootstrap / Gradle wrapper verification | Passed |
| Rust host tests and Android target checks | Passed |
| Supply-chain checks | Passed |
| Android unit tests and debug APK | Passed |
| Release APK, no-INTERNET permission check, 16 KB ZIP/ELF alignment and JNI exports | Passed |
| R8 native keep rules | Passed |
| Android emulator instrumentation (API 34, x86_64) | **13 tests, 0 failures, 0 skipped; 9.448 s** |

The instrumented suite contains 12 `RustBridgeInstrumentedTest` tests (0 failures, 0 skipped; 0.223 s) and one `GalleryScreenTest` (0 failures, 0 skipped; 9.225 s). Confirmed JNI cases include `editorFrameRendersWhitePageOnGrayWorkspaceThroughJni`, `renderWritesIntoCallerOwnedDirectBufferAndReusesIt`, `renderRejectsHeapAndUndersizedBuffers`, `rustPanicBecomesAnExceptionAndTheProcessSurvives`, and the thumbnail renderer tests. The editor-frame test checks gray workspace, white page and opaque alpha for every output pixel.

**Scope of evidence:** run #190 proves that the merged JNI/render path passed the API 34 x86_64 CI emulator. It does not prove performance or lifecycle behavior on the owner's Xiaomi Android 15 / API 35 device. Physical-device first-open, rotation/resize, background/resume and sustained-stroke acceptance remain open.


## Pending PR — PixelCopy verification of the presented editor frame (2026-12-07)

The existing PR #83 emulator run verified the Rust/JNI output buffer and all of its alpha bytes, but did not inspect Android's actual `SurfaceView` or the final Compose/Activity window. A new instrumentation regression test is being added on branch `test/surfaceview-pixelcopy-render-path-2026-12-07`.

- `CanvasSurfaceView.lastFramePresentedAtNanos` becomes non-zero only after `unlockCanvasAndPost` returns, so the test waits for an accepted Surface buffer rather than sampling the initial opaque SurfaceView buffer.
- PixelCopy captures the SurfaceView surface and checks its top-left workspace pixel (`#808080`) and center page pixel (`#FFFFFF`).
- `UiAutomation.takeScreenshot()` captures the final display, including SurfaceFlinger-composited SurfaceView layers, and checks the corresponding on-screen pixels relative to `getLocationOnScreen()`. This distinguishes a good native frame from a blank/covered on-screen SurfaceView.
- CI result is pending. The emulator test does not replace physical validation on the owner's Android 15 phone.


## PR #87 — Engine-wide unique tile-payload budget (2026-12-07)

PR #87 was merged into `main` by the repository owner.

- Default Engine-wide cap: **512 MiB** of unique live RGBA8 tile payloads across all documents/layers in one Engine.
- Every unique allocation is an `Arc<TileAllocation>` with one RAII reservation. COW/history references share the lease; it is released only when the final Arc drops.
- New tile and COW writes use fallible APIs. A failed reservation leaves the existing store/pixels unchanged.
- Active-stroke commit preflights all tiles and restores the preview if a shared tile allocation cannot be reserved. Errors map to the typed `ResourceLimit` JNI exception.
- Separate existing limits remain: **64 MiB** active-stroke reservation and **256 MiB** undo/redo history.
- The 512 MiB cap is not total RSS: it excludes HashMap capacity, Arc/allocator metadata, u16 coverage, render workspace, JNI buffers and Android Bitmaps. Pressure-driven spill/eviction and crash-safe recovery remain incomplete.

## PRs #88–#97 — production first-frame PixelCopy investigation (2026-12-07)

- **PR #88** adds renderer lifecycle diagnostics to `CanvasSurfaceView`: surface timestamps, draw attempts, render phase, last failure, retry count and last posted-frame timestamp.
- **PR #89** adds production navigation and separate waits for Editor Compose visibility, View lookup, Surface readiness and first-frame publication, with Activity View-tree diagnostics.
- **PR #90** fixes a duplicate local `instrumentation` declaration in the Android test.
- **PR #91** fixes premature `CanvasSurfaceView` disposal. Effects keyed by `canvasView` / `inputDispatcher` were disposed when `AndroidView.factory` assigned the initial null values, destroying the newly created SurfaceView before its first posted frame. Cleanup now uses a stable `DisposableEffect(Unit)` and `rememberUpdatedState`.
- **PR #92** reads `getLocationOnScreen()` via `Instrumentation.runOnMainSync`, avoiding an asynchronous UI-thread callback race in the display capture.
- **PR #93** reconciles the Stage 2.8 memory-budget documentation with the Engine-wide unique tile-payload budget.
- **PR #94** adds the owner-supplied UI reference documentation and source-backed function implementation audit. The merged PR file list did not include the binary image objects; this follow-up adds those two files under `docs/assets/`.
- **PR #95/#96** add a narrowly scoped PixelCopy colour-management tolerance: neutral workspace readback may differ from `#808080` by at most 6 per RGB channel and must remain neutral (channel spread ≤4). Exact Rust/JNI buffer tests are unchanged.
- **PR #97** refreshes the function audit, project context, stage snapshot and verification log.

### CI evidence

| Run | Commit / scope | Result |
|---|---|---|
| #210 | Main commit `870089a`; bootstrap, Rust, debug/release APK, offline manifest, JNI exports, R8 and native alignment | All these checks passed; emulator PixelCopy failed because API 34 read back `#848284` for a nominal `#808080` workspace pixel. |
| #217 | Main commit `4668411c706c48eef042ebee83e6c95cb2456819` after PR #95 | Follow-up run started; it is not evidence for the later PR #96/#97 main state. |
| #219 | Main commit `fb21727e401a2b83aa31eb7cb475095e15e62f19` after PR #96 | Follow-up run started; it is not evidence for the later PR #97 main state. |
| #221 | Main commit `ba3af7f91f43b3aacb220d2801040cc1d01ab464` after PR #97 | Bootstrap passed; Rust, supply-chain and Android jobs had not completed when this log was refreshed. |

The PixelCopy tolerance applies only to colour-managed Android readback. It is not a workaround for the Rust renderer, and must not be copied into exact native/JNI tests. A successful emulator run still does not replace physical acceptance on the owner's Android 15 phone.


## Verification update — through PR #104 (2026-12-07)

**Audited main:** `ca66cecfe65a736123a131e6e3f4c38dd5f7b364` (PR #104 merge).

- PR #99 repaired the PixelCopy instrumentation helper after earlier compile errors in the test source.
- PR #101 added the production navigation-to-SurfaceView presentation test.
- PR #102, #103 and #104 add document-scoped ViewModel state, atomic active-layer selection, and safe Undo/Redo during a live stroke respectively. Rust host tests and Android target checks passed in their corresponding CI job snapshots; final full workflow acceptance is tracked on the current main run.
- Actions #225 and #227 are historical failures from earlier PixelCopy test-source revisions. Both failed at `:app:compileDebugAndroidTestKotlin`; they did not reach the PixelCopy assertions. The error output included invalid Kotlin syntax in the test helper. Do not use these results as proof that the renderer itself failed, but do not erase them from the verification history.
- Actions #233 is the current-main run after PR #104. At the time of this entry its bootstrap and supply-chain jobs had passed; Rust target checking and Android build/instrumentation were still running.
- PR #105 is a housekeeping change to ignore/remove tracked Python bytecode. Its Actions run #234 is pending.

No physical-device test was performed in this workflow. First-open, rotation/resize, background/resume, repeated open/close and sustained-stroke testing on the owner's Android 15 device remain outstanding.


## Engine-wide active-stroke memory budget — implementation branch (2026-12-07)

The implementation change following main commit `420fcf062a043bda18e7a818d3146528cb7f6df1` adds a shared active-stroke reservation category in addition to the existing unique tile-payload budget.

- Default aggregate cap: **128 MiB** across JNI-created raster DrawingSessions in the process.
- Existing per-stroke cap remains **64 MiB**; this new cap is not a replacement.
- The reservation is conservative and per touched tile: high-precision u16 coverage allowance, preview/COW RGBA8 tile and fixed bookkeeping allowance.
- StrokeMemoryBudget uses an atomic checked reservation. The RAII lease is stored in the stroke buffer and released when the stroke commits, cancels, rolls back after an error or is dropped with its session.
- JNI maps aggregate-budget exhaustion to the existing typed ResourceLimit exception. The Rust MemoryUsage snapshot reports shared active-stroke usage and limit separately from per-session tracked bytes.
- New Rust tests cover two independent stores sharing one allowance, re-use after cancellation and commit, and concurrent reservations that must not exceed a one-tile cap.

**CI state at branch preparation:** current main Actions run #239 had passed bootstrap, Rust host tests/Android target checks and supply-chain validation; its emulator instrumentation step was still running. The PR branch must run `cargo test --workspace --locked`, Android target checks, Android APK/R8/offline checks and the existing emulator suite. No claim is made here that those branch checks have passed.

**Limitations preserved:** this is not a total process-RSS cap. It does not cover every allocation in HashMaps/allocators, the 256 MiB per-session history budgets across multiple documents, retained render workspaces, Kotlin Bitmaps/direct buffers or all other native temporaries. Overall auxiliary-memory pressure handling and tile spill/recovery remain future work.

## Verification update — PRs #108–#117 and current main (2026-12-07)

**Current audited main before pending fixes:** `35b496617896c6a1d8fcb6755a3f262c9444a88a` (PR #114 merge).

### Confirmed green evidence

- **Actions #242** on PR #108's PixelCopy repair branch passed the production Android emulator instrumentation suite: 14 tests, 0 failures, 0 skipped. It traverses the real app route and checks the SurfaceView buffer plus the composed display.
- **Actions #261** on PR #117's one-line Engine test fix: bootstrap and supply-chain passed; Rust host tests and Android target checks passed. The Android debug/release job was still running at this update.
- **Actions #242** included successful debug/release APK, R8/JNI keep/export, offline manifest/APK permission checks and native 16 KiB alignment.

### Historical red runs and diagnosed causes

- **Actions #254** on main commit `150449ecc2a2f0afb4fa6b1a29f2e12386d72e83` failed at `:app:compileDebugKotlin`. The compiler reported that `Modifier.padding(start = 8.dp, vertical = 8.dp)` is invalid because the overload accepting `vertical` does not accept `start`. PR #116 updates this to explicit `start`, `top`, and `bottom` values.
- **Actions #257/#258** on main commits `59ce2ecff79d030d73672882fd599b5b78d1a521` and `35b496617896c6a1d8fcb6755a3f262c9444a88a` failed at `cargo test`. The Engine rename/reorder regression test passed raw `u64` to `Document::layer(LayerId)`. PR #117 wraps the value in `LayerId`; its Rust host/Android-target checks passed in run #261.
- **Actions #258** also failed the Android debug/unit-test job on the same Compose padding call. These are compile/test integration failures, not evidence that the Rust drawing algorithm or the PixelCopy renderer assertion failed.

### Pending at this update

- Actions **#262** for PR #116 after the Compose padding fix.
- Full Android build, R8/offline/APK checks and emulator instrumentation on PR #117 run **#261**.
- A fresh main workflow after PR #116/#117 changes are integrated.
- Physical-device validation on the owner's Android 15 phone (first open, rotation/resize, background/resume, repeated document open/close, sustained drawing and memory behaviour).

Do not mark the current main CI green until a workflow on the post-fix main SHA completes with all mandatory jobs successful.
