# Pure Rust egui mobile-first editor UI

**Scope:** `crates/dzp-ui-egui`; no network access or additional runtime service.

## Component tree

```text
src/ui/
├── top_bar.rs          # one-row icon toolbar and typed action output
├── side_brush_rail.rs  # vertical Size/Opacity controls and quick actions
├── floating_drawers.rs # compact phone drawers with corner drag/rotate/collapse/close
├── compact_hud.rs      # two-line lower-left diagnostics
├── icon.rs             # egui Painter vector icons and touch-sized targets
├── brush_preview.rs    # translucent centered brush preview
└── layout.rs           # shared 600 dp breakpoint
```

The components are presentation-only. Toolbar and rail actions call the existing `EditorRuntime`, project persistence, NativeActivity picker and export methods. The existing `CanvasInputGate` owns initial pointer arbitration: a contact that starts on a UI widget stays UI-owned through release/cancel, and a canvas stroke temporarily hides open drawers and restores them after the stroke ends.

## Layout behavior

- The bottom dock keeps Brush/Eraser, Brushes, Eyedropper, Color and Layers visible as separately labeled actions; the active panel/tool receives a visible state cue.
- Dock controls retain 48 dp touch targets. The dock scrolls horizontally on narrow phones rather than compressing its controls. Less frequent viewport, import, export and diagnostic actions remain under More.
- The editor top bar is one 52 dp row with Gallery, File, Undo, Redo and a dedicated Settings gear. The File menu contains Save, Save As, Open, Import, PNG/JPEG/WebP export and viewport reset. The separate Settings drawer exposes left/right-handed layout, finger drawing, quick brush-rail visibility, floating-panel opacity, stroke stabilization, diagnostics, fullscreen and panel-layout reset.
- Pinch zoom remains in the viewport gesture path; the side rail exposes a conditional 100% reset.
- On phones, Brush Size and Opacity use a compact two-row horizontal shelf above the bottom dock, so a tall vertical rail does not consume the canvas edge. On tablets, the vertical sliders remain at the non-dominant hand edge. Right-handed layout places the tablet rail on the left; left-handed layout places it on the right.
- The quick brush controls can be hidden from Settings. A centered translucent brush preview appears while a size or opacity control is dragged.
- Below 600 dp, Brush settings, Layers, Color and Editor Settings use foreground drawers without a full-screen modal scrim. Tool drawers derive their width and maximum height from the current safe viewport; their scroll-area height does not use the last rendered window height. This avoids a recursive shrinking-height feedback loop after a drawer has once been rendered short or restored on a smaller screen. The HSV field contracts to the actual drawer width rather than overflowing. An outside contact is not automatically treated as a close command: the canvas remains available outside the drawer, and a canvas stroke temporarily hides then restores the open drawer. This is deliberate pass-through behaviour, not outside-tap dismissal.
- Phone drawers have a dedicated 44 dp corner grip for immediate movement and retain the 400 ms header-hold drag as a second option. The rotate control switches the panel geometry between portrait and landscape proportions in 90° steps; text and controls remain upright. Drawers can be collapsed, expanded or closed. They are not edge-resizable in the compact phone presentation.
- At 600 dp and above, the panels use independent egui windows with native move/resize/collapse chrome. Their geometry is clamped to the current safe content rectangle.
- The debug HUD is off by default and uses two short lines at the lower-left of the canvas. The Settings gear keeps app-wide interface and input preferences separate from the Brush Settings panel, which only controls the active brush.

## Input ownership

The floating-window hit-test rejects canvas input that begins inside a visible window. Contacts that begin outside remain available to the canvas. The input gate latches the original owner until Up/Cancel, so dragging from a panel into the canvas cannot accidentally create a stroke. Stylus routing uses the same window ownership check before starting a stroke.

## State and persistence boundary

Panel layout has a bounded, versioned persistence path. On editor startup, `DzpApp` restores the Brush, Layers and Color panel geometry (position and size) plus each panel's collapsed state from the app-private `editor-window-layout-v1.txt` file. The `DZP_WINDOW_LAYOUT_V2` codec stores portrait/landscape layout along with geometry and collapse state, validates a complete snapshot and clamps restored rectangles to the current viewport. The reader continues to accept V1 snapshots, defaulting their rotation state to portrait; malformed, partial, duplicate, unknown or oversized data is rejected without partially mutating the window manager.

Changes are saved after a 500 ms debounce. The file is capped at 1 KiB and written through a temporary file, `sync_all`, then rename; failed temporary writes are cleaned up. Visibility and z-order are intentionally not persisted and reset to their startup defaults. This is persistence for the three panel layouts, not a general-purpose user HUD/profile system. Automated codec tests cover round trips, viewport clamping, invalid snapshots, duplicate/unknown entries and size limits. Physical-device restart/rotation acceptance remains open.

## Diagnostics qualification

The HUD measures Rust frame rendering and GL texture transfer. eframe swaps the EGL surface after `App::ui` returns and does not expose a swap-completion callback, so swap timing is shown as unavailable (`—`) rather than a fabricated zero. These measurements are diagnostic phase durations, not a physical-device performance claim.

## Preserved constraints

- No new dependencies, runtime networking or INTERNET permission.
- Rust remains the source of truth for document, raster, layer, brush and history state.
- Android safe-area/insets, project persistence, image import and exports remain intact.
- The existing `CanvasInputGate` and stylus arbitration are retained.
- `ControlFlow::Wait` is unchanged.
- The legacy Kotlin/Compose/Gradle application remains a compatibility fallback and is not the active editor UI.
- Exact-head CI and physical Android input acceptance remain separate gates.
