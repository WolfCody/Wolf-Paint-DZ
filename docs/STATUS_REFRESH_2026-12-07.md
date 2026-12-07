# Wolf Paint DZ — verified project status snapshot

**Snapshot date:** 2026-12-07  
**Audited main:** `0380b1e1044b383bb84c6215d7628961a0e5185a` (PR #137 merge).  
**Purpose:** this document supersedes earlier status snapshots in the hand-off, function audit, stage plan, UI plan and verification log where their current-state statements conflict. Older entries remain as historical verification records.

## Repository and architecture

Wolf Paint DZ is an offline Android painting application. Kotlin/Jetpack Compose owns Android UI and lifecycle; Rust owns document pixels, sparse raster tiles, layers, brush rasterization, compositing, history, viewport geometry and the new image-import source session. Android `SurfaceView` is the presenter, not a second drawing engine. No runtime network access is part of the product.

## Verified merged capabilities

| Area | Current verified state |
|---|---|
| Raster engine | Rust-owned sparse 256×256 premultiplied RGBA8 tiles, COW snapshots, compositor and viewport pan/zoom/rotation. |
| Brush and history | Brush/Eraser, hardness, size, opacity, flow, pressure interpolation, live preview, high-precision u16 coverage, Undo/Redo and live-stroke cancellation. |
| Layers | Add/remove, selection, visibility, opacity, rename, reorder and functional lock enforcement. Locking the active layer cancels its live preview; subsequent drawing is rejected until unlock. |
| Input ordering | Stylus samples, Undo/Redo, replacement stroke cancellation and layer-lock commands are serialized through the native input queue. |
| Memory limits | 512 MiB engine-wide unique RGBA tile payloads; 128 MiB engine-wide active-stroke reservations for JNI raster sessions; 64 MiB per active stroke; 256 MiB history per session. These are separate category limits, not a process RSS ceiling. PR #136 restored the shared 128 MiB budget for every JNI session via one native-session factory. |
| Editor UI | Brush/Eraser rail; contextual top bar shows the native document name and brush-colour swatch (PR #133); wide-screen (≥560 dp) layer/colour dock (PR #129); five built-in brush parameter profiles (PR #131/#132). |
| Image transform | Rust projective homography with convex-quad validation (PR #126). |
| Native image-import session | Rust `ImageImportSession` (PR #137): copies straight-alpha RGBA8 with a 64 MiB source cap, stores a validated projective quad, updates it transactionally and bilinearly samples premultiplied pixels. |

### Important limits that remain

The five brush profiles set only existing hardness, flow and opacity parameters. They are not texture tips, a custom brush library, QR/ABR import or online brushes.

PR #137 is not yet a user-facing image importer. SAF picker/decode, bounded Android transfer, JNI preview, transform gestures, on-canvas preview, Apply/Cancel, insertion as a sparse raster layer and a single history operation remain unimplemented.

Native `.rpx` save/open, autosave/recovery, flattened PNG/JPEG/WebP export, editable vector scene graph/SVG, selection masks, layer duplication/merge/clipping, advanced blend modes, stabilization/pressure curves, full texture brush library, filters/materials, customizable HUD/shortcuts/gestures, animation and timelapse remain unimplemented.

## Recent PR sequence

- **#129/#130:** wide-screen layer/colour dock and Compose import fix.
- **#131/#132:** five built-in parameter profiles and production instrumentation coverage.
- **#133:** native document title and live brush-colour swatch in the top bar.
- **#134/#136:** a temporary native-session constructor regression bypassed the shared active-stroke budget; #136 restored the invariant with a process-wide shared-budget factory and an Arc-identity regression test.
- **#135:** waits for the modal scrim to disappear before the final PixelCopy assertion.
- **#137:** bounded Rust-native image-import source session and updated `IMAGE_IMPORT_TRANSFORM_PLAN.md`.

## CI status at snapshot time

Main Actions [#307](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47847812121) had passed Bootstrap, Rust host tests/Android-target checks and supply-chain validation. Its Android debug-APK/unit-test job was still running. Main Actions [#306](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47847756095) had passed Bootstrap, Rust and supply-chain, but the Android job failed while resolving the Compose plugin marker `org.jetbrains.kotlin.plugin.compose:2.5.0`. The error was plugin-marker resolution, not a Kotlin source compiler diagnostic. The pinned version is recorded in `docs/VERSIONS.md`; do not change it based only on this failure. Main is not declared fully CI-green until #307 completes. Physical Android 15 acceptance remains separate.

## Next implementation slice

Follow `IMAGE_IMPORT_TRANSFORM_PLAN.md` in order:

1. Android SAF picker and bounded image decode. Enforce the source byte/dimension cap before allocating a direct transfer buffer.
2. A narrow direct-buffer/JNI contract into the Rust-owned import session.
3. Rust preview composition through the existing SurfaceView path. Do not draw a second bitmap overlay with Compose or Android Canvas.
4. Reversible transform controls using the existing Rust viewport mapping.
5. Apply/Cancel: Cancel must leave layer count, tiles, active layer and history unchanged; Apply must create exactly one raster layer and one Undo/Redo unit, with all tile-budget failures rolling back the whole import.

After this importer slice, re-read the updated stage plan and function audit before selecting the next task. Keep each implementation slice in its own branch and PR. Never merge PRs or push directly to `main`.

🐾
