# Stage 3 — editable vector core and SVG

This plan follows the top-level roadmap in `docs/ARCHITECTURE.md`: Stage 3 is
the vector core plus SVG. It is distinct from Stage 3 in `docs/UI_MIGRATION_PLAN.md`,
which refers to layers and colour panels.

## Architecture contract

- Keep the vector scene graph independent from raster tiles and the Android UI.
- Use stable object, layer and path-node IDs; never use current array indices as identity.
- Store geometry in document coordinates and keep affine transforms explicit.
- Keep the CPU document model authoritative. Rasterization is derived output.
- Preserve unsupported SVG elements as bounded opaque XML so an import/export
  cycle does not silently discard information the editor cannot yet edit.
- Never hand untrusted SVG text to a renderer before size, nesting, reference and
  external-resource checks have passed.
- Keep the app offline. SVG import must not resolve remote resources, fonts or URLs.

## Incremental implementation sequence

1. **Scene graph foundation** — independent `core-vector` crate, canvas bounds,
   vector layers, groups, stable IDs, primitive shapes, path commands and validation.
2. **SVG codec** — import supported SVG elements into the editable graph, map
   transforms/styles/path commands, preserve unknown elements, and export a
   deterministic SVG document. Use a maintained XML parser, not handwritten tag scanning.
3. **CPU vector rasterization** — rasterize supported vector objects with
   `tiny-skia` into bounded output; keep rasterization separate from edit state
   and add pixel-level golden tests.
4. **Document/persistence integration** — define versioned vector records for
   RPX, ensure raster-only RPX v1 remains readable, and publish loaded vector
   state transactionally only after all limits and references validate.
5. **Editor integration** — add vector-specific commands, selection, object
   transforms and undo/redo. Do not enable the existing Vector mode switch until
   it reaches a real vector runtime.
6. **Feature expansion** — gradients, masks, boolean path operations, editable
   text and path-node handles; unsupported features remain preserved as SVG XML
   until their editors are implemented.

## Acceptance gates

- Scene graph IDs are stable across reorder and mutation; duplicate and exhausted
  IDs are rejected.
- Every geometry/style/transform value is finite and bounded before publication.
- Group nesting, object count, path-command count, raw XML bytes and text bytes
  have explicit limits.
- Layer locks apply to object mutations; failed allocations do not publish partial
  objects.
- SVG tests cover round-trip of supported geometry/styles, unknown-element
  preservation, malformed XML, external references, entity expansion, deep
  nesting, excessive attributes/path commands and size limits.
- Rasterization tests compare canonical pixels and alpha against deterministic
  golden fixtures.
- Full workspace formatting, tests, Clippy, offline/dependency checks and exact-head
  Android APK CI must pass before a Stage 3 slice is merged.

## Current progress

- [x] Independent `core-vector` scene-graph crate and bounded model foundation.
- [ ] SVG import/export codec.
- [ ] CPU vector rasterizer.
- [ ] RPX versioned vector payload.
- [ ] Rust editor commands and undo/redo.
- [ ] Device/UI acceptance.
