# DZP — Dzek Wolf Paint

DZP is an offline Android raster-painting application. The only Android application build is the Pure Rust frontend in `crates/dzp-ui-egui`, using egui/eframe, Winit, the framework-provided `android.app.NativeActivity` and the Glow OpenGL ES renderer.

The current source tree contains **zero Java and zero Kotlin files**. The APK launcher is the system `android.app.NativeActivity`; the project does not declare Java sources or a custom Activity subclass. The Winit Android backend is vendored at the pinned upstream version with a narrow Rust patch that forwards NDK MotionEvent metadata and requests redraws for content-rectangle/inset changes. The APK validation gate rejects DEX files such as `classes.dex`.

The Rust application is connected directly to the shared raster/session engine and includes app-private RPX projects, crash-recovery autosaves, a multi-document gallery, a phone-first top-right five-tool strip (Brush/Smudge/Eraser/Layers/Color), a two-view Brush Studio, layer controls, dirty-rectangle CPU/GLES presentation, image import/transform/transactional Apply, and MediaStore export. Photo import uses Android MediaStore. The folder browser remains available for RPX and accessible images.

See [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) for the migration architecture and acceptance gates, and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md) for the feature-by-feature port matrix. [docs/PURE_RUST_RETIREMENT_AUDIT.md](docs/PURE_RUST_RETIREMENT_AUDIT.md) records the zero-source inventory and remaining verification.

## Pure Rust status

| Area | Current implementation |
|---|---|
| Android entry | Framework `android.app.NativeActivity`; egui/eframe, Winit, Glow; idle `ControlFlow::Wait` |
| Source contract | 0 `.java`, 0 `.kt`, no Gradle application, no custom Activity source |
| Raster engine | Shared `core-model`, `core-raster`, `core-brush`, `core-history`, `core-render` and `core-session`; no duplicate UI pixel model |
| Canvas/presentation | Brush, eraser, contiguous fill, line, rectangle and ellipse outlines, Undo/Redo, viewport navigation and Fit view; retained GLES texture and CPU compositor update accumulated dirty rectangles |
| Gallery | App-private RPX projects, multi-document sessions, create/list/select/close, thumbnails and texture cache |
| Layers | Runtime-backed add/remove/select/rename/reorder/visibility/opacity/lock/duplicate; Merge Down with Undo/Redo restores layer presentation metadata |
| Brushes | 104 built-in recipes in eight categories, nine procedural tip families, split Library/Adjust studio, editable pressure curves, opt-in tilt shaping and production Smudge colour sampling |
| Image import | MediaStore gallery, bounded background staging, Android BitmapFactory called from Rust JNI, transform preview and transactional Apply to a new raster layer |
| Export | PNG/JPEG/lossless WebP to `Pictures/WolfPaint`; RPX and SVG to `Download/WolfPaint`, streamed through MediaStore with pending-row cleanup |
| Input | NDK MotionEvent data forwarded by the patched Winit input loop: pointer IDs, tool type, pressure, tilt, orientation, buttons and historical samples |
| Insets/focus | Winit redraws on NativeActivity content-rect/inset changes; egui uses `AndroidApp::content_rect()`; focus loss cancels active input |
| Persistence | Versioned RPX v1 ZIP32 archive, manifest/tile CRC validation, atomic save/open, autosave checkpoints and append-only `DZPWAL01` recovery journal |

### Photos, references and vector editing

- Choose **Layers → Add photo** or use the image button. **Allow photos** requests Android photo access. On Android 14+ you can authorize selected photos. **Refresh** reloads the newest accessible images. The 18-item pages use local MediaStore thumbnails on Android 10+. **Files** switches to the folder browser. Cloud-only photos may need a local copy.
- Preview a photo, then choose **Apply** to create a raster layer. Images over the 64 MiB decoded budget are sampled down in powers of two. Source files are unchanged. The source limit is 256 MiB and the longest supported side is 32768 pixels.
- **Reference** in Layers, Tools or the vector toolbar opens a movable, collapsible photo with a size slider. One reference is shared between editors for the current session only. It never becomes part of the drawing or export.
- **Layers** in the vector toolbar opens the editable stack. Add and select layers, move them up or down, toggle visibility and locking, rename them or apply opacity, and delete an unlocked layer after confirmation. Every new shape is placed on the selected layer; hidden or locked layers cannot be drawn into. Layer edits participate in Undo/Redo, and DZV/SVG/PNG preserve the appropriate layer properties.
- **Select** a shape to move it, scale by 10% or rotate by 15 degrees around its center. Each operation has its own Undo step. **Save** preserves the DZV project. **SVG** writes committed paths, shapes, transforms and style attributes without rasterizing them. Unsupported text or opaque XML aborts export. Renderers may differ in edge antialiasing. **PNG** exports transparent pixels.

### Android storage constraints

The built-in browser is not a replacement for unrestricted filesystem access. Android scoped storage may hide files created by other applications in Downloads/Documents. `READ_MEDIA_IMAGES` and `READ_MEDIA_VISUAL_USER_SELECTED` grant image access, not arbitrary RPX/document access. The browser reports inaccessible folders instead of silently presenting them as empty. DZP-created exports are published through MediaStore.

Direct public-folder export uses MediaStore on Android 10+ (API 29+). App-private project save/open remains available independently. The application does not request `MANAGE_EXTERNAL_STORAGE` or `android.permission.INTERNET`.

### Drawing tools

Open the top tool menu to choose **Fill**, **Line**, **Rectangle** or **Ellipse**. The menu shows the selected mode. Tap **Freehand** to return to the brush. **Fit view** recentres the canvas, clears rotation and fits the whole document without modifying pixels.

- Fill a closed area by tapping the active visible, unlocked layer. The fill follows four-connected pixels of exactly the same premultiplied RGBA value. It uses the current color and opacity. Gaps or antialiasing can affect the boundary. The fill stops at 8,388,608 pixels or 131,072 pending seeds and discards any unfinished work.
- Drag an outline to preview its geometry, then release to paint it with the brush. The preview shows the path and nominal width. Textured tips can change the final appearance. Use a second contact to cancel and navigate.
- In the brush adjustment panel, drag the three pressure handles or choose Soft, Linear, Firm or Constant. Linear restores the default response. Constant applies full pressure at every input level.

### Still awaiting acceptance

- Exact-main commit `9604cd8ec302c1145e2155900115e60d336c662e` passed formatting, workspace tests, strict Clippy, ARM64 Android compilation, offline/dependency policy, zero-Java source checks, APK DEX/manifest checks and 16 KiB packaging in [run #48298938034](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48298938034). Every subsequent code change must pass the same exact-head workflow.
- Physical Android 15 verification is still required for permission behavior, MediaStore publication, orientation/IME insets, stylus pressure/tilt/buttons, palm handling and sustained drawing.
- R/C/S phase timing HUD and complete render/presentation memory diagnostics remain incomplete.
- Merge Down is implemented with Undo/Redo. Selection/clipping masks and advanced blend modes, custom texture-tip import and ibisPaint `.ipcfg` import are not implemented.

## Build source of truth

`.github/workflows/pure-rust-android.yml` is the single Android build workflow. It produces one ARM64 APK; it does not produce a second distributable ABI or a Gradle APK. JDK 17 remains installed in CI for `keytool` signing utilities, not for compiling application Java source.

The workflow checks Rust formatting/tests/Clippy, `cargo xtask check-project`, `cargo xtask check-offline`, ARM64 Android compilation, cargo-deny, manifest policy and APK structure. The release APK is size-optimized and symbol-stripped, limited to 48 MiB, packaged for 16 KiB pages and checked for ARM64-only native libraries, ELF PT_LOAD alignment and ZIP alignment. The APK checker rejects any DEX entry.

The migration branch has not yet completed an exact-head green CI run or physical Android 15 acceptance. Zero Java/Kotlin source files is established by the repository tree; release acceptance remains gated on the checks above.

## Raster engine invariants

- Sparse 256 × 256 RGBA8 premultiplied-alpha tiles; empty canvas regions allocate no tile payload.
- Rust brush sampling/resampling, pressure interpolation, high-precision sparse u16 stroke coverage and commit-on-release compositing.
- Copy-on-write tile snapshots for cancellation, Undo and Redo.
- Raster layer metadata and pixel stores remain owned by the Rust document model.
- Shared logical memory budgets: 512 MiB unique tile payloads; 128 MiB aggregate active-stroke reservations; 64 MiB per stroke; 256 MiB default Undo/Redo history; 64 MiB RGBA8 CPU presentation frame.
- These limits are not a process-RSS cap: allocator/map overhead, temporary objects, render workspace and platform allocations are not all included.

## Offline and reproducible builds

The installed application must not request `android.permission.INTERNET` and must not contain runtime networking clients. Cargo dependencies are pinned in `Cargo.lock` and built with `--locked`. Build-time dependency retrieval is separate from runtime permissions.

With Rust 1.99.1, Android SDK platform `android-37.0`, Build Tools 36.0.0 and NDK 28.2.13676358 installed:

```bash
cargo metadata --locked --format-version 1
cargo fetch --locked --target aarch64-linux-android
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask check-project
cargo xtask check-offline
cargo check --package dzp-ui-egui --target aarch64-linux-android --locked
cargo deny check bans licenses sources
CARGO_RAPK_PAGE_SIZE_KB=16 cargo rapk build --package dzp-ui-egui --target aarch64-linux-android --release
```

See [docs/CI.md](docs/CI.md), [docs/VERSIONS.md](docs/VERSIONS.md), [docs/PURE_RUST_MIGRATION.md](docs/PURE_RUST_MIGRATION.md) and [docs/FUNCTION_IMPLEMENTATION_STATUS.md](docs/FUNCTION_IMPLEMENTATION_STATUS.md).
