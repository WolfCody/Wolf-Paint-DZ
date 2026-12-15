# Stage 3 — editable vector core and SVG

**Product-stage definition:** Stage 3 is the vector core + SVG stage described in `docs/ARCHITECTURE.md` and section 9 of `docs/WOLF_PAINT_DZP_FUNCTION_CATALOG.md`. The similarly numbered layers/colour-panel stage in `UI_MIGRATION_PLAN.md` belongs to the earlier Kotlin UI workstream and is not the current Pure Rust product-stage definition.

## Architecture contract

- The editable scene graph is owned by Rust. Do not keep a second vector model in egui or Android platform code.
- Keep the vector model independent of egui, Android, JNI, filesystem/network access and the current raster presentation cache.
- Reuse the workspace's validated `CanvasSize`; stable IDs must survive rename, reorder, save/open and SVG round trips.
- The scene graph is the source of truth. Rasterized tiles, thumbnails and GLES textures are derived caches only.
- Keep parsing, model mapping, rendering and UI integration as separate modules. `usvg`/resvg may normalize or render SVG, but must not replace the editable document model because normalization can flatten or discard source structure.
- Preserve unsupported SVG elements as bounded original XML fragments. SVG import must not fetch remote resources, scripts, fonts or external references.
- Use checked arithmetic, finite geometry validation, explicit resource limits and fallible reservations for attacker-controlled or imported collections.

## Slices and acceptance gates

### 3.1 Scene graph foundation — implemented in PRs #490–#493

- [x] Add a dependency-light `core-vector` crate and register it in the workspace/lockfile.
- [x] Add stable non-zero vector layer and node IDs.
- [x] Add group trees and the base geometry model: paths (move/line/quadratic/cubic/arc/close), rect, circle, ellipse, line, polyline, polygon and editable text.
- [x] Add affine transforms and solid fill/stroke style values.
- [x] Preserve unknown SVG source fragments as opaque scene nodes.
- [x] Bound layer/node/path/text/opaque-fragment sizes and reject duplicate IDs, non-finite geometry and invalid styles before mutation.
- [x] Cover identity stability, group removal, locked-layer mutation, invalid geometry and opaque XML retention with unit tests.
- [ ] Exact-head workspace CI passes rustfmt, tests, Clippy, Android ARM64 build and APK acceptance.

### 3.2 Vector editing operations

- [x] Implement leaf geometry and style replacement with stable-ID preservation and validation-before-mutation.
- [x] Implement same-layer z-order changes and group reparenting with cycle, depth and allocation guards.
- [x] Add conservative world-space bounds for primitives, paths, text and nested groups.
- [x] Add topmost-first broad-phase AABB hit candidates and an ephemeral stable-ID selection holder.
- [x] Add bounded exact fill/stroke narrow-phase hit testing with fill-rule and tolerance semantics, including extreme finite coordinates, tiny geometry, affine zoom and dash-distance overflow cases.
- [x] Add deterministic local-coordinate path flattening for lines, quadratic/cubic curves and SVG endpoint arcs, with tolerance, depth and segment budgets.
- [ ] Define undo/redo snapshots or deltas without duplicating unbounded scene payloads.
- [ ] Add allocation-failure injection and transactional mutation tests for every tree operation.

**Current scope note:** text bounds are font-metric estimates; path bounds use the control hull and a conservative arc envelope. Hit testing uses AABBs as a broad phase and bounded exact fill/stroke checks for supported geometry; text and opaque SVG nodes do not have full glyph/element-level narrow-phase selection. Path flattening remains deterministic local-coordinate geometry; callers apply transforms, and it is used by exact path hit-testing but is not yet the vector renderer. Selection is an ID holder and is not yet wired to the editor or history.


### 3.3 Styling and rasterization

The first renderer is `core_vector::rasterize::rasterize_tile`. It renders solid
fills and solid strokes for the editable shape/path nodes into bounded,
premultiplied RGBA8 canvas tiles with tiny-skia (no PNG or network features).
It uses the model's fill rule, group transforms, layer visibility and layer
opacity, and returns explicit errors for unsupported text, opaque SVG, dashed
strokes and out-of-budget tiles. Derived pixels are not persisted as vector
objects. This is a renderer API, not an Android editing mode; the Vector
workspace remains unavailable until editable save/open and history exist.

- Add gradient resources (linear/radial), stroke joins/caps/dashes, opacity and clipping/mask representation.
- Add deterministic CPU rasterization into bounded raster tiles using the architecture-approved renderer.
- Keep raster conversion one-way unless the user explicitly converts the editable object; never silently replace vector truth with raster output.
- Compare known geometry fixtures against golden images, including transforms, curves, alpha edges and tile boundaries.

### 3.4 SVG interoperability

- Implement a bounded SVG parser and exporter with an explicit supported-element matrix.
- Map supported path and basic-shape geometry into the editable scene graph; retain unsupported XML elements for loss-minimizing round trips.
- Preserve IDs, group order, transforms, text/style data and namespace-qualified unknown elements where representable.
- Reject malformed XML, oversized documents, excessive depth/element counts, non-finite numbers, unsafe external references and unsupported URI schemes.
- Test import → model → export → import round trips, malformed files and preservation of unknown elements. Never claim complete SVG fidelity for unsupported filters, scripts, CSS or external-resource features.

### 3.5 Boolean geometry and editor integration

`core_vector::scene_io` implements the standalone `DZPVEC01` scene payload.
The versioned, checksummed payload preserves the edit graph, stable IDs and
allocation cursors, dimensions, layer metadata, styles and bounded opaque SVG
source. Its byte API has no filesystem side effects; decoding validates a new
candidate before returning it. RPX integration, atomic save/recovery, Android
editing and Undo/Redo remain separate work.

- Add union/intersect/subtract/XOR only after deterministic path normalization, numeric robustness and golden tests exist.
- Add tracing/vectorization as an explicit conversion workflow, not as hidden canvas behaviour.
- Connect vector documents to RPX serialization and recovery with bounded, versioned data and transactional open/save.
- Add a real Vector workspace/editor workflow only after runtime operations, persistence and undo/redo are covered; do not display a working-mode toggle before then.

## Completion definition

Stage 3 is complete only when all of the following are true:

1. The scene graph, supported geometry, stable IDs, editing operations, layers/groups, style resources and masks are implemented and tested.
2. Supported SVG import/export is transactional and round-trips supported data; unknown elements are retained safely.
3. Rasterization is deterministic, memory-bounded and golden-tested against tile boundaries and transforms.
4. Boolean operations and tracing have explicit documented scope and regression coverage.
5. Vector state is persisted/recovered through the project format, and the editor reaches the same Rust-owned model without a parallel UI-side truth.
6. Exact-head Android CI passes. Device acceptance for touch/pen interaction is recorded separately from CI.

The 3.1 foundation is not a completed Stage 3 release. Do not mark the stage complete or expose unfinished controls until later gates pass.
