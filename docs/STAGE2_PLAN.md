# Stage 2 plan: raster editor

**Status snapshot:** 2026-12-07, `main` at `ca66cecfe65a736123a131e6e3f4c38dd5f7b364` (PR #104). [Actions run #233](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47830879678) is the current-main verification run; its final result was pending at this update.

The original Stage 2 plan is no longer a list of future work: the repository already contains an integrated Rust raster editor foundation. This document now distinguishes implemented capabilities from incomplete acceptance work. Source and tests are authoritative where this plan and code differ.

Goal: on a phone, create and edit a raster document (up to the current canvas limits), draw and erase with a stylus (primary) or finger (secondary), pan/zoom, undo/redo, work with layers, and eventually save and reopen the document. Architecture stays Kotlin + Compose + Rust over JNI; `applicationId` stays `com.dzekiwolf.wolfpaintdz`; minSdk stays 26; no INTERNET permission, cloud, ads, analytics, telemetry or network dependencies.

Primary device and its caveats: `docs/DEVICES.md`. A reported Adreno GPU is not proof of hardware rendering because `persist.sys.force_sw_gles=1` is reported for the device.

## Architecture decisions (ADRs)

1. **Pixel format:** RGBA8, premultiplied alpha, sRGB-encoded, blending in that space (stage 2: Normal only).
2. **Stroke buffer:** each stroke accumulates coverage above 8-bit precision in sparse u16 tiles. The editor may show an RGBA8 preview while drawing; on release the preview is discarded and the high-precision mask is composited once onto the pre-stroke layer. This avoids repeated 8-bit rounding in the committed result.
3. **Viewport:** Rust owns the view transform; Kotlin sends gesture deltas and pointer samples.
4. **Presenter:** the current CPU presenter is Android `SurfaceView` + `lockCanvas`, with a reusable `Bitmap` and direct `ByteBuffer`. Rust outputs premultiplied RGBA8; Kotlin copies it with `Bitmap.copyPixelsFromBuffer`. `wgpu` is a future optional presenter and may become the default only after gate G1.
5. **Working copy:** intended design is a local working directory (tile files + change journal), temp-dir + rename. The `.rpx` archive is a later exported snapshot. This storage design is not implemented yet.
6. **Kotlin side:** UI, lifecycle, SAF and Android services only. Raster operations and document truth stay in Rust.

## Stage status

| Stage | Status | Implemented scope / remaining work |
|---|---|---|
| 2.0 Hardening | **Done** | Offline build checks, JNI/R8 checks, native library alignment, supply-chain and lockfile validation. See `docs/CI.md` and `docs/VERIFICATION.md`. |
| 2.1 Raster document core | **Done** | `core-raster` tiles/geometry/sparse store; Rust `Document` owns raster layer stores; JNI bridge exposes layers and document info. |
| 2.2 Brush and stroke v0 | **Implemented** | Round brush, eraser, dab coverage/hardness, spacing, pressure resampling, u16 per-stroke coverage with RGBA8 live preview and commit-on-release. Seeded randomness and additional brush tips remain future work. |
| 2.3 History v0 | **Implemented** | Tile-level before snapshots, undo/redo, stroke cancellation, layer cleanup and a 256 MiB history budget. Eviction currently removes oldest past entries; this is not an LRU/global memory manager. |
| 2.4 CPU compositor and viewport | **Implemented baseline** | Rust CPU compositor, premultiplied RGBA8 output, visible tile window, sparse layer cache, reusable render workspace, pan/zoom/rotation and viewport coordinate mapping. Incremental dirty-rectangle rendering remains future work. |
| 2.5 Surface and presenter | **CPU path implemented; GPU pending** | Android `SurfaceView`, serialized/coalesced redraw, reusable direct frame buffer and Bitmap presenter. No `wgpu` backend yet. Gate G1 is still required. |
| 2.6 Input and gestures | **Core implemented; device verification pending** | Stylus/eraser priority, finger-draw toggle, one-finger pan, two-finger pan/zoom/rotation, MotionEvent history batching and ordered background JNI command queue. Physical stylus axes/ranges and latency have not been measured. |
| 2.7 Editor UI | **Partial** | Brush controls/colour palette and layer add/remove/visibility/opacity controls exist. Layer reordering, selection, masks, pressure curves and broader tool UX remain future work. |
| 2.8 Memory budget and spill | **In progress** | A shared Engine-wide 512 MiB budget now accounts for unique live RGBA8 tile payload allocations across documents and shared snapshots. Each active stroke also has a 64 MiB reservation budget and each session's undo history has a separate 256 MiB budget. Remaining: global auxiliary-memory accounting, deterministic memory-pressure policy, tile eviction/spill and crash-safe tile recovery. |
| 2.9 Basic save/reopen | **Not started** | No native document serialization or `.rpx` save/open implementation is present yet. |
| 2.10 Acceptance and measurements | **Not complete** | Correctness tests exist, but there is no maintained `docs/PERF.md` benchmark report or verified physical-device performance baseline yet. |

## Important implementation notes

### Sparse raster storage

`core-raster` provides:
- `Tile`: 256 × 256 RGBA8 premultiplied pixel storage, allocated on the heap.
- `TileStore`: sparse `HashMap<TileCoord, Arc<Tile>>`, copy-on-write mutation, snapshots, transparent-tile pruning and memory accounting.
- Geometry helpers for pixel-to-tile mapping, clipping and tile ranges.

`core-model::Document` is the single source of truth for raster layer metadata and pixel stores. `DrawingSession` owns transient editor state, history, viewport and the active stroke buffer; it must not become a second persistent document image.

### Memory-accounting boundaries

- `TileStore::resident_bytes()` reports logical RGBA tile payload bytes referenced by a store. Copy-on-write `Arc<Tile>` payloads can be counted by more than one store; this is deliberately conservative, not unique-allocation accounting. Hash-map/control-block/allocator overhead is not fully included.
- `Document::resident_tile_bytes()` sums the layer stores in one document. It does not create a process-wide budget across documents.
- `History::resident_bytes()` tracks retained past/future tile snapshots against its separate 256 MiB FIFO budget.
- `DrawingSession::memory_usage()` reports document tiles, history snapshots, detached active-stroke snapshots, active-stroke coverage and render workspace. Categories can overlap by design and are an estimate, not RSS.
- Tile payload ownership now uses a shared `Arc<TileAllocation>` lease and one Engine-wide budget, so shared snapshots are charged once and released when the final owner drops the tile. The 512 MiB limit covers only unique RGBA8 tile payloads; it does not cap the process RSS, stroke coverage, history metadata, render workspaces, Kotlin frame buffers or allocator overhead. Stage 2.8 still needs a process/session-wide auxiliary-memory policy, deterministic pressure handling, and only then an on-disk spill/recovery layer with atomic writes and tested cleanup.


### High-precision stroke commit

`core-brush::StrokeState` snapshots brush settings when a stroke begins. It retains a sparse u16 coverage tile for every affected tile and also updates the visible RGBA8 preview. At stroke end it restores the pre-stroke store and applies the u16 coverage once. Stroke cancel restores the original COW snapshot and discards the buffer.

A dense u16 coverage plane is 128 KiB per tile; sparse tiles retain only touched-pixel coverage until the dense threshold is reached. `StrokeBuffer` currently applies a **64 MiB default reservation budget per active stroke** for coverage plus possible RGBA8 copy-on-write preview tiles. The Engine separately caps unique live RGBA8 tile payloads at **512 MiB by default** across all documents and shared snapshots. Undo/redo history has its independent **256 MiB** budget. These are separate budgets and are not a total RSS guarantee: allocator/map overhead, render workspaces, JNI buffers and Android Bitmaps remain outside the tile-payload cap.

### Rendering

The Rust CPU compositor outputs premultiplied RGBA8. Android's `CanvasSurfaceView` uses a reusable direct `ByteBuffer`, copies the pixels into a reusable `Bitmap.Config.ARGB_8888` with `copyPixelsFromBuffer`, and draws it to the `SurfaceView`. The Bitmap is a presentation buffer only; it is not the document model or drawing engine.



### Editor presentation baseline

See [`EDITOR_UI_REFERENCE.md`](EDITOR_UI_REFERENCE.md) for the owner-supplied reference and acceptance checklist. The editor uses a dedicated opaque frame path with a white backing inside document bounds and a `#808080` workspace outside them. The separate transparent renderer remains unchanged for document/export output. Android JNI instrumentation checks the real frame's page and workspace colours. The Compose tool selector exposes only implemented brush, eraser and finger draw/pan behavior; debug builds show an FPS/frame-time HUD.

### Offline and verification

The offline promise is enforced by several checks described in `docs/CI.md`. A successful host Rust run does not prove Android runtime behavior; Android target checks, APK/R8 checks, emulator tests and physical-device tests must be reported separately.

## Recommended next sequence

1. Extend Stage 2.8 beyond the tile-payload cap: account for aggregate stroke coverage, history, render workspaces and presentation buffers, then define a predictable memory-pressure policy. Consider tile spill only after ownership, cleanup and crash-recovery rules are tested.
2. Implement Stage 2.9 local save/reopen and the `.rpx` format with atomic/crash-safe writes.
3. Add Stage 2.10 benchmark fixtures and report measured results on the supported device; measure physical stylus pressure/range/latency.
4. Continue Editor UI quality work and only then begin the editable vector scene graph.

## GPU gate G1

A GPU presenter remains optional until the same test scenes match the CPU oracle within ±1 per channel on the emulator and the physical test device, including rotation and background/resume cycles. Software-rendered results must not be used as evidence of hardware GPU performance.


## Follow-up status — PRs #102–#104

PR #102 scopes editor ViewModels by generational document handle. PR #103 makes Rust active-layer selection atomic with document validation. PR #104 cancels an in-progress stroke before Undo/Redo so the pending preview cannot restore stale tiles after history changes. Their implementation is present on the audited main base. The full persistence/vector/advanced-tool roadmap remains unchanged; see docs/FUNCTION_IMPLEMENTATION_STATUS.md for the complete status matrix.
