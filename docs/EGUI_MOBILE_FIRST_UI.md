# Pure Rust egui mobile-first editor UI

**Scope:** `crates/dzp-ui-egui`; no network access or additional runtime service.

## Component tree

```text
src/ui/
├── top_bar.rs          # one-row icon toolbar and typed action output
├── side_brush_rail.rs  # edge-anchored vertical Size/Opacity rail
├── floating_drawers.rs # tool drawers plus a safe-area settings sheet
├── compact_hud.rs      # two-line lower-left diagnostics
├── icon.rs             # egui Painter vector icons and touch-sized targets
├── brush_preview.rs    # translucent centered brush preview
└── layout.rs           # shared 600 dp breakpoint
```

The components are presentation-only. Toolbar and rail actions call the existing `EditorRuntime`, project persistence, NativeActivity picker and export methods. The existing `CanvasInputGate` owns initial pointer arbitration: a contact that starts on a UI widget stays UI-owned through release/cancel, and a canvas stroke temporarily hides open drawers and restores them after the stroke ends.

## Layout behavior

- The top-right painting strip keeps five separate, one-tap actions visible in a Procreate-inspired order: Brush (opens the library), Smudge, Eraser, Layers and Color. The five 48 dp targets stay in one row; very narrow phones scroll the strip instead of wrapping or shrinking controls. The active tool and open panel have distinct selection states. Color sampling remains a canvas gesture, not a tool-strip mode.
- Painting controls retain 48 dp touch targets. Brush, Smudge and Eraser are separate tools; Smudge selects the production source-colour smudge preset directly. Less frequent viewport, import, export and diagnostic actions remain under the File menu. The tool strip floats just below the top action bar at the safe-area upper-right edge, leaving the lower canvas unobstructed.
- The editor top bar is one 52 dp row with Gallery, File, Undo and Redo. On phones, a separate Settings gear is pinned to the upper-right safe-area corner so it remains available independently of toolbar clipping. The Android layout validates NativeActivity's content rectangle and applies conservative top/bottom fallbacks when it is empty or reports the full edge-to-edge window, preventing controls from being placed under the status/navigation bars. The File menu contains Save, Save As, Open, Import, PNG/JPEG/WebP export and viewport reset. Settings opens a near-full-screen sheet with a fixed header and independent scrolling; it exposes interface, gesture, drawing, workspace and file-related preferences.
- Pinch zoom remains in the viewport gesture path; the side rail exposes a conditional 100% reset.
- On phones and tablets, Brush Size and Opacity use a narrow vertical side rail on the non-dominant hand side, following the Procreate sidebar pattern (left for right-handed use, right for left-handed use). The 44 dp grip moves the rail vertically only; it cannot be dragged into the middle of the canvas. A dedicated control collapses or expands it. Phone sliders shorten on compact/landscape viewports while retaining 48 dp touch targets. The old full-width floating shelf is intentionally retired because it could be dragged over and obscure the drawing.
- The Size/Opacity controls can be hidden from Settings or reset to their default position from the Settings sheet. A centered translucent brush preview appears while a size or opacity control is dragged.
- Below 600 dp, Brush library/adjustments, Layers and Color use foreground tool drawers. Brush opens a two-view Brush Studio: Library uses a left category navigator beside a right brush list with larger live stroke previews, while Adjust separates brush character and stylus settings from the library. Size and Opacity stay on the side rail rather than being repeated in the Adjust view. App-wide Settings is deliberately different: it uses a centered, near-full-screen safe-area sheet with a fixed Done header, a modal backdrop and its own vertical scroll area. Its width and scroll height are recalculated from the current safe viewport on every frame, not from the last rendered window size. Tool drawers retain the same safe-viewport sizing rule to prevent recursive height shrinking. The HSV field contracts to the actual drawer width rather than overflowing. Tool drawers remain pass-through outside their bounds; the Settings sheet blocks canvas input while open.
- Phone tool drawers have a dedicated 44 dp corner grip for immediate movement and retain the 400 ms header-hold drag as a second option. The rotate control switches panel proportions between portrait and landscape in 90° steps; text and controls remain upright. Drawers can be collapsed, expanded or closed. They are not edge-resizable in the compact phone presentation. The Settings sheet is not draggable, rotated or collapsible, so its controls stay in a predictable place.
- At 600 dp and above, the panels use independent egui windows with native move/resize/collapse chrome. Their geometry is clamped to the current safe content rectangle.
- The debug HUD is off by default and uses two short lines at the lower-left of the canvas. The Settings gear keeps app-wide interface and input preferences separate from Brush Settings, which only controls the active brush. Quick Eyedropper is configured under Settings → Gestures; its long-press delay is adjustable from 250 ms to 1.5 s (default 600 ms). It works with finger and native stylus input. Moving more than 12 dp before activation starts a normal brush stroke; a second finger or pointer cancellation cancels sampling.

## Input ownership

The floating-window hit-test rejects canvas input that begins inside a visible window. Contacts that begin outside remain available to the canvas. The input gate latches the original owner until Up/Cancel, so dragging from a panel into the canvas cannot accidentally create a stroke. Stylus routing uses the same window ownership check before starting a stroke. A pending Quick Eyedropper press is canceled when a second finger takes over for multi-touch navigation.

## State and persistence boundary

Panel layout has a bounded, versioned persistence path. On editor startup, `DzpApp` restores the Brush, Layers and Color panel geometry (position and size) plus each panel's collapsed state from the app-private `editor-window-layout-v1.txt` file. The `DZP_WINDOW_LAYOUT_V2` codec stores portrait/landscape layout along with geometry and collapse state, validates a complete snapshot and clamps restored rectangles to the current viewport. The reader continues to accept V1 snapshots, defaulting their rotation state to portrait; malformed, partial, duplicate, unknown or oversized data is rejected without partially mutating the window manager.

Changes are saved after a 500 ms debounce. The file is capped at 1 KiB and written through a temporary file, `sync_all`, then rename; failed temporary writes are cleaned up. Visibility and z-order are intentionally not persisted and reset to their startup defaults. This is persistence for the three panel layouts, not a general-purpose user HUD/profile system. Quick Eyedropper enabled state and activation delay are stored separately in the bounded app-private `editor-preferences-v1.txt` snapshot; malformed or out-of-range data falls back to safe defaults. Automated codec tests cover round trips, viewport clamping, invalid snapshots, duplicate/unknown entries and size limits. Physical-device restart/rotation acceptance remains open.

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
