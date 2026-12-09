# Brush preset shelf — current Pure Rust implementation

The Pure Rust editor contains **64 built-in brush recipes** in eight categories (eight recipes per category). The library is implemented in crates/core-brush/src/brush.rs and rendered by crates/dzp-ui-egui/src/android/panels.rs.

| Category | Presets |
|---|---|
| Pen | Dip Pen Hard, Dip Pen Soft, G-Pen, Mapping Pen, Crowquill, School Pen, Fineliner, Technical Pen |
| Pencil | Graphite HB, Graphite 2H, Graphite 2B, Mechanical 0.5, Charcoal Soft, Chalk Pencil, Soft Graphite 6B, Blue Sketch Pencil |
| Airbrush | Airbrush Fine, Airbrush Soft, Airbrush Dense, Soft Glow, Wide Spray, Shadow Mist, Bloom Airbrush, Soft Shadow |
| Paint & Mix | Watercolor Light, Watercolor Dense, Watercolor Edge, Flat Brush, Flat Wash, Smudge, Opaque Gouache, Dry Watercolor |
| Marker | Felt Tip Pen, Alcohol Marker, Brush Marker, Broad Marker, Soft Marker, Dry Marker, Twin Marker, Brush Tip Marker |
| Ink | Sumi Ink, Brush Ink, Dry Ink, Wet Ink Look, Calligraphy, Soft Brush Ink, Expressive Ink, Outline Ink |
| Texture | Rough Graphite, Grain Pencil, Paper Charcoal, Pastel Soft, Pastel Hard, Dry Brush, Sponge Texture, Stipple Brush |
| Special | Soft Erase Look, Edge Blender, Soft Blender, Chisel Detail, Round Detail, Wash Texture, Feather Blender, Hard Detail |

The UI provides category tabs with preset counts, case-insensitive search across names/categories, full-width brush rows with procedural stroke previews, and quick All / Recent / Starred views. Starred presets and the last 12 selected brushes are held in egui session memory (not in a saved custom-preset file). The live stroke preview, 0–10 One-Euro stabilizer and editable Size, Hardness, Opacity, Flow, Color and (for Chisel) Tip angle controls remain available. Selecting a preset preserves the current brush size and color.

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

These are real procedural CPU brush behaviours, not imported bitmap textures. The preset recipes configure tip family, hardness, flow, opacity and angle. They do not claim to reproduce proprietary ibisPaint brush algorithms or textures. The procedural Watercolor tip is not a wet-pigment/fluid simulation; Smudge is source-colour sampling and redistribution with memory-budgeted accumulation.

## Known limitations

- **Pressure response curves are implemented** in the production stroke path. Validated monotonic low/mid/high anchors are user-editable; the identity curve preserves the default response.
- **Tilt-sensitive geometry is implemented** as an opt-in, bounded oriented elliptical footprint driven by native tilt and orientation. It is disabled by default so the legacy brush footprint remains unchanged unless enabled.
- Physical Android 15 pressure/tilt calibration, palm rejection, hardware-button semantics and perceived latency are still pending device acceptance.
- Watercolor wet-pigment pickup/diffusion and colour mixing are not implemented.
- Additive/glow blending is not implemented as a brush blend mode.
- Custom user-created presets are not yet saved as a reusable library.
- External brush import (ibisPaint .ipcfg, QR payloads and Photoshop ABR) is not implemented. Do not infer a binary format from a filename or header; parser work requires genuine clean/custom samples and fixture tests.
- A texture-tip import pipeline is not implemented.

## Validation

The exact PR/main commit must pass the Pure Rust Android APK workflow: rustfmt, workspace tests, Clippy, Android ARM64 compile, dependency policy and APK packaging/alignment checks. Physical Android input, pressure/tilt and latency acceptance remain separate from CI.
