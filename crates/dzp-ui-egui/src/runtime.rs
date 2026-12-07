//! Direct, platform-independent bridge between the egui shell and the raster engine.
//!
//! The UI owns this runtime and calls the session directly. No JNI handles,
//! command queue, Bitmap, or Kotlin adapter is involved.

use std::path::Path;
use std::sync::{Arc, Mutex};

use core_brush::{DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES, StrokeMemoryBudget};
use core_model::raster_layer::LayerId;
use core_model::{
    CanvasSize, Document, DocumentMode, Engine, EngineConfig, Handle, Result, RpxError,
};
use core_session::{DrawingSession, MemoryUsage};

const DEFAULT_CANVAS_WIDTH: u32 = 2048;
const DEFAULT_CANVAS_HEIGHT: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl DirtyRect {
    fn union(self, other: Self) -> Self {
        let left = self.x.min(other.x);
        let top = self.y.min(other.y);
        let right = self
            .x
            .saturating_add(self.width)
            .max(other.x.saturating_add(other.width));
        let bottom = self
            .y
            .saturating_add(self.height)
            .max(other.y.saturating_add(other.height));
        Self {
            x: left,
            y: top,
            width: right.saturating_sub(left),
            height: bottom.saturating_sub(top),
        }
    }
}

/// Owns one live raster document and its editor session for the lifetime of the UI.
pub struct EditorRuntime {
    // The Engine owns the process-wide 512 MiB unique-tile budget and registry.
    _engine: Engine,
    _document_handle: Handle,
    document: Arc<Mutex<Document>>,
    session: DrawingSession,
    frame_rgba: Vec<u8>,
    frame_size: [u32; 2],
    dirty_rect: Option<DirtyRect>,
    stroke_active: bool,
}

impl EditorRuntime {
    /// Creates a sparse 2048×2048 raster document with one editable layer.
    pub fn new(work_dir: impl AsRef<Path>) -> Result<Self> {
        Self::with_canvas_size(work_dir, DEFAULT_CANVAS_WIDTH, DEFAULT_CANVAS_HEIGHT)
    }

    /// Testable constructor; the canvas itself remains sparse until pixels are painted.
    pub fn with_canvas_size(
        work_dir: impl AsRef<Path>,
        canvas_width: u32,
        canvas_height: u32,
    ) -> Result<Self> {
        let engine = Engine::new(EngineConfig::new(work_dir.as_ref().to_path_buf()))?;
        let canvas = CanvasSize::new(canvas_width, canvas_height)?;
        let document_handle = engine.create_document("Untitled", DocumentMode::Raster, canvas)?;
        let layer_id = engine.add_layer(document_handle, "Layer 1".to_owned())?;
        let document = engine.document(document_handle)?;

        let stroke_budget = Arc::new(StrokeMemoryBudget::new(
            DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES,
        ));
        let mut session = DrawingSession::new_with_shared_stroke_budget(
            canvas_width,
            canvas_height,
            stroke_budget,
        );
        session.add_layer(LayerId(layer_id));

        Ok(Self {
            _engine: engine,
            _document_handle: document_handle,
            document,
            session,
            frame_rgba: Vec::new(),
            frame_size: [0, 0],
            dirty_rect: None,
            stroke_active: false,
        })
    }

    /// Renders the current document into a reusable opaque RGBA8 editor buffer.
    /// The CPU compositor remains the pixel-correct reference path.
    pub fn render_frame(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(RpxError::InvalidArgument(
                "render target dimensions must be positive".into(),
            ));
        }
        let byte_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| RpxError::InvalidArgument("render target size overflow".into()))?;

        if self.frame_size != [width, height] {
            self.mark_dirty_rect(DirtyRect {
                x: 0,
                y: 0,
                width,
                height,
            });
        }
        if self.frame_rgba.len() != byte_len {
            self.frame_rgba
                .try_reserve_exact(byte_len.saturating_sub(self.frame_rgba.len()))
                .map_err(|error| {
                    RpxError::Internal(format!("unable to reserve editor frame: {error}"))
                })?;
            self.frame_rgba.resize(byte_len, 0);
        }

        let document = self.document.clone();
        let document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.prepare_viewport(&document, width, height);
        self.session
            .render_editor_frame_to_buffer(&document, &mut self.frame_rgba);
        self.frame_size = [width, height];
        Ok(())
    }

    pub fn frame_rgba(&self) -> &[u8] {
        &self.frame_rgba
    }

    pub fn frame_size(&self) -> [u32; 2] {
        self.frame_size
    }

    /// Returns and clears the accumulated screen-space dirty rectangle.
    pub fn take_dirty_rect(&mut self) -> Option<DirtyRect> {
        self.dirty_rect.take()
    }

    fn mark_dirty_rect(&mut self, rect: DirtyRect) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        self.dirty_rect = Some(match self.dirty_rect {
            Some(current) => current.union(rect),
            None => rect,
        });
    }

    fn mark_dirty_around_screen_point(&mut self, x: f32, y: f32) {
        let [width, height] = self.frame_size;
        if width == 0 || height == 0 || !x.is_finite() || !y.is_finite() {
            return;
        }
        // Brush diameter is in canvas units; viewport zoom converts it to screen pixels.
        // The extra two pixels cover the antialiasing fringe.
        let radius = (self.session.brush.size * self.session.viewport.zoom * 0.5 + 2.0)
            .ceil()
            .clamp(2.0, width.max(height) as f32) as u32;
        let center_x = x.floor().max(0.0) as u32;
        let center_y = y.floor().max(0.0) as u32;
        let left = center_x.saturating_sub(radius);
        let top = center_y.saturating_sub(radius);
        let right = center_x.saturating_add(radius).saturating_add(1).min(width);
        let bottom = center_y
            .saturating_add(radius)
            .saturating_add(1)
            .min(height);
        self.mark_dirty_rect(DirtyRect {
            x: left,
            y: top,
            width: right.saturating_sub(left),
            height: bottom.saturating_sub(top),
        });
    }

    pub fn stroke_begin(&mut self, x: f32, y: f32, pressure: f32) -> Result<()> {
        self.mark_dirty_around_screen_point(x, y);
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = self.session.stroke_begin(&mut document, x, y, pressure);
        if result.is_ok() {
            self.stroke_active = true;
        }
        result
    }

    pub fn stroke_move(&mut self, x: f32, y: f32, pressure: f32) -> Result<()> {
        self.mark_dirty_around_screen_point(x, y);
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.stroke_move(&mut document, x, y, pressure)
    }

    pub fn stroke_end(&mut self) -> Result<()> {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = self.session.stroke_end(&mut document);
        if result.is_ok() {
            self.stroke_active = false;
        }
        result
    }

    /// Cancels any active stroke and applies a two-or-more-touch camera gesture.
    /// Gesture deltas and pivot are expressed in physical screen pixels.
    pub fn apply_viewport_gesture(
        &mut self,
        pan_x: f32,
        pan_y: f32,
        zoom_factor: f32,
        rotation_radians: f32,
        pivot_x: f32,
        pivot_y: f32,
    ) {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.stroke_cancel(&mut document);
        self.stroke_active = false;
        self.session.viewport.apply_pan(pan_x, pan_y);
        self.session
            .viewport
            .apply_zoom(zoom_factor, pivot_x, pivot_y);
        self.session
            .viewport
            .apply_rotation_at(rotation_radians.to_degrees(), pivot_x, pivot_y);
        let [width, height] = self.frame_size;
        self.mark_dirty_rect(DirtyRect {
            x: 0,
            y: 0,
            width,
            height,
        });
    }

    pub fn stroke_cancel(&mut self) {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.stroke_cancel(&mut document);
        self.stroke_active = false;
    }

    pub fn has_active_stroke(&self) -> bool {
        self.stroke_active
    }

    pub fn undo(&mut self) -> bool {
        let [width, height] = self.frame_size;
        self.mark_dirty_rect(DirtyRect {
            x: 0,
            y: 0,
            width,
            height,
        });
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.undo(&mut document)
    }

    pub fn redo(&mut self) -> bool {
        let [width, height] = self.frame_size;
        self.mark_dirty_rect(DirtyRect {
            x: 0,
            y: 0,
            width,
            height,
        });
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.redo(&mut document)
    }

    pub fn memory_usage(&self) -> MemoryUsage {
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.memory_usage(&document)
    }

    pub fn document_name(&self) -> String {
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        document.name().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_work_dir(label: &str) -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("dzp-runtime-{label}-{stamp}"))
    }

    #[test]
    fn runtime_creates_a_sparse_document_and_renders_the_white_page() {
        let work_dir = temp_work_dir("render");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(80, 60).unwrap();
        let frame = runtime.frame_rgba();
        assert_eq!(frame.len(), 80 * 60 * 4);
        assert_eq!(&frame[0..4], &[128, 128, 128, 255]);
        let center = (30 * 80 + 40) * 4;
        assert_eq!(&frame[center..center + 4], &[255, 255, 255, 255]);
        assert_eq!(runtime.memory_usage().engine_tile_payload_bytes, 0);
        assert_eq!(runtime.document_name(), "Untitled");
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn stroke_dirty_rect_is_bounded_to_the_brush_region() {
        let work_dir = temp_work_dir("dirty");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        assert_eq!(
            runtime.take_dirty_rect(),
            Some(DirtyRect {
                x: 0,
                y: 0,
                width: 128,
                height: 128
            }),
        );

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        let dirty = runtime.take_dirty_rect().unwrap();
        assert!(dirty.width < 128 && dirty.height < 128);
        assert!(dirty.x <= 64 && dirty.y <= 64);
        assert!(dirty.x + dirty.width > 64);
        assert!(dirty.y + dirty.height > 64);
        runtime.stroke_cancel();
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn second_touch_camera_gesture_cancels_live_stroke_and_marks_full_frame_dirty() {
        let work_dir = temp_work_dir("gesture");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        runtime.take_dirty_rect();
        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        assert!(runtime.has_active_stroke());
        runtime.take_dirty_rect();

        runtime.apply_viewport_gesture(8.0, 4.0, 1.1, 0.05, 64.0, 64.0);
        assert!(!runtime.has_active_stroke());
        runtime.stroke_end().unwrap();
        assert_eq!(
            runtime.take_dirty_rect(),
            Some(DirtyRect {
                x: 0,
                y: 0,
                width: 128,
                height: 128
            }),
        );
        assert_eq!(runtime.memory_usage().engine_tile_payload_bytes, 0);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn direct_session_strokes_and_undo_update_the_same_document() {
        let work_dir = temp_work_dir("stroke");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();
        assert!(runtime.memory_usage().engine_tile_payload_bytes > 0);
        assert!(runtime.undo());
        assert!(runtime.memory_usage().history_snapshot_bytes > 0);
        assert!(runtime.redo());
        assert!(runtime.memory_usage().engine_tile_payload_bytes > 0);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }
}
