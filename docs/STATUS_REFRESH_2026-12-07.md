# Wolf Paint DZ — verified project status snapshot

**Snapshot date:** 2026-12-07  
**Audited main:** `efafac41199b04f44bcb511a425daddb45f8710e` (PR #142 merge).  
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
| Native image-import session | Rust `ImageImportSession` (PR #137): owns straight-alpha RGBA8 under a 64 MiB cap, validates projective quads, updates them transactionally and bilinearly samples premultiplied pixels. Android `ImageImportDecoder` (PR #140) bounds-checks local image streams before decoding and returns a direct top-down straight-alpha RGBA8 buffer under the same 64 MiB cap. |

### Important limits that remain

The five brush profiles set only existing hardness, flow and opacity parameters. They are not texture tips, a custom brush library, QR/ABR import or online brushes.

PR #140 completes only the Android decode primitive, not a user-facing importer. There is still no system picker action, persistable URI-grant flow, JNI transfer into Rust, on-canvas preview, transform gestures, Apply/Cancel, sparse raster-layer insertion or one-step history operation. The decoder rejects non-local URI schemes, but its `content://` entry point can be called once a picker is wired.

Native `.rpx` save/open, autosave/recovery, flattened PNG/JPEG/WebP export, editable vector scene graph/SVG, selection masks, layer duplication/merge/clipping, advanced blend modes, stabilization/pressure curves, full texture brush library, filters/materials, customizable HUD/shortcuts/gestures, animation and timelapse remain unimplemented.

## Recent PR sequence

- **#129/#130:** wide-screen layer/colour dock and Compose import fix.
- **#131/#132:** five built-in parameter profiles and production instrumentation coverage.
- **#133:** native document title and live brush-colour swatch in the top bar.
- **#134/#136:** a temporary native-session constructor regression bypassed the shared active-stroke budget; #136 restored the invariant with a process-wide shared-budget factory and an Arc-identity regression test.
- **#135:** waits for the modal scrim to disappear before the final PixelCopy assertion.
- **#137:** bounded Rust-native image-import source session and updated `IMAGE_IMPORT_TRANSFORM_PLAN.md`.
- **#138:** authoritative current project-status snapshot and links from the historical hand-off/audit docs.
- **#139:** merged with zero changed files; no additional implementation claim.
- **#140:** bounded Android image decode primitive. It checks MIME/dimensions/64 MiB before pixel decode or transfer-buffer allocation, then produces direct straight-alpha RGBA8 row by row and recycles the temporary Bitmap.
- **#141:** calm blue-grey editor chrome and matching Material 3 theme; its initial launcher pass uses a vector wolf mark.
- **#143:** replaces the temporary launcher mark with the owner's approved generated wolf portrait as a 256 px WebP adaptive foreground, and makes the decoder instrumentation fixture deterministic without weakening byte assertions.

## CI status at snapshot time

- Main Actions [#317](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47852583555) failed only in the emulator instrumentation phase. The Gradle report has 21 tests, 1 failure and 0 skipped. The only failure is `ImageImportDecoderInstrumentedTest.pngDecodesToDirectTopDownStraightAlphaRgba`: the fixture expected red=200 but Android read red=199 after premultiplied ARGB_8888 storage and PNG encoding. This quantization happened before the production decoder; the decoder's direct straight-alpha output contract is unchanged.
- The remaining 20 tests passed, including 14 RustBridge tests, the Gallery test, the production SurfaceView/PixelCopy path and four other image-decoder tests.
- Main Actions #314 and #315 share the same one-test failure; neither showed a Rust, Kotlin compile, resource-linking or launcher-resource error.
- PR #143 corrects the test fixture with exactly representable half-alpha channels and preserves exact RGBA byte assertions. It also installs the approved generated wolf portrait as the adaptive launcher foreground. Its post-fix CI must pass before main can be labelled green.

Physical Android 15 acceptance remains separate.

## Next implementation slice

Follow `IMAGE_IMPORT_TRANSFORM_PLAN.md` in order:

1. Add the Android `ACTION_OPEN_DOCUMENT`/OpenDocument picker and persist its URI grant only for the duration actually required. Keep the app offline and do not request broad storage permissions.
2. Add a narrow direct-buffer/JNI contract into the Rust-owned import session. Preserve straight-alpha RGBA8 input and the exact 64 MiB cap; account for the extra temporary Kotlin direct buffer plus Rust-owned source copy.
3. Add Rust preview composition through the existing SurfaceView path. Do not draw a second bitmap overlay with Compose or Android Canvas.
4. Reversible transform controls using the existing Rust viewport mapping.
5. Apply/Cancel: Cancel must leave layer count, tiles, active layer and history unchanged; Apply must create exactly one raster layer and one Undo/Redo unit, with all tile-budget failures rolling back the whole import.

After this importer slice, re-read the updated stage plan and function audit before selecting the next task. Keep each implementation slice in its own branch and PR. Never merge PRs or push directly to `main`.

🐾
