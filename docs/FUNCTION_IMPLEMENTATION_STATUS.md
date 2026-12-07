# Wolf Paint DZ — function implementation status

**Audit date:** 2026-12-07  
**Audited base:** `main` at `ba3af7f91f43b3aacb220d2801040cc1d01ab464` (PR #97 merge)  
**Latest CI at audit time:** [Actions run #221](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/47828244587), associated with the audited commit; final Android emulator result pending at the time of this update.  
**Detailed function wish-list:** [WOLF_PAINT_DZP_FUNCTION_CATALOG.md](WOLF_PAINT_DZP_FUNCTION_CATALOG.md)

This is an implementation audit, not a claim that the full product specification has been completed. Status is based on the Rust/Kotlin source, tests, merged PRs and Actions results available at the audited commit. A planned screen, enum, document-mode flag, catalogue entry or roadmap item does not count as a working feature.

## Status key

- **Implemented** — real code exists and has targeted tests or CI evidence.
- **Partial** — a usable subset exists; important behaviours or acceptance checks remain.
- **Not implemented** — no working end-to-end path is present in the audited source.
- **Pending device validation** — code and emulator evidence exist, but physical-device acceptance remains open.

## Architecture and offline operation

| Area | Status | Verified scope / limitation |
|---|---|---|
| Android application shell | Implemented | Kotlin, Jetpack Compose, Android lifecycle and SAF-oriented architecture; minSdk 26. |
| Native graphics engine | Implemented | Rust workspace behind JNI; opaque document handles and typed native errors. |
| Offline policy | Implemented in CI | Debug/release merged manifests and APK permission checks reject `android.permission.INTERNET`; dependency and supply-chain checks run in CI. This is a build-time verification, not proof that every future dependency remains harmless without re-running CI. |
| GPU rendering | Not implemented | CPU renderer is the reference. No production `wgpu` presenter is enabled. |
| Render surface | Implemented; pending device validation | Rust renders into caller-owned direct memory; Android presents through a reusable `SurfaceView`/Bitmap path. PRs #89–#92 add first-frame and PixelCopy regression coverage and address the initial lifecycle/screen-coordinate failures. |

## Raster drawing

| Area | Status | Verified scope / limitation |
|---|---|---|
| Raster document and tiles | Implemented | Sparse 256 × 256 RGBA8 premultiplied tiles; transparent regions do not allocate tile payloads. |
| Canvas viewport | Implemented | Rust-owned pan, zoom, rotation and visible-tile windowing. |
| Basic brush | Implemented | Round brush with size, hardness, opacity, flow, dab spacing and pressure interpolation/resampling. |
| Eraser | Implemented | Uses the same raster stroke pipeline with erase behaviour. |
| Stroke precision | Implemented | Sparse/dense high-precision u16 coverage with live RGBA8 preview and commit-on-release; stroke cancellation restores the COW snapshot. |
| Undo/redo | Implemented | Tile-level snapshots and bounded history (256 MiB per session). |
| Raster layers | Partial | Add/remove, active layer, visibility and opacity work. Rename, duplicate, reorder, lock, merge, clipping, masks and advanced blend modes are not yet implemented. |
| Colour selection | Partial | RGB sliders and a small fixed swatch palette exist. A colour wheel, HSB controls, user palettes and history of recent colours are not implemented. |
| Input | Partial | Stylus/eraser priority, finger draw toggle, batched MotionEvent samples and two-finger pan/zoom/rotation exist. Physical stylus pressure/tilt/button ranges and latency have not been measured; configurable pressure curves and palm rejection are not complete. |
| Editor UI | Partial | Current real controls include brush, eraser, finger draw/pan, size, hardness, opacity, flow, RGB colour, fixed swatches, basic layer controls and undo/redo. The screenshots in [EDITOR_UI_REFERENCE.md](EDITOR_UI_REFERENCE.md) are targets for future UX, not evidence that every displayed tool exists. |

### Memory limits

The audited Rust engine has a shared **512 MiB Engine-wide budget for unique live RGBA8 tile payload allocations** across documents and shared COW snapshots. Active-stroke coverage has a separate 64 MiB reservation budget; undo history has a separate 256 MiB per-session budget. These are scoped budgets, not a process-RSS cap. They do not fully cover auxiliary allocations, allocator overhead, all render/presentation buffers or every temporary object. Tile spill/eviction and crash-safe tile recovery are not implemented.

## Vector editing and exchange

| Area | Status | Verified scope / limitation |
|---|---|---|
| Vector document mode | Partial | A document mode flag/metadata exists; it is not a vector editor. |
| Editable vector object graph | Not implemented | No complete scene graph for paths, nodes, shapes, groups or editable text. |
| SVG import/export | Not implemented | No end-to-end editable SVG import/export path. |
| Raster/vector conversion | Not implemented | No supported layer/object conversion workflow. |

## Persistence, files and gallery

| Area | Status | Verified scope / limitation |
|---|---|---|
| In-memory gallery | Implemented | Lists documents currently open in the Rust engine; raster thumbnails are generated on demand. |
| Native `.rpx` projects | Not implemented | No project archive save/open or format migration path. |
| Autosave and crash recovery | Not implemented | No persistent working copy, journal, recovery prompt or verified restoration flow. |
| Room/DataStore integration | Not implemented for project persistence | Current gallery/document state is in memory; persistent project index and settings storage still need implementation. |
| PNG/JPEG/WebP/SVG export | Not implemented | No verified end-to-end export flow in the audited source. |
| SAF import/export | Not implemented as a document pipeline | A complete streaming file-descriptor route into Rust is still required. |

## Tools, assets and advanced editing

| Area | Status | Verified scope / limitation |
|---|---|---|
| Selection masks | Not implemented | No functional rectangle/ellipse/lasso/magic-wand mask pipeline. |
| Shapes, fill, gradient, smudge, blur, eyedropper, text | Not implemented as working editor tools | These must be connected to actual Rust operations before appearing as available tools. |
| Advanced brush library | Not implemented | No multi-tip local library, user brush management or brush-texture pipeline. |
| ibis Paint X QR import | Not implemented | No verified parser built from real ibis Paint brush QR samples. |
| Photoshop ABR import | Not implemented | No validated ABR parser-to-engine end-to-end import. |
| Filters | Not implemented | No production filter pipeline or validated 60-filter catalogue. |
| Materials, manga tones and comic panels | Not implemented | No local material catalogue or functional comic-panel tools. |
| Local fonts and text editing | Not implemented | No text objects, font import or rasterized text pipeline. |

## Workflow and productivity

| Area | Status | Verified scope / limitation |
|---|---|---|
| Fixed quick controls | Partial | Existing editor exposes basic controls, but a configurable quick-action dock is not implemented. |
| Customizable HUD | Not implemented | No panel drag/drop, docking, profiles, per-mode layouts or persisted layout editor. |
| Physical keyboard shortcuts | Not implemented | No centralized command registry or configurable shortcut screen. |
| User-configurable gestures | Not implemented | Basic canvas gestures exist; configurable action mapping and conflict handling do not. |
| Animation | Not implemented | No frame model, timeline, onion skin or playback. |
| Timelapse | Not implemented | No event/history recording, recording-layer participation property, layer-filtered playback or MP4/GIF export. |

## Next implementation order

1. Complete memory-pressure policy and safe handling for auxiliary memory; add measured large-canvas benchmarks.
2. Implement durable local save/reopen and the versioned `.rpx` format, then autosave/recovery and persistent gallery metadata.
3. Complete the raster editor incrementally: brush library, layer reorder/locking, selection masks, additional tools and blend modes.
4. Build the editable vector scene graph and SVG import/export separately from the raster model.
5. Add brush import only after obtaining and testing genuine ibis Paint QR samples and real ABR fixtures.
6. Implement the shared command system, configurable HUD/keyboard/gestures, then animation and layer-filtered timelapse.

Do not mark a row **Implemented** until the feature is connected to real engine behaviour and has a meaningful test. Update this audit whenever code and acceptance evidence change.


## Verification note — main commit 4668411

Actions run #210 passed bootstrap, supply-chain checks, Rust host tests/Android target checks, debug/release APK construction, merged-manifest/APK offline checks, 16 KB native alignment, JNI export validation and R8 rules. Its production PixelCopy instrumentation failed at the SurfaceView buffer workspace corner because API 34 read back `#848284` instead of the nominal `#808080`. PR #95 added a tightly scoped colour-management tolerance to the PixelCopy readback assertion; it did not relax Rust/JNI renderer pixel tests. Actions run #217 on commit `4668411c706c48eef042ebee83e6c95cb2456819` is the follow-up run and was still active when this audit snapshot was refreshed. The CI emulator result and physical Android 15 acceptance must remain separate claims.


## Verification note — main commit ba3af7f

Actions run #210 passed bootstrap, supply-chain checks, Rust host tests/Android target checks, debug/release APK construction, merged-manifest/APK offline checks, 16 KB native alignment, JNI export validation and R8 rules. Its production PixelCopy instrumentation failed because API 34 returned `#848284` for a nominal `#808080` neutral workspace pixel. PR #95/#96 scope a small colour-management tolerance to the PixelCopy readback assertion only; native Rust/JNI renderer pixel tests remain exact. Actions run #221 on commit `ba3af7f91f43b3aacb220d2801040cc1d01ab464` is the current follow-up CI run and was still in progress when this audit snapshot was refreshed. The CI emulator result and physical Android 15 acceptance must remain separate claims.
