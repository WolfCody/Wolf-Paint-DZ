# DZP egui UI architecture

Status: staged refactor plan, based on the source tree audited on 2026-12-08.

## Constraints

- Preserve the public crate API and the NativeActivity entry point.
- Do not change raster-engine ownership or pixel storage. `EditorRuntime` remains the owner-facing façade over `core-model` and `core-session`.
- Do not add Cargo dependencies or change `Cargo.lock`.
- Keep Android/JNI code target-gated.
- Preserve existing MotionEvent ordering, queue overflow cancellation, stylus guard behaviour, GL texture upload semantics, SAF staging paths and UI behaviour.

## Target source layout

```text
src/
  lib.rs
  runtime.rs
  input/
    mod.rs                 # native pointer sample queue and JNI MotionEvent bridge
    motion.rs              # MotionEvent decoding / normalization
    stylus.rs              # stylus pointer routing and queue policy
    palm_rejection.rs      # palm classification and rejection policy
    stabilization.rs      # One-Euro filter integration
  render/
    mod.rs
    context.rs             # Glow context and lifecycle
    canvas_texture.rs      # retained canvas texture allocation/update
    dirty_rect.rs          # dirty-region upload calculations
  ui/
    mod.rs
    state.rs               # UI-only state, never raster pixel buffers
    gallery.rs
    toolbar.rs
    brush_panel.rs
    layers_panel.rs
    dialogs.rs
  platform/
    mod.rs
    activity.rs            # NativeActivity entry and event-loop bootstrap
    image_picker.rs        # SAF image import JNI adapter
    project_file_picker.rs # SAF RPX/PNG/JPEG/WebP exchange JNI adapter
    insets.rs              # window-insets/focus callbacks
```

## Ownership boundaries

### Input

Input owns platform pointer metadata and transient gesture/filter state. It may
produce validated pointer samples and cancellation signals, but it must not own
document pixels, raster tiles, layer storage, or undo history.

### Rendering

Rendering owns the Glow context, GPU texture handles, texture dimensions and
dirty upload bookkeeping. CPU image data is borrowed from the runtime for an
upload; no second persistent canvas pixel buffer is introduced. Dirty uploads
must continue to use the same GLES sub-rectangle semantics and pixel format.

### UI

The future `UiState` contains presentation and interaction state only:
active screen, panel visibility/opacity, selected brush profile, dialog state,
rename/edit buffers, import-preview manipulation state and transient status.
Document, layer, stroke, history and pixel state remain in `EditorRuntime`
and the core crates. Thumbnail/egui texture handles are caches, not raster data.

### Platform

Platform owns NativeActivity lifecycle/bootstrap, JNI callbacks, SAF intents and
window-insets/focus notifications. It forwards events to the input/UI boundary;
it does not implement brush/raster operations.

## Refactor stages

1. **Boundary extraction:** move the native pointer queue into `input/` and
   SAF adapters into `platform/` without changing their implementations.
2. **Input decomposition:** split sample decoding, stylus/palm policy and
   stabilization while preserving event order and overflow cancellation.
3. **Render decomposition:** isolate Glow context lifecycle, canvas texture
   allocation and dirty rectangle uploads. Keep the existing GLES calls and
   update cadence unchanged.
4. **UI decomposition:** introduce `UiState`, then move gallery, toolbar,
   brush/layer panels and dialogs into focused modules. Keep `DzpApp` as the
   eframe application/controller facade.
5. **Platform lifecycle:** move `android_main` and insets/focus callbacks into
   platform modules, preserving exported JNI symbol names and NativeActivity ABI.
6. **Validation:** run the four required Cargo commands on the exact candidate
   commit and resolve all warnings/errors before merge.

## Current extraction in this change

- `src/input/mod.rs` is the existing bounded native pointer queue/JNI bridge,
  moved without behavioural edits from `src/android_input.rs`.
- `src/platform/image_picker.rs` and
  `src/platform/project_file_picker.rs` are the existing SAF adapters,
  moved without behavioural edits from `src/android/`.
- `android.rs` remains the application/controller module during the staged
  migration. Render and UI extraction, including `UiState`, are explicitly
  pending and must not be described as complete until their source is moved and
  the validation matrix passes.
