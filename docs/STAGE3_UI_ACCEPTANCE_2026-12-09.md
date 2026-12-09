# Stage 3 UI acceptance — Pure Rust Android

**Audited source:** `main` at `e48fe2d128a757c50eec0c89a54f491162ca0fde` (2026-12-09).  
**Current implementation:** `crates/dzp-ui-egui` (egui/eframe + NativeActivity).  
**Build evidence:** historical exact-head APK [Run #748](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48176599623) on the earlier raster/UI-only source. Current exact-head [Run #821](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48240772422) has passed Rust formatting, all workspace tests and strict Clippy; Android SDK/NDK validation is in progress. No APK from the current vector-enabled source is confirmed yet.

This audit separates the current Pure Rust UI milestone from the older Compose UI plan and from the vector milestone in the architecture document. It is an implementation/acceptance record, not a claim of physical-device approval.

## Resolve the “Stage 3” naming collision

There are two different milestones named Stage 3 in the repository:

1. **UI migration plan — “layers and colour panels.”** The original `docs/UI_MIGRATION_PLAN.md` describes the former Compose frontend. Its wide-screen dock and narrow-phone follow-up are historical for that UI. The current Pure Rust replacement is described by `docs/EGUI_MOBILE_FIRST_UI.md` and implemented in `crates/dzp-ui-egui`.
2. **Architecture roadmap — “vector core + SVG.”** `docs/ARCHITECTURE.md` uses Stage 3 for an editable vector scene graph (`core-vector`) and SVG interoperability. That is a separate product milestone, not the layer/colour-panel task. The architecture-stage vector foundation now exists in `crates/core-vector`: the Rust-owned scene graph and initial editing/bounds/selection APIs are present, and bounded deterministic path flattening is implemented. However, SVG parsing/export, exact fill/stroke hit testing, renderer integration, vector undo/redo and the later 3.3–3.5 slices remain incomplete. Do not mark this architecture milestone complete based on the UI work below.

This document audits **the UI Stage 3** only.

## Current implementation — code present

| Requirement | Current Pure Rust implementation | Evidence / qualification |
|---|---|---|
| Layer management | Add, remove, select, rename, reorder, visibility, lock, opacity and duplicate | `android/panels.rs::show_layer_panel` is connected to `EditorRuntime`; reorder uses a dedicated grip and guarded index mapping. |
| Colour selection | HSV hue strip and saturation/value square, 16 quick swatches, current/previous previews, alpha slider and RGBA hex readout | `android/color_picker.rs`; tests cover HSV round trips, hue/SV endpoints, out-of-bounds drags, black/gray retention, cached-square corners, swatch uniqueness and alpha preservation. |
| Phone layout | Below 600 logical points, Brush, Layers and Color use compact foreground drawers; outside contacts do not automatically dismiss them; the canvas remains available outside each drawer | `ui/floating_drawers.rs`, composed in `android.rs`. |
| Tablet/wide layout | At 600 logical points and above, panels use resizable egui windows constrained to the safe content rectangle | `android.rs`; window geometry is tracked by `FloatingWindowManager`. |
| Collapse, move and window ordering | Drawers can collapse/expand; the title bar has a 400 ms hold before moving; the manager clamps geometry and resolves the topmost visible window | `ui/floating_drawers.rs` and `floating_windows.rs`. The layer row uses a separate drag grip so buttons are not nested in the drag handle. |
| Canvas vs UI pointer ownership | Initial pointer-down determines ownership until release; canvas focus temporarily hides drawers and restores their previous state after the stroke | `touch.rs` / Android input routing and `android/input_router.rs`; do not replace this with independent UI hit tests. |
| Touch ergonomics | 48 logical-point interaction targets on phones and 44 on wider layouts | Regression tests cover the 600-point breakpoint and target sizes. |

The current Pure Rust colour panel is an HSV picker with 16 named quick swatches, current/previous colour previews, alpha control and an RGBA hex readout. Palette import and comparison loupe are not implemented.

## Automated regression evidence

The historical exact-head Run #748 completed successfully on its earlier source SHA. Its single job passed formatting, workspace tests, strict Clippy, pinned Android SDK/NDK verification, ARM64 compilation, dependency policy, NativeActivity release APK packaging, manifest checks, 16 KiB ELF/ZIP checks, the non-debuggable check and artifact upload. For the current vector-enabled main SHA, Run #821 has passed formatting, tests and strict Clippy; Android SDK/NDK verification is in progress, so current APK/ARM64 status is not yet established.

Targeted tests present in the audited source include:

- **Touch:** 600-point phone/tablet breakpoint, phone/tablet interaction target sizes and pointer-owner latching until release.
- **Floating windows:** edge clamping, min/max resize constraints, viewport/orientation re-clamping, z-order/hit testing and collapse/expand preserving the previous height.
- **Layers:** display/document index mapping and rejection of invalid reorder indices.
- **Colour picker:** HSV/RGB round trips, hue and SV endpoint mapping, clamping outside the picker, preservation of hue for black/gray, cached SV texture corner colours, 16 unique quick swatches and alpha preservation.
- **Panel persistence:** versioned layout codec round trips, viewport clamping, rejection of invalid/partial/duplicate/unknown/oversized snapshots; debounced atomic file writes.

These tests establish source-level behaviour. They do not replace a real Android touch/stylus acceptance pass.

## Physical-device acceptance — still open

Run this checklist on the Android 15 device with the APK built by Run #748:

- [ ] Install and launch; confirm first frame is shown and the editor is usable.
- [ ] Repeat in portrait and landscape; rotate while each drawer is open and confirm it stays inside safe insets.
- [ ] Open/close/collapse/expand Brush, Layers and Color; verify the explicit close control closes the drawer, while an outside canvas contact remains available for drawing and temporarily hides/restores the drawer around the stroke.
- [ ] Hold a drawer title for the documented drag threshold; move it to each edge and confirm it remains reachable.
- [ ] With a drawer open, start a stroke on the canvas and confirm the drawer temporarily leaves the way and returns after pointer release.
- [ ] Tap/drag every layer action; confirm a tap on a panel never starts a canvas stroke. Check add/remove/select/rename/reorder/visibility/lock/opacity/duplicate.
- [ ] Change hue and saturation/value from each edge and corner; select all 16 quick swatches; test the alpha slider and RGBA hex readout; verify the brush colour used by the next stroke matches the selected RGBA value.
- [ ] Test a physical stylus over panel controls and over the canvas; verify tool type, pressure, eraser and pointer ownership without accidental strokes.
- [ ] Background/resume the app with a drawer open and repeat the input checks.

Panel geometry (position/size) and collapsed state are persisted by the versioned app-private layout file with a 500 ms debounce and atomic replacement. Visibility and z-order intentionally reset on launch. The automated codec/persistence implementation is present, but physical restart, interrupted-write and rotation acceptance remain open.

## Architecture Stage 3 — vector/SVG remains a separate milestone

The vector implementation has started and its 3.1 scene-graph foundation and initial 3.2 editing/flattening slices are present. Remaining 3.2 work includes exact fill/stroke hit testing, vector undo/redo and allocation-failure transactional tests. Stage 3.3 styling/rasterization, 3.4 SVG interoperability and 3.5 boolean/tracing/RPX/editor integration remain open. Stage 2 auxiliary-memory and physical-device performance/input acceptance must also be kept as separate prerequisites rather than inferred from vector unit tests.

The architecture design calls for a Rust-owned editable scene graph in `core-vector`, rasterization through the agreed `tiny-skia` boundary, an SVG parser/mapper based on `roxmltree`, preservation of unknown SVG elements, and independent tests for editable semantics. Rendering-only SVG libraries must not become the source-of-truth object model.

## PR #489 audit — no production fix to cherry-pick

PR #489 is closed without merge. Its actual patch changes calls inside the `#[cfg(test)]` legacy reference helper and patterned test-store constructor. It does not modify the production `paint_dab` path. On this audited main, production dab writes acquire tiles with `try_tile_mut` and update the tile buffer directly; the old `set_pixel` compatibility calls are in test code. Therefore, do not cherry-pick #489 as a production Smudge fix without a new reproduction and a patch that changes production code.

## Artifact qualification

Run #748 uploaded `dzp-pure-rust-release-apk`; the downloaded `main.apk` is 6,005,318 bytes. CI verifies that the release manifest does not enable debugging or request INTERNET and checks 16 KiB ELF/ZIP alignment. The workflow signs with an ephemeral CI-only key, so this APK is suitable for installation/testing, not as a production-distribution signing identity.
