# Brush preset shelf — current Pure Rust implementation

The Pure Rust editor contains **104 built-in brush recipes** in eight categories (13 recipes per category). The library is implemented in crates/core-brush/src/brush.rs and rendered by crates/dzp-ui-egui/src/android/panels.rs.

| Category | Presets |
|---|---|
| Pen | Dip Pen Hard, Dip Pen Soft, G-Pen, Mapping Pen, Crowquill, School Pen, Fineliner, Technical Pen, Studio Pen, Monoline Pen, Drafting Pen, Flex Nib, Fine Liner 02 |
| Pencil | Graphite HB, Graphite 2H, Graphite 2B, Mechanical 0.5, Charcoal Soft, Chalk Pencil, Soft Graphite 6B, Blue Sketch Pencil, Graphite 4H, Graphite 4B, Graphite 8B, Colored Pencil, Loose Sketch |
| Airbrush | Airbrush Fine, Airbrush Soft, Airbrush Dense, Soft Glow, Wide Spray, Shadow Mist, Bloom Airbrush, Soft Shadow, Airbrush Ultra Fine, Airbrush Wide, Airbrush Low Flow, Highlight Mist, Particle Cloud |
| Paint & Mix | Watercolor Light, Watercolor Dense, Watercolor Edge, Flat Brush, Flat Wash, Smudge, Opaque Gouache, Dry Watercolor, Watercolor Glaze, Watercolor Bloom, Watercolor Wash, Gouache Detail, Soft Blend Smudge |
| Marker | Felt Tip Pen, Alcohol Marker, Brush Marker, Broad Marker, Soft Marker, Dry Marker, Twin Marker, Brush Tip Marker, Chisel Marker Fine, Chisel Marker Bold, Pastel Marker, Layering Marker, Dry Felt Marker |
| Ink | Sumi Ink, Brush Ink, Dry Ink, Wet Ink Look, Calligraphy, Soft Brush Ink, Expressive Ink, Outline Ink, Sumi Detail, Sumi Broad, Comic Inker, Brush Lettering, Contour Ink |
| Texture | Rough Graphite, Grain Pencil, Paper Charcoal, Pastel Soft, Pastel Hard, Dry Brush, Sponge Texture, Stipple Brush, Canvas Grain, Speckle Scatter, Dusty Pastel, Charcoal Grain, Dry Bristle |
| Special | Soft Erase Look, Edge Blender, Soft Blender, Chisel Detail, Round Detail, Wash Texture, Feather Blender, Hard Detail, Soft Edge Blender, Directional Blender, Fine Chisel, Wide Chisel, Particle Wash |

The Brush Studio opens as a dedicated sheet with three views: **Brushes**, **My Brushes** and **Adjust**. Brushes uses the full sheet width with a searchable, virtualized list of stroke previews. All / Recent / Favorites scopes and a category selector stay above the scrolling list. Tapping a name or sample selects the recipe and returns to the canvas; the separate star target toggles favorites without selecting. Favorites and the last 24 selected recipes persist offline in a bounded app-private snapshot keyed by category and recipe name. Adjust includes Size, Opacity, Hardness, Flow, stabilization, pressure response, tilt dynamics and Chisel angle. Selecting a preset preserves the current brush size and colour. The lightweight procedural previews are not exact raster-engine output.

## Procedural tip families

The CPU dab engine implements nine tip families:

- **Round** — circular coverage with hardness-controlled edge falloff.
- **Chisel** — rotated flat/elliptical footprint.
- **Pencil** — deterministic grain pattern.
- **Airbrush** — soft radial falloff.
- **Watercolor** — softer edge with subtle procedural paper-like grain.
- **Smudge** — samples and redistributes existing canvas colour under the dab.
- **Spray** — deterministic sparse particle coverage.
- **DryBrush** — broken, canvas-anchored grain.
- **Marker** — broad, even felt-tip coverage.

These are real procedural CPU brush behaviours, not imported bitmap textures. All 104 preset recipes configure one of the nine existing tip families plus hardness, flow, opacity and angle. The expanded catalogue adds ready-to-use parameter combinations; it does not claim 104 separate brush algorithms or reproduce proprietary ibisPaint brush textures. The procedural Watercolor tip is not a wet-pigment/fluid simulation; Smudge is source-colour sampling and redistribution with memory-budgeted accumulation.

## Known limitations

- **Pressure response curves are implemented** in the production stroke path. Validated monotonic low/mid/high anchors are user-editable; the identity curve preserves the default response.
- **Tilt-sensitive geometry is implemented** as an opt-in, bounded oriented elliptical footprint driven by native tilt and orientation. It is disabled by default so the legacy brush footprint remains unchanged unless enabled.
- Physical Android 15 pressure/tilt calibration, palm rejection, hardware-button semantics and perceived latency are still pending device acceptance.
- Watercolor wet-pigment pickup/diffusion and colour mixing are not implemented.
- Additive/glow blending is not implemented as a brush blend mode.
- The My Brushes tab saves up to 64 named recipes locally, including size, opacity, flow, hardness, tip, pressure curve, tilt, angle, eraser and stabilization. Recipes retain the currently selected canvas colour when applied. Names must be unique; deletion requires confirmation.
- External brush import (ibisPaint .ipcfg, QR payloads and Photoshop ABR) is not implemented. Do not infer a binary format from a filename or header; parser work requires genuine clean/custom samples and fixture tests.
- A texture-tip import pipeline is not implemented.

## Validation

The exact PR/main commit must pass the Pure Rust Android APK workflow: rustfmt, workspace tests, Clippy, Android ARM64 compile, dependency policy and APK packaging/alignment checks. Physical Android input, pressure/tilt and latency acceptance remain separate from CI.
