# Brush preset shelf — implementation slice 1

The editor brush panel now exposes twelve categorized parameter profiles:

| Category | Profiles |
|---|---|
| Pen | Dip Pen Hard, Dip Pen Soft, G-Pen |
| Pencil-like | Mechanical Pencil, Graphite Pencil, Charcoal |
| Airbrush-like | Airbrush, Soft Glow, Fine Spray |
| Paint-like | Watercolor, Flat Brush, Wash |

These profiles tune the currently supported round raster tip's hardness, flow and opacity. They preserve the selected size and colour. Selecting a profile exits eraser mode.

## Engine limitations (intentionally explicit)

This is a preset shelf, not yet a textured multi-tip brush engine. The current raster brush model does not provide grain textures, tilt-shaped stamps, additive blending, wet pigment pickup, watercolour diffusion or smudge sampling. The category names describe intended use and parameter feel only; the UI explicitly labels this limitation rather than implying those effects are already available.

The existing One-Euro stabilizer remains adjustable from 0 to 10 in the same panel. The filter runs on pointer samples and is reset when the selected level changes.

## Validation

The exact branch must pass the Pure Rust Android APK workflow, including rustfmt, workspace tests, Clippy, the ARM64 Android compile check and APK packaging/validation. Physical Android testing is still needed for touch ergonomics, pressure/tilt mapping and measured latency.
