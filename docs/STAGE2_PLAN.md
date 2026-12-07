# Stage 2 plan: raster editor

> **Current source snapshot:** see [STATUS_REFRESH_2026-12-07.md](STATUS_REFRESH_2026-12-07.md). This historical document contains earlier snapshots; use the linked status for main HEAD `0380b1e` and current CI.

**Status snapshot:** 2026-12-07, `main` at `35b496617896c6a1d8fcb6755a3f262c9444a88a` (PR #114). [Actions run #258](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47834449223) is red: a Rust test type mismatch and an Android Compose padding compile error were found. PRs #116 and #117 carry the respective fixes; full validation on the updated source is pending.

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
| 2.5 Surface and presenter | **CPU path implemented; GPU pending** | Android `SurfaceView`, serialized/coalesced redraw, reusable direct frame buffer and Bitmap presenter. Production navigation/first-frame/PixelCopy/display-capture test passed in PR #108 Actions #242; physical Android 15 acceptance remains pending. No `wgpu` backend yet. Gate G1 is still required. |
| 2.6 Input and gestures | **Core implemented; device verification pending** | Stylus/eraser priority, finger-draw toggle, one-finger pan, two-finger pan/zoom/rotation, MotionEvent history batching and ordered background JNI command queue. Live strokes are cancelled before replacement (PR #109); new-editor input is gated until the initial layer is ready (PR #110). Physical stylus axes/ranges and latency have not been measured. |
| 2.7 Editor UI | **Partial** | Compact top bar, Brush/Eraser rail, brush size/hardness/opacity/flow controls, layer management and undo/redo are implemented. PRs #120/#122/#124/#127 add functional Rust-backed layer locking with ordered input commands. PR #129 adds a wide-screen (≥560 dp) right dock for layers and colour selection (wheel, hex value, fixed swatches); narrow phones retain the panel workflow. Full brush catalogue, stabilization/pressure curves, additional tools and mobile floating-panel adaptation remain future work. |
| 2.8 Memory budget and spill | **In progress** | The Engine has a shared 512 MiB budget for unique RGBA8 tile payloads and a separate shared 128 MiB budget for active-stroke tile reservations across JNI raster documents. Each stroke retains a 64 MiB local cap; history remains 256 MiB per session. RAII leases release shared reservations on commit/cancel/failure/session drop. Remaining: process-wide auxiliary allocation accounting, render/presentation budgets, deterministic pressure policy, tile eviction/spill and crash-safe tile recovery. |
| 2.9 Basic save/reopen | **Not started** | No native document serialization or `.rpx` save/open implementation is present yet. |
| 2.10 Acceptance and measurements | **Not complete** | Debug R/C/S frame timing and source-level editor optimizations are present, but there is no verified physical-device FPS/stylus-latency baseline yet. See `docs/PERF.md`. |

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
- `DrawingSession::memory_usage()` reports document tiles, history snapshots, detached active-stroke snapshots, active-stroke coverage and render workspace, plus shared Engine tile-payload and active-stroke reservation usage/limits. Categories overlap or aggregate across sessions by design; these values are not RSS.
- Tile payload ownership uses a shared `Arc<TileAllocation>` lease and one Engine-wide 512 MiB budget, so shared snapshots are charged once and released when the final owner drops the tile. This change adds a second RAII-based Engine-wide 128 MiB reservation budget for active stroke coverage/preview tile reservations, while retaining the per-stroke 64 MiB cap. This is not a process RSS limit: it does not include all hash/allocator overhead, history metadata, the RenderWorkspace vectors, Kotlin frame Bitmap/direct buffer or other native allocations. Stage 2.8 still needs an explicit overall auxiliary-memory pressure policy and, only after that, on-disk tile spill/recovery with atomic writes and tested cleanup.


### High-precision stroke commit

`core-brush::StrokeState` snapshots brush settings when a stroke begins. It retains a sparse u16 coverage tile for every affected tile and also updates the visible RGBA8 preview. At stroke end it restores the pre-stroke store and applies the u16 coverage once. Stroke cancel restores the original COW snapshot and discards the buffer.

A dense u16 coverage plane is 128 KiB per tile; sparse tiles retain only touched-pixel coverage until the dense threshold is reached. `StrokeBuffer` applies a **64 MiB local reservation budget per active stroke** for coverage plus possible RGBA8 copy-on-write preview tiles. JNI-created raster sessions also share an **Engine-wide 128 MiB active-stroke reservation cap**; each touched tile acquires an atomic RAII lease which is released on commit, cancel, error or session drop. The Engine separately caps unique live RGBA8 tile payloads at **512 MiB** across all documents and shared snapshots. Undo/redo history has its independent **256 MiB per-session** budget. These are separate scoped reservations, not a total RSS guarantee: allocator/map overhead, history metadata, render workspaces, JNI buffers and Android Bitmaps remain outside these caps.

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


### Engine-wide active-stroke reservations

JNI-created raster DrawingSessions receive the same process-lifetime StrokeMemoryBudget from the native FFI layer. The default cap is **128 MiB** across all such sessions; the existing **64 MiB per-stroke** limit remains in force. A stroke reserves one conservative coverage-plus-preview amount for each newly touched tile. Reservations are obtained atomically and held by RAII leases until the stroke is committed, cancelled, rolled back after an error or dropped with its session. A rejected aggregate reservation is surfaced as the existing typed ResourceLimit exception, and the active stroke's touched-tile preview rollback remains in place.

Rust regression tests verify that a second independent store is rejected when the first has consumed the shared allowance, that cancellation and commit release the allowance, and that two concurrent attempts cannot overbook a one-tile budget. This caps only the temporary stroke reservation category; it does not solve total process-memory budgeting or tile spill.

## Follow-up — PRs #108–#114 (2026-12-07)

- PR #108 repairs the production PixelCopy instrumentation path; Actions #242 passed the 14-test emulator suite (0 failures, 0 skipped). Device-level verification is still required.
- PR #109 cancels an unfinished live preview before a replacement stroke begins.
- PR #110 gates input until the first document layer is ready.
- PR #111 implements layer rename/reorder, stable-ID preservation and removal of the arbitrary 256-layer count cap using fallible collection reservation.
- PR #112 implements an additional 128 MiB Engine-wide active-stroke reservation category; 64 MiB per stroke, 512 MiB tile payload and 256 MiB history remain separate limits.
- PRs #113/#114 provide a compact Brush/Eraser tool rail and touch-target refinements. PR #116 is refining the editor top bar.

Current-main Actions #258 is red due a Rust test argument mismatch and invalid Compose padding parameters; fixes are in PR #117 and #116 respectively. The current tree must be revalidated after those changes merge. Do not conflate these compile failures with the separate PixelCopy result from #242.
