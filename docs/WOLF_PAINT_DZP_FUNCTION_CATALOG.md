# Wolf Paint DZP — complete function catalogue and roadmap

**Project:** DZP — Dzek Wolf Paint  
**Repository:** [WolfCody/Wolf-Paint-DZ](https://github.com/WolfCody/Wolf-Paint-DZ)  
**Source:** 13-page function catalogue PDF supplied by the project owner on 2026-12-07  
**Owner's mark:** 🐾

This repository document preserves the source PDF's scope, terminology, implementation-status distinctions and priority roadmap in searchable Markdown. The uploaded PDF itself is not embedded in this commit; this file is a text reference derived from it.

## Current foundation

The source catalogue describes a working baseline built with Kotlin, Jetpack Compose and Rust JNI:

- Sparse 256 × 256 RGBA8 premultiplied raster tiles; 512 × 512 remains experimental.
- Round brush and eraser with u16 coverage accumulation.
- Basic raster layers, undo/redo with a 256 MiB history budget.
- CPU compositor presented through Android SurfaceView.
- In-memory document gallery and thumbnails.

Architecture boundary: Kotlin owns Android UI, SurfaceView, SAF, Room and DataStore. Rust owns graphics, tile storage, stroke geometry, filters and project serialization. The app is required to remain offline and must not request `android.permission.INTERNET`.

## Functional catalogue

| Area | Scope recorded in the source | Status recorded in source |
|---|---|---|
| Document model and tiles | Sparse 256 × 256 RGBA8; optional 512 × 512; canvas up to 32768 px including 8000 × 8000; lazy loading, memory accounting, disk spill and seamless tile edges | Partial: sparse 256 × 256 and lazy allocation work; full memory budget and disk spill planned |
| Brushes and dynamics | Pencil, pen, special pen, marker, airbrush, watercolor, oil, charcoal, crayons, textured/stamp/pixel/ink brushes and textured erasers; spacing, angle, scatter, size/angle randomness, taper, stabilization and grain | Partial: round brush, eraser and live RGBA8 preview work |
| Brush import | Photoshop .abr via SAF; ibis Paint X QR-code import; common Brush/BrushMapper model; incompatibility report; searchable categorized local library and test canvas | Not implemented |
| Stylus and touch | Ordered batched MotionEvent samples; stylus/eraser/finger distinction; button mapping; historical points; configurable pressure curve; tilt/orientation; palm rejection using ACTION_CANCEL and FLAG_CANCELED | Partial: ordered batches and pressure interpolation work; advanced axes/buttons/palm rejection planned |
| Raster tools and comics | Smudge, blur, eyedropper, fill, gradient, previewable geometry; stamp and local TTF/OTF text; transform/free transform; manga tones, patterns, frames and panel splitting | Not implemented beyond the basic brush, eraser and navigation |
| Layers, masks and blending | Add/remove, visibility, opacity; rename, duplicate, reorder, lock; clipping masks, merge, flip/rotate, image import; 20+ blend modes and non-destructive adjustment layers | Partial: basic lifecycle, visibility and opacity work; advanced layer features and blend modes planned |
| Selection and guides | Rectangle/ellipse/freeform/polygon lasso, magic wand, color selection, boolean mask operations, inversion, feather/smoothing, copy/paste/transform; line/circle/ellipse/concentric/radial/symmetry/perspective rulers | Not implemented |
| Filters and local upscaling | Catalogue of 60+ filters across color/tone, levels/curves, gradient maps, cross-tile blurs, sharpening/edges/relief, artistic/procedural effects and geometric deformation; nearest, bilinear, bicubic and Lanczos scaling | Not implemented |
| Vector and SVG | Editable stable-ID object tree for paths, Bézier curves/nodes, primitive shapes, text and groups; gradients, strokes, masks, boolean operations, SVG import/export preserving unknown nodes, rasterization and tracing | Partial: a vector-document mode flag exists; editable scene graph is planned |
| Rendering and GPU | CPU premultiplied RGBA8 compositor; optional wgpu over ANativeWindow/Vulkan with real-adapter verification and ±1-channel parity; correct SurfaceHolder resource recreation | Partial: CPU compositor and SurfaceView work; wgpu presenter not connected |
| .rpx, autosave and gallery | ZIP .rpx with manifest, preview, binary tiles, vector JSON, resources, animation frames and CRC32; safe paths/size limits; atomic working copy and change journal; delayed/periodic autosave; crash recovery; Room, DataStore, SAF, 30-day trash, search/folders/sort; PNG/JPEG/WebP/SVG export | Partial: in-memory gallery/thumbnails work; local save, .rpx, Room/SAF and exports planned |
| Animation and timelapse | Frame list/timeline, FPS/duration/onion skin, duplicate/delete; GIF/MP4 without watermark; per-layer "Participates in recording" switch; isolated compositing without changing layer visibility; pause trimming and file-size estimate | Not implemented |
| HUD, shortcuts and gestures | Existing brush/layer panels and two-finger pan/zoom/rotate; editable dockable/floating/collapsible HUD, presets and profiles; keyboard command bus; customizable quick actions and multitouch gestures | Partial: basic panels and gestures work; HUD editor and keyboard dispatcher planned |

## Offline dependencies and Android constraints

The source catalogue sets three boundaries for future dependencies:

1. Strict offline behavior with no hidden network calls.
2. License compatibility with `deny.toml`, principally MIT, Apache-2.0, BSD-3-Clause and Unicode-3.0.
3. Android 15+ 16 KB native LOAD-segment alignment.

Its suggested implementation building blocks are:
- Photoshop .abr import: `brushkit-abr` with deferred decoding, after auditing all transitive dependencies and licenses via `cargo deny`.
- ibis Paint X QR decoding: pure Java `com.google.zxing:core:3.5.3`; diagnose real IPBZ payloads before assuming undocumented binary details.
- SVG import/rasterization: `usvg`, `resvg` and `tiny-skia`, while retaining the editable scene graph in the project's own vector model.
- .rpx ZIP streaming: `zip` with bounded memory; enforce path traversal, decompressed-size and CRC32 checks in project I/O.
- GIF: `gif`; MP4: Android MediaCodec + MediaMuxer with explicit presentation timestamps.
- wgpu: optional future presenter, only after CPU/GPU image parity and 16 KB native alignment are verified.

The catalogue notes NDK r28 as the 16 KB-aligned baseline and specifies explicit linker flags for older NDKs, with `llvm-readelf` and `zipalign` verification.

## Six recommended additions

1. **Render/input diagnostics overlay:** actual renderer backend (CPU/GLES/wgpu AdapterInfo), memory page size, tile-cache footprint and raw MotionEvent fields.
2. **Stylus button mapper:** automatic detection and remapping to eraser, eyedropper, hand or undo.
3. **Thermal-aware background throttling:** reduce autosave, preview or timelapse work when Android ThermalStatus rises.
4. **Reference View:** floating reference image above the canvas with eyedropper sampling and no extra paint layer.
5. **Recent colors and sRGB/Linear switch:** fast color history; sRGB remains the default until linear blending is implemented and validated.
6. **Stronger CI regression gate:** strict Clippy, Android Lint, fixed cargo-deny policy and periodic CPU-vs-wgpu parity tests.

## Priority roadmap

1. Stabilize CI and keep Rust/JNI/R8 signatures and expected methods synchronized.
2. Complete memory accounting and disk spill for inactive tiles; measure 8000 × 8000 canvases under real strokes.
3. Implement .rpx, atomic working copy, journal, autosave, crash recovery, Room and SAF.
4. Complete the raster editor: blend modes, full layer operations, selection masks, brush library, 60+ filters and PNG/JPEG/WebP export.
5. Add .abr/ibis brush import, editable HUD, keyboard shortcuts and unified EditorCommand routing.
6. Add frame animation and layer-selective GIF/MP4 timelapse.
7. Add editable vector scene graph and optional wgpu renderer after CPU parity is demonstrated.

## Status snapshot caveat

The original PDF includes a historical GitHub Actions snapshot with failures #175–#180. It predates PR #81 and the green main run #184 on 2026-12-07. Historical CI data remains part of the source document; current repository status is tracked in [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md) and [CI.md](CI.md).

🐾
