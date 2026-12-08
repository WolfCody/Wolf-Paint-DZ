# Floating editor windows

The Android egui editor presents Brush settings, Layers and Color as independent foreground windows. The three panels can be open together.

## Interaction

- **Open/close:** use the matching toolbar action. Each window has a stable egui ID, so its position and size are retained by egui while the editor context remains alive.
- **Move:** drag the title bar. egui owns pointer capture and foreground ordering; the most recently interacted window is brought forward.
- **Resize:** drag an edge or corner. Each panel has explicit minimum and maximum dimensions.
- **Viewport changes:** every window is constrained to the current safe content rectangle. The geometry model reclamps tracked rectangles when the device rotates or the available area changes.
- **Collapse:** use the native egui title-bar collapse control. The geometry model also preserves the expanded height when its own collapse/expand API is used.
- **Canvas input:** the floating-window model provides topmost hit testing. Native stylus, finger-stroke and multi-touch camera routing reject contacts that begin inside a tracked window; contacts outside windows can still reach the canvas.
- **Layer operations:** the Layers panel continues to call the editor runtime for add, select, visibility, lock, rename, reorder, opacity and remove.
- **Color operations:** the Color window edits the active runtime brush color and palette swatches use 44 dp targets.

## Implementation

- `crates/dzp-ui-egui/src/floating_windows.rs` is a platform-independent geometry/state model. It implements viewport clamping, bounded resizing, drag positioning, collapse/expand, visibility, z-order and topmost hit testing.
- Unit tests cover edge clamping, resize limits, viewport changes, overlapping-window z-order, canvas input pass-through and collapse/expand.
- `crates/dzp-ui-egui/src/android.rs` uses the model to seed and track the three egui windows. egui remains responsible for native window drawing, drag/resize chrome and interaction.
- `crates/dzp-ui-egui/src/android/input_router.rs` checks the model before accepting stylus/finger strokes or applying multi-touch gestures.

## Verification checklist

1. Run `cargo fmt --package dzp-ui-egui -- --check`.
2. Run `cargo test --locked --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.
3. Run the Pure Rust Android ARM64 workflow and inspect the produced APK.
4. On an Android phone and tablet, open all three windows together; drag, resize, collapse and reopen each; rotate the device; verify all windows remain inside safe bounds.
5. Draw and navigate the canvas both inside and outside the window rectangles to verify input ownership and pass-through.

This is a source-level implementation slice. It is not yet device-verified, and does not claim that advanced blend modes, layer masks, full brush dynamics or all requested ibis Paint tools are implemented.
