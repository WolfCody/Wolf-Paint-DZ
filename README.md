# DZP — Dzek Wolf Paint

DZP is an offline Android painting app. The interface is written in Kotlin and Jetpack Compose; the raster engine is being moved into Rust so that drawing, tiles, brush sampling, compositing and history share one native implementation.

## Current raster engine

* Sparse 256 × 256 RGBA8 tiles are owned by the Rust document model. Empty areas do not allocate pixel buffers.
* Raster layers have independent visibility and opacity and are composited by the Rust CPU renderer.
* The round brush and eraser draw into premultiplied-alpha tile storage. Stroke input is resampled in Rust, with pressure interpolation between samples.
* Copy-on-write tile snapshots back stroke cancellation, undo and redo.
* JNI calls are guarded against native panics and convert Rust errors into typed Kotlin exceptions.
* The editor supports stylus drawing, a finger-drawing toggle, one-finger canvas panning and two-finger pan/zoom/rotation.

The current editor is an early raster foundation, not yet a full Ibis Paint replacement. The next usability work includes a richer brush/color panel, layer panel, pressure curves, more brush tips, low-latency surface rendering and device-level stylus testing.

## Roadmap

* **Raster editor:** stable canvas transforms, comfortable brush controls, pressure response, brush presets, layers UI, selection and masks.
* **Persistence:** native .rpx document format, autosave and crash-safe recovery.
* **Performance:** incremental/tile-dirty rendering and a GPU backend after the CPU path is correct.
* **Vector:** a separate editable object model with Bézier paths, fills and strokes. Vector mode is currently only a document-mode flag; it is not a raster canvas.

## Offline and reproducible builds

The merged Android manifest must not request the INTERNET permission. CI verifies the debug and release APKs, JNI exports, R8 keep rules and 16 KB alignment.

The repository commits the Gradle wrapper files and Cargo.lock. Builds use the pinned versions documented in docs/VERSIONS.md, and Cargo runs with --locked.

Useful local checks:

~~~bash
python3 scripts/check_project_consistency.py --strict
python3 scripts/check_jni_symbols.py
python3 scripts/check_lock_policy.py
python3 -m unittest discover -s scripts/tests
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked
./gradlew :app:testDebugUnitTest :app:assembleDebug
~~~

See docs/ARCHITECTURE.md, docs/STAGE2_PLAN.md, docs/VERIFICATION.md and docs/NAMING.md for implementation details and stage boundaries.
