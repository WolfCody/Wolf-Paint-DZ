# Pure Rust egui mobile-first editor UI

**Scope:** `crates/dzp-ui-egui`; no Cargo dependency or lockfile changes.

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

The components remain presentation-only. Toolbar and rail actions use the existing `EditorRuntime`, project persistence, NativeActivity picker and export methods. The existing `CanvasInputGate` remains the authority for initial pointer ownership; UI-originated contacts stay UI-owned through release, and canvas-focus state restores drawers after the stroke ends.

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
