# Floating editor windows

The Android egui editor presents Brush settings, Layers and Color as independent foreground panels. The three panels can be open together, subject to available safe-area space.

## Interaction

- **Open/close:** use the matching editor control. Each window has a stable egui ID; its position and size are retained while the editor context remains alive.
- **Move:** tablet/desktop-style egui windows use native title-bar dragging. Compact phone drawers have a dedicated 44 dp corner grip for immediate drag, plus the existing 400 ms title hold as a second gesture. The content area and its controls do not become a drag surface.
- **Rotate:** the compact drawer header has a rotate control that toggles its geometry between portrait and landscape proportions (a 90° layout turn). Text and controls stay upright and readable; this is not a free-angle rotation of the rendered widget tree.
- **Resize:** wide-layout egui windows can be resized by edge/corner. Compact phone drawers are not edge-resizable.
- **Viewport changes:** the geometry manager reclamps tracked rectangles to the current safe content rectangle when the device rotates or available area changes.
- **Collapse:** wide-layout windows use egui's title-bar collapse control. Compact phone drawers expose explicit collapse/expand and close controls.
- **Canvas input:** the floating-window model provides topmost hit testing. Native stylus, finger-stroke and multi-touch camera routing reject contacts that begin inside a tracked panel; contacts outside panels can still reach the canvas. Pointer ownership is latched through release/cancel, preventing a drag that began on a panel from becoming a canvas stroke.
- **Canvas focus:** when a canvas stroke starts outside a drawer, open drawers are temporarily hidden and restored when the stroke completes/cancels. Outside contact is pass-through; it is not an automatic close action.
- **Layer operations:** Layers calls the Rust editor runtime for add, select, visibility, lock, rename, reorder, opacity, duplicate and remove.
- **Color operations:** Color edits the active runtime brush color. The HSV picker includes hue and saturation/value selection, alpha, current/previous previews and a hexadecimal readout.

## Implementation

- `crates/dzp-ui-egui/src/floating_windows.rs` is a platform-independent geometry/state model. It implements viewport clamping, bounded resizing, drag positioning, 90° portrait/landscape panel proportions, collapse/expand, visibility, z-order and topmost hit testing.
- `crates/dzp-ui-egui/src/android.rs` seeds and tracks the three panels. The phone presentation uses `ui/floating_drawers.rs`; wide layouts use egui windows.
- `crates/dzp-ui-egui/src/android/input_router.rs` and `android/touch.rs` check panel ownership before accepting stylus/finger strokes or applying multi-touch gestures.
- Panel position, size, collapsed state and the portrait/landscape toggle are stored in the bounded app-private layout snapshot. V2 adds the rotation bit while the reader remains compatible with V1 snapshots. This is not a freeform HUD-layout profile.

## Source-level verification

Unit tests cover edge clamping, resize limits, viewport changes, overlapping-window z-order, canvas input pass-through, collapse/expand and pointer-origin ownership. The exact-head Rust workspace/Android CI is linked from the [UI migration plan](UI_MIGRATION_PLAN.md). These tests do not prove physical touch ergonomics.

## Device verification checklist

1. Run `cargo fmt --all -- --check`, `cargo test --locked --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.
2. Run the exact-head Pure Rust Android workflow and inspect its APK.
3. On a phone, open each drawer, scroll it, move it immediately by the corner grip and separately by the header hold; toggle the 90° portrait/landscape proportions, collapse/expand and close it. Verify content buttons remain clickable.
4. Draw outside a panel and try to draw from inside it. The first must reach the canvas; the second must remain UI-owned.
5. On a wide device, open all three panels; drag, resize, collapse and reopen them; rotate; verify they remain inside safe bounds.
6. Repeat finger/stylus drawing and two-finger navigation while panels are open, including background/resume.

Advanced blend modes, layer masks, full brush dynamics and imported ibisPaint/Photoshop brush formats are separate features and are not implied by this panel implementation.
