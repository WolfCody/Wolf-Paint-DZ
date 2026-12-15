# Phone workspace ergonomics

The thumb-first dock keeps Tools, Brush, Color and Layers accessible, with a dedicated Brush/Eraser switch pinned at the left edge outside the scroll area. Secondary tools currently implemented by the raster editor are in the Tools popup. Eraser is a reversible toggle with a 84 × 64 logical-point target, both brush and eraser icons and labels, a bidirectional arrow and a highlighted active mode. It preserves brush parameters and is disabled during a live stroke or image import; the switching frame consumes canvas input. Size and opacity controls reserve space below the canvas on phones with at least 420 logical points of height and 250 points of width; shorter layouts retain the existing rail where it fits or use Brush Studio Adjust. No dynamic hiding of the bottom shelf during strokes. Undo and Redo come first in the top bar. The Tools popup owns pointer input through its closing frame.

## Device acceptance
- Portrait 320/360/400 dp, landscape and system insets: toolbar targets reachable and drawing surface does not resize when starting/ending a stroke.
- Drag size/opacity, tap plus/minus, open/dismiss Tools, switch eraser twice via the leftmost button (including when the other dock tools are scrolled); no accidental marks, brush color/recipe retained.
- Open layers: selection, visibility, drag order, overflow and opacity control reachable; repeat on narrow panels.
- Color picker and brush studio remain usable; canvas gestures still work after dismissal.
- Verify real Android stylus, pinch, rotation and finger drawing after closing popups.

## Later work
Actual layer thumbnails (bounded cache and invalidation), more compact color-wheel/palette layouts, brush previews from the raster engine, configurable tool grids, and vector tool integration. No placeholder tools are exposed.

## Minimal editor menu
The bottom-right Menu stays pinned while the left brush/eraser switch remains fixed. Help, Settings, Save image (PNG/JPEG/WebP), Project (editable RPX save/open) and My gallery are grouped there. The top bar keeps Undo, Redo and Import image. The Tools popup no longer duplicates Brush, Color, Layers or the eraser switch. Verify menu dismissal, image export, RPX save/open and gallery return on portrait and landscape devices without accidental canvas marks.

The four middle cells use 48-point slots with 44-point icon targets so more tools fit on typical portrait screens. The save/file dialog retains canvas-input ownership through its closing frame.
