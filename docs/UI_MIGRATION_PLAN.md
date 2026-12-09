# Wolf Paint DZ — editor UI and feature migration plan

> **Historical plan:** this document describes the former Kotlin/Compose editor. The active frontend is now the Pure Rust egui/eframe application. Use [EGUI_MOBILE_FIRST_UI.md](EGUI_MOBILE_FIRST_UI.md) for its current layout and [STAGE3_UI_ACCEPTANCE_2026-12-09.md](STAGE3_UI_ACCEPTANCE_2026-12-09.md) for the current layers/colour-panel implementation and acceptance status. The “Stage 3” heading below is the old UI-stage label, not the separate vector/SVG Stage 3 in [ARCHITECTURE.md](ARCHITECTURE.md).


> **Current source snapshot:** see [FUNCTION_IMPLEMENTATION_STATUS.md](FUNCTION_IMPLEMENTATION_STATUS.md), [PURE_RUST_MIGRATION.md](PURE_RUST_MIGRATION.md) and [CI.md](CI.md). The dated status refreshes below are historical records, not current-main acceptance evidence.

The original plan was written for the Kotlin/Compose editor. The Kotlin/Compose application, Gradle project, legacy `core-ffi` bridge and custom Java Activity have since been retired. The active application is Pure Rust egui/eframe on the system `android.app.NativeActivity`; Winit owns NDK lifecycle, input, focus and inset events, while Rust JNI calls the required Android framework APIs. There is no Java/Kotlin compatibility frontend or Activity-result/SAF picker. The built-in file browser respects Android scoped-storage access, and exports use MediaStore. Do not reintroduce a second drawing engine or a legacy Android application layer.

## Design reading

The visual target is a dark, compact drawing workspace: a persistent canvas, short top navigation, tool access near the screen edge, layer and colour controls close to the canvas, and brush parameters that remain reachable on phones. The brush-library reference is a separate local catalogue with search, category tabs, brush previews and editable parameters.

The screenshot is a functional reference, not a requirement to copy third-party branding or to expose unfinished tools. Every visible control must call a real Rust runtime operation.

## Safe migration rules

1. Rust remains the source of truth for documents, raster pixels, layers, brushes, history, viewport transforms, project I/O and editor operations.
2. egui is the active editor UI. Keep lifecycle, native pointer metadata, focus and insets on the system NativeActivity/Winit NDK path; call Android framework APIs through Rust JNI only where required. Do not reintroduce a Java Activity or SAF Activity-result bridge, and do not move drawing or document state into a second Android-side engine.
3. Keep `CanvasInputGate`, the native stylus router and the Rust input/session ordering. A pointer that starts on a UI panel must not become a canvas stroke when it crosses the panel edge.
4. Add controls only when they invoke a real runtime operation. A visual placeholder is not an implemented feature.
5. Keep the app offline. Do not add INTERNET permission, network clients, online brush feeds, analytics or cloud sync.
6. Preserve the transparent document model and presentation-only page/workspace background. UI panels must respect Android safe insets and must not intercept contacts intended for the canvas.
7. Run formatting, workspace tests, strict Clippy, Android target checks and the exact-head Pure Rust Android workflow. CI success does not replace physical Android-device acceptance.

## Migration stages

### Stage 1 — navigation and document context

**Current implementation:** the egui editor provides a compact top action bar, document/gallery navigation, Undo/Redo, project open/save, image import, PNG/JPEG/WebP export, touch/handedness controls and optional diagnostics. Actions are connected to the Rust runtime, NativeActivity/Winit callbacks or bounded Rust JNI calls; do not add status labels that imply a file was saved before the save operation succeeds.

### Stage 2 — tool rail and brush controls

**Current implementation:** the edge rail exposes brush size and opacity controls; the bottom dock provides Brush/Eraser, Color, Layers and additional actions. The local brush library contains 64 built-in recipes in eight categories, with search, previews and editable size, hardness, opacity, flow, colour and tip angle. Nine procedural tip families are implemented in the Rust brush engine, and the One-Euro input stabilizer has a 0–10 control.

**Explicit limits:** the presets are local procedural recipes, not imported ibisPaint or Photoshop brushes. Custom texture-tip import, ibisPaint `.ipcfg`/QR parsing, Photoshop ABR import, user-saved brush collections, user-defined pressure curves, tilt-shaped dabs and wet-pigment mixing are not claimed as implemented.

### Stage 3 — layers and colour panels

**Source implementation complete on the audited main:**

- The Layers panel is connected to Rust document/session APIs for add, remove, select, rename, reorder, visibility, opacity, lock/unlock and duplicate. Reordering uses an explicit drag grip or directional controls; layer controls do not act as a drawing surface.
- The Color panel edits the active Rust brush colour. It provides a hue strip, saturation/value square, alpha control, a 16-colour fixed quick palette, current/previous colour preview and hexadecimal readout. Quick swatches have 48 dp hit targets, update RGB without changing the current alpha, and synchronize the HSV selection. Hue is retained while selecting black or gray; the saturation/value field uses a cached texture with an allocation-fallible mesh fallback.
- At widths below 600 dp, Brush, Layers and Color are compact foreground drawers. The canvas remains visible, and input routing rejects contacts that begin inside a drawer while allowing canvas contacts outside it. A canvas stroke temporarily hides open drawers and restores them after the stroke.
- At 600 dp and above, the panels use independent egui windows. The floating-window geometry model clamps positions and sizes to the safe content rectangle, handles overlap/z-order and reclamps after viewport changes.
- The phone drawer header supports a deliberate long-press drag and collapse/expand. Tablet windows support native egui move/resize/collapse interactions. These positions are editor-session state; they are **not** persisted across application restarts and must not be described as a persistent customizable HUD.

**Remaining Stage 3 gate:** physical phone/tablet acceptance is still required. The current CI workflow verifies source/build/package properties but does not prove Android touch ergonomics, stylus pass-through or rotation behaviour on physical hardware. Persistent HUD profiles, cross-restart panel geometry and a generalized docking/layout editor are separate future work, not claimed by this stage.

### Stage 4 — stabilization and stylus response

**Source implementation:** native pressure and stylus axes travel from the Android MotionEvent queue through the Rust router, EditorRuntime and DrawingSession into the active StrokeState and production StrokeBuffer. Pressure uses the existing user-editable monotonic three-anchor response curve. Optional tilt dynamics generate a bounded, direction-aligned elliptical footprint; inclination and orientation interpolate for resampled dabs, including the +/-PI wrap boundary. Tilt geometry is disabled by default, has a validated minimum-width ratio, and invalid samples/settings fall back safely. The mobile Brush panel exposes a tilt toggle and minimum footprint-width control. The implementation is recorded in [FUNCTION_IMPLEMENTATION_STATUS.md](FUNCTION_IMPLEMENTATION_STATUS.md) and the physical-device checklist in [STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md](STAGE4_STYLUS_ACCEPTANCE_2026-12-09.md).

**Remaining acceptance:** the current Android axis values are normalized to the MotionEvent ranges (tilt 0..PI/2; orientation -PI..PI). The exact-head workflow must pass formatting, workspace tests, strict Clippy, Android ARM64 compilation, offline/dependency checks and aligned release APK packaging. Physical-device calibration and acceptance remain mandatory: measure actual pressure/tilt ranges and latency; verify pen orientation, barrel buttons, eraser, hover, ACTION_CANCEL, multi-pointer ownership, palm rejection/cooldown, rotation and sustained drawing on supported Android stylus devices. Do not claim full device parity from host tests/CI alone.

### Stage 5 — persistence and file workflows

**Current implementation:** the Rust document model supports RPX v1 project save/open, validated transactional loading, atomic writes, app-private autosave/recovery snapshots and a checksummed append-only WAL. The Android UI uses a built-in file browser over locations that Android scoped storage makes accessible, stages files into app-private storage, and routes bounded image decoding, transform preview and transactional Apply through Rust. RPX project export is streamed to MediaStore Downloads; flattened PNG, JPEG and lossless WebP are streamed to MediaStore Pictures. This is not unrestricted access to third-party files in Documents/Downloads, and the app does not request broad all-files access.

**Source-level coverage:** tests exercise RPX round trips and corrupt-archive rejection, atomic replacement, WAL replay, torn-tail truncation, checksum/document/checkpoint validation, restart recovery before the autosave debounce, corrupt-autosave/WAL fallback, and bounded atomic image encoding. A new WAL regression test checks partial transaction headers, payloads and commit footers while preserving the preceding committed transaction.

**Remaining acceptance:** exercise Android-scoped folder permissions and unavailable paths; real MediaStore publication and cleanup after provider I/O failure; process termination during save/export; recovery after app restart; repeated RPX open/save and PNG/JPEG/WebP export; and rotation/background/resume on physical Android devices. These hardware/provider checks are not established by host tests or APK compilation. Do not describe Stage 5 as device-accepted until they are recorded.

### Stage 6 — advanced raster tools, vector mode and animation

Implement each operation in Rust first, with deterministic tests, before adding a tool button. Selection/lasso masks, bucket fill, rulers/symmetry, general transform tools, shapes, gradients, text, production filters/materials, advanced blend modes, editable vector scene graph/SVG interoperability, animation timeline, onion skin and timelapse are not implied by the current UI.

The Vector document flag is not an editable vector editor. The vector roadmap requires a separate editable scene graph, stable object IDs, serialization and SVG import/export that preserves unknown elements. Do not present the vector mode as functional until that work is complete.

## Stage 3 source-level verification

The audited source includes targeted tests for:

- Layer display-order mapping and safe top/bottom reorder bounds.
- Floating-window edge clamping, minimum/maximum dimensions, viewport changes, z-order, topmost hit-testing, canvas pass-through and collapse/expand.
- Canvas pointer-origin ownership remaining latched until release/cancel.
- HSV conversion, square/hue coordinate mapping, drag clamping and retaining hue for black/gray selections.
- The quick palette contains 16 unique named colours, and selecting a swatch preserves the current alpha channel.

The exact main build [run #748](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48176599623) passed workspace formatting, tests, strict Clippy, Android ARM64 compilation and APK manifest/ELF/ZIP alignment checks on the audited head. This is source/CI evidence, not physical-device acceptance.

## Stage 3 physical-device acceptance checklist

- [ ] On a narrow phone in portrait, open Brush, Layers and Color independently from the editor controls; verify that each panel fits inside the safe area and remains scrollable.
- [ ] Open and overlap multiple panels where supported; verify correct foreground ordering, close and collapse/expand behaviour.
- [ ] Drag a phone drawer by its title area and verify its content controls remain independently clickable. Confirm the position remains clamped after rotation and window resizing.
- [ ] Tap and draw outside a panel. Confirm the canvas still receives the contact; confirm a stroke that starts inside a panel never leaks into the canvas.
- [ ] With a physical stylus, draw both inside and outside panel bounds. Verify stylus priority, panel hit-testing and release/cancel ownership.
- [ ] Change hue, saturation, value and alpha. Verify the preview, hex readout and brush colour agree, including black/gray selections and transparent colours.
- [ ] Add, select, rename, duplicate, reorder, hide/show, lock/unlock, change opacity and remove layers. Verify that the final layer cannot be removed and that locking the active layer prevents subsequent drawing.
- [ ] On a wide tablet layout, move, resize, collapse and reopen panels; rotate the device and verify all windows remain inside the safe area.
- [ ] Repeat drawing, Undo/Redo and panel interactions after background/resume.

Do not mark Stage 3 device-accepted until this checklist has been executed on the target Android phone and a wide-layout device. CI cannot substitute for these checks.

🐾
