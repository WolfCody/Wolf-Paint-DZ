# DZP — Dzek Wolf Paint

DZP is an offline Android painting app. Android UI and platform integration use Kotlin and Jetpack Compose; the raster document and drawing engine are implemented in Rust.

## Current raster engine

- Sparse 256 × 256 RGBA8 premultiplied-alpha tiles are owned by the Rust document model. Empty canvas areas do not allocate pixel buffers.
- Documents have raster layers with independent visibility and opacity. The Rust CPU compositor renders the visible layers through a reusable tile lookup workspace.
- The round brush and eraser use Rust-side dab sampling and stroke resampling, including interpolation of pressure between input samples.
- Each active stroke keeps a live RGBA8 preview and accumulates its final coverage in sparse u16 tiles. At stroke end, the preview is discarded and the high-precision coverage is composited onto the original layer once.
- Copy-on-write tile snapshots back stroke cancellation, undo and redo. History currently has a 256 MiB budget and evicts its oldest entries when required.
- Kotlin batches stylus samples and sends them through an ordered background command queue. Rust remains responsible for stroke geometry, coverage, raster writes, history and compositing.
- The CPU renderer outputs premultiplied RGBA8 into caller-owned direct memory. Android presents it through a reusable `SurfaceView` frame buffer and `Bitmap.copyPixelsFromBuffer`.
- JNI functions contain native panics and translate Rust errors to typed Kotlin exceptions.

## Current editor scope

The editor includes a brush panel with size, hardness, opacity, flow and colour controls; a layer panel with add/remove, visibility and opacity; undo/redo; stylus/finger input; canvas panning; and two-finger pan, zoom and rotation.

This is an early raster foundation, not yet a full Ibis Paint replacement. The current limits are important:

- Native document save/reopen and the `.rpx` project format are not implemented yet.
- Vector mode is currently a document-mode flag; there is no editable vector scene graph.
- Selection, masks, pressure curves, additional brush tips, filters and layer reordering remain future work.
- There is no global resident-memory budget or tile spill system yet. The history limit does not substitute for a complete document/stroke memory budget.
- The GPU/`wgpu` presenter is not implemented. The CPU path remains the reference and the required parity gate must be passed before a GPU path becomes the default.
- Stylus pressure is forwarded when Android reports it. Tilt, orientation, buttons and the exact capabilities of the developer's physical stylus have not yet been measured on the target device.

## Roadmap

1. **Memory safety:** account for document, history, render and in-progress stroke memory; define predictable behavior under pressure; add disk spill where appropriate.
2. **Persistence:** implement local save/reopen and the native `.rpx` document format with crash-safe writes.
3. **Acceptance and measurement:** add reproducible benchmarks for large canvases, sparse/dense strokes, undo/redo and rendering; record physical-device measurements.
4. **Editor completeness:** refine brush controls, pressure response, layers, selection, masks and filters.
5. **Vector:** build a separate editable scene graph for paths, fills and strokes; do not treat vector mode as raster drawing.

## Offline and reproducible builds

The merged Android manifest must not request the INTERNET permission. CI checks debug and release APKs, JNI exports, R8 keep rules, 16 KB native alignment and the Rust supply chain. Application code and documents remain local.

The repository commits the Gradle wrapper files and `Cargo.lock`. Builds use the pinned versions documented in `docs/VERSIONS.md`, and Cargo runs with `--locked`.

Useful local checks:

~~~bash
python3 scripts/check_project_consistency.py --strict
python3 scripts/check_jni_symbols.py
python3 scripts/check_lock_policy.py
python3 -m unittest discover -s scripts/tests
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked
./gradlew :app:testDebugUnitTest :app:assembleDebug
~~~

See `docs/ARCHITECTURE.md`, `docs/STAGE2_PLAN.md`, `docs/VERIFICATION.md`, `docs/DEVICES.md` and `docs/NAMING.md` for implementation details and stage boundaries.
