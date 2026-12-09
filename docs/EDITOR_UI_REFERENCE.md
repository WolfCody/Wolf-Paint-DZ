# DZP editor workspace — visual reference and acceptance criteria

> **Current source snapshot:** see [STATUS_REFRESH_2026-12-07.md](STATUS_REFRESH_2026-12-07.md). This historical document contains earlier snapshots; use the linked status for main HEAD `0380b1e` and current CI.

**Status:** reference contract; the dedicated editor-frame JNI renderer is merged. This follow-up adds the bottom tool selector and debug-only FPS HUD. Android instrumentation and physical-device acceptance are required.  
**Primary reference:** the two screenshots supplied by the project owner on 2026-12-07.

## Owner-supplied visual references

The following files are kept in this repository so the layout target is available to contributors and remains versioned with the editor documentation. The first upload was supplied as WebP (the user referred to it as PNG). The second upload carried a `.jpg` filename but its bytes are WebP-encoded. Both are preserved as optimized WebP reference assets.

### Main drawing workspace

![Owner-supplied mobile drawing workspace reference](assets/editor-workspace-reference.webp)

Use this image as the primary functional reference for the editor's mobile workspace: compact tool access, floating panels, layer controls, colour selection, brush stabilisation, size/opacity controls and a persistent canvas area. It is a UX reference, not a requirement to copy third-party branding or proprietary artwork.

### Brush library and import reference

![Owner-supplied brush library reference](assets/brush-library-reference.webp)

Use this supplementary image when designing a local brush catalogue, brush previews, parameter controls and future import flows. It does not imply that ibis Paint QR or Photoshop ABR import is already implemented.

## Product intent

The editor should feel like a practical mobile drawing workspace, not a black fullscreen page with controls detached from the document. Use the first supplied screenshot as the layout reference and the second supplied screenshot as the regression example.

The target is inspired by the separation of workspace, document canvas and tool controls in ibis Paint X. DZP is its own editor: reproduce the useful interaction model, not ibisPaint artwork, branding, assets or proprietary code.

## Canvas and workspace contract

- Default new raster document remains **2048 × 2048 px**, a square canvas. This is already the default in `NewDocumentDialog.kt`; dimension presets remain user-selectable.
- The visible document page is white by default: **`#FFFFFF`**.
- The workspace outside the document bounds is neutral gray: **`#808080`** (RGB 128, 128, 128).
- The white document backing is a **display/compositing background**, not a dense white raster layer and not pre-filled pixels. It must not allocate tiles across the canvas or be included in the future transparent-image export path.
- Paint layers remain transparent and sparse. Transparent strokes are previewed over the white page. Pan, zoom and rotation move the page and its contents together.
- The canvas is fitted and centred the first time the editor viewport is prepared. Later surface resizes must preserve the user's current pan, zoom and rotation.
- The workspace colour and document background are separate concepts. Future settings may let users change either independently; the initial target is the fixed default above.

## Visual language and eye comfort

The editor chrome uses a calm, low-glare blue-grey graphite palette. This is separate from the canvas contract above: the document remains white and the canvas workspace remains neutral `#808080`.

- Main chrome surfaces: deep slate-blue graphite, not pure black.
- Panels and tool buttons: slightly lighter blue-grey surfaces with quiet borders and rounded corners.
- Selection and active controls: desaturated steel-blue; avoid high-saturation neon blue, red outlines and large glowing areas.
- Primary text: soft cool off-white; secondary labels: muted blue-grey. Do not use pure-white text for every secondary value.
- Red is reserved for error states and the wolf artwork's eyes, not normal selected controls.
- Keep control density compact while preserving 44–48 dp touch targets. Prefer stable contrast over decorative gradients or flashing animations.

The launcher identity is an original stylized charcoal wolf with the owner's red-eye motif and restrained blue rim lighting. It avoids lettering inside the launcher glyph so it remains legible at small sizes.

## Editor layout

1. **Top action row:** back, undo and redo; the document title; the current brush-colour indicator opening brush settings; finger draw/pan mode; and Layers. The app is offline; the bar must not claim autosave or saved-to-disk state while document persistence is absent.
2. **Central viewport:** takes the remaining height. It shows the full page where possible, with visible gray space around it. It must remain the dominant area and receive stylus/touch input.
3. **Brush controls:** the active Pure Rust phone layout uses a persistent, edge-anchored vertical Size/Opacity rail with touch-sized sliders and a live brush preview while dragging. The older horizontal-shelf description is retained only as the original workspace concept.
4. **Top-right painting strip:** the current Pure Rust phone layout exposes five dedicated actions: Brush (opens the Library/Adjust Brush Studio), Smudge, Eraser, Layers and Color. The Brush Studio keeps category navigation and brush selection separate from brush dynamics. Unimplemented selection/transform tools are not advertised. The left Size/Opacity rail and top-right tool strip deliberately leave the lower canvas open.
5. Controls must remain touch-sized and adapt to portrait/landscape, display density, edge-to-edge insets and narrow devices. Avoid a fixed canvas screen-size assumption.

The initial UI does not claim that selection, rulers, shapes, import, export, filters or a full ibisPaint tool palette are implemented. The tool selector currently exposes Brush, Eraser, Draw with finger and Pan canvas only. Add visible controls only when they have real behavior.

## Input and viewport behavior

- Stylus/eraser input has priority over finger contacts.
- Finger drawing remains enabled by default; the existing toggle switches one-finger input between drawing and navigation.
- Two fingers navigate the viewport (pan, zoom and rotate).
- Drawing coordinates must continue to be converted through the Rust viewport. Do not add a second Kotlin-side transform or move pixel/document ownership into Compose.
- Brush sliders and panels must not intercept stylus input intended for the canvas.

## Architecture constraints

- Rust remains the sole owner of document pixels, raster layers, brush rasterization, history and viewport transforms.
- Kotlin/Compose owns editor layout and Android lifecycle only.
- The editor-only white/gray backing is applied after transparent layer compositing through a dedicated Rust/JNI `renderEditorFrameToBuffer` path. The generic `renderToBuffer` remains transparent. The page backing is not stored in document tiles and is not included in export-oriented output.
- Keep the CPU renderer as the reference implementation. Do not introduce a GPU backend or a Kotlin drawing engine as part of this UI task.
- Keep the app offline; no network permission, cloud, analytics, ads or runtime network dependency.

## Ibis Paint X reference research

The official ibisPaint site documents the canvas-screen background as a way to make the boundary between the artwork and the surrounding workspace easier to see. It also documents a separate canvas background colour setting. These are distinct from the transparent drawing layers.

- [ibisPaint official new-feature notes — canvas screen background colour](https://ibispaint.com/newFeature.jsp?lang=en)
- [ibisPaint official new-feature notes — canvas background colour](https://ibispaint.com/newFeature.jsp)
- [ibisPaint official tutorials — introduction, toolbar and layers](https://ibispaint.com/lecture/index.jsp?lang=en&no=0)
- [Example editor workspace published on ibisPaint](https://ibispaint.com/art/384626914/)

These references support the general workspace/page separation and tool organization. The exact colours and layout priority in this document come from the project owner's screenshots.

## Acceptance checklist

- [ ] On opening a new blank 2048 × 2048 raster document, the page is visibly white and the surrounding workspace is `#808080`; no full-screen black frame is shown.
- [ ] The page is centred and fitted initially in both portrait and landscape.
- [ ] The white page stays attached to the viewport during pan, pinch zoom and rotation.
- [ ] A transparent or partially transparent brush stroke is visible over white without changing the source alpha semantics of the raster layer.
- [ ] The background presentation allocates no canvas-sized white tile set.
- [ ] The generic compositor and JNI `renderToBuffer` still return transparent pixels; the separate editor-frame path returns opaque page/workspace pixels.
- [ ] Brush size and opacity values are readable and directly adjustable from the bottom controls.
- [ ] The top bar displays the open document's name from the Rust engine, with a safe fallback if the handle is unavailable.
- [ ] The top-bar brush swatch matches the current BrushState colour and opens the existing brush settings panel.
- [ ] Undo/redo, brush/eraser, colour/settings, layers and back controls all perform their advertised actions.
- [ ] Android instrumentation or physical-device testing confirms stylus input reaches the canvas and is not blocked by the surrounding UI.
- [ ] An Android instrumentation test captures the `SurfaceView` buffer with `PixelCopy` and the final display with `UiAutomation` after a posted Rust frame; both must show a `#808080` workspace pixel and a `#FFFFFF` page pixel.
- [ ] Verify on the project owner's Android device; emulator or host Rust tests alone do not prove physical-device rendering or input behavior.
