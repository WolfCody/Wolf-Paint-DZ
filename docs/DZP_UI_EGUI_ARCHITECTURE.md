# DZP UI module architecture

**Scope:** `crates/dzp-ui-egui` Android frontend refactor.  
**Base:** current `main` snapshot `c9b8d86b5c932172b61973a40252006a34bec670`.

## Target tree

```text
src/
  android.rs                    # eframe composition root / DzpApp adapter
  input/
    mod.rs                      # bounded MotionEvent JNI queue
    state.rs                    # transient stylus, filter and gesture state
    router.rs                   # Android canvas pointer arbitration
    touch.rs                    # touch style and canvas ownership primitives
  render/
    canvas_texture.rs           # Glow context/texture and dirty GLES uploads
  ui/
    state.rs                    # presentation-only UiState
    diagnostics.rs              # memory HUD
    gallery.rs                  # welcome and gallery
    image_import.rs             # import preview and UI event handling
    panels.rs                   # brush and layer panels
    persistence.rs              # save/open dialogs and autosave UI
    mod.rs                      # reusable public egui primitives
  platform/
    mod.rs
    activity.rs                 # NativeActivity/winit bootstrap (private child of android.rs)
    image_picker.rs             # SAF image import JNI adapter
    project_file_picker.rs      # SAF RPX/PNG/JPEG/WebP adapter
    insets.rs                   # focus-loss and window-insets JNI callbacks
```

The controller-specific modules are loaded from `android.rs` with explicit paths.
This preserves their existing private access to `DzpApp` while keeping the source
files grouped by responsibility. SAF adapters are exposed through the crate's
Android-only `platform` module.

## State ownership

- `EditorRuntime` remains the only frontend-facing owner of document/session
  operations. Raster pixels, sparse tiles, layers and history remain in
  `core-model`, `core-session` and the raster core.
- `UiState` owns screen selection, panel visibility, dialog/edit buffers,
  presentation preferences, status/error messages, and egui texture caches.
  It never stores document pixels or raster-layer copies.
- `InputState` owns the One-Euro filter, StylusGuard, active pointer identity,
  native pointer timestamps, hardware-eraser restoration and canvas-input gate.
- `RenderState` owns only disposable GPU handles/context identity/texture size.
  CPU pixels are borrowed from the runtime for upload; no persistent CPU canvas
  mirror is added.
- `Platform` owns SAF JNI adapters and NativeActivity insets/focus callbacks.
  The activity bootstrap remains a private child of `android.rs` so the
  existing eframe application and private controller construction remain intact.

## Behaviour-preservation rules

1. Keep the native MotionEvent queue capacity and overflow cancellation contract.
2. Preserve pointer sample ordering, stylus/palm arbitration, eraser restoration,
   and touch ownership until Up/Cancel.
3. Preserve GLES texture formats, unpack alignment/row-length handling,
   context-loss reinitialization, dirty rectangle clipping and
   `glTexSubImage2D` upload semantics.
4. Preserve SAF intent methods, JNI exported symbol names, staging paths and
   bounded file/image transfer.
5. Do not change raster algorithms, RPX format, persistence transaction rules,
   or public crate API.
6. Do not add Cargo dependencies or modify `Cargo.lock`.

## Required validation

Run on the exact PR head:

```sh
cargo fmt --package dzp-ui-egui -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo check --package dzp-ui-egui --target aarch64-linux-android --locked
```

A green host check is not Android device acceptance. Keep the separate emulator
and physical Android 15 gates documented in `PURE_RUST_MIGRATION.md`.
