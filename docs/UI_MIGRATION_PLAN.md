# Wolf Paint DZ — editor UI migration plan

> **Historical plan:** this document describes the former Kotlin/Compose editor. The active frontend is now the Pure Rust egui/eframe application. Use [EGUI_MOBILE_FIRST_UI.md](EGUI_MOBILE_FIRST_UI.md) for its current layout and [STAGE3_UI_ACCEPTANCE_2026-12-09.md](STAGE3_UI_ACCEPTANCE_2026-12-09.md) for the current layers/colour-panel implementation and acceptance status. The “Stage 3” heading below is the old UI-stage label, not the separate vector/SVG Stage 3 in [ARCHITECTURE.md](ARCHITECTURE.md).


> **Current source snapshot:** see [STATUS_REFRESH_2026-12-07.md](STATUS_REFRESH_2026-12-07.md). This historical document contains earlier snapshots; use the linked status for main HEAD `0380b1e` and current CI.

**Base:** `main` at `4c1f15cb2ffa7d6b5ea08a6773cdbcb935a43923` (PR #129).  
**Visual sources:** owner-supplied workspace and brush-library references in [EDITOR_UI_REFERENCE.md](EDITOR_UI_REFERENCE.md).

## Design reading

The primary reference is a dark, compact drawing workspace: a persistent canvas, short top navigation, tool access to the left, layer and colour panels to the right, and brush controls close to the bottom. The brush-library reference is a separate catalogue screen/panel: search and category tabs, brush previews, and editable size/opacity values.

The present app already has the dark workspace/page treatment, a top action bar, a two-tool Brush/Eraser rail, a bottom brush-control area, and a mobile layer/brush panel workflow. PR #129 adds the layer/colour dock for workspaces at least 560 dp wide. The screenshot is therefore a target, not a list of controls that should all be drawn immediately.

## Safe migration rules

1. Rust remains the source of truth for document pixels, layers, strokes, history, and viewport transforms. Kotlin/Compose owns presentation and Android lifecycle.
2. Keep `CanvasSurfaceView`, `InputDispatcher`, the FIFO native command queue and the existing `EditorViewModel` action methods. UI work must not replace the SurfaceView with Compose Canvas or move drawing into Kotlin.
3. Add controls only when they call a real engine/ViewModel operation. A visual placeholder is not an implemented feature.
4. Keep the app offline. Do not add network permissions, online brush feeds, analytics or cloud sync.
5. Every UI iteration must preserve the white document page, gray workspace, transparent raster layers, stylus priority and viewport-coordinate mapping.
6. Require Kotlin unit tests, Rust tests/Android target checks, APK/R8 verification and relevant emulator presentation tests. Physical Android-device acceptance remains separate.

## Migration stages

### Stage 1 — top navigation and document context

**Current state:** Back, Undo, Redo, Brush settings, finger draw/pan and Layers already work. PR #116/#118 supply the compact dark top bar.

**This iteration:** show the open document name returned by `NativeEngine.documentName(handle)` instead of a generic title, and replace the generic brush-settings glyph with a small swatch of the current `BrushState` colour. The swatch remains the same button and opens the existing brush panel. If the native handle cannot provide a name, use the localized fallback title.

**Explicitly excluded:** Save/Autosave, a “saved” status, zoom percentage, Raster/Vector toggle and settings buttons that do not yet have working backends. Documents are currently in-memory only.

### Stage 2 — tool rail and brush controls

**Implemented baseline:** Brush and Eraser are the only real tools on the canvas rail. Size, hardness, opacity, flow and RGB colour are connected to the brush state.

**Next:** refine the compact selector, keep touch targets accessible, and then build a local brush catalogue with search, category tabs, preview, user brushes and brush-specific parameters. Keep catalogue data local. Do not claim ibis Paint QR or Photoshop ABR import until parsers are validated against genuine sample files.

### Stage 3 — layers and colour panels

**Implemented on wide layouts by PR #129:** right dock with active-layer selection, visibility, lock/unlock, opacity, add/manage actions, a hue/saturation/value picker, hex readout and fixed colour swatches.

**Remaining:** adapt these controls for narrow phones without blocking the canvas or intercepting stylus input; add panel collapse/drag/docking only after a persisted HUD-layout model exists. Layer locking is Rust-backed and is serialized with pointer input; keep that command ordering.

### Stage 4 — stabilization and stylus response

The reference contains a stabilization slider and a pressure toggle. These should not be added as decorative controls. First define the data contract and tests for stabilization/resampling and pressure curves, implement the behavior in the Rust brush/input path, pass pressure/tilt/button data through the existing JNI input pipeline, and then expose the settings in Compose. Measure on the physical stylus device.

### Stage 5 — persistence and file workflows

Implement local save/reopen and the versioned `.rpx` format in Rust before displaying Save, Autosave or Saved indicators. Use atomic/crash-safe writes, a verified import/export boundary and Android SAF file descriptors. Keep the presentation-only white page out of transparent image exports.

### Stage 6 — advanced tools and vector mode

Implement operations in Rust first, with tests, before adding buttons for selection/masks, fill, smudge, eyedropper, shapes, text, filters, animation or timelapse. The current Vector mode flag is not an editable vector editor; build a separate scene graph and serialization path before presenting it as a working mode.

## First-iteration acceptance checklist

- The title is the current document name from the native engine; an unavailable/empty name falls back to the localized editor title.
- The brush swatch reflects the current RGB values and updates when colour is changed in the right dock or brush panel.
- Tapping the swatch opens the existing brush settings flow.
- Back, Undo, Redo, touch mode and Layers retain their existing callbacks and test tags.
- No new native drawing path, JNI method, dependency, network access or document-pixel mutation is introduced.
- Existing SurfaceView/PixelCopy and stroke-order tests remain unchanged and pass.

🐾
