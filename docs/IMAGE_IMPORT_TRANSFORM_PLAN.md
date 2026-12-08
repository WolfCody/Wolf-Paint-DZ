# Image import, transform and project persistence — implementation contract

**Status on main 4e49ae563295abb3d8a8a10fb560b7da527becd5 (2026-12-08):** projective geometry, bounded Android image decode, the GameActivity ACTION_OPEN_DOCUMENT picker, Rust-owned preview, move/scale/rotate, perspective-corner editing, Apply into a new sparse raster layer as one history operation, and non-destructive Cancel are implemented. Durable .rpx save/open, autosave/recovery and PNG/JPEG/WebP export remain unimplemented.

## Product behavior

The editor will support two distinct file operations:

- **Import image:** choose one local image through Android's system document picker. The image enters the document as a new raster layer, not as a Compose decoration or a second canvas.
- **Save/export:** save the editable project as .rpx; export a flattened copy as PNG, JPEG or WebP. These are different operations and must not overwrite one another.

The import preview is a reversible editor mode. Its controls are a small non-modal panel so the SurfaceView remains available for pointer gestures:

1. The user chooses an image from the system picker.
2. The app validates its decoded dimensions and memory cost before allocating native tiles.
3. Rust creates an image-import session and returns an initial fit-to-canvas preview.
4. The user can move, scale and rotate the image. A Perspective mode exposes four corner handles, matching the supplied reference interaction. Mesh deformation is a later extension, not a first-release promise.
5. Apply commits the transformed pixels to a new raster layer as one history operation. Cancel drops the temporary image and leaves the document byte-for-byte unchanged.
6. The new layer can be renamed, moved, hidden, locked and removed using the existing layer panel.

## Architecture boundary

- Android/Compose owns the system picker, file descriptors, decode lifecycle, labels and touch controls.
- Kotlin must not draw the imported image over the SurfaceView using graphicsLayer, Image, Compose Canvas or a duplicate viewport transform.
- Rust owns temporary image pixels, transform geometry, document-coordinate mapping, resampling, tile allocation, final layer pixels and undo/redo.
- The current Rust Viewport remains the only authority for converting screen positions to document coordinates. Perspective corner edits are expressed in document coordinates after passing through the same viewport mapping.
- CanvasSurfaceView continues to display only Rust frames. It may draw transient touch affordances only if those affordances are excluded from the document and export.
- The CPU renderer remains the correctness oracle; this feature does not introduce wgpu, a Kotlin painting engine or a runtime network dependency.
- No broad storage permission is required. Use ACTION_OPEN_DOCUMENT / ACTION_CREATE_DOCUMENT and content URIs through Storage Access Framework. The app remains offline-only.

## Native transform contract

The source image is a normalized unit square. A convex quadrilateral in document coordinates defines its destination. Rendering uses an inverse 3×3 projective matrix to sample source pixels for a destination pixel.

Requirements:

- Accept either clockwise or counter-clockwise convex quads.
- Reject self-intersecting, concave, non-finite, near-zero-area or singular quads without mutating the document.
- Use bilinear image sampling for previews and final rasterization; clamp only within the validated source bounds.
- Keep alpha and convert imported straight-alpha RGBA into the document's premultiplied RGBA8 representation exactly once.
- Enforce the existing document dimension and tile-memory budgets. Image decode size and temporary source bytes require their own explicit cap.
- Apply must allocate tiles fallibly. Any budget or validation failure rolls back the whole import and removes the temporary session.
- Store the final pixels in sparse 256×256 tiles. Do not retain an untracked full-canvas bitmap in Kotlin or Rust after commit.

## Current native image-session milestone

The first source-session primitive lives in `core-render::image_import`:

- Owns a copy of decoded, top-to-bottom straight-alpha RGBA8 source bytes.
- Rejects zero/oversized dimensions, mismatched buffer lengths and source payloads above **64 MiB** before copying.
- Stores a validated projective mapping and accepts new convex destination quads transactionally; a rejected update leaves the previous mapping intact.
- Samples destination document points with bilinear interpolation in premultiplied-alpha space, preventing RGB from fully transparent texels from bleeding into edge pixels.
- Has no Android, JNI, document mutation or tile allocation. It is a temporary native model only; the preview surface and Apply/Cancel integration remain pending.

This source cap is separate from the Engine tile-payload budget. Android decode code must enforce the same cap before allocating the direct transfer buffer and must provide straight-alpha RGBA8 bytes.

## Current Android decode milestone

`ImageImportDecoder` is the Android-side decode primitive:

- Reads a local `content://` SAF URI (or an app-private `file://` URI) through `ContentResolver`; no broad storage permission is added.
- Runs `BitmapFactory` in bounds-only mode first. Invalid files, dimensions above **32,768 px** per side and RGBA source payloads above **64 MiB** are rejected before pixel decoding or transfer-buffer allocation.
- Decodes to an sRGB `ARGB_8888` software bitmap without density scaling or alpha premultiplication.
- Copies one row at a time using Android's non-premultiplied sRGB `getPixels` values into a single direct RGBA8 buffer. The returned buffer is direct, top-to-bottom, straight-alpha and positioned at byte zero.
- Recycles the temporary bitmap on success and failure. It does not retain the bitmap or allocate a full-canvas secondary pixel array.

This section defines the decoder primitive only; the picker integration is described in the Current SAF picker integration milestone below. The selected URI is consumed immediately and is not retained, so the UI does not request a persistable URI grant. The 32,768 side limit mirrors `core-model::MAX_CANVAS_DIMENSION`; the 64 MiB byte cap matches `core-render::MAX_IMPORT_SOURCE_BYTES`.

## Current SAF picker integration milestone

The editor's existing tool-selection window now exposes **Import image**:

- Launches Android's single-document ACTION_OPEN_DOCUMENT flow through ActivityResultContracts.OpenDocument() with an image/* MIME filter. It does not request broad storage permissions.
- Reads the provider display name and decodes the selected URI immediately with the existing ImageImportDecoder on a background dispatcher. The URI is not retained, so the app does not request a persistable grant.
- Reuses the decoder's bounds-first validation and 64 MiB straight-alpha RGBA8 direct-buffer contract. During the synchronous JNI handoff, the Kotlin direct buffer and Rust-owned source copy coexist; at the full source limit this is up to approximately 128 MiB of image payload before allocator/runtime overhead. The Kotlin buffer becomes eligible for release after the call; Rust retains the bounded source for preview.
- Calls NativeEngine.beginImageImport; the image is drawn only by the Rust opaque SurfaceView compositor. No Compose image overlay or Kotlin-side viewport transform is introduced.
- A non-modal preview panel shows the selected name and pixel dimensions while leaving the canvas touchable. Cancel, top-bar Back and system Back call cancelImageImport. Back during decode/native transfer is consumed until that operation completes safely; coroutine cancellation also attempts native preview cleanup.
- Vector documents are rejected before opening the picker. Provider, decode and JNI errors are surfaced in the editor.

The SAF picker milestone itself exposes **preview and Cancel**. The subsequent transform-interaction slice now supports move, corner-drag perspective editing, and two-finger scale/rotate in that temporary preview. Applying the transformed image into a new raster layer with a single history operation remains pending.
## Current Rust/JNI preview milestone

A decoded direct RGBA8 buffer can be passed synchronously into the document's `DrawingSession`:

- JNI validates positive dimensions, checked RGBA byte size, the **64 MiB** limit, direct-buffer address and capacity before reading the source.
- Rust copies the source into one session-local `ImageImportSession`. Only one image preview may be active per document; another begin is rejected instead of temporarily doubling the source allocation.
- The initial projective mapping fits the image inside the document bounds and preserves its aspect ratio.
- The temporary image is composited only into the opaque editor frame through the existing Rust viewport mapping. It is not written into raster tiles and does not appear in transparent document rendering/export.
- While the modal preview exists, Rust rejects new strokes and makes Undo/Redo no-ops. Cancel drops only the temporary source and restores the normal editor frame.
- `MemoryUsage` includes the Rust-owned source capacity in the per-session tracked total; caller-owned Kotlin buffers and other process allocations remain outside that figure.
- Rust and Android instrumentation tests cover preview display, transparent-render separation, source-memory tracking, tile-count stability, Cancel, unchanged history and invalid direct-buffer/size requests.

This is not yet the full feature. Transform gestures now update the temporary quad only; Apply, new-layer creation and one-step tile/history commit remain unimplemented.

## .rpx project format

.rpx is the editable project format; PNG/JPEG/WebP are flattened exports.

- Use a versioned ZIP archive with a manifest and deterministic tile entries.
- Manifest records canvas size, color model, format version, layer IDs/order/names/visibility/lock/opacity and each layer's occupied tile coordinates.
- Tile payloads store exact 256×256 premultiplied RGBA8 bytes; transparent/absent tiles are omitted.
- Sort layers and tile coordinates before writing. Verify archive CRC and manifest lengths when reading.
- Reject path traversal, duplicate entries, unknown required versions, invalid dimensions, oversized entry counts, decompression bombs and malformed tile lengths before the document becomes visible.
- Save through a temporary local working file, flush and sync, validate the completed archive, then atomically replace the prior app-owned snapshot. SAF export copies a completed validated snapshot to the selected destination; failed copies must leave the internal snapshot intact.
- Open is transactional: parse and validate into an isolated document, then publish a new handle only after every required entry has passed checks. A failed open must not close or alter any already-open document.

## Implementation sequence

1. **Native geometry:** tested projective transform math and validation, independent of Android/UI (implemented).
2. **Native source session:** bounded straight-alpha RGBA ownership, transactional quad updates and bilinear premultiplied sampling (implemented in this change).
3. **Image decode, SAF picker and native preview:** bounded Android decode, a system OpenDocument picker, and Rust/JNI editor-frame preview with Cancel are implemented. The preview is modal and non-destructive.
4. **Transform interaction (implemented in the current slice):** move the image by dragging inside its frame, edit perspective by dragging one of four corner handles, and scale/rotate with two fingers. Rust returns and validates the quad; every pointer coordinate is mapped through the existing Rust viewport. The visible blue outline/handles are drawn only into the opaque editor frame, never into document pixels or transparent export. The input queue coalesces adjacent absolute quad updates to the newest pointer position without crossing stroke or Cancel commands.
5. **Commit/history:** add Apply after transform interaction is validated. Rasterize into sparse tiles with complete tile-budget rollback and exactly one new layer / one Undo-Redo unit. Keep Cancel non-destructive.
6. **Save/open .rpx:** native ZIP serializer/parser, versioned manifest, deterministic entries, transactional loading and atomic internal snapshot.
7. **Flattened export:** full-document PNG/JPEG/WebP output through SAF, with alpha rules and streaming bounds.
8. **Recovery and acceptance:** autosave journal/recovery, malformed-file tests, emulator and physical-device tests on Android 15.

## Required regression tests

- Homography maps all four source corners exactly to the destination corners.
- Rectangle transform reduces to affine scale/translation.
- Trapezoid and skewed convex quads round-trip interior points through forward/inverse matrices.
- Concave, bow-tie, degenerate, non-finite and near-singular inputs are rejected.
- Cancel leaves layer count, tile payloads, history and active-layer selection unchanged.
- Apply creates exactly one layer and exactly one undo unit.
- Temporary preview and transform handles appear only in the opaque editor frame; transparent render output remains byte-for-byte unchanged.
- Screen-space quad queries round-trip through the current Rust viewport after pan, zoom and rotation.
- A corner drag updates the projective quad; self-intersecting/invalid quads are rejected without replacing the previous valid transform.
- Two-finger gestures transform all four screen-space corners about the gesture midpoint; adjacent absolute updates may be coalesced, but stroke points and control barriers are never dropped or crossed.
- While preview is active, stroke input is rejected and Undo/Redo do not mutate history.
- Undo removes the imported content/layer; redo restores identical pixels and layer metadata.
- Import exceeding image or tile memory caps leaves the document unchanged.
- .rpx open rejects corrupt CRC, missing/duplicate entries, path traversal, invalid tile length and unsupported major version.
- Save/open round-trips layer metadata, ordering and exact premultiplied tile bytes.
- Exported PNG preserves transparency; JPEG uses an explicit background color.
- SAF cancellation and provider write failures never crash the editor or destroy the previous internal snapshot.


## Transactional assertion clarification — 2026-12-07

The viewport round-trip test now compares the transformed document-space corners with a 0.001 tolerance after f32 screen-coordinate conversion. After that valid update, the test stores the new quad as the last accepted transform. A subsequent invalid/self-intersecting update must leave that exact stored value unchanged. This separates expected float quantization from the atomic rejection guarantee.


## Current-main implementation refresh — PRs #243–#247 (2026-12-08)

This section supersedes earlier milestone paragraphs above wherever they say that Apply or the current picker integration is still pending.

### Implemented import path

- The Pure Rust egui editor exposes the system image picker through the Android GameActivity subclass in crates/dzp-ui-egui/android/java. It launches Intent.ACTION_OPEN_DOCUMENT with an image/* filter; no broad storage permission or INTERNET permission is added.
- Decode is performed off the UI thread after bounds, dimension and 64 MiB RGBA8 payload validation. The temporary Android bitmap is converted to a top-down straight-alpha direct ByteBuffer.
- The Rust JNI callback validates positive dimensions, checked byte length, the direct-buffer capacity and non-null address before copying the bytes into a bounded Rust-owned allocation. The JNI bridge is pinned to 0.22.4 and uses typed jni_str!, jni_sig! and JString::try_to_string APIs (PR #247).
- The temporary source and transform belong to the active DrawingSession; egui drives the Rust runtime. The canvas preview is composed by Rust and does not create a second Compose/Android overlay.
- Single-pointer movement and perspective-corner editing plus two-finger scale/rotation update the Rust-owned quadrilateral through the existing viewport mapping.
- Apply rasterizes the preview into a new sparse raster layer and records exactly one created-layer history entry. Undo removes the import and Redo restores it (PR #243).
- Layer/tile snapshot allocation is fallible; if a snapshot reservation or tile allocation cannot be completed, the operation returns an error without publishing a partial layer/history transition (PRs #244–#246).

The bridge used by the image picker is a small Java/JNI platform adapter, not the legacy ViewModel-to-Rust raster command queue. It remains a known boundary if the final requirement is zero project-owned Java/JNI code.

### Implementation sequence status

1. Native projective geometry and validation — implemented.
2. Bounded straight-alpha RGBA8 source session — implemented.
3. Android bounded decode, OpenDocument picker, Rust preview and Cancel — implemented.
4. Move, perspective-corner editing and two-finger scale/rotation — implemented in the Pure Rust UI.
5. Apply into a sparse raster layer with transactional allocation and one Undo/Redo entry — implemented; retain regression tests for success and failure paths.
6. Versioned .rpx archive save/open with transactional loading — next persistence milestone.
7. Flattened PNG/JPEG/WebP export through SAF — pending after project persistence contracts are defined.
8. Autosave journal, crash recovery, corruption tests and Android acceptance — pending.

Do not carry forward the earlier statements that steps 3–5 are wholly pending. The current next product milestone is persistent editable projects, not a second implementation of image Apply.


## Current-main persistence and NativeActivity update — PRs #251, #258, #261, #264 (2026-12-08)

Earlier sections above describe the original Kotlin/Compose integration and the planned milestones. The current implementation boundary is:

- The active editor is egui/NativeActivity. Image selection still uses the isolated Java NativeActivity subclass and a JNI 0.22.4 callback; it is not a Compose UI or a brush-command bridge.
- `core-model` contains the RPX v1 stored-ZIP archive writer/reader. The archive records dimensions, document metadata, ordered layers and sparse premultiplied RGBA8 tiles; it validates paths, entry counts/sizes, flags, CRCs and manifest consistency. The writer uses a temporary file, verifies the finished archive and atomically replaces its target.
- `EditorRuntime` owns a stable app-private project path and a separate recovery snapshot for each document. On startup it compares modification times, loads the newest valid snapshot, and falls back to the last canonical project if the recovery file is invalid or older.
- The gallery is populated from recovered/opened runtime documents. The editor's Save project action writes the canonical app-private RPX and removes the corresponding recovery snapshot only after the durable save succeeds.
- Mutations that affect persisted pixels or layer metadata enter a dirty queue. A quiet-period debounce triggers full atomic RPX snapshots; this is recoverable crash state, **not** an append-only WAL or per-operation tile journal.
- User-selected SAF project Open/Save As and flattened PNG/JPEG/WebP export are separate pending file workflows. Do not conflate the image-import picker with project import/export.

### Updated implementation sequence

1. Projective transform geometry and validation — implemented.
2. Bounded RGBA8 source session — implemented.
3. NativeActivity Android image picker, bounded decode and Rust preview/Cancel — implemented.
4. Move, perspective-corner and two-finger scale/rotate transforms — implemented.
5. Apply to a sparse raster layer as one Undo/Redo operation with fallible allocation rollback — implemented.
6. Versioned RPX save/open, atomic archive validation and transactional loading — implemented in `core-model`/runtime.
7. App-private canonical project storage, debounced autosave, restart recovery and manual-save promotion — implemented; tests cover restart recovery and stale autosave handling.
8. User-selected SAF RPX Open/Save As and flattened PNG/JPEG/WebP export — pending.
9. Append-only working-copy journal/WAL and replay, if retained as a product requirement — pending.
10. Emulator/physical Android 15 input, lifecycle and sustained-performance acceptance — pending.

