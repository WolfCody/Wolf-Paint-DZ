# Jack Graphite — workspace roadmap

## Design direction
- Neutral graphite (#151517 background, #202023 surface), readable pale text (#EDEDF0), restrained crimson (#EF525A). Preserve art colors independently of UI colors.
- Offline-first, mobile-first, pure Rust; no account, telemetry, payments or advertising required. User-provided artwork is a visual reference only; do not publish it or personal account information in the repository.
- Main menu: new canvas, gallery, continue, import, settings. Use compact gallery tiles and touch-sized controls.

## Implementation checklist
- [x] Graphite home/global UI palette, gallery navigation and phone grid.
- [x] New canvas common sizes and swap width/height.
- [x] Settings available from home/gallery/editor, persistence of handedness, finger drawing, brush rail, diagnostic overlay, panel opacity and settings-page stabilization.
- [ ] Pressure curve graph with direct handles, presets and reset; optional global pressure switch and calibration with real stylus.
- [ ] Touch offset calibration and reset, cursor modes (brush outline, crosshair, hidden), palm rejection policy and remappable stylus buttons.
- [ ] Configurable tool picker layout/columns, labels, undo feedback, optional sound and configurable layer row height.
- [ ] Layer drag reorder, full-canvas vs content thumbnail, canvas background color and new-layer activation preference.
- [ ] Independent reset actions for built-in brushes, custom brush recipes, palettes, filters, adjustment layers, stylus and window settings; confirm destructive actions.
- [ ] Versioned offline settings backup/restore; validate imports and preserve existing files on failure.
- [ ] Persist tool parameters (fill, stabilization, shapes, selection, filters, adjustments); implement unavailable tools before exposing preferences.
- [ ] Texture memory budget with measured device limits, automatic safe mode and manual override; stress tests.
- [ ] Reference images, font management, brush texture imports and real raster-engine brush test pad.
- [x] Case-insensitive project-name search in the gallery and saved projects.
- [ ] Gallery multi-select, sort, thumbnails and safe local batch actions; test hundreds of projects.
- [ ] Optional remote sync only after a separate storage/privacy design; never require cloud or reproduce paid/promotional UI.
- [ ] Vector/raster canvas chooser and vector editing tools, as separate engine milestones.

## Validation
Strict rustfmt, workspace tests, Clippy, Android ARM64 build, then real-device portrait/landscape, keyboard, stylus and gallery testing. Checked items mean implemented in source, not device-verified.
