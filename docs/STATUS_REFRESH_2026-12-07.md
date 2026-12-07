# Wolf Paint DZ — verified project status snapshot

**Snapshot date:** 2026-12-07  
**Audited main:** `6be093b94a70b9dc8ab87ea269fc00e4bb5aaf95` (PR #141 merge).  
**Purpose:** this document supersedes earlier status snapshots in the hand-off, function audit, stage plan, UI plan and verification log where their current-state statements conflict. Older entries remain as historical verification records.

## Current-source addendum — PRs #144–#151 and SAF picker integration (2026-12-07)

The historical snapshot above was audited through PR #141. The later implementation sequence is:

- **PR #144:** persistent editor display preferences, Rust-side interpolation selection and popup tool-picker placement.
- **PR #145:** connects the existing Rust image-import source session to JNI and the opaque editor-frame preview with Cancel.
- **PRs #146/#147:** align JNI symbol and R8 signature tests with the display-settings render parameters.
- **PR #148:** restores the Rust image preview composition after the display-settings merge.
- **PR #149:** restores the Boolean Undo/Redo result contract through the Android engine abstraction.
- **PR #150:** updates the gallery test FakeEngine for the image-import and render contracts.
- **PR #151:** applies the approved wolf portrait launcher icon.
- **This SAF picker slice:** adds a system OpenDocument entry in the editor tool picker, reuses the bounded decoder, starts the existing Rust preview, and offers non-destructive Cancel. It does not yet add transform gestures or Apply/layer commit.

**Current base for this slice:** `addb5f073f0ca9c03c877a8efac7ebe7f9d92025` (PR #151 merge). Main Actions run #335 passed on the prior base `083abc62790b0ebe6fe825daa9a1e1b0fc2b5f56`; post-PR #151 run #337 was in progress when this addendum was prepared. Recheck the current run before describing main as CI-green. Physical Android 15 acceptance remains separate.

**Next import step:** reversible move/scale/rotate and perspective-corner controls, using only the Rust viewport mapping. Apply/raster-layer commit remains a later, separately tested step.
## Repository and architecture

Wolf Paint DZ is an offline Android painting application. Kotlin/Jetpack Compose owns Android UI and lifecycle; Rust owns document pixels, sparse raster tiles, layers, brush rasterization, compositing, history, viewport geometry and the new image-import source session. Android `SurfaceView` is the presenter, not a second drawing engine. No runtime network access is part of the product.

## Verified merged capabilities

| Area | Current verified state |
|---|---|
| Raster engine | Rust-owned sparse 256×256 premultiplied RGBA8 tiles, COW snapshots, compositor and viewport pan/zoom/rotation. |
| Brush and history | Brush/Eraser, hardness, size, opacity, flow, pressure interpolation, live preview, high-precision u16 coverage, Undo/Redo and live-stroke cancellation. |
| Layers | Add/remove, selection, visibility, opacity, rename, reorder and functional lock enforcement. Locking the active layer cancels its live preview; subsequent drawing is rejected until unlock. |
| Input ordering | Stylus samples, Undo/Redo, replacement stroke cancellation and layer-lock commands are serialized through the native input queue. |
| Memory limits | 512 MiB engine-wide unique RGBA tile payloads; 128 MiB engine-wide active-stroke reservations for JNI raster sessions; 64 MiB per active stroke; 256 MiB history per session. These are separate category limits, not a process RSS ceiling. PR #136 restored the shared 128 MiB budget for every JNI session via one native-session factory. |
| Editor UI | Brush/Eraser rail; contextual top bar shows the native document name and brush-colour swatch (PR #133); wide-screen (≥560 dp) layer/colour dock (PR #129); five built-in brush parameter profiles (PR #131/#132). |
| Image transform | Rust projective homography with convex-quad validation (PR #126). |
| Native image-import session | Rust `ImageImportSession` (PR #137): owns straight-alpha RGBA8 under a 64 MiB cap, validates projective quads, updates them transactionally and bilinearly samples premultiplied pixels. Android `ImageImportDecoder` (PR #140) bounds-checks local image streams before decoding and returns a direct top-down straight-alpha RGBA8 buffer under the same 64 MiB cap. |

### Important limits that remain

The five brush profiles set only existing hardness, flow and opacity parameters. They are not texture tips, a custom brush library, QR/ABR import or online brushes.

PRs #145 and #148 connect the Rust-owned source to the opaque editor-frame preview with Cancel, and the current SAF picker slice exposes that preview from the editor tool selector. Transform gestures, Apply/Cancel, sparse raster-layer insertion and the one-step history commit are still not implemented. The decoder rejects non-local URI schemes and the UI does not retain a long-lived URI grant.

Native `.rpx` save/open, autosave/recovery, flattened PNG/JPEG/WebP export, editable vector scene graph/SVG, selection masks, layer duplication/merge/clipping, advanced blend modes, stabilization/pressure curves, full texture brush library, filters/materials, customizable HUD/shortcuts/gestures, animation and timelapse remain unimplemented.

## Recent PR sequence

- **#129/#130:** wide-screen layer/colour dock and Compose import fix.
- **#131/#132:** five built-in parameter profiles and production instrumentation coverage.
- **#133:** native document title and live brush-colour swatch in the top bar.
- **#134/#136:** a temporary native-session constructor regression bypassed the shared active-stroke budget; #136 restored the invariant with a process-wide shared-budget factory and an Arc-identity regression test.
- **#135:** waits for the modal scrim to disappear before the final PixelCopy assertion.
- **#137:** bounded Rust-native image-import source session and updated `IMAGE_IMPORT_TRANSFORM_PLAN.md`.
- **#138:** authoritative current project-status snapshot and links from the historical hand-off/audit docs.
- **#139:** merged with zero changed files; no additional implementation claim.
- **#140:** bounded Android image decode primitive. It checks MIME/dimensions/64 MiB before pixel decode or transfer-buffer allocation, then produces direct straight-alpha RGBA8 row by row and recycles the temporary Bitmap.
- **#141:** calm blue-grey editor chrome, matching theme colours, a charcoal wolf launcher icon with restrained blue edge and the owner's red-eye motif; visual reference updated.

## CI status at snapshot time

- PR #140 Actions [#312](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47851383261): bootstrap, Rust host tests, Clippy, Android-target checks and supply-chain validation have passed. The Android job has reached APK verification; release/R8 and the later emulator instrumentation step have not yet completed at this refresh.
- Main Actions [#314](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47851910358), after PR #140: bootstrap and supply-chain passed; Rust Android-target checks and Android build were still running.
- Main Actions [#315](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47851991213), after PR #141: bootstrap and supply-chain passed; Rust tests and Android SDK/build were still running.
- Earlier main Actions [#307](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47847812121) passed every job, but it validates the previous main before PRs #140/#141. Earlier #306's Compose plugin marker-resolution issue is historical and does not describe the current #312 source.

Do not label the current main CI-green until the post-merge run #315 completes. Physical Android 15 acceptance remains separate.

## Next implementation slice

Follow `IMAGE_IMPORT_TRANSFORM_PLAN.md` in order:

1. Add the Android `ACTION_OPEN_DOCUMENT`/OpenDocument picker and persist its URI grant only for the duration actually required. Keep the app offline and do not request broad storage permissions.
2. Add a narrow direct-buffer/JNI contract into the Rust-owned import session. Preserve straight-alpha RGBA8 input and the exact 64 MiB cap; account for the extra temporary Kotlin direct buffer plus Rust-owned source copy.
3. Add Rust preview composition through the existing SurfaceView path. Do not draw a second bitmap overlay with Compose or Android Canvas.
4. Reversible transform controls using the existing Rust viewport mapping.
5. Apply/Cancel: Cancel must leave layer count, tiles, active layer and history unchanged; Apply must create exactly one raster layer and one Undo/Redo unit, with all tile-budget failures rolling back the whole import.

After this importer slice, re-read the updated stage plan and function audit before selecting the next task. Keep each implementation slice in its own branch and PR. Never merge PRs or push directly to `main`.

🐾


## Current-main refresh — PRs #152–#159 (2026-12-07)

The earlier addenda above are historical snapshots. The current main is `d5ea99c0b049f4a0b1878a165a5131db6cc55fa4` after PR #159.

- **PR #152:** system `OpenDocument` picker, bounded local decode, Rust preview and non-destructive Cancel.
- **PR #153:** orders image preview begin/cancel with canvas input commands.
- **PR #154:** adds debug-only R/C/S frame-phase timing (Rust render, Bitmap copy, and Surface presentation).
- **PR #155:** lets the editor compositor initialize an opaque page/workspace backing and composite layers over it, reducing redundant full-frame work while preserving the transparent renderer.
- **PR #157:** removes the redundant Surface clear immediately before drawing the full opaque frame; also fixes the zero-index expression in its regression test.
- **PR #158:** fixes a Clippy `erasing_op` error introduced in the sparse-backdrop regression assertion.
- **PR #159:** routes input-triggered redraws directly to `CanvasSurfaceView.requestRedraw()` instead of updating the editor ViewModel state for every input batch, avoiding whole-screen Compose recomposition on the high-frequency input path.

**CI:** Main Actions run [#357](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47874397109) passed all four job groups: Bootstrap, supply-chain, Android debug APK/unit tests, and Rust host tests/Android target checks. This is CI evidence only, not a physical-device FPS benchmark.

**Performance qualification:** the source now has specific optimizations and the debug HUD splits posted-frame time into R/C/S. The reported 0–20 FPS/stutter still cannot be attributed to one phase without physical-device measurements. `docs/PERF.md` records what each timing means and a repeatable measurement procedure. Physical Android 15 acceptance remains outstanding.

**Next image-import step:** transform interaction is being connected through Rust/JNI/InputDispatcher. Apply to a sparse raster layer, exactly-one history operation, `.rpx` save/open and flattened export remain later stages.


## Current-main refresh — PRs #162–#163 and next Rust assertion fix (2026-12-07)

Current main is `2ab98765a943dcc0691326fdc711037905fef783` after PR #163.

- **PR #162:** changed the screen/document quad round-trip test to use a 0.001 document-coordinate tolerance for f64/f32 conversion.
- **PR #163:** fixed the invalid Compose snackbar padding overload and completed the exhaustive queue-test branches for the new image-quad commands.
- The next Rust run still found a distinct test-oracle issue: after a successful screen round-trip, the test compared the state after a rejected bow-tie quad to the original pre-round-trip geometry, rather than to the last successfully accepted round-tripped geometry. **PR #165** updates the reference to that last-valid value; native quad validation and update transaction semantics are unchanged.
- Current-main Actions run [#367](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47880855452) and PR #163 validation are still subject to completion. Do not mark main CI-green until the new Rust and Android jobs pass.

PR #161 retains the new HW/SW Surface backend indication on the debug HUD. This remains unmeasured on the physical device; the user's 0–20 FPS concern still needs R/C/S readings and sustained drawing observations on Android 15.


## Latest main CI finding — run #376 (2026-12-07)

Main run [#376](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47882726768) passed Bootstrap, supply-chain, Rust host tests/Clippy/Android-target checks, Kotlin unit tests and R8 validation. One emulator display-capture test failed after the editor layout changed from a vertically stacked top bar/canvas to a full-size SurfaceView with translucent Compose overlays. The test sampled the SurfaceView's top-left display pixel, which is now intentionally covered by the translucent top bar (`#3a4350`); PixelCopy of the SurfaceView itself still verified the gray workspace and white Rust canvas. PR #170 moves the display-level workspace sample to the left edge at mid-height, outside the centered page and away from fixed editor controls. This corrects the test's screen-coordinate assumption; it does not change the renderer or UI.

The PR #170 emulator run must pass before current main is treated as green. The Apply/new-layer work remains uncommitted until this baseline is repaired and verified.


## Current-main refresh — Pure Rust migration through PR #178 (2026-12-07)

**Audited main:** `8f7cc57b25e9bb93564aea5f4b172d76e32edfd2`. This section supersedes earlier CI/source-current statements in this file where they conflict.

- PRs **#171–#175** established the Pure Rust egui/GameActivity scaffold and repaired several migration/bootstrap checks.
- **PR #176** repaired post-merge CI infrastructure, including a malformed project-consistency check, a target-policy workflow loop, stale lock-refresh tests and the assumption that every GameActivity AAR includes resources.
- **PR #177** made a further migration-bootstrap correction.
- **PR #178** extracted `DrawingSession` into the new platform-independent `core-session` crate. The old `core-ffi`/JNI adapter and Kotlin/Compose/Gradle app are still present; this extraction does not itself replace them.
- **PR #179 is open and unmerged at this snapshot.** It proposes the first real egui-to-engine integration: starter raster document/layer, finger-drag brush, brush-size control, Undo/Redo and dirty-triggered full texture upload. Its PR body lists remaining gaps: stylus pressure/tool classification, palm rejection, multi-touch camera gestures, dirty-rectangle GL updates, layer UI, gallery and SAF import.

### Migration status by subsystem

| Subsystem | Current status |
|---|---|
| Raster model/tiles/brush/history/compositor | Existing Rust implementation retained |
| DrawingSession | Extracted to `core-session` in main |
| JNI bridge | Still present as legacy adapter; not retired |
| Pure Rust Android shell | Present in `crates/dzp-ui-egui`; physical launch/acceptance not yet established |
| Live egui drawing integration | Proposed in open PR #179; do not count as merged until accepted |
| Dirty-rectangle GPU presentation | Not implemented; proposed PR #179 still replaces the full texture when dirty |
| Stylus pressure/palm rejection/multi-touch | Not yet ported to the new egui path |
| Full gallery/layer/editor parity | Not yet ported to the new egui path |
| SAF picker and image Apply | Not yet ported to the new egui path |
| Gradle/Kotlin/Compose retirement | Not authorized for immediate deletion; conditional on all gates in `PURE_RUST_MIGRATION.md` |

**Owner decision:** the project owner has approved the eventual full Pure Rust transition and removal of the legacy Kotlin/Compose/Gradle/application-JNI implementation after acceptance. The fallback must remain until the replacement passes the documented gates. This is not a waiver for premature source or CI deletion.

**CI qualification:** migration PRs have had repeated red runs. The most recent source must be rechecked against its own Actions run; no physical Android 15 acceptance or final Pure Rust APK parity is claimed here. See the per-run status in GitHub Actions rather than copying historical run states from earlier addenda.

See [`PURE_RUST_MIGRATION.md`](PURE_RUST_MIGRATION.md) for the complete retirement checklist and no-regression policy.

## Current-main refresh — PRs #178–#181 and Pure Rust migration gates (2026-12-07)

**Reviewed main:** `8f7cc57b25e9bb93564aea5f4b172d76e32edfd2` after PR #180 and PR #181. This addendum supersedes earlier statements about the migration being only a blank egui shell.

- **PR #178:** moved `DrawingSession` into the new platform-independent `core-session` crate. `core-ffi` and its JNI bridge remain for the legacy app.
- **PR #180:** added `EditorRuntime` in `crates/dzp-ui-egui/src/runtime.rs` and connected the egui Android surface to the existing document/session/brush/history code. The current slice creates a sparse 2048×2048 raster document and starter layer, handles basic finger drag through the Rust brush session, offers Undo/Redo and basic brush/finger/panel controls, and reports FPS plus memory categories.
- The runtime contains a `DirtyRect` accumulator, but the current egui surface still obtains a full CPU-composited viewport buffer and uploads/replaces the full egui texture when redrawing. This must not be described as `glTexSubImage2D` dirty-region rendering.
- Input is not yet stylus-complete: the egui canvas currently supplies pressure 1.0 for primary pointer drag. Real stylus classification/pressure, palm rejection, second-contact cancellation and two-finger camera gestures remain to be implemented and tested.
- Full gallery/lazy thumbnails, complete layer UI, SAF import/transform/Apply and persistent save/reopen are still not ported to the Pure Rust path.
- **PR #182** is open at this snapshot and proposes further egui runtime/presenter work; do not count it as merged until its exact head and CI are verified.
- The old Kotlin/Compose/Gradle app, JNI bridge and legacy checks remain in main as the fallback. The owner has approved their eventual removal only after the acceptance gates in `PURE_RUST_MIGRATION.md` pass.

**CI qualification:** post-merge and migration Actions have shown repeated failures during the transition. The current source must be checked against the latest main push and PR checks; this addendum does not declare main CI-green or claim physical Android 15 acceptance.



## Current-main refresh — PRs #182, #188 and #190 (2026-12-07)

**Reviewed main:** `be7fce59dbf991fcc0d92267461c28890b061a37` after PR #190.

- **PR #182:** connects egui directly to the Rust raster engine and `core-session`. The new path now supports a starter sparse document, brush strokes, Undo/Redo, Touch force where available, canvas two-finger gestures and a persistent Glow texture updated by dirty-rectangle `tex_sub_image_2d` transfers.
- **PR #188:** expands dirty rectangles over the full pointer segment between samples and invalidates the complete active-stroke region on cancel. This protects resampled brush dabs from disappearing between GPU uploads.
- **PR #190:** imposes a 64 MiB logical RGBA8 CPU presentation-buffer budget, rejects larger targets before allocation, and skips CPU recompositing when the frame dimensions and dirty state are unchanged.
- The CPU compositor still renders a full viewport for a dirty frame; only the GPU texture transfer is partial. This is not incremental CPU tile compositing.
- egui Touch force is forwarded when available and multi-touch deltas pan/zoom/rotate. Android ToolType classification, device-specific stylus pressure/tilt/buttons and palm rejection remain unverified/unimplemented in the Pure Rust path.
- Gallery/document lifecycle, lazy thumbnails, complete layers UI, brush library/settings parity, SAF import/transform/Apply and persistent `.rpx` save/reopen remain pending.
- The original Kotlin/Compose/Gradle/JNI app remains in main as a compatibility fallback. The owner approved its eventual removal after the complete feature, CI, offline, 16 KiB and physical-device acceptance gates; no legacy deletion has happened.

**Memory qualification:** the presentation-frame cap is 64 MiB of logical RGBA8 data. It is separate from the existing 512 MiB unique tile-payload, 128 MiB shared active-stroke, 64 MiB per-stroke and 256 MiB history budgets. None of these alone is a total process RSS limit.

**CI qualification:** the main push run immediately after PR #190 was still queued at the time of this refresh. Do not call the current main CI-green until the post-merge workflow completes. Physical Android 15 validation is a separate outstanding gate.


## Current-main refresh — Pure Rust capabilities through PR #208 (2026-12-07)

**Audited main:** `a2920810fae39141559fba97b3547e37d29929f0`.

- **PR #197/#201:** the egui layer panel and regression tests now exercise the Rust document layer APIs: add/remove/select, rename, reorder, visibility, opacity and lock.
- **PR #199/#202:** active-stroke memory reservations are shared by all `core-session` sessions, not just sessions created through JNI.
- **PR #204:** removes the obsolete duplicate first-stage `crates/dzp-app` scaffold and its unused build helpers; the actual legacy `app/`, Gradle, Kotlin/Compose and JNI implementation remains in main.
- **PR #206:** ports five brush parameter profiles (Soft, Balanced, Crisp, Sketch, Wash), brush size/hardness/opacity/flow/colour controls and Brush/Eraser mode into the egui runtime.
- **PR #208:** makes the default 256 MiB Undo/Redo budget process-wide across sessions; releases are accounted for on redo-branch invalidation, entry eviction, layer removal and session drop.

### Current new-UI scope

The Rust canvas is connected to the actual sparse document/session/brush/history model. It supports basic finger strokes, eraser mode, Undo/Redo, two-finger viewport gestures, partial GL texture uploads, adaptive layer controls, brush profiles/settings and an FPS/memory HUD. The CPU compositor still produces a full viewport buffer for each dirty frame.

### Remaining Pure Rust gaps

Gallery and multi-document lifecycle/lazy thumbnails; full Android stylus ToolType and device-specific pressure/tilt/palm rejection; full brush library/pressure curves; SAF image picker and transactional transform/Apply; native `.rpx` save/reopen/autosave/recovery; incremental CPU tile compositing; physical Android 15 acceptance.

**Memory accounting:** 512 MiB unique tile payloads, 128 MiB global active-stroke reservation, 64 MiB per stroke, 256 MiB per-history and shared default history budget, and 64 MiB CPU presentation frame are separate logical categories, not a process RSS ceiling.

**Legacy path:** the owner has approved eventual Kotlin/Compose/Gradle/application-JNI retirement only after the gates in `docs/PURE_RUST_MIGRATION.md`. PR #204 removed only the redundant earlier Rust scaffold; it did not remove the legacy app fallback.

**CI:** the post-PR #208 main push was queued at this refresh. Do not claim the newest main is green until that exact run completes; physical-device acceptance remains distinct.


## Current-main refresh — PR #213 Welcome/Gallery UI (2026-12-07)

**Audited main:** `beb088db05c70002573721e17842c6f4c00cbcdd`.

- PR #210/#212 provides multi-document lifecycle and per-document in-memory DrawingSessions, with a bounded thumbnail-render API.
- **PR #213** adds the visible Welcome → Gallery → Editor flow and return-to-gallery navigation.
- Gallery uses `ScrollArea::show_rows` virtualization to request thumbnails only for visible rows. It displays names, dimensions, layer counts and active-document state, and supports Open/Close.
- The GPU thumbnail cache is limited to 32 entries. New documents are currently fixed at 2048×2048.
- Documents remain in memory only. Native `.rpx` save/open, autosave, recovery and custom canvas dimension/name dialog remain future work.
- The existing legacy Kotlin/Compose app, Gradle build and JNI bridge remain present as a fallback.

**CI qualification:** the post-merge workflow runs for PR #213 were queued at this refresh. Do not label the latest main CI-green until its exact push run completes. Physical Android 15 gallery/touch acceptance is separate.


## Current-main refresh — PR #222 and Pure Rust APK CI (2026-12-08)

**Reviewed main:** `3f024a3ab76030995527a37903bdb707369b1ee5`.

- **PR #222** enables the Pure Rust APK workflow on `push: main`, expands PR path filters to Rust core/build-policy changes and makes the workflow read-only. It validates Cargo lockfile/target dependencies, Rust formatting/tests/Clippy, Python policy tests, Android targets, cargo-deny, the GameActivity APK, INTERNET permission, ELF PT_LOAD 16 KiB alignment and APK zip alignment.
- **PR #221** is a formatting-only fix to the multi-document session-switch method.
- **PR #220** reworks an obsolete duplicate migration bootstrap workflow; the legacy Android application remains.
- PRs #210–#213 add runtime-backed multi-document gallery, virtualized lazy thumbnails and Welcome/Gallery/Editor UI.
- Current Pure Rust UI capabilities and gaps are documented in `docs/PURE_RUST_MIGRATION.md`.

### CI qualification

Earlier main runs #105/#484 are marked `startup_failure` and have no job records. That outcome does not identify a source-code failure. The exact current main commit must have successful post-merge legacy and Pure Rust workflow runs before CI is called green. Physical Android 15 acceptance remains separate.

### Function-preservation rule

Legacy features retained in `app/` are preserved, but are not automatically ports to egui. The current Rust UI has its own implementation matrix in `docs/FUNCTION_IMPLEMENTATION_STATUS.md`. Do not remove the fallback or downgrade feature claims until each Pure Rust replacement is wired to the real Rust engine and covered by tests.
