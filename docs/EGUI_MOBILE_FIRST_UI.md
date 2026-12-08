# Pure Rust egui mobile-first editor UI

**Scope:** `crates/dzp-ui-egui`; no Cargo dependency or lockfile changes.
**Implementation branch:** `feat/egui-mobile-first-editor-ui`  
**Scope:** `crates/dzp-ui-egui` only; no Cargo dependency or lockfile changes.

## Component tree

```text
src/ui/
├── top_bar.rs          # one-row icon toolbar and typed action output
├── side_brush_rail.rs  # vertical Size/Opacity controls and quick actions
├── floating_drawers.rs # compact phone drawers and outside-tap dismissal
├── compact_hud.rs      # two-line lower-left diagnostics
├── icon.rs             # egui Painter vector icons and 48 dp targets
├── brush_preview.rs    # translucent centered brush preview
└── layout.rs           # shared 600 dp breakpoint
```

The components remain presentation-only. Toolbar and rail actions use existing `EditorRuntime`, project persistence, NativeActivity picker and export methods. The existing `CanvasInputGate` remains the authority for initial pointer ownership; UI-originated contacts stay UI-owned through release, and canvas-focus state restores drawers after the stroke ends.

## Layout behavior

- The editor top bar is one 52 dp row. The document menu contains Save, Save As, Open, Import, PNG/JPEG/WebP export, Debug HUD and handedness.
- The separate zoom row is removed. Pinch zoom remains in the viewport gesture path; the side rail exposes a conditional 100% reset.
- Brush Size and Opacity are vertical drag sliders on the screen edge. Right-handed layout places the rail on the left; left-handed layout places it on the right.
- The rail is visible on phones and tablets, and the centered translucent brush preview appears while either slider is dragged.
- Below 600 dp, brush settings, layers and colour use compact foreground drawers. They have no full-screen modal scrim and dismiss on outside tap. A canvas-originating stroke temporarily hides and then restores an open drawer.
- At 600 dp and above, brush and layer panels can dock as side panels.
- The debug HUD is off by default and uses two short lines at the lower-left of the canvas.

## Diagnostics qualification

The HUD measures Rust frame rendering and GL texture transfer. eframe swaps the EGL surface after `App::ui` returns and does not expose a swap-completion callback, so S is shown as unavailable (`—`) rather than a fabricated zero. The current measurements are diagnostic phase durations, not a physical-device performance claim.

## Preserved constraints

- No new dependencies and no network access.
- Android safe-area/insets, Rust runtime, raster engine, persistence, layers, undo/redo, import and exports remain intact.
- The existing `CanvasInputGate` and stylus arbitration are retained.
- `ControlFlow::Wait` is unchanged.
- The legacy Kotlin/Compose/Gradle fallback is untouched.
- Exact-head CI and physical Android input acceptance remain required.
├── mod.rs
├── top_bar.rs          # one-row action bar and typed action output
├── side_brush_rail.rs  # vertical size/opacity controls and quick actions
├── floating_drawers.rs # phone drawer frame and 600 dp breakpoint
├── compact_hud.rs      # two-line diagnostic chip
├── icon.rs             # egui Painter vector icons and 48 dp targets
├── brush_preview.rs    # centered brush preview overlay
└── layout.rs           # phone/tablet layout classification
```

The components are presentation-only. The Android editor controller maps typed toolbar/rail actions to the existing `EditorRuntime`, import picker, and SAF export methods. The document model, raster engine, persistence, layer operations, and history remain the source of truth.

## Layout behavior

- The editor toolbar is a single 52 dp row with horizontally scrollable 48 dp touch targets; file operations live in the folder menu.
- The zoom slider is removed. Pinch zoom remains routed through the existing viewport gesture path; a 100% action is available from the side rail when zoom differs from 1×.
- Size and opacity use vertical drag sliders on a floating edge rail. The active slider shows a centered brush preview.
- Below 600 dp, brush and layer controls use compact foreground drawers with outside-tap dismissal. At 600 dp and above, brush and layer panels use side panels. The colour picker remains a compact floating drawer.
- Drawer visibility is temporarily saved while a canvas stroke owns input and restored on stroke completion/cancellation.
- The debug HUD is disabled by default and paints a two-line chip in the lower-left corner when enabled.
- The canvas response uses hover sense while pointer routing remains explicit. Pointer ownership is checked against the active egui layer so taps beginning on controls, rails, menus, or drawers are not routed into raster strokes; a UI-owned pointer remains captured until release.

## Diagnostics qualification

The HUD reports measured Rust frame-render time and egui/GL texture transfer time. The eframe `App::ui` callback does not expose an EGL swap-completion timing hook, so the surface component is displayed as unavailable (`—`) rather than presenting an invented measurement. A separate platform presentation callback would be needed to report S as a measured value.

## Preserved constraints

- No new dependencies; all icons are vector primitives or standard glyphs.
- Existing NativeActivity safe-area handling and Android insets are retained.
- Existing Rust runtime, image import, project save/open, PNG/JPEG/WebP export, layers, and undo/redo operations are reused.
- `ControlFlow::Wait` remains unchanged.
- The legacy Kotlin/Compose/Gradle fallback is untouched.
- Emulator/physical-device input validation and all exact-head CI checks remain required; this source change alone is not device acceptance.
