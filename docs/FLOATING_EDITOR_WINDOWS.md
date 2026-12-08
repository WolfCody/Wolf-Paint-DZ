# Floating editor windows

The Android egui editor uses native foreground `egui::Window` panels for Layers and Brush settings.

## Interaction

- **Open/close:** use the Layers and Brush settings toolbar actions. Each panel has its own open state; both windows can be visible simultaneously.
- **Move:** drag a window by its title bar. egui maintains the window position under its stable ID.
- **Resize:** drag an edge or corner. The windows have a minimum size and are capped to the current safe content area.
- **Collapse:** use the title-bar disclosure control to reduce a panel to its header without closing it.
- **Close:** use the title-bar close control. The matching toolbar action opens it again.
- **Layer operations:** the Layers panel uses the editor runtime for add, select, visibility, lock, rename, reorder and remove operations. Each layer's Opacity slider updates the runtime layer opacity.

## Implementation

The windows are created in `crates/dzp-ui-egui/src/android.rs` with stable IDs:

- `dzp-brush-floating-window`
- `dzp-layers-floating-window`

Their contents remain implemented in `crates/dzp-ui-egui/src/android/panels.rs`; the window shell does not duplicate editor state or layer data. Brush settings continue to update `EditorRuntime`, and layer controls call the runtime's layer APIs.

The floating windows replace the previous mobile-only modal drawers and desktop side panels for these two tools. The color picker and import preview retain their existing presentation and are not yet part of this window system.

## Verification checklist

On an Android build, verify:

1. Open Layers and Brush settings; both remain visible together.
2. Drag each panel by its title bar and confirm the canvas remains usable outside the window.
3. Resize from an edge and a corner; confirm the window respects its minimum size and screen bounds.
4. Collapse and expand each panel; close and reopen it from the toolbar.
5. Add a layer, select it, toggle visibility, change opacity, lock/unlock, rename, reorder and remove it.
6. Change brush profile, size, hardness, opacity, flow and color; confirm the active brush settings update.

This implementation is source-level complete, but it still requires Android compilation and on-device interaction testing before being considered device-verified.
