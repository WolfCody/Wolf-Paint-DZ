# Wolf Paint DZ — function implementation status

# Wolf Paint DZ — function implementation status

## Current verified status — main 9604cd8 (2026-12-09)

**Main commit:** `9604cd8ec302c1145e2155900115e60d336c662e`, including PR #638. The PR-head workflow [#48298062367](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48298062367) passed the complete Pure Rust Android pipeline: formatting, locked workspace tests, strict Clippy, Android SDK/NDK and ARM64 checks, zero-Java/offline/dependency gates, release ARM64 APK creation, signing/zipalign, manifest/DEX/ELF/ZIP 16 KiB validation and artifact upload. The post-merge `main` run [#48298938034](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48298938034) is the exact-main follow-up and must be checked separately before making a new claim about current-main CI.

**Mobile UI correction:** PRs #632 and #634 are included in this source history. Android editor chrome is constrained to the NativeActivity visible content rectangle with conservative fallback insets when that rectangle is empty or reports the full edge-to-edge window. The former wide draggable phone Brush Size/Opacity shelf is replaced with a narrow vertical edge rail that can move vertically but cannot be dragged over the canvas. Automated geometry tests passed in run #48298062367; physical phone/rotation acceptance remains open.

**Layers:** the Layers UI exposes add/remove/select/rename/reorder/visibility/opacity/lock/duplicate and Merge Down. Merge Down composites the upper raster layer into the lower layer as one Undo/Redo operation. PR #638 fixes a history defect by retaining the lower layer's pre/post visibility and opacity; Undo restores the original lower metadata and upper layer, while Redo restores the merged state. Regression coverage checks the hidden lower-layer/non-default-opacity case. Clipping masks, selection masks and advanced blend modes remain unimplemented.

**Stage 5 — source implementation:** RPX v1 save/open uses bounded validation, CRC checks, candidate-only publication and atomic replacement. App-private canonical projects, debounced autosave snapshots and the checksummed append-only WAL are connected to EditorRuntime. The WAL is bound to its exact RPX checkpoint; torn tails are truncated, complete corrupt transactions are rejected, and recovery falls back to the latest valid checkpoint. PR #637 adds regression coverage for incomplete WAL headers, payloads and commit footers. The egui browser is limited to app-private and Android-scoped-storage-accessible locations; selected images are bounded/staged for Rust-owned transform preview and transactional Apply. RPX export streams through MediaStore Downloads; flattened PNG/JPEG/lossless WebP export streams through MediaStore Pictures. Arbitrary third-party RPX files may be inaccessible in shared Documents/Downloads under scoped storage.

**Android source migration:** the tracked application tree contains zero Java and zero Kotlin files. The launcher is the system `android.app.NativeActivity`; Winit owns the NDK event loop, pointer/focus/inset forwarding, while Rust JNI calls Android framework APIs where required. The old custom Java Activity and SAF Activity-result flow are retired. This does not claim unrestricted filesystem access or device acceptance.

**Remaining acceptance:** physical Android testing is still required for scoped-storage folder visibility/permission denial, MediaStore provider success and cleanup on failure, process interruption during save/export, restart recovery, repeated open/save/export, rotation/resume/IME/cutouts and stylus calibration/palm rejection/latency. GitHub Actions builds the ARM64 APK but does not run a physical device or emulator. Do not mark Stage 5 device-accepted until these checks are recorded.

---

## Historical verification snapshot — main 264fe5d (2026-12-09)

**Historical audited source:** main at 264fe5de336a51809a7d5d4d6404727ef157830f (2026-12-09). This is retained for traceability; the current verified state is recorded above. This is a source audit, not a claim that the entire product specification is complete.

**Exact-head CI:** [Pure Rust Android run #48263224258](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48263224258) is running on this exact source SHA. At this refresh, formatting, locked workspace tests, strict Clippy, Android SDK/NDK setup, ARM64 linker setup and dependency fetch have passed; ARM64 target compilation is in progress. APK packaging, manifest validation, ELF/ZIP 16 KiB checks and artifact upload are not yet verified on this SHA. The previous full candidate [run #969](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48259431394) passed on a different SHA and is not exact-main evidence.

**Repository/source migration (2026-12-09):** current main has zero Java source files and zero Kotlin source files, no Gradle application and no legacy Python validation tree. The custom Activity and SAF bridge have been removed. The launcher is the framework android.app.NativeActivity; Winit forwards NDK MotionEvent data to Rust; the egui browser opens Android-accessible files; MediaStore handles RPX and raster exports. Exact-head CI and physical Android 15 acceptance remain required.

**Raster/brush implementation:** the Rust core uses sparse 256×256 premultiplied RGBA8 tiles and scoped budgets: 512 MiB unique live tile payloads, 128 MiB shared active-stroke reservations, 64 MiB per stroke and 256 MiB history per session. These are not total process-RSS caps. The production stroke path has nine procedural tips, editable validated pressure curves, opt-in tilt/orientation geometry and per-pixel Smudge source-colour accumulation with explicit auxiliary-memory reservation.

**Stage 4.5:** native stylus metadata reaches the active Rust stroke through Android input, EditorRuntime, DrawingSession, StrokeState and StrokeBuffer. The combined pressure/tilt/brush/history matrix is present in PRs #595/#599; PR #600 restores a meaningful cancellation assertion by checking pixels changed by the live preview before verifying rollback. The current exact-main workflow has passed host formatting/tests/Clippy at this refresh. Physical Android 15 digitizer calibration, palm rejection, hardware button/hover behaviour and perceived latency remain unverified.

**Architecture Stage 3:** core-vector has the bounded Rust-owned scene graph, stable IDs, group editing/reparenting, conservative bounds, broad-phase candidates, bounded exact fill/stroke hit-testing and deterministic bounded path flattening. The overall stage is not complete: vector history/deltas, systematic allocation-failure/transactional mutation tests, gradient/styling, deterministic vector rasterization, SVG import/export, Boolean/tracing, RPX persistence/recovery and editor integration remain open. See STAGE3_VECTOR_PLAN.md.

**Device and emulator acceptance:** NativeActivity catches unwind panics, and app-private persistence uses bounded reads and atomic writes. This does not prove recovery from panic=abort, OOM, process death or EGL/Surface loss. Physical lifecycle, rotation, process restoration and sustained drawing require device acceptance. The current release workflow is ARM64-only and has no emulator-launch step; an ARM64 build is not emulator acceptance.

Historical audits below remain dated snapshots. Their embedded SHAs, feature tables and transient Actions states are not current.
---

## Historical verified addendum — 2026-12-09


**Audited source:** `main` at `725361c98e60c7f2ad2669abf600cc35c5650a01`.  
**Exact-head CI:** [Pure Rust Android APK run #748](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48176599623) completed successfully on that SHA. Formatting, workspace tests, strict Clippy, pinned Android SDK/NDK, ARM64 compilation, dependency policy, release APK creation, manifest checks, 16 KiB ELF/ZIP checks, non-debuggable verification and artifact upload all passed.  
**Artifact:** `dzp-pure-rust-release-apk`; downloaded `main.apk` size 6,005,318 bytes. It is CI-signed with an ephemeral test key and is not a production-distribution signing identity.

The current Pure Rust UI Stage 3 audit is [STAGE3_UI_ACCEPTANCE_2026-12-09.md](STAGE3_UI_ACCEPTANCE_2026-12-09.md). The layers/colour-panel work is present in the egui frontend; physical Android 15 acceptance remains open. The architecture roadmap's separate Stage 3 (editable vector graph + SVG) is not complete and must not be conflated with the UI milestone.

PR #489 was checked against its actual diff: it modifies only test helpers, not production Smudge drawing. No production cherry-pick is warranted from that patch.

The older migration and implementation matrices below are retained for history; their embedded source SHAs and transient Actions states are not current. Use this addendum and the linked Stage 3 audit for the exact current-main verification. A green CI run is not evidence of physical-device acceptance.

---

## Historical audit — Pure Rust migration branch, 2026-12-09


| Area | Current state | Evidence / remaining gate |
|---|---|---|
| Android application/build | 100% Rust application source with framework NativeActivity | Kotlin/Compose, Gradle app, legacy engine JNI and custom Java Activity are removed; framework APIs are invoked through Rust JNI and the Winit NDK input path. |
| Legacy engine JNI | Removed | core-ffi and its old RustBridge JNI exports removed from the workspace and lockfile. |
| CI pipeline | One workflow | Only pure-rust-android.yml; one ARM64 release APK, no x86_64 APK build and no Gradle build. Main SHA ec07779 passed the complete workflow in run #742; this PR head is validated separately. |
| Python tooling | Removed | scripts/ and all Python checks/tests removed; Rust xtask now performs offline source, APK ABI/size/ELF and manifest checks; cargo-deny checks dependency policy. |
| Java/Kotlin source | 0 Java / 0 Kotlin | `cargo xtask check-project` rejects Java/Kotlin sources and custom Java packaging metadata; APK validation rejects DEX entries. Exact-head CI still required. |
| Raster drawing / eraser / Undo/Redo | Implemented in Rust | Shared Rust document/session/brush/history engine and egui runtime. If a committed stroke cannot fit the bounded history budget, stale Undo/Redo is cleared safely and the UI warns without rolling back the stroke. |
| Gallery / RPX / autosave / recovery | Implemented in Rust | App-private projects, versioned RPX persistence, WAL recovery and multi-document UI. |
| Layers | Implemented subset | Add/remove/select/rename/reorder/visibility/opacity/lock/duplicate and Merge Down with Undo/Redo; clipping/selection masks and advanced blend modes remain unimplemented. |
| Brush profiles | 64 built-in recipes in eight categories; nine procedural tip families | Recipes tune tip, hardness, flow, opacity and angle. Imported textures, wet-pigment mixing, user-saved presets, editable pressure curves and tilt-shaped stamps remain unimplemented. |
| Custom texture brushes / .ipcfg import | Not implemented | Wait for the clean-settings .ipcfg sample before defining the format; do not guess the binary schema. |
| Stylus and palm rejection | Native pointer ownership and foreign-Up protection implemented; device acceptance pending | MotionEvent data is routed to Rust; unrelated stylus Up events cannot release the active pointer's canvas capture. Physical Android 15 pressure, tilt, buttons and palm-filter accuracy remain unverified. Tilt-sensitive brush geometry and configurable pressure curves remain incomplete. |
| Release packaging | Checks implemented | 16 KiB ELF/ZIP alignment, no INTERNET, ARM64-only and 48 MiB limit are enforced by workflow/xtask. CI status is scoped to the exact source SHA; physical-device installation and sustained-use acceptance remain separate. |

Source retirement is implemented in the current main source tree: zero Java/Kotlin source files, no custom Activity and no SAF Activity-result bridge. This is not a release-acceptance claim until exact-head Android CI and physical-device checks pass.


> **Current source snapshot:** main `ec07779c9b459a73e09412896a453cd3f2f996a7` (2026-12-09, after PRs #485 and #486). The final implementation matrix at the end of this file supersedes all earlier dated status tables; earlier tables are preserved as historical audits.

**Audit date:** 2026-12-09  
**Validation policy:** Do not copy a transient Actions state into this document. Check the exact current `main` commit in GitHub Actions before describing the repository as CI-green or device-accepted.  
**Detailed function wish-list:** [WOLF_PAINT_DZP_FUNCTION_CATALOG.md](WOLF_PAINT_DZP_FUNCTION_CATALOG.md)

This is an implementation audit, not a claim that the full product specification has been completed. The current Android frontend is Rust-only; remaining historical Kotlin/Compose milestone tables below describe retired implementations, not the active application. Status is based on source, tests, merged PRs and Actions results available at the audited commit. A planned screen, enum, document-mode flag, catalogue entry or roadmap item does not count as a working feature.

## Status key

- **Implemented** — real code exists and has targeted tests or CI evidence.
- **Partial** — a usable subset exists; important behaviours or acceptance checks remain.
- **Not implemented** — no working end-to-end path is present in the audited source.
- **Pending device validation** — code and emulator evidence exist, but physical-device acceptance remains open.

## Architecture and offline operation

| Area | Status | Verified scope / limitation |
|---|---|---|
| Android application shell | Implemented | Kotlin, Jetpack Compose, Android lifecycle and SAF-oriented architecture; minSdk 26. |
| Native graphics engine | Implemented | Rust workspace behind JNI; opaque document handles and typed native errors. |
| Offline policy | Implemented in CI | Debug/release merged manifests and APK permission checks reject `android.permission.INTERNET`; dependency and supply-chain checks run in CI. This is a build-time verification, not proof that every future dependency remains harmless without re-running CI. |
| GPU rendering | Not implemented | CPU renderer is the reference. No production `wgpu` presenter is enabled. |
| Render surface | Implemented; emulator regression passed, physical-device validation pending | Rust renders into caller-owned direct memory; Android presents through a reusable `SurfaceView`/Bitmap path. The production route test passed on PR #108 Actions run #242 (14 instrumentation tests, 0 failures/0 skipped), including first frame, PixelCopy and the composed display. The later main run #258 is red for separate Rust-test and Compose compile issues; that is not a renderer assertion failure. First-open, rotation/resize, resume and sustained drawing on the owner's Android 15 device remain unverified. |
| Render surface | Implemented; pending device validation | Rust renders into caller-owned direct memory; Android presents through a reusable `SurfaceView`/Bitmap path. PR #108 repairs the production instrumentation source; Actions #242 passed the full SurfaceView/PixelCopy navigation test on the emulator. PR #91 fixes premature Compose disposal; PR #92 fixes UI-thread coordinate sampling; PR #95/#96 scope colour tolerance to PixelCopy readback. Physical Android 15 validation remains open. The latest main run #258 is red for an unrelated Rust test compile mismatch fixed in PR #115. |

## Raster drawing

| Area | Status | Verified scope / limitation |
|---|---|---|
| Raster document and tiles | Implemented | Sparse 256 × 256 RGBA8 premultiplied tiles; transparent regions do not allocate tile payloads. |
| Canvas viewport | Implemented | Rust-owned pan, zoom, rotation and visible-tile windowing. |
| Basic brush | Implemented | Round brush with size, hardness, opacity, flow, dab spacing and pressure interpolation/resampling. |
| Eraser | Implemented | Uses the same raster stroke pipeline with erase behaviour. |
| Stroke precision | Implemented | Sparse/dense high-precision u16 coverage with live RGBA8 preview and commit-on-release; stroke cancellation restores the COW snapshot. |
| Undo/redo | Implemented | Tile-level snapshots and bounded history (256 MiB per session). PR #104 cancels an unfinished live stroke before Undo/Redo; PR #106 routes history actions through the same FIFO queue as pointer samples so undo/redo cannot overtake accepted stroke input. Rust and Kotlin regression tests cover ordering/cancellation. |
| Raster layers | Partial | Add/remove, active selection, visibility, opacity, rename, reorder and edit locking are implemented across Rust → JNI → Kotlin → Compose. Locking the active layer cancels and rolls back an in-flight preview; direct writes and new strokes are rejected until unlock. Stable IDs, validated names, fallible metadata reservation and tests for 300 layers remain in place. Duplicate, merge, clipping, masks and advanced blend modes remain unimplemented. |
| Colour selection | Partial | RGB/brush colour settings and fixed swatches exist. PR #129 adds an interactive hue/saturation/value picker, hex readout and swatches in the wide-screen right dock. User-managed palettes and recent-colour history are not implemented. |
| Input | Partial | Stylus/eraser priority, finger draw toggle, batched MotionEvent samples and two-finger pan/zoom/rotation exist. Physical stylus pressure/tilt/button ranges and latency have not been measured; configurable pressure curves and palm rejection are not complete. |
| Editor UI | Partial | Current controls include Back, Undo/Redo, brush settings, touch mode and Layers in the top bar; Brush/Eraser in the tool rail; brush size/hardness/opacity/flow; layer add/remove/visibility/opacity/rename/reorder/lock; and the PR #129 right dock on workspaces ≥560 dp (layers plus colour picker/hex/swatches). Narrow phones keep the panel workflow. Stabilization controls and a full local brush library are not yet implemented. |
| Raster layers | Partial | Add/remove, active layer, visibility, opacity, rename, reorder and edit lock work end-to-end through Rust → Engine → JNI → Kotlin → Compose (PRs #111, #120, #122, #124, #127). The arbitrary 256-layer cap was removed; allocation failures are reported rather than promising unlimited layers. Duplicate, merge, clipping, masks and advanced blend modes remain unimplemented. |
| Colour selection | Partial | RGB/brush colour settings and fixed swatches exist. PR #129 adds an interactive hue/saturation/value picker, hex readout and swatches in the wide-screen right dock. User-managed palettes and recent-colour history are not implemented. |
| Input | Partial | Stylus/eraser priority, finger-draw toggle, batched MotionEvent samples and two-finger pan/zoom/rotation exist. Rust cancels a previous live stroke before accepting a replacement begin (PR #109); editor input is gated until the initial layer is ready (PR #110). Physical stylus pressure/tilt/button ranges and latency have not been measured; configurable pressure curves and palm rejection are not complete. |
| Editor UI | Partial | A compact canvas-side rail exposes Brush and Eraser with 48 dp targets (PRs #113/#114). Brush settings, layer sheet, top actions and canvas navigation are connected. On wide layouts PR #129 adds a persistent right-side layer/colour dock. The rail does not expose unimplemented fill, smudge, selection, shapes, text or vector commands. |

### Memory limits

The audited Rust engine has a shared **512 MiB Engine-wide budget for unique live RGBA8 tile payload allocations** across documents and shared COW snapshots, plus a separate shared **128 MiB engine-wide reservation budget for active strokes** created by JNI raster sessions. Each individual stroke retains its own **64 MiB local reservation cap**; undo history remains **256 MiB per session**. Active-stroke reservations are RAII leases charged per touched tile and released when a stroke commits, cancels, fails or its session is dropped. Tests cover two documents contending for one shared reservation and a concurrent race that must not overbook the cap. These are scoped budgets, not a process-RSS cap. They do not fully cover map/allocator overhead, history metadata, render/presentation buffers or every temporary object. A full auxiliary-memory pressure policy, tile spill/eviction and crash-safe tile recovery are not implemented.

## Vector editing and exchange

| Area | Status | Verified scope / limitation |
|---|---|---|
| Vector document mode | Partial | A document mode flag/metadata exists; it is not a vector editor. |
| Editable vector object graph | Not implemented | No complete scene graph for paths, nodes, shapes, groups or editable text. |
| SVG import/export | Not implemented | No end-to-end editable SVG import/export path. |
| Raster/vector conversion | Not implemented | No supported layer/object conversion workflow. |

## Persistence, files and gallery

| Area | Status | Verified scope / limitation |
|---|---|---|
| In-memory gallery | Implemented | Lists documents currently open in the Rust engine; raster thumbnails are generated on demand. |
| Native `.rpx` projects | Not implemented | No project archive save/open or format migration path. |
| Autosave and crash recovery | Not implemented | No persistent working copy, journal, recovery prompt or verified restoration flow. |
| Room/DataStore integration | Not implemented for project persistence | Current gallery/document state is in memory; persistent project index and settings storage still need implementation. |
| PNG/JPEG/WebP/SVG export | Not implemented | No verified end-to-end export flow in the audited source. |
| SAF import/export | Not implemented as a document pipeline | A complete streaming file-descriptor route into Rust is still required. |

## Tools, assets and advanced editing

| Area | Status | Verified scope / limitation |
|---|---|---|
| Selection masks | Not implemented | No functional rectangle/ellipse/lasso/magic-wand mask pipeline. |
| Shapes, fill, gradient, smudge, blur, eyedropper, text | Not implemented as working editor tools | These must be connected to actual Rust operations before appearing as available tools. |
| Advanced brush library | Not implemented | No multi-tip local library, user brush management or brush-texture pipeline. |
| ibis Paint X QR import | Not implemented | No verified parser built from real ibis Paint brush QR samples. |
| Photoshop ABR import | Not implemented | No validated ABR parser-to-engine end-to-end import. |
| Filters | Not implemented | No production filter pipeline or validated 60-filter catalogue. |
| Materials, manga tones and comic panels | Not implemented | No local material catalogue or functional comic-panel tools. |
| Local fonts and text editing | Not implemented | No text objects, font import or rasterized text pipeline. |

## Workflow and productivity

| Area | Status | Verified scope / limitation |
|---|---|---|
| Fixed quick controls | Partial | The brush/eraser rail and editor top-bar actions are real and wired to existing commands; its contents, position and profiles are not user-configurable. |
| Customizable HUD | Not implemented | No panel drag/drop, docking, profiles, per-mode layouts or persisted layout editor. |
| Physical keyboard shortcuts | Not implemented | No centralized command registry or configurable shortcut screen. |
| User-configurable gestures | Not implemented | Basic canvas gestures exist; configurable action mapping and conflict handling do not. |
| Animation | Not implemented | No frame model, timeline, onion skin or playback. |
| Timelapse | Not implemented | No event/history recording, recording-layer participation property, layer-filtered playback or MP4/GIF export. |

## Next implementation order

1. Complete memory-pressure policy and safe handling for auxiliary memory; add measured large-canvas benchmarks.
2. Implement durable local save/reopen and the versioned `.rpx` format, then autosave/recovery and persistent gallery metadata.
3. Complete the raster editor incrementally: build on implemented layer locking with duplication/merge/clipping, selection masks, pressure curves, additional tools, blend modes and the local brush library.
3. Complete the raster editor incrementally: layer duplication/merge/clipping, selection masks, brush library and pressure curves, additional tools and blend modes. Layer rename/reorder/locking are already implemented.
4. Build the editable vector scene graph and SVG import/export separately from the raster model.
5. Add brush import only after obtaining and testing genuine ibis Paint QR samples and real ABR fixtures.
6. Implement the shared command system, configurable HUD/keyboard/gestures, then animation and layer-filtered timelapse.

Do not mark a row **Implemented** until the feature is connected to real engine behaviour and has a meaningful test. Update this audit whenever code and acceptance evidence change.


## Verification note — main commit 4668411

Actions run #210 passed bootstrap, supply-chain checks, Rust host tests/Android target checks, debug/release APK construction, merged-manifest/APK offline checks, 16 KB native alignment, JNI export validation and R8 rules. Its production PixelCopy instrumentation failed at the SurfaceView buffer workspace corner because API 34 read back `#848284` instead of the nominal `#808080`. PR #95 added a tightly scoped colour-management tolerance to the PixelCopy readback assertion; it did not relax Rust/JNI renderer pixel tests. Actions run #217 on commit `4668411c706c48eef042ebee83e6c95cb2456819` is the follow-up run and was still active when this audit snapshot was refreshed. The CI emulator result and physical Android 15 acceptance must remain separate claims.


## Verification note — main commit ba3af7f

Actions run #210 passed bootstrap, supply-chain checks, Rust host tests/Android target checks, debug/release APK construction, merged-manifest/APK offline checks, 16 KB native alignment, JNI export validation and R8 rules. Its production PixelCopy instrumentation failed because API 34 returned `#848284` for a nominal `#808080` neutral workspace pixel. PR #95/#96 scope a small colour-management tolerance to the PixelCopy readback assertion only; native Rust/JNI renderer pixel tests remain exact. Actions run #221 on commit `ba3af7f91f43b3aacb220d2801040cc1d01ab464` is the current follow-up CI run and was still in progress when this audit snapshot was refreshed. The CI emulator result and physical Android 15 acceptance must remain separate claims.


## Audit update — PRs #98–#104 (2026-12-07)

The audited base includes the following additional merged work:

- **PR #99:** repairs the production PixelCopy test assertions; it does not change the raster document model.
- **PR #100:** adds the owner-supplied WebP editor references and synchronizes audit/context documentation.
- **PR #101:** adds the production navigation → editor → SurfaceView presentation test path, including PixelCopy and display capture.
- **PR #102:** scopes each editor ViewModel to the generational document handle so switching documents cannot reuse stale editor state.
- **PR #103:** validates and changes the active Rust layer under the document/session critical section, preventing a concurrent layer removal from leaving a stale active-layer ID.
- **PR #104:** cancels a live preview before Undo/Redo and adds regression tests for both commands.

No PR in this range implements .rpx persistence, vector editing, selection/masks, advanced brush import, the 60-filter pipeline, customizable HUD, configurable keyboard shortcuts, animation or timelapse. Those requirements remain explicitly **Not implemented** in this audit; they were not silently dropped or replaced by placeholders.

**CI qualification:** older Actions runs #225 and #227 failed while compiling the PixelCopy instrumentation source (`:app:compileDebugAndroidTestKotlin`), before an emulator assertion could establish runtime behaviour. Actions #233 is the first current-main run after PR #104 and must finish successfully before the new source state is called CI-green. Physical Android 15 acceptance remains separate.


## Audit update — PRs #105–#107 (2026-12-07)

- **PR #105:** removes seven tracked Python bytecode artifacts and ignores future __pycache__/ and *.py[cod] files; no application runtime behaviour changes.
- **PR #106:** sends Undo/Redo through the same serialized input command queue as stroke samples, preserving FIFO order at the Kotlin/JNI boundary.
- **PR #107:** refreshes the function audit, stage plan, project context and verification notes through the preceding merged work.

The current raster foundation remains the only usable drawing mode. The major requirements in the owner specification that are still **Not implemented** remain unchanged: persistent .rpx/autosave, editable vector scene graph/SVG, selection and masks, advanced brushes and QR/ABR import, 60+ filters, customizable HUD, configurable keyboard shortcuts, animation and layer-filtered timelapse.

The active-stroke aggregate budget described in this change is not considered accepted until its Rust/Android CI run passes.

## Audit update — PRs #108–#114 (2026-12-07)

The audited source includes the following changes after PR #107:

- **PR #108:** repairs the malformed PixelCopy instrumentation test. Its Actions run #242 passed the production Welcome → Gallery → Editor → SurfaceView route; the emulator suite reported 14 tests with 0 failures and 0 skipped, including PixelCopy and a full-display screenshot. This is emulator evidence only; owner-device acceptance remains open.
- **PR #109:** cancels an unfinished live Rust stroke before a replacement stroke begins, preventing the previous preview from contaminating the next one.
- **PR #110:** gates pointer dispatch until the initial active layer is created and selected, avoiding first-touch loss on a newly opened document.
- **PR #111:** adds layer rename and stack reordering end-to-end. The previous fixed 256-layer ceiling is removed; allocation of layer metadata/order collections uses fallible reservation. Stable IDs and tile data are preserved. The Engine regression test initially contained a Rust type mismatch; PR #117 fixes that test-only error.
- **PR #112:** adds an Engine-wide 128 MiB active-stroke reservation budget across JNI drawing sessions, in addition to the existing 64 MiB per-stroke cap, 512 MiB unique tile-payload cap and 256 MiB per-session history budget. These are separate accounting categories, not a total RSS limit.
- **PRs #113/#114:** add a compact canvas tool rail for the implemented Brush and Eraser tools and improve touch-target sizing/visual presentation. This is not a configurable HUD or a complete tool palette.
- **PR #116:** in progress at this audit snapshot; softens the editor top bar/chrome and fixes a Compose padding overload that caused `:app:compileDebugKotlin` to fail on the earlier main snapshot.
- **PR #117:** in progress at this audit snapshot; fixes the `LayerId` argument in the Engine rename/reorder regression test.

### Current red CI is not one single product failure

- [Actions #242](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47832473914) passed the PixelCopy emulator suite on the PR #108 repair branch.
- [Actions #254](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47834288909) failed Kotlin compilation because `Modifier.padding(start = 8.dp, vertical = 8.dp)` is not a valid named-argument combination. PR #116 changes this to explicit start/top/bottom padding.
- [Actions #257/#258](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47834449223) failed Rust tests because `Document::layer` takes the `LayerId` newtype, while the new Engine test passed a raw `u64`. PR #117 wraps the value correctly.
- The reruns for PRs #116/#117 were still in progress when this audit was written. The current `main` snapshot must not be labelled green until a run for the post-fix merge commit passes.

The remaining owner-spec requirements are not silently dropped: `.rpx` persistence/autosave, editable vector objects/SVG, selection/masks, functional lock/duplicate/merge/blend modes, advanced brush library/QR/ABR import, filters, materials/comic tools, customizable HUD/shortcuts/gesture mappings, animation and layer-filtered timelapse remain explicitly **Not implemented**.
- **PR #108:** repairs the production SurfaceView instrumentation sequence. Actions #242 passed the navigation-to-editor path, first Rust frame, PixelCopy buffer assertion and composed-display capture on the emulator.
- **PR #109:** Rust cancels/rolls back a prior live stroke if a replacement StrokeBegin arrives, even when input does not come through the normal Kotlin dispatcher.
- **PR #110:** prevents editor input from reaching Rust until the asynchronous initial layer is ready.
- **PR #111:** implements layer rename and stack reordering end-to-end, with stable IDs, serialized ViewModel mutations, a 300-layer regression test and allocation-failure handling instead of the former arbitrary 256-layer ceiling.
- **PR #112:** adds the separate Engine-wide 128 MiB active-stroke reservation budget. Existing budgets remain 512 MiB for unique tile payloads, 64 MiB per stroke and 256 MiB per-session undo history. These are scoped accounting budgets, not an RSS limit.
- **PRs #113/#114:** add/refine the compact editor tool rail; the only actual tool buttons currently exposed are brush and eraser, with 48 dp targets.

The latest main Actions run #258 is red because a new Rust regression test used the public numeric u64 layer ID where the document model requires LayerId. This is a test compile mismatch, not a renderer failure or lost feature. PR #115 fixes the conversion; its full workflow is still pending. Do not call current main CI-green until a post-fix run passes.

The large remaining requirements are unchanged and remain explicitly not implemented: .rpx save/reopen and autosave; editable vector scene graph/SVG; selection and masks; duplicate/lock/merge layers and advanced blend modes; advanced brushes and QR/ABR import; 60+ filters; configurable HUD/keyboard/gesture mapping; animation and layer-filtered timelapse.


## Audit update — PRs #115–#129 (2026-12-07, supersedes earlier rows where they conflict)

The audited source is `main` at `4c1f15cb2ffa7d6b5ea08a6773cdbcb935a43923`.

- **PR #116/#118:** editor top-bar/chrome work and its Compose padding-overload correction are in main. The previous `Modifier.padding(start, vertical)` compile failure is a historical failure on an earlier commit, not a current-source defect.
- **PR #120:** functional layer locking is implemented in Rust `Document`/`DrawingSession`, the JNI bridge and `NativeEngine`. Locking the currently active layer cancels and rolls back an in-flight preview; subsequent strokes and direct pixel writes are rejected until unlock.
- **PR #122:** exposes the lock state and toggle through the editor ViewModel and layer sheet.
- **PR #124/#127:** lock changes are serialized with stroke commands through the FIFO input queue; the exhaustive `when` test dispatcher now handles `SetLayerLocked`. This resolves the Kotlin unit-test compilation failure observed in stale run #282.
- **PR #125:** updates the Gallery FakeEngine contract for the new NativeEngine method.
- **PR #126:** adds a dependency-free Rust projective transform/homography foundation with geometry validation and unit tests in `core-render`. This is not yet connected to a user-facing image importer, raster-layer insertion, save/reopen or export path.
- **PR #128:** merged with no net file changes; it does not represent a new feature by itself.
- **PR #129:** adds `EditorRightDock` on workspaces at least 560 dp wide: a layer list with select/visibility/lock/opacity/add/manage actions plus a colour picker, hex readout and fixed swatches. Narrow phones retain the existing panel workflow. This is a presentation layer delegating to existing ViewModel/Rust operations; it does not move pixels or drawing into Compose.

The remaining screenshot gaps include a full local brush catalogue, brush import, a complete set of drawing tools and the dedicated stabilization/pressure workflow. Do not display controls for features that are not implemented.

**CI qualification:** Actions #288 (PR #129) and #289 (post-merge main) were still running when this audit update was prepared. Bootstrap, Rust host tests/Android target checks and supply-chain checks had passed; the Android debug-APK/unit-test jobs were still in progress. The current main is therefore not yet declared CI-green. Physical-device acceptance remains a separate requirement.

**Still not implemented:** persistent `.rpx` save/open, autosave/recovery, transformed image Apply/new-layer commit, flattened export, an editable vector scene graph/SVG pipeline, selection masks, layer duplication/merge/clipping, advanced blend modes, pressure curves/stabilization, a full local brush library, ibis Paint QR and Photoshop ABR import, production filters/materials, customizable HUD/keyboard/gesture mappings, animation and layer-filtered timelapse.

## Current-source audit update — PRs #137–#151 and SAF picker slice (2026-12-07)

The earlier audit sections are historical snapshots. The current main base for this implementation sequence is `addb5f073f0ca9c03c877a8efac7ebe7f9d92025` (PR #151 merge).

- **PR #137:** adds the bounded Rust `ImageImportSession` and validated projective mapping.
- **PR #140:** adds Android bounds-first image decode into direct, straight-alpha RGBA8 under the 64 MiB source cap.
- **PR #145/#148:** connect the source session through JNI and render the temporary preview through the existing Rust opaque editor-frame compositor; Cancel is non-destructive and transparent render output stays unchanged.
- **PR #144:** adds persisted editor display settings and tool-picker placement; the post-import processing preference is stored but intentionally dormant until import offers a processing action.
- **PR #146/#147, #149/#150:** repair the JNI/R8 tests, Android Undo/Redo contract and gallery test fake following the new native APIs.
- **PR #151:** applies the approved wolf portrait launcher icon.
- **This SAF picker slice:** adds the system OpenDocument picker to the existing tool-selection window, decodes on a background dispatcher, passes the direct buffer into the existing Rust preview, shows filename/dimensions, and supports Cancel through the modal, top-bar Back and system Back. It does not introduce Compose canvas overlays, broad storage permissions or a persistent URI grant.

### Current image-import capability boundary

| Capability | Status | Scope / limitation |
|---|---|---|
| Projective geometry and convex-quad validation | Implemented | Rust homography foundation, tested independently of Android UI. |
| Bounded Android image decode | Implemented | Bounds-first, local content/file URI, straight-alpha RGBA8 direct buffer, 64 MiB cap. |
| Rust/JNI temporary preview and Cancel | Implemented | Rust owns bounded source; preview only in opaque editor frame; transparent document output, tiles and history remain unchanged. |
| System SAF picker to Rust preview | Implemented in this slice | One local image through ACTION_OPEN_DOCUMENT; uses existing decoder; Cancel releases temporary preview. |
| Move/scale/rotate/perspective UI | Not implemented | Must use the Rust viewport mapping; keep handles transient and non-destructive. |
| Apply to new raster layer | Not implemented | Requires sparse tile allocation with full rollback and exactly one history entry. |
| .rpx save/open and flattened export | Not implemented | Follow the separate persistence/export sequence in IMAGE_IMPORT_TRANSFORM_PLAN.md. |

**Verification:** CI must confirm Kotlin compilation, Android instrumentation smoke coverage for the tool-picker action, and the existing Rust/JNI preview regression suite. A successful emulator run does not replace physical Android 15 acceptance.

**Still not implemented:** persistent `.rpx` save/open, autosave/recovery, transformed image Apply/new-layer commit, flattened PNG/JPEG/WebP export, editable vector scene graph/SVG, selection masks, layer duplicate/merge/clipping, advanced blend modes, pressure curves/stabilization, a full local brush library, QR/ABR import, production filters/materials, customizable HUD/shortcuts/gesture mappings, animation and layer-filtered timelapse.


## Current-source audit addendum — merged performance work and transform slice (2026-12-07)

Current main is `d5ea99c0b049f4a0b1878a165a5131db6cc55fa4`. PRs #152–#159 have merged. The latest main CI run #357 passed Bootstrap, supply-chain, Android debug APK/unit tests, and Rust host/Android-target checks.

- Image import currently includes the local SAF picker, bounded decode, Rust-owned preview/Cancel, and FIFO serialization with canvas input.
- PR #154 adds the debug R/C/S timings; PR #155 reduces an extra full-frame pass in the editor compositor; PR #157 removes a separate redundant Surface clear; PR #159 bypasses Compose StateFlow recomposition for each high-frequency canvas input update.
- The current transform branch adds Rust-owned quad screen query/update APIs, Rust-rendered transient corner handles, one-finger move/corner edit and two-finger scale/rotation. These are temporary-preview transformations only, not a document-layer commit. The branch remains subject to CI before merging.
- Apply/new-layer commit, one-operation undo/redo, `.rpx` persistence, flattened export and physical-device performance acceptance remain unimplemented.

See `docs/IMAGE_IMPORT_TRANSFORM_PLAN.md` for the importer boundary and `docs/PERF.md` for the FPS diagnostics and measurement procedure.


## Current-source test repair — PR #165 (2026-12-07)

The Rust round-trip test now validates the screen-to-document mapping with a 0.001 tolerance. A follow-on assertion was still comparing after a rejected update against the pre-round-trip `Quad`, even though the successful f32 screen round-trip had already committed a slightly different valid f64 quad. PR #165 records that accepted round-tripped quad as `last_valid`, then confirms the rejected self-intersecting update leaves it exactly unchanged. No runtime code or validation threshold changes.


## Emulator display-test correction — PR #170 (2026-12-07)

Main run #376's only failing check was `CanvasSurfaceViewInstrumentedTest.productionEditorShowsGrayWorkspaceAndWhiteRustCanvasOnTheActualDisplay`. Surface PixelCopy passed; the UiAutomation display sample was taken at `top + 1`, a location covered by the translucent editor top bar after the editor became a Box overlay. The observed `#3a4350` is the expected toolbar composite, not the Rust workspace color. PR #170 samples the left workspace at mid-height (`left + 1`, `top + view.height / 2`) for both the wait predicate and final assertion. Rust rendering and production SurfaceView code are untouched.


## Historical migration audit — Pure Rust Android transition (2026-12-07)

This is an addendum to the earlier Kotlin/Compose implementation audit. It records migration status separately so existing features are not mistaken for already-ported egui functionality.

| Area | Current state on main `8f7cc57b25e9bb93564aea5f4b172d76e32edfd2` |
|---|---|
| Existing Kotlin/Compose editor and gallery | Still present in `app/`; retained as transition fallback |
| Existing Rust raster core | Preserved in `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` |
| Platform-independent drawing session | Extracted into `core-session` by merged PR #178 |
| Legacy JNI bridge / `core-ffi` | Still present; not yet retired |
| Pure Rust NativeActivity/egui UI | Scaffold present in `crates/dzp-ui-egui`; not full feature parity |
| Egui brush/stroke/Undo/Redo integration | Proposed in open PR #179 at this audit; not counted as merged |
| Stylus pressure, palm rejection, two-finger camera gestures | Not yet verified in Pure Rust path |
| Dirty-rectangle GL texture updates | Not implemented; full texture replacement is the current proposed first integration fallback |
| New gallery, lazy thumbnails, complete layer UI | Not yet ported/verified in Pure Rust path |
| SAF import, transform preview and transactional Apply | Not yet ported/verified in Pure Rust path |
| Pure Rust APK on physical Android 15 device | Pending; no physical-device acceptance claim |

### Explicit no-regression / retirement rule

The owner has approved full retirement of the legacy Android UI/build/JNI path **after** the Pure Rust implementation reaches the acceptance gates in `docs/PURE_RUST_MIGRATION.md`. Until then, legacy files, legacy workflow checks and the original feature audit are to remain available. A feature is only marked as ported when the new UI reaches the real engine path and is covered by a relevant test; legacy code presence alone is preservation, not migration completion.

Do not downgrade an existing feature from implemented to removed simply because its new UI control is not yet wired. Track its state as “preserved in legacy path; Pure Rust port pending” until the new implementation passes its gate.

## Historical Pure Rust migration audit — main after PR #180 (2026-12-07)

This current-source addendum separates existing legacy functionality from features that have actually been connected to the Pure Rust Android UI.

| Area | State on main `8f7cc57b25e9bb93564aea5f4b172d76e32edfd2` |
|---|---|
| Sparse raster document/tiles, brush/eraser algorithms, COW history, CPU compositor | Preserved in the existing Rust core |
| Platform-independent `DrawingSession` | Extracted to `core-session` by PR #178 |
| JNI bridge and `core-ffi` | Still used by the legacy Kotlin app; not retired |
| egui Android shell | Merged through PR #173 and later hardened |
| Live egui raster runtime | Merged in PR #180: direct `EditorRuntime` connects `core-model` and `core-session` |
| Basic new-canvas drawing | Implemented in the current slice: sparse starter document/layer and primary-pointer/finger drag using the Rust brush session |
| Undo/Redo in egui | Basic direct session actions are connected |
| Brush size/finger mode/panel opacity | Basic controls are connected |
| FPS and memory HUD | Basic readout is present |
| Stylus hardware classification and pressure | Not yet ported to the new UI; current drag input uses pressure 1.0 |
| Palm rejection and cancel-on-second-contact | Not yet ported to the new UI |
| Two-finger pan/zoom/rotation | Not yet ported to the new UI |
| Dirty-rectangle GPU upload | Not implemented; current surface renders a full CPU frame and replaces the egui texture |
| Gallery/document management/lazy thumbnails | Not yet ported to the new UI |
| Complete layers dock and layer operations | Not yet ported to the new UI |
| SAF image picker, transform preview and atomic Apply | Not yet ported to the new UI |
| Native `.rpx` save/reopen and recovery | Not implemented |
| Physical Android 15 acceptance | Pending |

### Explicit retirement authorization and no-regression rule

The owner approved the eventual full Pure Rust migration and removal of Kotlin/Compose/Gradle/application-JNI code **after** the acceptance gates in `docs/PURE_RUST_MIGRATION.md` pass. Until then, keep the legacy sources, legacy CI and function audit. Do not mark a function “ported” solely because the corresponding old implementation still exists.

The raster core and its memory budgets are product invariants. Every migration slice must either reuse them directly or document and test an equivalent implementation before legacy code is removed.



## Historical Pure Rust migration audit — main after PR #190 (2026-12-07)

This table distinguishes implementation already connected to the new egui path from functionality retained only in the legacy app.

| Area | Current Pure Rust status |
|---|---|
| Sparse raster model/tiles, brush/eraser algorithms, COW history, CPU compositor | Reused from the existing Rust core |
| Platform-independent drawing session | `core-session`, extracted in PR #178 |
| Legacy JNI / Kotlin / Compose / Gradle app | Still present as a fallback; not retired |
| egui/NativeActivity application | Merged scaffold and runtime integration |
| Basic raster document and layer | Implemented: sparse starter document/layer owned by Engine |
| Brush stroke begin/move/end/cancel | Implemented via `DrawingSession` |
| Undo/Redo | Connected to Rust session |
| Touch pressure | egui Touch force forwarded when supplied; default pressure is used otherwise |
| Two-finger viewport pan/zoom/rotation | Implemented via egui multi-touch events |
| Stroke cancellation on multi-touch | Implemented for a recognized gesture on the canvas |
| Dirty-rectangle GPU uploads | Implemented through Glow/GLES `tex_sub_image_2d`; full pointer-segment bounds and cancel invalidation covered in PR #188 |
| CPU compositor incremental rendering | Not implemented; the full viewport is recomposited when the frame is dirty |
| Idle-frame composite skipping | Implemented in PR #190 when dimensions are unchanged and no dirty rectangle exists |
| CPU RGBA8 presentation-buffer budget | Implemented in PR #190: 64 MiB logical frame cap; oversized target rejected before allocation |
| Android ToolType stylus/finger classification | Not implemented; egui Touch does not provide the Android ToolType |
| Physical stylus pressure/tilt/button mapping and palm rejection | Not implemented/validated on target hardware |
| Gallery/document create/list/open/close and lazy thumbnails | Not yet ported to egui |
| Full layer UI and all layer operations | Not yet ported to egui |
| Full brush settings/preset parity | Not yet ported to egui |
| SAF image picker, transform preview and transactional Apply | Not yet ported to egui |
| Native `.rpx` save/reopen, autosave and recovery | Not implemented |
| Physical Android 15 acceptance and performance measurements | Pending |

### Owner-approved legacy retirement

The owner has approved eventual removal of the legacy Android UI/build/JNI path after every acceptance gate in `docs/PURE_RUST_MIGRATION.md` passes. Until that point, keep the old source, tests and CI. Do not equate “preserved in legacy” with “ported to egui”. The Rust raster engine and its memory budgets remain invariants through migration.


## Pure Rust port audit — main after PR #208 (2026-12-07)

| Feature | Pure Rust state |
|---|---|
| Sparse raster model, brush/eraser algorithms, CPU compositor | Reused from existing Rust core |
| Platform-independent drawing session | `core-session`; shared across Rust UI and JNI frontends |
| Basic egui canvas drawing | Implemented: starter sparse document/layer, finger drag, stroke end/cancel |
| Undo/Redo | Connected to shared session; default histories use the process-wide 256 MiB budget |
| Shared active-stroke memory | 128 MiB `core-session` budget, plus 64 MiB per stroke |
| 512 MiB tile memory | Existing Engine-wide unique tile-payload budget retained |
| 64 MiB presentation frame | Oversized CPU RGBA8 frame is rejected before allocation |
| Partial GPU transfer | Implemented using Glow/GLES dirty-rect `tex_sub_image_2d`; full viewport CPU composition remains |
| Two-finger camera | Basic egui multi-touch pan/zoom/rotation implemented |
| Layer panel | Add/remove/select/rename/reorder/visibility/opacity/lock connected to Rust Document; runtime tests exist |
| Brush settings | 64 built-in recipes across eight categories and nine procedural tip families; size/hardness/opacity/flow/colour and Brush/Eraser mode |
| Gallery/multiple documents/lazy thumbnails | Not yet ported |
| Stylus ToolType, tilt/buttons and palm rejection | Not yet completed/device-validated |
| Pressure curves and advanced/custom brush tips | Not implemented |
| SAF image import, transform preview and transactional Apply | Not yet ported to egui |
| Native `.rpx` persistence/autosave/recovery | Not implemented |
| Incremental CPU tile rendering | Not implemented |
| Physical Android 15 acceptance | Pending |

### Legacy retirement

The owner approved eventual removal of the legacy Kotlin/Compose/Gradle/application-JNI path only after all acceptance gates in `docs/PURE_RUST_MIGRATION.md` pass. The legacy application and workflow remain the fallback. Do not treat an existing legacy feature as a Pure Rust port until the new UI path invokes the engine and is covered by meaningful tests.


## Pure Rust migration audit — main after PR #213 Welcome/Gallery (2026-12-07)

| Feature | Current Pure Rust state |
|---|---|
| Welcome screen | Implemented: Start Drawing / Open Gallery |
| In-memory document gallery | Implemented: Engine-backed list, Open and Close actions |
| Multiple open documents | Implemented in runtime; each document retains its own DrawingSession/Undo history |
| Lazy thumbnails | Implemented: virtualized visible rows, bounded 32-entry GPU texture cache |
| New-document creation | Implemented for fixed 2048×2048 starter canvas; custom dimensions/name controls remain pending |
| Persistent document storage | Not implemented; state is lost on process termination |
| Native `.rpx` save/open, autosave and recovery | Not implemented |
| Brush/layers/canvas baseline | Existing Pure Rust UI is wired to the current Rust session/document APIs as documented above |
| Legacy Kotlin/Compose/Gradle/JNI fallback | Preserved in repository; not retired |

The in-memory Gallery rows represent open runtime documents, not files on disk. Do not claim a durable project library until `.rpx` persistence, recovery and lifecycle tests have landed.


## Pure Rust port audit — main after PR #222 (2026-12-08)

| Feature | Pure Rust state |
|---|---|
| NativeActivity/egui/glow app entry | Implemented in `crates/dzp-ui-egui`; APK build acceptance remains a separate CI/device gate |
| Raster document/session/brush/history | Reuses existing Rust crates through `EditorRuntime` and `core-session` |
| Canvas brush/eraser and Undo/Redo | Connected to the Rust runtime |
| Dirty-rectangle GL texture upload | Implemented; CPU composition still full-viewport on dirty frames |
| Welcome screen | Implemented |
| In-memory multi-document gallery | Implemented: create/list/open/close; new canvas defaults to 2048×2048 |
| Lazy thumbnails | Implemented: virtualized rows and bounded 32-entry GPU texture cache |
| Layer panel | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock |
| Brush panel | Five parameter profiles, size/hardness/opacity/flow/colour, Brush/Eraser |
| Two-touch camera | Basic pan/zoom/rotation and cancel-on-second-contact |
| Stylus ToolType, hardware pressure, tilt/buttons | Not yet implemented/device-validated in egui path |
| Palm rejection and raw-input panel priority | Not yet complete |
| R/C/S phase HUD | Not implemented in egui UI |
| System image picker / bounded preview / Apply | Rust image-import API exists; end-to-end egui flow is not implemented |
| Durable `.rpx`, autosave and recovery | Not implemented |
| Custom canvas dimensions/name | Not implemented |
| Physical Android 15 acceptance | Pending |
| Legacy Kotlin/Compose/Gradle/JNI fallback | Preserved; retirement conditional on acceptance gates |

Do not mark the legacy rows as ported to Pure Rust. The old Android application remains a compatibility fallback until the new UI has matching implementation and tests.

## Pure Rust implementation audit — 2026-12-08 (PRs #243–#270)

This is the newest source-state matrix. It supersedes older audit tables below that say these features are pending. Exact-head GitHub checks and physical-device acceptance remain independent validation gates.

| Feature | Current Pure Rust state |
|---|---|
| NativeActivity SAF image picker and bounded decode | Implemented; Android system document picker, 64 MiB straight-alpha RGBA8 cap, Rust-owned preview |
| Transform preview | Implemented; move, scale/rotate and perspective-corner editing through Rust viewport mapping |
| Transactional image Apply | Implemented; new sparse raster layer, exactly one Undo/Redo unit, allocation/tile-budget rollback |
| RPX save/open | Implemented; versioned ZIP32 stored-only archive, bounded manifest, CRC checks, atomic save, transactional candidate open and shared tile budget |
| Autosave and crash recovery | Implemented in EditorRuntime; debounced app-private recovery snapshots and startup restoration of the newest valid state |
| Persistent gallery | App-private RPX persistence plus NativeActivity SAF Open/Save As and flattened PNG export are implemented |
| Custom canvas dimensions/name | Implemented with CanvasSize validation; 2048×2048 remains the default |
| Incremental CPU composition | Implemented; CPU recomposites only the requested dirty frame region |
| Partial GLES upload | Implemented; updates the same dirty rectangle via `glTexSubImage2D` |
| Dirty composition regression | Implemented; compares partial output against a full-frame reference and verifies outside-region pixels |
| Stylus/palm rejection/pressure tilt/buttons | Not yet device-validated or fully implemented |
| Physical Android 15 acceptance | Pending real-device validation |
| Legacy Kotlin/Compose/Gradle/JNI fallback | Preserved; the Pure Rust PRs do not modify `app/` |

RPX v1 is a local raster project format and now also has a NativeActivity SAF import/export path. Flattened PNG export is connected; JPEG/WebP remain future work. The 512 MiB limit applies to Engine tile payloads, not total process RSS. App-private projects persist between launches.

## Current follow-up audit — after PR #276–#280 (2026-12-08)

This section supersedes all older feature tables above.

| Feature | Current Pure Rust state |
|---|---|
| NativeActivity/egui frontend | Implemented; GameActivity and AndroidX Maven AARs are not required by the Pure Rust application |
| Android image import | SAF image picker, bounded RGBA8 decode, Rust-owned transform preview, Cancel and transactional Apply are implemented |
| App-private RPX library | Named Save/Open, persistent project list, canonical project snapshots and debounced recovery snapshots are implemented |
| Crash recovery | Startup chooses the newest valid project/autosave candidate; malformed recovery falls back to the saved project |
| Stroke/document transitions | Active strokes are committed before select/create/close transitions; restart-recovery regression tests cover create and close |
| Project filenames | Unicode-safe basenames preserve Cyrillic and other letters, filter path punctuation and cap UTF-8 byte length |
| CPU/GLES partial rendering | CPU compositor recomputes only the dirty frame region; GLES updates the same dirty rectangle; equivalence tests compare against full-frame output |
| Android stylus/palm handling | Raw stylus ToolType, verified hardware pressure/tilt/buttons and palm rejection remain incomplete or not device-validated |
| External project interchange/export | SAF RPX Open/Save As and flattened PNG export are implemented; JPEG/WebP remain pending |
| Diagnostics/device acceptance | R/C/S phase HUD and physical Android 15 acceptance remain pending |
| Legacy fallback | Kotlin/Compose/Gradle/JNI app/ remains preserved until all migration acceptance gates pass |

Autosave writes full atomic RPX recovery snapshots after a debounce. Separately, incremental recovery uses the append-only tile WAL with checkpoint/replay documented in the verified feature table below. The Pure Rust frontend is not ready for legacy retirement until its Android APK and device acceptance gates pass.

## Verified Pure Rust status — main 68827d5 (2026-12-08)

This is the current source snapshot and supersedes the older PR #289 export table and earlier feature-status tables. Those earlier entries remain historical records, not current status.

| Feature | Current Pure Rust state |
|---|---|
| Android frontend | egui/eframe + winit + NativeActivity; Rust owns the editor UI, runtime and drawing/session state |
| Gallery/documents | Create/list/select/close multiple open documents, with per-document session/history and lazy thumbnail rendering; persistent project and recovery index is app-private |
| Raster engine | Shared Rust sparse-tile engine, brush/eraser, stroke memory budgets, COW history, Undo/Redo and runtime-backed layers |
| Image import | NativeActivity SAF picker, 64 MiB bounded RGBA8 decode, Rust-owned non-destructive transform preview, Cancel and transactional Apply |
| Project persistence | Versioned RPX v1, bounded validation, atomic safe writes, app-private recovery snapshots and startup recovery |
| Incremental recovery | Append-only tile WAL with checkpoint/replay is implemented; host integration tests cover recovery/restart paths |
| External file exchange | SAF RPX Open/Save As and flattened PNG/JPEG/lossless-WebP export are implemented through bounded staging |
| Native pointer input | NativeActivity mirrors pointer IDs, ToolType, historical/current coordinates and timestamps, pressure, tilt, orientation and buttons into a bounded Rust queue |
| Stylus/palm behavior | Rust routes stylus/eraser samples, blocks finger drawing while a pen is hovering/contacting and for 450 ms after release/exit, and restores hardware-eraser settings on cancellation |
| Tilt behavior | Tilt/orientation are captured for diagnostics; brush-shape dynamics do not yet use them |
| Physical Android acceptance | Pending: verify input/tool mapping, pressure curves, palm rejection, lifecycle/rotation/resume, sustained drawing and memory on real Android 15 hardware |
| Diagnostics | Full R/C/S phase-timing HUD is still pending |
| Legacy fallback | `app/`, Gradle, `core-ffi` and their validation remain until all migration acceptance gates pass |

### Android build evidence

- PR #320 removed stale NativeActivity Rust APIs/duplicate SAF handlers. Its Android ARM64 and x86_64 target compiles passed.
- PR #321 fixed duplicate Java JNI declarations and replaced the nonexistent framework palm tool constant with a private `-1` sentinel, decoded by Rust as `PointerToolType::Palm`.
- Pure Rust APK run [48003531618](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48003531618) completed successfully on the PR #321 source SHA. It built and uploaded `dzp-pure-rust-debug-apk`; APK manifest/offline checks, native ELF 16 KiB PT_LOAD alignment and APK ZIP alignment all passed.
- **PR #323:** the Pure Rust workflow now also builds an x86_64 APK and includes an API 35 Google APIs emulator launch/tap smoke. The exact-main run [48006360441](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48006360441) on `68827d52432aa98f93fe601cede3218d071237de` was queued at this audit; the PR branch run [48005195716](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48005195716) had passed compilation/dependency checks and was building the APK. Do not claim the emulator smoke has passed until that run completes successfully.
- **PR #324:** fixed the current MotionEvent sample so both historical and current pointer samples use the same ambiguous-gesture Palm normalizer.
- **PR #325:** added Python regression tests for current/history normalization and Palm sentinel mapping. The host suite passed **176 tests, 0 failures** on the PR head. This is source-level regression coverage, not real stylus-device acceptance.
- Exact-main post-merge Actions must complete on `68827d5` before calling every build stage green. Physical Android 15 pressure, hover, palm, rotation/resume and sustained-drawing acceptance remains separate.

### Rust share measurement

A source-tree count of non-empty physical lines (including comments and tests) gives approximately:

| Source | Files | Non-empty lines |
|---|---:|---:|
| Rust | 40 | 17,058 |
| Kotlin | 38 | 6,940 |
| Java NativeActivity shim | 1 | 510 |

Rust is therefore about **69.6%** of all counted non-empty .rs/.kt/.java lines while the legacy Kotlin application and its tests remain in the repository. Excluding that legacy Kotlin fallback, Rust is about **97.1%** of Rust + Java shim lines. This is a transparent source-line estimate, not a semantic measure of application logic or binary size. The Java file remains Android platform glue for system SAF/input APIs.

### Retirement rule

Do not delete the Kotlin/Compose app, Gradle project/wrapper, `core-ffi` or legacy CI merely to inflate the Rust percentage. Retire them only in a separate change after feature parity, exact-head CI, emulator smoke/lifecycle coverage and physical Android 15 acceptance pass; replace every legacy-only check with equivalent Pure Rust verification.


## Current UI architecture follow-up — PRs #336, #339 and #340 (2026-12-08)

**Reviewed main:** `422531ee22f5481b64304201e167bf9a66ac766f`.

- **PR #336:** the existing Android shell responsibilities were decomposed into private modules for gallery, image import, input routing, panels, persistence, presentation and diagnostics. The initial HUD extraction preserved the existing FPS/tile/stroke/history display; it did not implement R/C/S timing.
- **PR #339:** added mobile-first egui UI components for the top bar, side brush rail, floating drawers, compact HUD, layout and icon rendering. These are UI primitives, not a claim that advanced editor functions have been ported.
- **PR #340:** added touch-oriented layout/ownership and panel-priority handling across the Android input router, panels and touch helpers. Physical Android 15 stylus/palm validation remains separate.
- **Remaining diagnostics gap:** measured Render/Composite/Submit phase timings are still not implemented as a complete optional HUD. Existing memory counters remain logical subsystem budgets, not process RSS.
- **Remaining stylus gap:** native samples capture pressure, tilt, orientation and button state, but tilt-sensitive brush geometry is still not wired into `core-brush`; physical pressure curves and palm behaviour remain device-acceptance work.
- **Follow-up refactor:** a separate branch extracts the remaining SAF project exchange and directory scanning into `android/persistence.rs`, and moves the NativeActivity entry/event-loop setup into `android/lifecycle.rs`. It preserves the current `DzpApp` state and rendering/input semantics.

The legacy-only/not-yet-implemented function rows elsewhere in this document remain outstanding; PRs #339/#340 do not implement selection masks, advanced brush libraries/import, vector/SVG editing, production filters/materials, customizable command/HUD/gesture mapping, animation or timelapse. Keep `app/`, Gradle and `core-ffi` until the full retirement gates pass.


### Mobile-first egui editor layout — 2026-12-08

The Pure Rust editor uses the one-row icon top bar, vertical Size/Opacity rail on phones and tablets, compact phone drawers with outside-tap dismissal and canvas-focus restoration, tablet side panels, a dedicated colour drawer and an opt-in two-line HUD. The existing `CanvasInputGate` owns pointer-start arbitration and latches UI ownership through release. See [EGUI_MOBILE_FIRST_UI.md](EGUI_MOBILE_FIRST_UI.md).

Render and texture-transfer durations are measured; EGL swap timing is unavailable from the eframe callback and is displayed as unavailable. Exact-head CI and physical-device validation remain separate gates.


## Historical feature audit — main 57c9047 (2026-12-09)

**Historical audited main:** 57c9047dbcae3e45b7c3fbea8c1966df9898d840 (PR #443 merge). This section is a dated snapshot and is superseded by the current verified status at the top of this file. The current color-picker replacement was being developed separately at that historical point.

### Verification evidence

- The latest fully successful feature PR validations are [run #736](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48169594031) for native stylus pointer capture and [run #738](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48170019790) for history-budget warnings.
- The post-merge `main` workflow [run #742](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48171422232) passed the complete Pure Rust Android pipeline on `ec07779`. Run #743 is the acceptance gate for the exact PR #487 head.
- This is CI evidence only. Physical Android device behaviour, stylus calibration, sustained performance and memory pressure still require device acceptance.

### Feature matrix

| Area | Verified state on main | Remaining work / qualification |
|---|---|---|
| Pure Rust Android app | egui/eframe + NativeActivity + Glow; Rust owns UI/runtime/document state | One Java NativeActivity adapter remains for Android callbacks; zero-Java retirement is not complete |
| Raster drawing | Sparse tiled Rust raster engine; brush, eraser, stroke preview/commit and Undo/Redo | Physical stylus and sustained-device acceptance pending |
| Canvas navigation | Two-touch pan/zoom/rotation; rotation snap helper exists | Physical multitouch acceptance pending |
| Input stabilization | One-Euro filter with 0–10 control; native pointer queue includes pressure, tilt, orientation, buttons and tool metadata; unrelated stylus Up cannot release the active pointer capture | User pressure curves, tilt-shaped dabs and verified physical palm rejection remain incomplete |
| Eyedropper | Canvas eyedropper mode is connected to the bottom dock | Long-press activation and comparison loupe are not yet documented as implemented |
| Brush/Eraser dock | One icon toggles Brush/Eraser; a second tap within 380 ms opens the brush library | Physical touch ergonomics still need device testing |
| Brush library | 64 presets in eight categories, search, preview, editable core parameters; nine procedural tip families | No custom saved preset library, imported texture pipeline, .ipcfg/QR/ABR import, wet mixing, additive brush mode, pressure curves or tilt geometry |
| Stabilizer | One-Euro pointer smoothing, level 0–10 | This smooths pointer samples; it is not a complete stroke taper/force-fade engine |
| Layers | Add, remove, select, rename, reorder by dedicated drag grip or move buttons, visibility, opacity, lock, duplicate and Merge Down | No layer thumbnails, Alpha Lock, clipping masks, invert or advanced blend modes |
| Color picker | Hue strip and square saturation/value field with clamped drag mapping, retained hue for black/gray, a hue-keyed texture cache and an allocation-fallible mesh fallback | Palette import and comparison loupe are not implemented; physical-device touch ergonomics still require validation. |
| Floating panels | Layers/Brush/Color drawers; position stored through floating-window manager; 400 ms header hold before panel drag; content buttons remain independently clickable | Persistent position across app restarts and device-specific touch acceptance are not established |
| Image import | SAF image picker, bounded RGBA decode, transform preview, transactional Apply | Physical-device file-provider coverage pending |
| Project persistence | RPX v1, atomic save/open, app-private snapshots, WAL recovery | Recovery and filesystem behaviour still need broader device fault testing |
| Export | SAF RPX plus flattened PNG/JPEG/lossless WebP | Physical-device validation pending |
| Diagnostics | Render and texture-copy timings; memory category counters | EGL swap-completion timing unavailable; counters are not total process RSS |
| Advanced raster tools | — | Lasso/selection masks, bucket fill, rulers/symmetry, general transform tool, shapes, gradients, filters and text are not implemented as complete editor tools |
| Vector and animation | — | Editable vector graph/SVG editing, animation timeline, onion skin and timelapse recording/export are not implemented |

### Closed PRs that were not merged

- **PR #436** is closed without merge. Its two intended changes are superseded by the current implementation: android.rs now restores stored drawer positions from FloatingWindowManager, and ui/floating_drawers.rs uses a dedicated title-bar drag with a 400 ms hold rather than making the entire panel movable. The layer panel uses a dedicated drag grip, so its buttons are not nested in the drag source. No cherry-pick of #436 is required based on the current source.
- **PR #365** is an older five-profile compatibility adjustment. The current UI selects from the 64-entry `BUILTIN_BRUSH_PRESETS` table directly; its old five-profile mapping is not the active brush-library path.
- **PRs #355/#357** contain earlier brush-rail preview adjustments. The current main has the rail, brush preview renderer and preview calls; their older patch is not a missing feature.
- **PR #361** is an earlier drawer interaction/UI patch. Current main has the mobile drawer component, outside-tap handling, stored positions and canvas input ownership; the closed PR should not be merged wholesale.
- **PR #352** is an earlier module ownership refactor. Current main already has decomposed Android panel/input/render modules; the old broad patch is not a safe cherry-pick.
- **PRs #398/#399/#402** are older packaging experiments. The current main workflow passed the final aligned APK verification in Run #633; these stale patches should not be cherry-picked without a new failing reproduction.
- **PR #394** is a formatting-only patch superseded by current formatted main.

### Merge discipline

Do not merge a closed/unmerged branch merely because it contains a desired feature name. Compare its exact diff against current main and verify the behaviour in the current source. Do not describe a feature as complete because a UI control or enum exists: require an end-to-end Rust operation and targeted tests. Keep physical-device acceptance distinct from GitHub Actions success.

## Stage 3 closeout update — 2026-12-09

**Base main audited:** `725361c98e60c7f2ad2669abf600cc35c5650a01`.  
**Scope:** layers/colour panel parity from `docs/UI_MIGRATION_PLAN.md`, not the later editable-vector architecture stage.

The mobile/wide-panel implementation is present in the source: Rust-backed add/remove/select/rename/reorder/visibility/opacity/lock/duplicate layer operations; compact phone drawers below 600 dp; wide-layout egui windows; safe-area geometry clamping; topmost panel hit testing and latched canvas/UI pointer ownership; HSV hue/SV/alpha editing and HEX readout.

This closeout patch restores the fixed quick-colour palette required by the original Stage 3 plan:
- 16 named fixed RGB swatches;
- 48 dp interaction targets;
- swatch selection updates the active colour and synchronizes the HSV state;
- the currently selected alpha channel is preserved;
- regression tests verify swatch uniqueness and alpha preservation.

**Source-level gate:** the Stage 3 feature set is complete after this patch is validated by the exact-head workflow. Targeted tests cover layer-order mapping, panel geometry/z-order/hit testing, pointer-origin ownership, HSV conversion/mapping and quick-swatch behavior.

**Still not device-accepted:** physical phone/tablet tests for touch ergonomics, stylus priority/pass-through, safe-area behaviour after rotation, sustained drawing and lifecycle/resume. The current Pure Rust workflow does not run a physical device. Panel geometry/visibility/collapse state is session-local, not a persisted customizable HUD profile. Compact phone drawers are not edge-resizable. Merge Down was implemented separately after this Stage 3 closeout (PRs #633/#638); advanced features such as thumbnails, Alpha Lock, clipping masks and advanced blend modes remain unimplemented.

The exact-main APK packaging run before this patch is [run #748](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48176599623). It passed Rust formatting/tests/Clippy, Android ARM64 compilation and APK manifest/16 KiB ELF/ZIP alignment checks. This evidence does not substitute for the new patch's exact-head CI or physical-device acceptance.


## Stage 4 stylus implementation audit — 2026-12-09

**Implementation state:** the Stage 4 stylus and brush changes are now present on `main`. This addendum supersedes earlier Stage 4 rows above when they say pressure curves, tilt-shaped geometry or production Smudge are not implemented. It does not change the historical main-SHA or CI evidence recorded in older sections.

### Source-level state

| Area | State on this branch | Qualification |
|---|---|---|
| Pressure response | Implemented | The existing monotonic light / medium / firm `PressureCurve` remains user-editable and feeds the production dab pipeline. |
| Native stylus metadata | End-to-end connected | Pressure, tilt and screen-relative orientation are passed through DOWN, MOVE and the final UP sample into the active Rust stroke. Existing pointer IDs, tool types, buttons, event time, eraser restoration and cancellation remain routed by the native adapter. |
| Tilt-shaped footprint | Implemented behind an opt-in setting | A bounded ellipse follows the reported pen axis and narrows as the pen approaches flat. Default is off; default minimum minor-axis ratio is 0.35, configurable from 0.2 to 1.0. |
| Resampling | Implemented | Tilt inclination and shortest-arc orientation are interpolated with position/pressure for each generated dab, including wraparound across +/-PI. |
| Invalid input/settings | Safe fallback | Non-finite axes are sanitized; invalid tilt settings disable tilt geometry rather than corrupting raster state. |
| Brush UI | Implemented | The mobile Brush panel exposes the tilt-dynamics switch and minimum footprint width. |
| Palm and pointer arbitration | Existing implementation retained | Stylus-first ownership, finger suppression/cooldown, unrelated-pointer-Up protection, eraser restoration and cancel paths remain in the input router. Physical accuracy is not yet accepted. |
| Procedural brush tips | All nine families connected to the production high-precision stroke buffer | Round, Chisel, Pencil, Airbrush, Watercolor, Spray, DryBrush and Marker use their production coverage. Smudge samples the live canvas, accumulates per-pixel unpremultiplied source colour using source-over weighting, and commits through a lazily allocated, memory-budgeted colour plane. |

### Targeted regression tests added

- Invalid/non-finite stylus axes sanitize to a neutral sample and valid angles are bounded.
- Orientation interpolation uses the shortest arc across the +/-PI boundary.
- Tilt dynamics default to disabled and validate the minimum-axis ratio.
- Disabled tilt preserves the existing round footprint even when a maximally tilted sample is supplied.
- Maximum tilt creates a bounded ellipse aligned with the native stylus axis.
- Invalid tilt configuration falls back to the pre-existing brush-tip geometry.
- Smudge commits sampled canvas colour rather than the configured brush colour.
- Overlapping Smudge samples use source-over weighted colour accumulation.
- Smudge colour-plane budget failures roll back the live preview without mutating the document.
- BrushSettings round-trip and reject invalid tilt ratios.

### Verification still required

The exact-head GitHub Actions workflow for this branch must pass formatting, the full locked workspace test suite, strict Clippy, Android ARM64 compilation, offline and dependency-policy checks, release APK creation, manifest checks and 16 KiB ELF/ZIP alignment. A red or pending run must not be described as green.

Physical Android stylus acceptance remains open. Execute [STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md](STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md) on real supported hardware before marking Stage 4 device-accepted. Host tests/CI cannot establish digitizer calibration, hardware button semantics, actual palm rejection or perceived input latency.


## Stage 4.5 production brush and stylus addendum — 2026-12-09

The main branch now routes native stylus axes through the Android pointer router, EditorRuntime, DrawingSession, StrokeState and StrokeBuffer. Tilt-shaped dabs are opt-in and the default retains the existing footprint. Pressure response curves are user-editable. All nine procedural tip families are connected to the high-precision stroke path, including per-pixel Smudge source-colour accumulation with explicit memory reservation and rollback tests.

**CI evidence:** exact-head workflow [#969](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48259431394) passed `cargo fmt`, locked workspace tests, strict Clippy, Android ARM64 compilation, target dependency policy, release APK packaging, native ELF/ZIP 16 KiB alignment and non-debuggable checks.

**Still not accepted:** physical Android device behaviour (digitizer calibration, pressure/tilt accuracy, palm rejection, buttons, hover and perceived latency), plus lifecycle/resume, IME/cutouts and file-provider acceptance. The zero-Java migration is already implemented: the tracked tree has no Java/Kotlin source, the system NativeActivity launcher is used, and the old Activity-result/SAF picker was replaced by the scoped-storage-aware egui browser and MediaStore export. See `STAGE4_5_PLAN.md` and `PURE_RUST_MIGRATION.md`.
