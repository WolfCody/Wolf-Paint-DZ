mod fill;

use std::sync::Arc;

use core_brush::{Brush, StrokeError, StrokeMemoryBudget, StrokeState, StylusInput};
use core_history::{History, LayerPresentationState, StrokeEntry, TileSnapshot};
use core_model::raster_layer::LayerId;
use core_model::{Document, DocumentMode, Result, RpxError};
use core_render::compositor::RenderWorkspace;
use core_render::{ImageImportError, ImageImportSession, TransformPoint, TransformQuad, Viewport};

/// Conservative memory accounting for the Rust drawing session.
///
/// These are logical payload/capacity categories, not process RSS. COW tiles
/// shared between the document and history can be counted in more than one
/// category, intentionally avoiding under-reporting during budget planning.
pub const MAX_IMAGE_IMPORT_OPERATION_PIXELS: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryUsage {
    /// Pixel bytes in the document's currently allocated raster tiles.
    pub document_tile_bytes: usize,
    /// Tile snapshot bytes attributed to past and future history entries.
    pub history_snapshot_bytes: usize,
    /// Detached pre-stroke tile payloads retained by an active COW snapshot.
    pub active_stroke_snapshot_bytes: usize,
    /// Capacity-based byte estimate for sparse/dense u16 coverage storage, excluding hash-table control bytes.
    pub active_stroke_coverage_bytes: usize,
    /// Retained Vec-capacity bytes in the CPU render workspace.
    pub render_workspace_bytes: usize,
    /// Rust-owned RGBA8 source capacity retained by an active image-import preview.
    pub image_import_source_bytes: usize,
    /// Unique RGBA tile payload bytes retained across all documents and snapshots
    /// in the owning Engine. Separate because other categories may overlap.
    pub engine_tile_payload_bytes: usize,
    /// Configured Engine-wide cap for unique RGBA tile payload allocations.
    pub engine_tile_payload_budget_bytes: usize,
    /// Aggregate active-stroke reservations across all raster documents in the native engine.
    pub engine_active_stroke_bytes: usize,
    /// Configured aggregate active-stroke reservation limit (not process RSS).
    pub engine_active_stroke_budget_bytes: usize,
}

impl MemoryUsage {
    /// Sum of per-session categories. Engine-wide tile and active-stroke fields are intentionally
    /// excluded because they overlap or aggregate across sessions; this is not process RSS.
    pub fn tracked_bytes(self) -> usize {
        self.document_tile_bytes
            .saturating_add(self.history_snapshot_bytes)
            .saturating_add(self.active_stroke_snapshot_bytes)
            .saturating_add(self.active_stroke_coverage_bytes)
            .saturating_add(self.render_workspace_bytes)
            .saturating_add(self.image_import_source_bytes)
    }
}

struct ActiveStroke {
    layer: LayerId,
    state: StrokeState,
}

fn map_image_import_error(error: ImageImportError) -> RpxError {
    match error {
        ImageImportError::SourceBufferTooLarge {
            requested_bytes,
            max_bytes,
        } => RpxError::ResourceLimit {
            requested_bytes: usize::try_from(requested_bytes).unwrap_or(usize::MAX),
            budget_bytes: max_bytes,
        },
        ImageImportError::AllocationFailed => {
            RpxError::Internal("unable to reserve memory for the decoded image".into())
        }
        other => RpxError::InvalidArgument(other.to_string()),
    }
}

fn map_stroke_error(error: StrokeError) -> RpxError {
    match error {
        StrokeError::MemoryBudgetExceeded {
            requested_bytes,
            budget_bytes,
        }
        | StrokeError::TileMemoryBudgetExceeded {
            requested_bytes,
            budget_bytes,
        }
        | StrokeError::EngineMemoryBudgetExceeded {
            requested_bytes,
            budget_bytes,
        } => RpxError::ResourceLimit {
            requested_bytes,
            budget_bytes,
        },
        StrokeError::AllocationFailed => {
            RpxError::Internal("unable to reserve memory for active stroke bookkeeping".into())
        }
        StrokeError::TileStoreInvariantViolation => {
            RpxError::Internal("raster tile store mutable-access invariant was violated".into())
        }
    }
}

/// Transient editor state for a document. Raster pixels are owned only by Document.
pub struct DrawingSession {
    pub active_layer: Option<LayerId>,
    pub history: History,
    pub viewport: Viewport,
    pub brush: Brush,
    stroke: Option<ActiveStroke>,
    viewport_initialized: bool,
    render_workspace: RenderWorkspace,
    active_stroke_memory_budget: Option<Arc<StrokeMemoryBudget>>,
    image_import_preview: Option<ImageImportSession>,
    history_warning_pending: bool,
}

impl DrawingSession {
    pub fn new(canvas_w: u32, canvas_h: u32) -> Self {
        Self::new_internal(canvas_w, canvas_h, None)
    }

    /// Creates a session that participates in the budget shared by every raster
    /// document opened through the owning native engine.
    pub fn new_with_shared_stroke_budget(
        canvas_w: u32,
        canvas_h: u32,
        budget: Arc<StrokeMemoryBudget>,
    ) -> Self {
        Self::new_internal(canvas_w, canvas_h, Some(budget))
    }

    fn new_internal(
        canvas_w: u32,
        canvas_h: u32,
        active_stroke_memory_budget: Option<Arc<StrokeMemoryBudget>>,
    ) -> Self {
        Self {
            active_layer: None,
            history: History::default_budget(),
            viewport: Viewport::new(canvas_w, canvas_h),
            brush: Brush::default(),
            stroke: None,
            viewport_initialized: false,
            render_workspace: RenderWorkspace::default(),
            active_stroke_memory_budget,
            image_import_preview: None,
            history_warning_pending: false,
        }
    }

    pub fn add_layer(&mut self, id: LayerId) {
        if self.active_layer.is_none() {
            self.active_layer = Some(id);
        }
    }

    pub fn active_layer_id(&self) -> Option<LayerId> {
        self.active_layer
    }

    /// Returns and clears the warning raised when a committed stroke could not
    /// be retained in Undo/Redo because the configured history budget was full.
    /// The stroke remains committed; stale history is cleared to protect its pixels.
    pub fn take_history_warning(&mut self) -> bool {
        std::mem::take(&mut self.history_warning_pending)
    }

    /// Test-only identity check for the process-wide stroke-budget factory.
    #[cfg(test)]
    pub(crate) fn shares_active_stroke_budget_with(&self, other: &Self) -> bool {
        match (
            self.active_stroke_memory_budget.as_ref(),
            other.active_stroke_memory_budget.as_ref(),
        ) {
            (Some(first), Some(second)) => Arc::ptr_eq(first, second),
            _ => false,
        }
    }

    /// Selects an existing raster layer while the caller holds the document lock.
    ///
    /// Keeping validation and the session update inside the same document critical
    /// section prevents a concurrent layer removal from leaving a stale active ID.
    pub fn set_active_layer(&mut self, document: &Document, id: LayerId) -> Result<()> {
        if document.layer_store(id).is_none() {
            return Err(RpxError::InvalidArgument(format!(
                "layer {} not found",
                id.0
            )));
        }
        self.active_layer = Some(id);
        Ok(())
    }

    pub fn remove_layer(&mut self, id: LayerId) {
        self.history.remove_layer(id);
        if self.active_layer == Some(id) {
            self.active_layer = None;
        }
        if self
            .stroke
            .as_ref()
            .is_some_and(|stroke| stroke.layer == id)
        {
            self.stroke = None;
        }
    }

    /// Duplicates a layer and records the creation as one atomic Undo/Redo action.
    pub fn duplicate_layer(
        &mut self,
        document: &mut Document,
        source: LayerId,
        name: &str,
    ) -> Result<LayerId> {
        if self.image_import_preview.is_some() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before duplicating a layer".into(),
            ));
        }
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }

        let duplicate = document.duplicate_layer(source, name)?;
        let snapshot = match document.snapshot_layer(duplicate) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let _ = document.remove_layer(duplicate);
                return Err(error);
            }
        };
        if let Err(error) = self.history.push_created_layer(snapshot) {
            let _ = document.remove_layer(duplicate);
            return Err(RpxError::ResourceLimit {
                requested_bytes: error.requested_bytes,
                budget_bytes: error.budget_bytes,
            });
        }

        self.active_layer = Some(duplicate);
        Ok(duplicate)
    }

    /// Merges the active raster layer into the immediately lower layer.
    ///
    /// The output is prepared under the shared tile budget before history or document
    /// state changes. One Undo restores the two original layers and their exact pixels.
    pub fn merge_layer_down(&mut self, document: &mut Document) -> Result<LayerId> {
        if self.image_import_preview.is_some() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before merging layers".into(),
            ));
        }
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }
        let upper_layer = self.active_layer.ok_or_else(|| {
            RpxError::InvalidArgument("select the upper layer before Merge Down".into())
        })?;
        let upper_index = document
            .layer_index(upper_layer)
            .ok_or_else(|| RpxError::InvalidArgument("active layer no longer exists".into()))?;
        if upper_index == 0 {
            return Err(RpxError::InvalidArgument(
                "the active layer has no layer below it".into(),
            ));
        }
        let lower_layer = document.layer_ids()[upper_index - 1];
        let prepared = document.prepare_layer_merge(lower_layer, upper_layer)?;

        let lower_metadata = document.layer(lower_layer).ok_or_else(|| {
            RpxError::Internal("Merge Down destination layer metadata is missing".into())
        })?;
        let upper_metadata = document.layer(upper_layer).ok_or_else(|| {
            RpxError::Internal("Merge Down source layer metadata is missing".into())
        })?;
        let lower_before = LayerPresentationState {
            visible: lower_metadata.visible,
            opacity: lower_metadata.opacity,
        };
        let lower_after = LayerPresentationState {
            visible: lower_metadata.visible || upper_metadata.visible,
            opacity: 1.0,
        };

        let lower_store = document.layer_store(lower_layer).ok_or_else(|| {
            RpxError::Internal("Merge Down destination tile store is missing".into())
        })?;
        let upper_store = document
            .layer_store(upper_layer)
            .ok_or_else(|| RpxError::Internal("Merge Down source tile store is missing".into()))?;
        let coordinates = lower_store.try_union_coords(upper_store).map_err(|error| {
            RpxError::Internal(format!(
                "unable to reserve Merge Down tile coordinate list: {error}"
            ))
        })?;
        let mut tile_snapshots = Vec::new();
        tile_snapshots
            .try_reserve_exact(coordinates.len())
            .map_err(|error| {
                RpxError::Internal(format!(
                    "unable to reserve Merge Down Undo snapshots: {error}"
                ))
            })?;
        for coord in coordinates {
            tile_snapshots.push(TileSnapshot {
                layer: lower_layer,
                coord,
                before: lower_store.shared_tile(coord).cloned(),
            });
        }

        let upper_snapshot = document.snapshot_layer(upper_layer)?;
        if let Err(error) = self.history.push_merged_layer(
            lower_layer,
            upper_layer,
            StrokeEntry {
                tiles: tile_snapshots,
            },
            upper_snapshot,
            lower_before,
            lower_after,
        ) {
            return Err(RpxError::ResourceLimit {
                requested_bytes: error.requested_bytes,
                budget_bytes: error.budget_bytes,
            });
        }

        if let Err(error) = document.commit_layer_merge(prepared) {
            self.history
                .discard_last_merged_layer(lower_layer, upper_layer);
            return Err(error);
        }
        self.active_layer = Some(lower_layer);
        Ok(lower_layer)
    }

    /// Updates the output surface size and fits the canvas exactly once when the editor opens.
    /// Further resizes keep the user's current zoom, rotation and pan.
    pub fn prepare_viewport(&mut self, document: &Document, screen_w: u32, screen_h: u32) {
        if screen_w == 0 || screen_h == 0 {
            return;
        }

        self.viewport.screen_w = screen_w;
        self.viewport.screen_h = screen_h;
        if !self.viewport_initialized {
            let canvas = document.canvas();
            self.viewport.fit_canvas(canvas.width(), canvas.height());
            self.viewport_initialized = true;
        }
    }

    /// Starts one temporary image-import preview, fitted inside the document.
    /// The decoded source is copied into bounded Rust-owned memory.
    pub fn begin_image_import(
        &mut self,
        document: &mut Document,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<()> {
        if self.image_import_preview.is_some() {
            return Err(RpxError::InvalidArgument(
                "an image-import preview is already active".into(),
            ));
        }
        if document.mode() != DocumentMode::Raster {
            return Err(RpxError::InvalidArgument(
                "image import is available only for raster documents".into(),
            ));
        }
        if width == 0 || height == 0 {
            return Err(RpxError::InvalidArgument(
                "image dimensions must be greater than zero".into(),
            ));
        }

        let canvas = document.canvas();
        let scale = (f64::from(canvas.width()) / f64::from(width))
            .min(f64::from(canvas.height()) / f64::from(height));
        let destination_width = f64::from(width) * scale;
        let destination_height = f64::from(height) * scale;
        let left = (f64::from(canvas.width()) - destination_width) * 0.5;
        let top = (f64::from(canvas.height()) - destination_height) * 0.5;
        let right = left + destination_width;
        let bottom = top + destination_height;
        let destination = TransformQuad::new(
            TransformPoint::new(left, top),
            TransformPoint::new(right, top),
            TransformPoint::new(right, bottom),
            TransformPoint::new(left, bottom),
        );

        // Build the candidate before cancelling any live stroke. Invalid data or
        // failed allocation therefore cannot disturb the document's current state.
        let preview = ImageImportSession::new(width, height, rgba, destination)
            .map_err(map_image_import_error)?;
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }
        self.image_import_preview = Some(preview);
        Ok(())
    }

    /// Starts an image-import preview by taking ownership of a bounded decoder buffer.
    /// The source allocation is not copied a second time.
    pub fn begin_image_import_owned(
        &mut self,
        document: &mut Document,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<()> {
        if self.image_import_preview.is_some() {
            return Err(RpxError::InvalidArgument(
                "an image-import preview is already active".into(),
            ));
        }
        if document.mode() != DocumentMode::Raster {
            return Err(RpxError::InvalidArgument(
                "image import is available only for raster documents".into(),
            ));
        }
        if width == 0 || height == 0 {
            return Err(RpxError::InvalidArgument(
                "image dimensions must be greater than zero".into(),
            ));
        }

        let canvas = document.canvas();
        let scale = (f64::from(canvas.width()) / f64::from(width))
            .min(f64::from(canvas.height()) / f64::from(height));
        let destination_width = f64::from(width) * scale;
        let destination_height = f64::from(height) * scale;
        let left = (f64::from(canvas.width()) - destination_width) * 0.5;
        let top = (f64::from(canvas.height()) - destination_height) * 0.5;
        let right = left + destination_width;
        let bottom = top + destination_height;
        let destination = TransformQuad::new(
            TransformPoint::new(left, top),
            TransformPoint::new(right, top),
            TransformPoint::new(right, bottom),
            TransformPoint::new(left, bottom),
        );

        let preview = ImageImportSession::new_owned(width, height, rgba, destination)
            .map_err(map_image_import_error)?;
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }
        self.image_import_preview = Some(preview);
        Ok(())
    }

    /// Returns the current image-import corners in SurfaceView-local screen pixels.
    /// Corner order is top-left, top-right, bottom-right, bottom-left.
    pub fn image_import_quad_screen(&self) -> Result<[f32; 8]> {
        let preview = self
            .image_import_preview
            .as_ref()
            .ok_or_else(|| RpxError::InvalidArgument("no image-import preview is active".into()))?;
        let mut result = [0.0_f32; 8];
        for (index, point) in preview.destination().points().iter().enumerate() {
            let screen = self
                .viewport
                .canvas_to_screen(point.x as f32, point.y as f32);
            if !screen.0.is_finite() || !screen.1.is_finite() {
                return Err(RpxError::InvalidArgument(
                    "image-import preview corners cannot be represented in screen coordinates"
                        .into(),
                ));
            }
            result[index * 2] = screen.0;
            result[index * 2 + 1] = screen.1;
        }
        Ok(result)
    }

    /// Updates the temporary image's four corners from SurfaceView-local screen pixels.
    ///
    /// The Rust-owned viewport performs the screen-to-document mapping. Invalid quads
    /// are rejected transactionally and leave the last valid preview transform intact.
    pub fn update_image_import_quad_from_screen(&mut self, screen_points: [f32; 8]) -> Result<()> {
        let top_left = self
            .viewport
            .screen_to_canvas(screen_points[0], screen_points[1]);
        let top_right = self
            .viewport
            .screen_to_canvas(screen_points[2], screen_points[3]);
        let bottom_right = self
            .viewport
            .screen_to_canvas(screen_points[4], screen_points[5]);
        let bottom_left = self
            .viewport
            .screen_to_canvas(screen_points[6], screen_points[7]);
        let destination = TransformQuad::new(
            TransformPoint::new(f64::from(top_left.0), f64::from(top_left.1)),
            TransformPoint::new(f64::from(top_right.0), f64::from(top_right.1)),
            TransformPoint::new(f64::from(bottom_right.0), f64::from(bottom_right.1)),
            TransformPoint::new(f64::from(bottom_left.0), f64::from(bottom_left.1)),
        );
        let preview = self
            .image_import_preview
            .as_mut()
            .ok_or_else(|| RpxError::InvalidArgument("no image-import preview is active".into()))?;
        preview
            .update_destination(destination)
            .map_err(map_image_import_error)
    }

    /// Rasterizes the current transformed preview into a new layer and commits
    /// exactly one layer-level Undo/Redo action. Any failure removes the candidate
    /// layer and leaves the preview, existing pixels and history stacks unchanged.
    pub fn apply_image_import(
        &mut self,
        document: &mut Document,
        layer_name: &str,
    ) -> Result<LayerId> {
        if self.image_import_preview.is_none() {
            return Err(RpxError::InvalidArgument(
                "no image-import preview is active".into(),
            ));
        }
        let (left, top, right, bottom) = {
            let preview = self.image_import_preview.as_ref().ok_or_else(|| {
                RpxError::InvalidArgument("no image-import preview is active".into())
            })?;
            let points = preview.destination().points();
            let min_x = points
                .iter()
                .map(|point| point.x)
                .fold(f64::INFINITY, f64::min);
            let min_y = points
                .iter()
                .map(|point| point.y)
                .fold(f64::INFINITY, f64::min);
            let max_x = points
                .iter()
                .map(|point| point.x)
                .fold(f64::NEG_INFINITY, f64::max);
            let max_y = points
                .iter()
                .map(|point| point.y)
                .fold(f64::NEG_INFINITY, f64::max);
            let canvas = document.canvas();
            let left = min_x.floor().clamp(0.0, f64::from(canvas.width())) as u32;
            let top = min_y.floor().clamp(0.0, f64::from(canvas.height())) as u32;
            let right = max_x.ceil().clamp(0.0, f64::from(canvas.width())) as u32;
            let bottom = max_y.ceil().clamp(0.0, f64::from(canvas.height())) as u32;
            (left, top, right, bottom)
        };

        if right <= left || bottom <= top {
            return Err(RpxError::InvalidArgument(
                "the transformed image does not overlap the document canvas".into(),
            ));
        }
        let operation_pixels = u64::from(right - left)
            .checked_mul(u64::from(bottom - top))
            .ok_or_else(|| {
                RpxError::InvalidArgument("image-import operation size overflow".into())
            })?;
        if operation_pixels > MAX_IMAGE_IMPORT_OPERATION_PIXELS {
            return Err(RpxError::ResourceLimit {
                requested_bytes: usize::try_from(operation_pixels.saturating_mul(4))
                    .unwrap_or(usize::MAX),
                budget_bytes: usize::try_from(MAX_IMAGE_IMPORT_OPERATION_PIXELS * 4)
                    .unwrap_or(usize::MAX),
            });
        }

        let layer = document.add_layer(layer_name)?;
        let raster_result = (|| -> Result<()> {
            let preview = self.image_import_preview.as_ref().ok_or_else(|| {
                RpxError::InvalidArgument("image-import preview was cancelled".into())
            })?;
            let store = document.layer_store_mut(layer).ok_or_else(|| {
                RpxError::Internal("new image-import layer has no tile store".into())
            })?;
            for y in top..bottom {
                for x in left..right {
                    let Some(pixel) = preview.sample_document_pixel(x, y) else {
                        continue;
                    };
                    if pixel[3] == 0 {
                        continue;
                    }
                    store
                        .try_set_pixel(x, y, pixel)
                        .map_err(|error| match error {
                            core_model::TileStoreMutationError::BudgetExceeded(error) => {
                                RpxError::ResourceLimit {
                                    requested_bytes: error.requested_bytes,
                                    budget_bytes: error.budget_bytes,
                                }
                            }
                            core_model::TileStoreMutationError::Allocation(error) => {
                                RpxError::Internal(format!(
                                    "unable to reserve raster tile index memory: {error}"
                                ))
                            }
                            core_model::TileStoreMutationError::InvariantViolation => {
                                RpxError::Internal(
                                    "raster tile store mutable-access invariant was violated"
                                        .into(),
                                )
                            }
                        })?;
                }
            }
            Ok(())
        })();
        if let Err(error) = raster_result {
            let _ = document.remove_layer(layer);
            return Err(error);
        }

        let snapshot = match document.snapshot_layer(layer) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let _ = document.remove_layer(layer);
                return Err(error);
            }
        };
        if let Err(error) = self.history.push_created_layer(snapshot) {
            let _ = document.remove_layer(layer);
            return Err(RpxError::ResourceLimit {
                requested_bytes: error.requested_bytes,
                budget_bytes: error.budget_bytes,
            });
        }

        self.active_layer = Some(layer);
        self.image_import_preview = None;
        Ok(layer)
    }

    /// Returns true while an image-import preview is awaiting Apply or Cancel.
    pub fn has_image_import_preview(&self) -> bool {
        self.image_import_preview.is_some()
    }

    /// Drops only the temporary source; document tiles and history remain unchanged.
    pub fn cancel_image_import(&mut self) {
        self.image_import_preview = None;
    }

    pub fn stroke_begin(
        &mut self,
        document: &mut Document,
        screen_x: f32,
        screen_y: f32,
        pressure: f32,
    ) -> Result<()> {
        self.stroke_begin_with_stylus_input(
            document,
            screen_x,
            screen_y,
            pressure,
            StylusInput::default(),
        )
    }

    pub fn stroke_begin_with_stylus_input(
        &mut self,
        document: &mut Document,
        screen_x: f32,
        screen_y: f32,
        pressure: f32,
        stylus_input: StylusInput,
    ) -> Result<()> {
        if self.image_import_preview.is_some() {
            return Err(RpxError::InvalidArgument(
                "painting is paused while an image-import preview is active".into(),
            ));
        }
        if !screen_x.is_finite() || !screen_y.is_finite() || !pressure.is_finite() {
            return Ok(());
        }

        // The session owns at most one live stroke. InputDispatcher normally sends
        // StrokeCancel before a replacement StrokeBegin, but keep the Rust API safe
        // even if another caller submits a second begin directly or commands race.
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }

        let Some(layer) = self.active_layer else {
            return Ok(());
        };
        if document
            .layer(layer)
            .is_some_and(|metadata| metadata.locked)
        {
            return Err(RpxError::InvalidArgument(format!(
                "layer {} is locked",
                layer.0
            )));
        }
        let (canvas_x, canvas_y) = self.viewport.screen_to_canvas(screen_x, screen_y);
        let canvas = document.canvas();
        let Some(store) = document.layer_store_mut(layer) else {
            return Ok(());
        };
        let state = match &self.active_stroke_memory_budget {
            Some(budget) => StrokeState::begin_with_shared_budget_and_stylus_input(
                canvas_x,
                canvas_y,
                pressure,
                stylus_input,
                store,
                canvas.width(),
                canvas.height(),
                &self.brush,
                Arc::clone(budget),
            ),
            None => StrokeState::begin_with_stylus_input(
                canvas_x,
                canvas_y,
                pressure,
                stylus_input,
                store,
                canvas.width(),
                canvas.height(),
                &self.brush,
            ),
        }
        .map_err(map_stroke_error)?;
        self.stroke = Some(ActiveStroke { layer, state });
        Ok(())
    }

    pub fn stroke_move(
        &mut self,
        document: &mut Document,
        screen_x: f32,
        screen_y: f32,
        pressure: f32,
    ) -> Result<()> {
        self.stroke_move_with_stylus_input(
            document,
            screen_x,
            screen_y,
            pressure,
            StylusInput::default(),
        )
    }

    pub fn stroke_move_with_stylus_input(
        &mut self,
        document: &mut Document,
        screen_x: f32,
        screen_y: f32,
        pressure: f32,
        stylus_input: StylusInput,
    ) -> Result<()> {
        if !screen_x.is_finite() || !screen_y.is_finite() || !pressure.is_finite() {
            return Ok(());
        }
        let (canvas_x, canvas_y) = self.viewport.screen_to_canvas(screen_x, screen_y);
        let move_result = {
            let Some(stroke) = self.stroke.as_mut() else {
                return Ok(());
            };
            let canvas = document.canvas();
            let Some(store) = document.layer_store_mut(stroke.layer) else {
                return Ok(());
            };
            stroke.state.move_to_with_zoom_and_stylus_input(
                [canvas_x, canvas_y],
                pressure,
                stylus_input,
                store,
                [canvas.width(), canvas.height()],
                self.viewport.zoom,
            )
        };

        if let Err(error) = move_result {
            // StrokeState has already restored its touched preview tiles on error.
            self.stroke.take();
            return Err(map_stroke_error(error));
        }
        Ok(())
    }

    pub fn stroke_end(&mut self, document: &mut Document) -> Result<()> {
        let Some(stroke) = self.stroke.take() else {
            return Ok(());
        };
        let canvas = document.canvas();
        let Some(store) = document.layer_store_mut(stroke.layer) else {
            return Ok(());
        };
        let snapshots = stroke
            .state
            .end(store, canvas.width(), canvas.height())
            .map_err(map_stroke_error)?;

        // Finalize only tiles carrying non-zero u16 coverage. Each snapshot was
        // captured before the first live-preview write to that tile.
        let mut changed = Vec::new();
        if changed.try_reserve_exact(snapshots.len()).is_err() {
            // The stroke has already reached the document. If history bookkeeping
            // cannot be reserved, restore every pre-stroke tile before returning.
            for snapshot in snapshots {
                match snapshot.before {
                    Some(tile) => {
                        store.insert(snapshot.coord, tile);
                    }
                    None => {
                        store.remove(snapshot.coord);
                    }
                }
            }
            return Err(RpxError::Internal(
                "unable to reserve committed stroke history snapshots".into(),
            ));
        }
        for snapshot in snapshots {
            store.prune_transparent(snapshot.coord);
            let after = store.shared_tile(snapshot.coord);
            let unchanged = match (snapshot.before.as_ref(), after) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if !unchanged {
                changed.push(TileSnapshot {
                    layer: stroke.layer,
                    coord: snapshot.coord,
                    before: snapshot.before,
                });
            }
        }
        if !self
            .history
            .push_committed_stroke(StrokeEntry { tiles: changed })
        {
            // The pixels are already committed. History clears stale Undo/Redo
            // entries on this path to prevent older snapshots replacing newer pixels.
            self.history_warning_pending = true;
        }
        Ok(())
    }

    pub fn stroke_cancel(&mut self, document: &mut Document) {
        let Some(stroke) = self.stroke.take() else {
            return;
        };
        if let Some(store) = document.layer_store_mut(stroke.layer) {
            stroke.state.cancel(store);
        }
    }

    /// Sets the edit lock on a layer. Locking the layer currently being painted
    /// first cancels and rolls back its live preview so no in-flight stroke can
    /// commit after the lock is enabled.
    pub fn set_layer_locked(
        &mut self,
        document: &mut Document,
        id: LayerId,
        locked: bool,
    ) -> Result<()> {
        if document.layer(id).is_none() {
            return Err(RpxError::InvalidArgument(format!(
                "layer {} not found",
                id.0
            )));
        }
        if locked
            && self
                .stroke
                .as_ref()
                .is_some_and(|stroke| stroke.layer == id)
        {
            self.stroke_cancel(document);
        }
        document.set_layer_locked(id, locked)
    }

    /// Returns conservative tracked memory categories for this session and document.
    /// Reports whether the last compositor pass failed a fallible scratch allocation.
    pub fn render_workspace_allocation_failed(&self) -> bool {
        self.render_workspace.allocation_failed()
    }

    pub fn memory_usage(&self, document: &Document) -> MemoryUsage {
        MemoryUsage {
            document_tile_bytes: document.resident_tile_bytes(),
            history_snapshot_bytes: self.history.resident_bytes(),
            active_stroke_snapshot_bytes: self
                .stroke
                .as_ref()
                .and_then(|stroke| {
                    document
                        .layer_store(stroke.layer)
                        .map(|current| stroke.state.snapshot_bytes_against(current))
                })
                .unwrap_or(0),
            active_stroke_coverage_bytes: self
                .stroke
                .as_ref()
                .map(|stroke| stroke.state.coverage_buffer_bytes())
                .unwrap_or(0),
            render_workspace_bytes: self.render_workspace.scratch_bytes(),
            image_import_source_bytes: self
                .image_import_preview
                .as_ref()
                .map(ImageImportSession::source_bytes)
                .unwrap_or(0),
            engine_tile_payload_bytes: document
                .tile_memory_usage()
                .map(|(used, _)| used)
                .unwrap_or(0),
            engine_tile_payload_budget_bytes: document
                .tile_memory_usage()
                .map(|(_, budget)| budget)
                .unwrap_or(0),
            engine_active_stroke_bytes: self
                .active_stroke_memory_budget
                .as_ref()
                .map(|budget| budget.used_bytes())
                .unwrap_or(0),
            engine_active_stroke_budget_bytes: self
                .active_stroke_memory_budget
                .as_ref()
                .map(|budget| budget.limit_bytes())
                .unwrap_or(0),
        }
    }

    /// Cancels any live preview before swapping document tiles through history.
    ///
    /// Undo can be triggered from the toolbar while a stylus is still down. Leaving
    /// the preview alive would let its later commit restore pre-stroke tiles over the
    /// history result. Trailing input samples/end events become no-ops after cancellation.
    pub fn undo(&mut self, document: &mut Document) -> bool {
        if self.image_import_preview.is_some() {
            return false;
        }
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }
        let merged_upper = self.history.undo_merged_upper_layer_id();
        let created_layer = self.history.undo_created_layer_id();
        let changed = self.history.undo(document);
        if changed {
            if let Some(layer) = merged_upper {
                self.active_layer = Some(layer);
            } else if created_layer == self.active_layer {
                self.active_layer = document.layer_ids().last().copied();
            }
        }
        changed
    }

    /// Redo has the same live-preview hazard as undo; discard an unfinished stroke first.
    pub fn redo(&mut self, document: &mut Document) -> bool {
        if self.image_import_preview.is_some() {
            return false;
        }
        if self.stroke.is_some() {
            self.stroke_cancel(document);
        }
        let merged_lower = self.history.redo_merged_lower_layer_id();
        let created_layer = self.history.redo_created_layer_id();
        let changed = self.history.redo(document);
        if changed {
            if let Some(layer) = merged_lower {
                self.active_layer = Some(layer);
            } else if let Some(layer) = created_layer {
                self.active_layer = Some(layer);
            }
        }
        changed
    }

    /// Transparent compositor output for export-oriented callers and regression tests.
    pub fn render_to_buffer(&mut self, document: &Document, out: &mut [u8]) {
        render_document_transparent_to_buffer(
            document,
            &self.viewport,
            &mut self.render_workspace,
            out,
        );
    }

    /// Opaque presentation frame for the interactive editor: white page, gray workspace.
    /// The page backing is never inserted into the document's raster layers.
    pub fn render_editor_frame_to_buffer(&mut self, document: &Document, out: &mut [u8]) {
        self.render_editor_frame_to_buffer_with_sampling(document, out, false);
    }

    pub fn render_editor_frame_to_buffer_with_sampling(
        &mut self,
        document: &Document,
        out: &mut [u8],
        interpolate: bool,
    ) {
        render_document_editor_frame(
            document,
            &self.viewport,
            self.image_import_preview.as_ref(),
            &mut self.render_workspace,
            out,
            interpolate,
        );
    }

    /// Updates only a dirty screen rectangle in the retained opaque editor frame.
    pub fn render_editor_frame_rect_to_buffer(
        &mut self,
        document: &Document,
        out: &mut [u8],
        dirty_rect: (u32, u32, u32, u32),
    ) {
        let canvas = document.canvas();
        core_render::compositor::composite_editor_iter_with_sampling_rect(
            document_layers(document),
            canvas.width(),
            canvas.height(),
            &self.viewport,
            self.image_import_preview.as_ref(),
            &mut self.render_workspace,
            out,
            false,
            dirty_rect,
        );
    }

    /// Composites the document at native canvas resolution with transparent background.
    ///
    /// This does not alter the interactive viewport, pending dirty rectangle or GL frame.
    pub fn render_canvas_to_buffer(&mut self, document: &Document, out: &mut [u8]) {
        let canvas = document.canvas();
        let width = canvas.width();
        let height = canvas.height();
        let export_viewport = Viewport::new(width, height);
        core_render::compositor::composite_iter(
            document_layers(document),
            width,
            height,
            &export_viewport,
            &mut self.render_workspace,
            out,
        );
    }

    /// Renders a fit-to-canvas editor preview without changing the interactive viewport.
    pub fn render_thumbnail_to_buffer(
        &mut self,
        document: &Document,
        width: u32,
        height: u32,
        out: &mut [u8],
    ) {
        let canvas = document.canvas();
        let mut thumbnail_viewport = Viewport::new(width, height);
        thumbnail_viewport.fit_canvas(canvas.width(), canvas.height());
        render_document_editor_frame(
            document,
            &thumbnail_viewport,
            None,
            &mut self.render_workspace,
            out,
            false,
        );
    }
}

fn document_layers(
    document: &Document,
) -> impl Iterator<Item = (LayerId, &core_model::TileStore, bool, f32)> {
    document.layer_ids().iter().filter_map(|id| {
        let meta = document.layer(*id)?;
        let store = document.layer_store(*id)?;
        Some((*id, store, meta.visible, meta.opacity))
    })
}

fn render_document_transparent_to_buffer(
    document: &Document,
    viewport: &Viewport,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
) {
    let canvas = document.canvas();
    core_render::compositor::composite_iter(
        document_layers(document),
        canvas.width(),
        canvas.height(),
        viewport,
        workspace,
        out,
    );
}

fn render_document_editor_frame(
    document: &Document,
    viewport: &Viewport,
    image_import: Option<&ImageImportSession>,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
    interpolate: bool,
) {
    let canvas = document.canvas();
    core_render::compositor::composite_editor_iter_with_sampling(
        document_layers(document),
        canvas.width(),
        canvas.height(),
        viewport,
        image_import,
        workspace,
        out,
        interpolate,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_brush::{BrushKind, BrushTip, PressureCurve, StylusInput, TiltDynamics};
    use core_model::{CanvasSize, DocumentMode, TileCoord};

    fn setup() -> (Document, DrawingSession, LayerId) {
        let canvas = CanvasSize::new(256, 256).unwrap();
        let mut document =
            Document::new("drawing-session-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        let mut session = DrawingSession::new(256, 256);
        session.add_layer(layer);
        (document, session, layer)
    }

    fn sampled_pixels(
        document: &Document,
        layer: LayerId,
        coordinates: &[(u32, u32)],
    ) -> Vec<[u8; 4]> {
        let store = document.layer_store(layer).unwrap();
        coordinates
            .iter()
            .map(|&(x, y)| store.pixel(x, y))
            .collect()
    }

    fn seed_smudge_track(
        document: &mut Document,
        layer: LayerId,
        x_start: u32,
        x_end: u32,
        y: u32,
    ) {
        let store = document.layer_store_mut(layer).unwrap();
        for py in y.saturating_sub(5)..=y + 5 {
            for px in x_start..=x_end {
                let color = if px < (x_start + x_end) / 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 255, 0, 255]
                };
                store.set_pixel(px, py, color);
            }
        }
    }

    fn begin_native_test_stroke(
        session: &mut DrawingSession,
        document: &mut Document,
        start_x: f32,
        end_x: f32,
        y: f32,
    ) {
        session
            .stroke_begin_with_stylus_input(
                document,
                start_x,
                y,
                0.25,
                StylusInput {
                    tilt_radians: 0.25,
                    orientation_radians: 0.15,
                },
            )
            .unwrap();
        session
            .stroke_move_with_stylus_input(
                document,
                end_x,
                y,
                0.95,
                StylusInput {
                    tilt_radians: 1.25,
                    orientation_radians: 1.0,
                },
            )
            .unwrap();
    }

    #[test]
    fn editor_frame_has_white_page_and_gray_workspace_while_transparent_render_stays_clear() {
        let canvas = CanvasSize::new(128, 128).unwrap();
        let mut document =
            Document::new("editor-frame-background-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        let mut session = DrawingSession::new(128, 128);
        session.add_layer(layer);
        session.prepare_viewport(&document, 64, 48);

        let mut transparent = vec![0x7Fu8; 64 * 48 * 4];
        session.render_to_buffer(&document, &mut transparent);
        assert!(transparent.iter().all(|byte| *byte == 0));

        let mut editor = vec![0x7Fu8; 64 * 48 * 4];
        session.render_editor_frame_to_buffer(&document, &mut editor);
        assert_eq!(&editor[0..4], &[128, 128, 128, 255]);
        let center = (24 * 64 + 32) * 4;
        assert_eq!(&editor[center..center + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn a_stroke_writes_into_the_documents_store() {
        let (mut document, mut session, layer) = setup();
        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        assert!(document.tiles_allocated() > 0);
        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 255);
    }

    #[test]
    fn locking_active_layer_cancels_preview_and_rejects_new_strokes_until_unlocked() {
        let (mut document, mut session, layer) = setup();

        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 255);

        session
            .set_layer_locked(&mut document, layer, true)
            .unwrap();
        assert!(document.layer(layer).unwrap().locked);
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(100, 100)[3],
            0,
            "locking an active layer must roll back its uncommitted preview",
        );

        let error = session
            .stroke_begin(&mut document, 120.0, 120.0, 1.0)
            .unwrap_err();
        assert!(matches!(error, RpxError::InvalidArgument(message) if message.contains("locked")));
        assert_eq!(document.layer_store(layer).unwrap().pixel(120, 120)[3], 0);
        session.stroke_end(&mut document).unwrap();
        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 0);

        session
            .set_layer_locked(&mut document, layer, false)
            .unwrap();
        assert!(!document.layer(layer).unwrap().locked);
        session
            .stroke_begin(&mut document, 120.0, 120.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        assert_eq!(document.layer_store(layer).unwrap().pixel(120, 120)[3], 255);
    }

    #[test]
    fn committed_stroke_warns_when_history_budget_rejects_undo_snapshot() {
        let (mut document, mut session, layer) = setup();
        session.history = History::new(1);

        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();

        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 255);
        assert!(!session.history.can_undo());
        assert!(!session.history.can_redo());
        assert!(session.take_history_warning());
        assert!(!session.take_history_warning());
    }

    #[test]
    fn undo_and_redo_apply_to_the_same_document_store() {
        let (mut document, mut session, layer) = setup();
        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        assert!(session.undo(&mut document));
        assert_eq!(document.tiles_allocated(), 0);
        assert!(session.redo(&mut document));
        assert!(document.tiles_allocated() > 0);
        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 255);
    }

    #[test]
    fn every_brush_tip_preserves_pressure_tilt_undo_redo_and_cancel_integration() {
        let tips = [
            BrushTip::Round,
            BrushTip::Chisel,
            BrushTip::Pencil,
            BrushTip::Airbrush,
            BrushTip::Watercolor,
            BrushTip::Smudge,
            BrushTip::Spray,
            BrushTip::DryBrush,
            BrushTip::Marker,
        ];
        let stroke_points = [(100, 100), (112, 100), (120, 100), (128, 100)];

        for tip in tips {
            let (mut document, mut session, layer) = setup();
            if tip == BrushTip::Smudge {
                seed_smudge_track(&mut document, layer, 95, 134, 100);
                seed_smudge_track(&mut document, layer, 145, 182, 150);
            }

            session.brush = Brush {
                tip,
                size: 24.0,
                hardness: 0.75,
                opacity: 1.0,
                flow: 1.0,
                color: [0, 0, 255, 255],
                pressure_curve: PressureCurve {
                    low: 0.2,
                    mid: 0.6,
                    high: 1.0,
                },
                tilt_dynamics: TiltDynamics {
                    enabled: true,
                    minimum_minor_axis_ratio: 0.35,
                },
                ..Brush::default()
            };

            let before = sampled_pixels(&document, layer, &stroke_points);
            begin_native_test_stroke(&mut session, &mut document, 100.0, 128.0, 100.0);
            session.stroke_end(&mut document).unwrap();
            let after = sampled_pixels(&document, layer, &stroke_points);
            assert_ne!(
                after, before,
                "{tip:?} should produce committed pixels from pressure/tilt samples"
            );

            if tip == BrushTip::Smudge {
                assert!(
                    after.iter().all(|pixel| pixel[2] == 0),
                    "Smudge must transfer source canvas colours, not the configured blue paint"
                );
            }

            assert!(session.undo(&mut document), "{tip:?} Undo should exist");
            assert_eq!(
                sampled_pixels(&document, layer, &stroke_points),
                before,
                "{tip:?} Undo must restore the pre-stroke pixels exactly"
            );
            assert!(session.redo(&mut document), "{tip:?} Redo should exist");
            assert_eq!(
                sampled_pixels(&document, layer, &stroke_points),
                after,
                "{tip:?} Redo must restore the committed stroke exactly"
            );

            let cancel_points = [(150, 150), (162, 150), (170, 150), (178, 150)];
            let before_cancel = sampled_pixels(&document, layer, &cancel_points);
            begin_native_test_stroke(&mut session, &mut document, 150.0, 178.0, 150.0);
            let live_preview = sampled_pixels(&document, layer, &cancel_points);
            assert_ne!(
                live_preview, before_cancel,
                "{tip:?} cancelled stroke must mutate the sampled pixels before rollback"
            );
            session.stroke_cancel(&mut document);
            assert_eq!(
                sampled_pixels(&document, layer, &cancel_points),
                before_cancel,
                "{tip:?} cancellation must roll back the complete live preview"
            );
        }
    }

    #[test]
    fn pressure_tilt_eraser_undo_redo_and_cancel_are_transactional() {
        let (mut document, mut session, layer) = setup();
        let store = document.layer_store_mut(layer).unwrap();
        for y in 90..=110 {
            for x in 90..=130 {
                store.set_pixel(x, y, [180, 70, 30, 255]);
            }
        }

        session.brush = Brush {
            kind: BrushKind::Eraser,
            tip: BrushTip::Round,
            size: 24.0,
            hardness: 0.8,
            opacity: 1.0,
            flow: 1.0,
            pressure_curve: PressureCurve {
                low: 0.2,
                mid: 0.6,
                high: 1.0,
            },
            tilt_dynamics: TiltDynamics {
                enabled: true,
                minimum_minor_axis_ratio: 0.35,
            },
            ..Brush::default()
        };
        let points = [(100, 100), (112, 100), (120, 100), (128, 100)];
        let before = sampled_pixels(&document, layer, &points);

        begin_native_test_stroke(&mut session, &mut document, 100.0, 128.0, 100.0);
        session.stroke_end(&mut document).unwrap();
        let after = sampled_pixels(&document, layer, &points);
        assert!(
            after
                .iter()
                .zip(&before)
                .any(|(after, before)| after[3] < before[3]),
            "eraser should reduce source alpha through the stylus-aware production path"
        );

        assert!(session.undo(&mut document));
        assert_eq!(sampled_pixels(&document, layer, &points), before);
        assert!(session.redo(&mut document));
        assert_eq!(sampled_pixels(&document, layer, &points), after);

        let before_cancel = sampled_pixels(&document, layer, &points);
        begin_native_test_stroke(&mut session, &mut document, 100.0, 128.0, 100.0);
        session.stroke_cancel(&mut document);
        assert_eq!(
            sampled_pixels(&document, layer, &points),
            before_cancel,
            "cancel must restore all eraser preview mutations"
        );
    }

    #[test]
    fn a_new_stroke_begin_cancels_an_unfinished_preview() {
        let (mut document, mut session, layer) = setup();

        session
            .stroke_begin(&mut document, 80.0, 80.0, 1.0)
            .unwrap();
        assert_eq!(document.layer_store(layer).unwrap().pixel(80, 80)[3], 255);

        // A second begin supersedes the first even if the caller omitted StrokeCancel.
        session
            .stroke_begin(&mut document, 120.0, 120.0, 1.0)
            .unwrap();
        let store = document.layer_store(layer).unwrap();
        assert_eq!(
            store.pixel(80, 80)[3],
            0,
            "the previous preview must be rolled back"
        );
        assert_eq!(
            store.pixel(120, 120)[3],
            255,
            "the replacement preview must be visible"
        );

        session.stroke_end(&mut document).unwrap();
        let store = document.layer_store(layer).unwrap();
        assert_eq!(
            store.pixel(80, 80)[3],
            0,
            "the replaced stroke must not leave ghost pixels"
        );
        assert_eq!(store.pixel(120, 120)[3], 255);

        assert!(session.undo(&mut document));
        let store = document.layer_store(layer).unwrap();
        assert_eq!(store.pixel(80, 80)[3], 0);
        assert_eq!(store.pixel(120, 120)[3], 0);
    }

    #[test]
    fn undo_cancels_live_preview_before_swapping_history_tiles() {
        let (mut document, mut session, layer) = setup();

        session
            .stroke_begin(&mut document, 80.0, 80.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        session
            .stroke_begin(&mut document, 120.0, 120.0, 1.0)
            .unwrap();

        assert_eq!(document.layer_store(layer).unwrap().pixel(80, 80)[3], 255);
        assert_eq!(document.layer_store(layer).unwrap().pixel(120, 120)[3], 255);

        assert!(session.undo(&mut document));
        session.stroke_end(&mut document).unwrap();

        let store = document.layer_store(layer).unwrap();
        assert_eq!(
            store.pixel(80, 80)[3],
            0,
            "undo must remove the committed stroke"
        );
        assert_eq!(
            store.pixel(120, 120)[3],
            0,
            "the unfinished preview must be cancelled"
        );
        assert!(session.redo(&mut document));
        let store = document.layer_store(layer).unwrap();
        assert_eq!(
            store.pixel(80, 80)[3],
            255,
            "redo restores only the committed stroke"
        );
        assert_eq!(store.pixel(120, 120)[3], 0);
    }

    #[test]
    fn redo_cancels_live_preview_before_restoring_future_tiles() {
        let (mut document, mut session, layer) = setup();

        session
            .stroke_begin(&mut document, 80.0, 80.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        assert!(session.undo(&mut document));
        session
            .stroke_begin(&mut document, 120.0, 120.0, 1.0)
            .unwrap();

        assert_eq!(document.layer_store(layer).unwrap().pixel(120, 120)[3], 255);
        assert!(session.redo(&mut document));
        session.stroke_end(&mut document).unwrap();

        let store = document.layer_store(layer).unwrap();
        assert_eq!(
            store.pixel(80, 80)[3],
            255,
            "redo restores the saved stroke"
        );
        assert_eq!(
            store.pixel(120, 120)[3],
            0,
            "redo must cancel the unfinished preview"
        );
    }

    #[test]
    fn cancel_restores_tiles_to_the_pre_stroke_snapshot() {
        let (mut document, mut session, layer) = setup();
        document.set_pixel(layer.0, 100, 100, 0xFFFF_0000).unwrap();
        let before = document.layer_store(layer).unwrap().snapshot();
        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        session
            .stroke_move(&mut document, 130.0, 100.0, 1.0)
            .unwrap();
        session.stroke_cancel(&mut document);
        let store = document.layer_store(layer).unwrap();
        assert_eq!(store.pixel(100, 100), before.pixel(100, 100));
        assert_eq!(store.pixel(130, 100), before.pixel(130, 100));
    }

    #[test]
    fn selecting_a_layer_that_was_removed_is_rejected_without_staling_the_active_layer() {
        let (mut document, mut session, active_layer) = setup();
        let removed_layer = document.add_layer("Layer 2").unwrap();

        session.set_active_layer(&document, active_layer).unwrap();
        document.remove_layer(removed_layer).unwrap();

        assert!(matches!(
            session.set_active_layer(&document, removed_layer),
            Err(RpxError::InvalidArgument(_)),
        ));
        assert_eq!(session.active_layer, Some(active_layer));
    }

    #[test]
    fn first_render_fits_canvas_and_input_uses_the_same_transform() {
        let (mut document, mut session, layer) = setup();
        session.prepare_viewport(&document, 512, 512);

        let (center_x, center_y) = session.viewport.screen_to_canvas(256.0, 256.0);
        assert!((center_x - 128.0).abs() < 0.001);
        assert!((center_y - 128.0).abs() < 0.001);

        session
            .stroke_begin(&mut document, 256.0, 256.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        assert_eq!(document.layer_store(layer).unwrap().pixel(128, 128)[3], 255);
    }

    #[test]
    fn input_after_pan_and_zoom_lands_on_the_rendered_canvas_coordinate() {
        let (mut document, mut session, layer) = setup();
        session.prepare_viewport(&document, 512, 512);
        session.viewport.apply_pan(31.0, -12.0);
        session.viewport.apply_zoom(1.75, 300.0, 180.0);

        let screen = session.viewport.canvas_to_screen(90.0, 140.0);
        session
            .stroke_begin(&mut document, screen.0, screen.1, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();

        assert_eq!(document.layer_store(layer).unwrap().pixel(90, 140)[3], 255);
    }

    #[test]
    fn empty_stroke_does_not_create_history() {
        let (mut document, mut session, _) = setup();
        session.stroke_end(&mut document).unwrap();
        assert!(!session.undo(&mut document));
    }
    #[test]
    fn global_tile_budget_errors_map_to_the_existing_typed_resource_limit() {
        let error = map_stroke_error(StrokeError::TileMemoryBudgetExceeded {
            requested_bytes: 512 * 1024,
            budget_bytes: 256 * 1024,
        });
        assert_eq!(
            error,
            RpxError::ResourceLimit {
                requested_bytes: 512 * 1024,
                budget_bytes: 256 * 1024,
            },
        );
    }

    #[test]
    fn memory_usage_reports_engine_unique_tile_payload_without_double_counting() {
        use core_model::TileMemoryBudget;

        const TILE_BYTES: usize =
            core_model::TILE_SIZE as usize * core_model::TILE_SIZE as usize * 4;

        let budget = Arc::new(TileMemoryBudget::new(TILE_BYTES * 2));
        let canvas = CanvasSize::new(128, 128).unwrap();
        let mut document = Document::new_with_tile_memory_budget(
            "engine-budget-memory-usage",
            DocumentMode::Raster,
            canvas,
            budget,
        )
        .unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();

        let mut session = DrawingSession::new(128, 128);
        session.add_layer(layer);
        let usage = session.memory_usage(&document);

        assert_eq!(usage.engine_tile_payload_bytes, TILE_BYTES);
        assert_eq!(usage.engine_tile_payload_budget_bytes, TILE_BYTES * 2);
        assert_eq!(usage.document_tile_bytes, TILE_BYTES);
        assert_eq!(usage.tracked_bytes(), TILE_BYTES);
    }

    #[test]
    fn memory_usage_tracks_tiles_active_stroke_history_and_render_workspace() {
        let (mut document, mut session, layer) = setup();
        document.set_pixel(layer.0, 5, 5, 0xFFFF_0000).unwrap();

        let initial = session.memory_usage(&document);
        assert_eq!(initial.document_tile_bytes, 256 * 1024);
        assert_eq!(initial.history_snapshot_bytes, 0);
        assert_eq!(initial.active_stroke_coverage_bytes, 0);

        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        let during_stroke = session.memory_usage(&document);
        assert_eq!(during_stroke.document_tile_bytes, 256 * 1024);
        assert!(during_stroke.active_stroke_coverage_bytes > 0);
        assert!(during_stroke.active_stroke_coverage_bytes < 256 * 256 * 2);
        assert!(during_stroke.tracked_bytes() >= during_stroke.active_stroke_coverage_bytes);

        session.stroke_end(&mut document).unwrap();
        let after_stroke = session.memory_usage(&document);
        assert_eq!(after_stroke.active_stroke_coverage_bytes, 0);
        assert!(after_stroke.history_snapshot_bytes >= 256 * 1024);

        session.prepare_viewport(&document, 256, 256);
        let mut output = vec![0u8; 256 * 256 * 4];
        session.render_to_buffer(&document, &mut output);
        let after_render = session.memory_usage(&document);
        assert!(after_render.render_workspace_bytes > 0);
    }

    #[test]
    fn active_stroke_memory_reports_cow_snapshot_tiles_until_commit_or_cancel() {
        let (mut document, mut session, layer) = setup();
        document.set_pixel(layer.0, 5, 5, 0xFFFF_0000).unwrap();

        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        let during = session.memory_usage(&document);
        assert_eq!(during.document_tile_bytes, 256 * 1024);
        assert_eq!(during.active_stroke_snapshot_bytes, 256 * 1024);
        assert!(during.active_stroke_coverage_bytes > 0);

        session.stroke_cancel(&mut document);
        let cancelled = session.memory_usage(&document);
        assert_eq!(cancelled.active_stroke_snapshot_bytes, 0);
        assert_eq!(cancelled.active_stroke_coverage_bytes, 0);
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(5, 5),
            [255, 0, 0, 255]
        );

        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        session.stroke_end(&mut document).unwrap();
        let committed = session.memory_usage(&document);
        assert_eq!(committed.active_stroke_snapshot_bytes, 0);
        assert_eq!(committed.active_stroke_coverage_bytes, 0);
        assert!(committed.history_snapshot_bytes >= 256 * 1024);
    }

    #[test]
    fn active_stroke_snapshot_memory_scales_with_touched_tiles_not_document_tiles() {
        let canvas = CanvasSize::new(768, 256).unwrap();
        let mut document =
            Document::new("touched-snapshot-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        document.set_pixel(layer.0, 300, 10, 0xFF00_FF00).unwrap();
        document.set_pixel(layer.0, 600, 10, 0xFF00_00FF).unwrap();

        let mut session = DrawingSession::new(768, 256);
        session.add_layer(layer);
        assert_eq!(
            session.memory_usage(&document).document_tile_bytes,
            3 * 256 * 1024
        );

        // Default viewport maps screen coordinates 1:1 here. This short stroke
        // touches only tile (0, 0), while two distant tiles remain untouched.
        session
            .stroke_begin(&mut document, 100.0, 100.0, 1.0)
            .unwrap();
        let during = session.memory_usage(&document);
        assert_eq!(during.active_stroke_snapshot_bytes, 256 * 1024);
        assert_eq!(document.layer_store(layer).unwrap().len(), 3);

        session.stroke_cancel(&mut document);
        let after_cancel = session.memory_usage(&document);
        assert_eq!(after_cancel.active_stroke_snapshot_bytes, 0);
        let store = document.layer_store(layer).unwrap();
        assert_eq!(store.len(), 3);
        assert_eq!(store.pixel(10, 10), [255, 0, 0, 255]);
        assert_eq!(store.pixel(300, 10), [0, 255, 0, 255]);
        assert_eq!(store.pixel(600, 10), [0, 0, 255, 255]);
    }

    #[test]
    fn thumbnail_fits_the_canvas_without_changing_the_editor_viewport() {
        let (mut document, mut session, layer) = setup();
        document
            .layer_store_mut(layer)
            .unwrap()
            .tile_mut(TileCoord::new(0, 0))
            .fill([210, 45, 80, 255]);

        session.prepare_viewport(&document, 320, 480);
        session.viewport.apply_pan(23.0, -17.0);
        session.viewport.apply_zoom(1.7, 140.0, 210.0);
        session.viewport.apply_rotation_at(12.0, 140.0, 210.0);
        let before = (
            session.viewport.pan_x,
            session.viewport.pan_y,
            session.viewport.zoom,
            session.viewport.rotation_deg,
            session.viewport.screen_w,
            session.viewport.screen_h,
        );

        let mut thumbnail = vec![0u8; 64 * 64 * 4];
        session.render_thumbnail_to_buffer(&document, 64, 64, &mut thumbnail);

        let after = (
            session.viewport.pan_x,
            session.viewport.pan_y,
            session.viewport.zoom,
            session.viewport.rotation_deg,
            session.viewport.screen_w,
            session.viewport.screen_h,
        );
        assert_eq!(
            after, before,
            "thumbnail rendering must not disturb editor navigation"
        );
        assert!(
            thumbnail
                .as_slice()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0),
            "the fitted preview must contain document pixels",
        );
    }

    #[test]
    fn shared_raster_session_factory_reuses_the_process_wide_stroke_budget() {
        let first = crate::new_shared_raster_drawing_session(256, 256);
        let second = crate::new_shared_raster_drawing_session(256, 256);

        let first_budget = first
            .active_stroke_memory_budget
            .as_ref()
            .expect("native raster sessions must have a shared budget");
        let second_budget = second
            .active_stroke_memory_budget
            .as_ref()
            .expect("every native raster session must have the shared budget");

        assert!(
            std::sync::Arc::ptr_eq(first_budget, second_budget),
            "all raster documents must reserve against the same process-wide budget",
        );
    }

    #[test]
    fn image_import_preview_is_editor_only_and_cancel_is_non_destructive() {
        let canvas = CanvasSize::new(128, 128).unwrap();
        let mut document =
            Document::new("image-import-preview-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        let mut session = DrawingSession::new(128, 128);
        session.add_layer(layer);
        session.prepare_viewport(&document, 64, 48);

        let before_tiles = document.tiles_allocated();
        let before_history = session.history.resident_bytes();
        let before_layer_count = document.layer_ids().len();
        let before_active_layer = session.active_layer;
        assert_eq!(before_tiles, 0);

        session
            .begin_image_import(&mut document, 1, 1, &[0, 255, 0, 255])
            .unwrap();
        assert!(session.memory_usage(&document).image_import_source_bytes >= 4);
        assert!(session.memory_usage(&document).tracked_bytes() >= 4);

        let mut transparent = vec![0x55_u8; 64 * 48 * 4];
        session.render_to_buffer(&document, &mut transparent);
        assert!(transparent.iter().all(|byte| *byte == 0));

        let mut editor = vec![0_u8; 64 * 48 * 4];
        session.render_editor_frame_to_buffer(&document, &mut editor);
        let center = (24 * 64 + 32) * 4;
        assert_eq!(&editor[center..center + 4], &[0, 255, 0, 255]);

        session.render_editor_frame_to_buffer_with_sampling(&document, &mut editor, true);
        assert_eq!(
            &editor[center..center + 4],
            &[0, 255, 0, 255],
            "the temporary image preview must remain visible with interpolation enabled",
        );

        assert!(matches!(
            session.stroke_begin(&mut document, 32.0, 24.0, 1.0),
            Err(RpxError::InvalidArgument(message)) if message.contains("image-import preview")
        ));
        assert!(!session.undo(&mut document));
        assert!(!session.redo(&mut document));
        assert_eq!(document.tiles_allocated(), before_tiles);
        assert_eq!(session.history.resident_bytes(), before_history);
        assert_eq!(document.layer_ids().len(), before_layer_count);
        assert_eq!(session.active_layer, before_active_layer);

        session.cancel_image_import();
        assert_eq!(session.memory_usage(&document).image_import_source_bytes, 0);
        session.render_editor_frame_to_buffer(&document, &mut editor);
        assert_eq!(&editor[center..center + 4], &[255, 255, 255, 255]);
        assert_eq!(document.tiles_allocated(), before_tiles);
        assert_eq!(session.history.resident_bytes(), before_history);
    }

    #[test]
    fn duplicate_import_preview_is_rejected_without_replacing_the_current_source() {
        let canvas = CanvasSize::new(128, 128).unwrap();
        let mut document = Document::new(
            "image-import-transaction-test",
            DocumentMode::Raster,
            canvas,
        )
        .unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        let mut session = DrawingSession::new(128, 128);
        session.add_layer(layer);
        session.prepare_viewport(&document, 64, 48);

        session
            .begin_image_import(&mut document, 1, 1, &[255, 0, 0, 255])
            .unwrap();
        assert!(matches!(
            session.begin_image_import(&mut document, 1, 1, &[0, 255, 0, 255]),
            Err(RpxError::InvalidArgument(_)),
        ));

        let mut editor = vec![0_u8; 64 * 48 * 4];
        session.render_editor_frame_to_buffer(&document, &mut editor);
        let center = (24 * 64 + 32) * 4;
        assert_eq!(&editor[center..center + 4], &[255, 0, 0, 255]);
        assert_eq!(document.tiles_allocated(), 0);
        session.cancel_image_import();
    }

    #[test]
    fn image_import_quad_screen_mapping_round_trips_and_invalid_updates_are_transactional() {
        let canvas = CanvasSize::new(256, 192).unwrap();
        let mut document = Document::new(
            "image-import-quad-screen-test",
            DocumentMode::Raster,
            canvas,
        )
        .unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        let mut session = DrawingSession::new(256, 192);
        session.add_layer(layer);
        session.prepare_viewport(&document, 320, 240);
        session.viewport.apply_pan(17.0, -9.0);
        session.viewport.apply_zoom(1.35, 142.0, 101.0);
        session.viewport.apply_rotation_at(11.0, 142.0, 101.0);
        session
            .begin_image_import(
                &mut document,
                2,
                2,
                &[
                    255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
                ],
            )
            .unwrap();

        let destination = TransformQuad::new(
            TransformPoint::new(34.0, 28.0),
            TransformPoint::new(210.0, 36.0),
            TransformPoint::new(198.0, 160.0),
            TransformPoint::new(42.0, 151.0),
        );
        session
            .image_import_preview
            .as_mut()
            .unwrap()
            .update_destination(destination)
            .unwrap();

        let screen_points = session.image_import_quad_screen().unwrap();
        let previous = session.image_import_preview.as_ref().unwrap().destination();
        session
            .update_image_import_quad_from_screen(screen_points)
            .unwrap();
        let round_tripped = session.image_import_preview.as_ref().unwrap().destination();
        // The screen API intentionally stores f32 coordinates because Android MotionEvent
        // and the viewport are float-based. A screen -> document -> screen round trip can
        // therefore differ by a few 1e-5 document units; compare geometrically, not by exact
        // f64 equality. This tolerance remains far below a visible pixel at normal zoom.
        const ROUND_TRIP_TOLERANCE: f64 = 1.0e-3;
        for (corner_index, (actual, expected)) in round_tripped
            .points()
            .into_iter()
            .zip(previous.points())
            .enumerate()
        {
            assert!(
                (actual.x - expected.x).abs() <= ROUND_TRIP_TOLERANCE,
                "screen-space round trip changed corner {corner_index} x: {actual:?} vs {expected:?}",
            );
            assert!(
                (actual.y - expected.y).abs() <= ROUND_TRIP_TOLERANCE,
                "screen-space round trip changed corner {corner_index} y: {actual:?} vs {expected:?}",
            );
        }
        // The screen round-trip itself is a valid update and establishes the latest
        // accepted f64 quad after f32 coordinate conversion. The invalid update below
        // must preserve this exact current value.
        let last_valid = round_tripped;

        let invalid_doc_points = [
            TransformPoint::new(20.0, 20.0),
            TransformPoint::new(220.0, 170.0),
            TransformPoint::new(20.0, 170.0),
            TransformPoint::new(220.0, 20.0),
        ];
        let mut invalid_screen_points = [0.0_f32; 8];
        for (index, point) in invalid_doc_points.iter().enumerate() {
            let screen = session
                .viewport
                .canvas_to_screen(point.x as f32, point.y as f32);
            invalid_screen_points[index * 2] = screen.0;
            invalid_screen_points[index * 2 + 1] = screen.1;
        }
        assert!(
            session
                .update_image_import_quad_from_screen(invalid_screen_points)
                .is_err()
        );
        assert_eq!(
            session.image_import_preview.as_ref().unwrap().destination(),
            last_valid,
            "invalid screen-space quad must not replace the last good transform",
        );
    }

    #[test]
    fn image_import_quad_screen_api_requires_a_live_preview() {
        let (_document, session, _) = setup();
        assert!(matches!(
            session.image_import_quad_screen(),
            Err(RpxError::InvalidArgument(message)) if message.contains("no image-import preview")
        ));
    }

    #[test]
    fn image_import_quad_update_requires_a_live_preview() {
        let (_document, mut session, _) = setup();
        assert!(matches!(
            session.update_image_import_quad_from_screen([
                0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0,
            ]),
            Err(RpxError::InvalidArgument(message)) if message.contains("no image-import preview")
        ));
    }

    #[test]
    fn oversized_image_import_returns_a_typed_resource_limit() {
        let canvas = CanvasSize::new(128, 128).unwrap();
        let mut document =
            Document::new("image-import-limit-test", DocumentMode::Raster, canvas).unwrap();
        let mut session = DrawingSession::new(128, 128);

        assert!(matches!(
            session.begin_image_import(&mut document, 4097, 4096, &[]),
            Err(RpxError::ResourceLimit { .. }),
        ));
        assert_eq!(document.tiles_allocated(), 0);
    }

    #[test]
    fn duplicate_layer_is_one_atomic_undo_redo_action() {
        let (mut document, mut session, base_layer) = setup();
        document.set_pixel(base_layer.0, 7, 9, 0xFFFF_0000).unwrap();

        let duplicate = session
            .duplicate_layer(&mut document, base_layer, "Layer 1 copy")
            .unwrap();
        assert_eq!(document.layer_ids(), &[base_layer, duplicate]);
        assert_eq!(session.active_layer_id(), Some(duplicate));
        assert_eq!(document.layer(duplicate).unwrap().name, "Layer 1 copy");
        assert_eq!(
            document.layer_store(duplicate).unwrap().pixel(7, 9),
            [255, 0, 0, 255]
        );

        assert!(session.undo(&mut document));
        assert!(document.layer(duplicate).is_none());
        assert_eq!(document.layer_ids(), &[base_layer]);
        assert_eq!(session.active_layer_id(), Some(base_layer));

        assert!(session.redo(&mut document));
        assert_eq!(document.layer_ids(), &[base_layer, duplicate]);
        assert_eq!(
            document.layer_store(duplicate).unwrap().pixel(7, 9),
            [255, 0, 0, 255]
        );
        assert_eq!(session.active_layer_id(), Some(duplicate));
    }

    #[test]
    fn merge_down_keeps_composited_pixels_and_is_one_atomic_undo_redo_action() {
        let (mut document, mut session, lower) = setup();
        let upper = document.add_layer("Top").unwrap();
        document.set_pixel(lower.0, 7, 9, 0xFF00_00FF).unwrap();
        document.set_pixel(upper.0, 7, 9, 0x80_FF0000).unwrap();
        document.set_pixel(upper.0, 31, 42, 0xFF00_FF00).unwrap();
        session.set_active_layer(&document, upper).unwrap();

        let merged = session.merge_layer_down(&mut document).unwrap();
        assert_eq!(merged, lower);
        assert_eq!(document.layer_ids(), &[lower]);
        assert_eq!(session.active_layer_id(), Some(lower));
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(7, 9),
            [128, 0, 127, 255],
            "the upper half-transparent red pixel must be composited over opaque blue",
        );
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(31, 42),
            [0, 255, 0, 255],
            "pixels that existed only in the upper layer must survive",
        );
        assert!(session.history.can_undo());
        assert!(!session.history.can_redo());

        assert!(session.undo(&mut document));
        assert_eq!(document.layer_ids(), &[lower, upper]);
        assert_eq!(session.active_layer_id(), Some(upper));
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(7, 9),
            [0, 0, 255, 255],
        );
        assert_eq!(
            document.layer_store(upper).unwrap().pixel(7, 9),
            [128, 0, 0, 128],
        );
        assert_eq!(
            document.layer_store(upper).unwrap().pixel(31, 42),
            [0, 255, 0, 255],
        );
        assert!(!session.history.can_undo());
        assert!(session.history.can_redo());

        assert!(session.redo(&mut document));
        assert_eq!(document.layer_ids(), &[lower]);
        assert_eq!(session.active_layer_id(), Some(lower));
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(7, 9),
            [128, 0, 127, 255],
        );
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(31, 42),
            [0, 255, 0, 255],
        );
        assert!(session.history.can_undo());
        assert!(!session.history.can_redo());
    }

    #[test]
    fn merge_down_bakes_layer_visibility_and_opacity_into_pixels() {
        let (mut document, mut session, lower) = setup();
        let upper = document.add_layer("Top").unwrap();
        document.set_pixel(lower.0, 12, 19, 0xFF00_00FF).unwrap();
        document.set_pixel(upper.0, 12, 19, 0x80_FF0000).unwrap();
        document.set_layer_opacity(lower, 0.5).unwrap();
        document.set_layer_opacity(upper, 0.75).unwrap();
        session.set_active_layer(&document, upper).unwrap();

        session.merge_layer_down(&mut document).unwrap();
        let merged = document.layer(lower).unwrap();
        assert_eq!(merged.opacity, 1.0);
        assert!(merged.visible);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(12, 19),
            [96, 0, 79, 176],
        );

        assert!(session.undo(&mut document));
        assert_eq!(document.layer(lower).unwrap().opacity, 0.5);
        assert_eq!(document.layer(upper).unwrap().opacity, 0.75);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(12, 19),
            [0, 0, 255, 255]
        );
        assert_eq!(
            document.layer_store(upper).unwrap().pixel(12, 19),
            [128, 0, 0, 128]
        );

        assert!(session.redo(&mut document));
        assert_eq!(document.layer(lower).unwrap().opacity, 1.0);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(12, 19),
            [96, 0, 79, 176],
        );
    }

    #[test]
    fn merge_down_undo_redo_restores_lower_layer_visibility_and_opacity() {
        let (mut document, mut session, lower) = setup();
        let upper = document.add_layer("Top").unwrap();
        document.set_pixel(lower.0, 12, 19, 0xFF00_00FF).unwrap();
        document.set_pixel(upper.0, 12, 19, 0x80_FF0000).unwrap();
        document.set_layer_visible(lower, false).unwrap();
        document.set_layer_opacity(lower, 0.4).unwrap();
        document.set_layer_opacity(upper, 0.8).unwrap();
        session.set_active_layer(&document, upper).unwrap();

        session.merge_layer_down(&mut document).unwrap();
        let merged = document.layer(lower).unwrap();
        assert!(merged.visible);
        assert_eq!(merged.opacity, 1.0);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(12, 19),
            [102, 0, 0, 102]
        );

        assert!(session.undo(&mut document));
        let restored_lower = document.layer(lower).unwrap();
        assert!(!restored_lower.visible);
        assert_eq!(restored_lower.opacity, 0.4);
        assert!(document.layer(upper).unwrap().visible);
        assert_eq!(document.layer(upper).unwrap().opacity, 0.8);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(12, 19),
            [0, 0, 255, 255]
        );
        assert_eq!(
            document.layer_store(upper).unwrap().pixel(12, 19),
            [128, 0, 0, 128]
        );

        assert!(session.redo(&mut document));
        let redone_lower = document.layer(lower).unwrap();
        assert!(redone_lower.visible);
        assert_eq!(redone_lower.opacity, 1.0);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(12, 19),
            [102, 0, 0, 102]
        );
    }

    #[test]
    fn merge_down_rejects_locked_layers_without_mutating_the_document() {
        let (mut document, mut session, lower) = setup();
        let upper = document.add_layer("Locked top").unwrap();
        document.set_pixel(lower.0, 4, 5, 0xFFFF_0000).unwrap();
        document.set_pixel(upper.0, 4, 5, 0xFF00_00FF).unwrap();
        document.set_layer_locked(upper, true).unwrap();
        session.set_active_layer(&document, upper).unwrap();

        assert!(session.merge_layer_down(&mut document).is_err());
        assert_eq!(document.layer_ids(), &[lower, upper]);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(4, 5),
            [255, 0, 0, 255]
        );
        assert_eq!(
            document.layer_store(upper).unwrap().pixel(4, 5),
            [0, 0, 255, 255]
        );
        assert!(document.layer(upper).unwrap().locked);
        assert_eq!(session.active_layer_id(), Some(upper));
        assert!(!session.history.can_undo());
        assert!(!session.history.can_redo());
    }

    #[test]
    fn merge_down_tile_budget_failure_is_transactional() {
        use core_model::TileMemoryBudget;

        const TILE_BYTES: usize = 256 * 256 * 4;
        let canvas = CanvasSize::new(512, 256).unwrap();
        let budget = Arc::new(TileMemoryBudget::new(TILE_BYTES * 2));
        let mut document = Document::new_with_tile_memory_budget(
            "merge-down-budget",
            DocumentMode::Raster,
            canvas,
            Arc::clone(&budget),
        )
        .unwrap();
        let lower = document.add_layer("Bottom").unwrap();
        let upper = document.add_layer("Top").unwrap();
        document.set_pixel(lower.0, 10, 10, 0xFFFF_0000).unwrap();
        document.set_pixel(upper.0, 300, 10, 0xFF00_00FF).unwrap();

        let mut session = DrawingSession::new(512, 256);
        session.add_layer(lower);
        session.set_active_layer(&document, upper).unwrap();
        assert_eq!(budget.used_bytes(), TILE_BYTES * 2);

        assert!(matches!(
            session.merge_layer_down(&mut document),
            Err(RpxError::ResourceLimit { .. })
        ));
        assert_eq!(document.layer_ids(), &[lower, upper]);
        assert_eq!(
            document.layer_store(lower).unwrap().pixel(10, 10),
            [255, 0, 0, 255]
        );
        assert_eq!(
            document.layer_store(upper).unwrap().pixel(300, 10),
            [0, 0, 255, 255]
        );
        assert_eq!(budget.used_bytes(), TILE_BYTES * 2);
        assert!(!session.history.can_undo());
        assert!(!session.history.can_redo());
    }

    #[test]
    fn applying_import_creates_one_layer_and_one_atomic_undo_redo_action() {
        let (mut document, mut session, base_layer) = setup();
        let source = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        session
            .begin_image_import(&mut document, 2, 2, &source)
            .unwrap();
        let layer = session
            .apply_image_import(&mut document, "Imported")
            .unwrap();

        assert_eq!(document.layer_ids().len(), 2);
        assert_eq!(session.active_layer_id(), Some(layer));
        assert_eq!(document.layer(layer).unwrap().name, "Imported");
        assert!(!document.layer_store(layer).unwrap().is_empty());
        assert_eq!(document.layer_store(base_layer).unwrap().len(), 0);
        assert!(session.history.can_undo());
        assert!(!session.history.can_redo());
        assert_eq!(session.memory_usage(&document).image_import_source_bytes, 0);

        assert!(session.undo(&mut document));
        assert_eq!(document.layer_ids(), &[base_layer]);
        assert_eq!(session.active_layer_id(), Some(base_layer));
        assert!(!session.history.can_undo());
        assert!(session.history.can_redo());

        assert!(session.redo(&mut document));
        assert_eq!(document.layer_ids().len(), 2);
        assert_eq!(document.layer_ids()[1], layer);
        assert_eq!(document.layer(layer).unwrap().name, "Imported");
        assert!(!document.layer_store(layer).unwrap().is_empty());
        assert_eq!(session.active_layer_id(), Some(layer));
        assert!(!session.history.can_redo());
    }

    #[test]
    fn import_tile_budget_failure_rolls_back_layer_and_preserves_redo_history() {
        use core_model::TileMemoryBudget;
        const TILE_BYTES: usize = 256 * 256 * 4;

        let canvas = CanvasSize::new(256, 256).unwrap();
        let budget = Arc::new(TileMemoryBudget::new(TILE_BYTES));
        let mut document = Document::new_with_tile_memory_budget(
            "image-import-rollback",
            DocumentMode::Raster,
            canvas,
            budget,
        )
        .unwrap();
        let base_layer = document.add_layer("Base").unwrap();
        document.set_pixel(base_layer.0, 4, 4, 0xFFFF_0000).unwrap();

        let mut session = DrawingSession::new(256, 256);
        session.add_layer(base_layer);
        session.set_active_layer(&document, base_layer).unwrap();
        let before = document.layer_store(base_layer).unwrap().snapshot();
        let coord = TileCoord::new(0, 0);
        assert!(session.history.push(StrokeEntry {
            tiles: vec![TileSnapshot {
                layer: base_layer,
                coord,
                before: None
            }],
        }));
        assert!(session.undo(&mut document));
        assert!(session.history.can_redo());
        let history_bytes = session.history.resident_bytes();
        let base_pixels_after_undo = document.layer_store(base_layer).unwrap().pixel(4, 4);
        assert_eq!(base_pixels_after_undo, [0, 0, 0, 0]);
        drop(before);

        session
            .begin_image_import(&mut document, 1, 1, &[0, 255, 0, 255])
            .unwrap();
        let layer_count = document.layer_ids().len();
        let error = session
            .apply_image_import(&mut document, "Must roll back")
            .unwrap_err();
        assert!(matches!(error, RpxError::ResourceLimit { .. }));
        assert_eq!(document.layer_ids().len(), layer_count);
        assert_eq!(document.tiles_allocated(), 0);
        assert_eq!(
            document.layer_store(base_layer).unwrap().pixel(4, 4),
            [0, 0, 0, 0]
        );
        assert_eq!(session.history.resident_bytes(), history_bytes);
        assert!(
            session.history.can_redo(),
            "a failed Apply must not clear Redo"
        );
        assert_eq!(session.active_layer_id(), Some(base_layer));
        assert!(session.memory_usage(&document).image_import_source_bytes > 0);
        assert!(
            !session.redo(&mut document),
            "history is intentionally blocked while the import preview is active"
        );
        session.cancel_image_import();
        assert!(
            session.redo(&mut document),
            "the pre-existing Redo action must remain usable after cancelling the preview"
        );
        assert_eq!(
            document.layer_store(base_layer).unwrap().pixel(4, 4),
            [255, 0, 0, 255]
        );
    }

    #[test]
    fn import_operation_pixel_limit_rejects_before_creating_a_layer() {
        let canvas = CanvasSize::new(4097, 4097).unwrap();
        let mut document =
            Document::new("image-import-operation-bound", DocumentMode::Raster, canvas).unwrap();
        let base = document.add_layer("Base").unwrap();
        let mut session = DrawingSession::new(4097, 4097);
        session.add_layer(base);
        session
            .begin_image_import(&mut document, 1, 1, &[255, 255, 255, 255])
            .unwrap();

        let error = session
            .apply_image_import(&mut document, "Too large")
            .unwrap_err();
        assert!(matches!(error, RpxError::ResourceLimit { .. }));
        assert_eq!(document.layer_ids(), &[base]);
        assert_eq!(document.tiles_allocated(), 0);
        assert!(!session.history.can_undo());
        assert!(session.memory_usage(&document).image_import_source_bytes > 0);
    }

    #[test]
    fn failed_history_reservation_does_not_mutate_existing_undo_or_redo_stacks() {
        use core_history::HistoryMemoryBudget;
        const TILE_BYTES: usize = 256 * 256 * 4;

        let canvas = CanvasSize::new(512, 256).unwrap();
        let mut document =
            Document::new("history-reservation-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Base").unwrap();
        let shared = Arc::new(HistoryMemoryBudget::new(TILE_BYTES));
        let mut history = History::with_shared_budget(TILE_BYTES, Arc::clone(&shared));
        assert!(history.push(StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(0, 0),
                before: None
            }],
        }));
        assert!(history.undo(&mut document));
        let before = history.resident_bytes();
        // The shared reservation is occupied by the pre-existing Redo branch;
        // the two-tile created layer is larger than this history's one-tile cap.
        let imported_layer = document.add_layer("temporary").unwrap();
        document
            .set_pixel(imported_layer.0, 0, 0, 0xFFFFFFFF)
            .unwrap();
        document
            .set_pixel(imported_layer.0, 300, 0, 0xFFFFFFFF)
            .unwrap();
        let imported_snapshot = document.snapshot_layer(imported_layer).unwrap();
        let error = history.push_created_layer(imported_snapshot).unwrap_err();
        assert_eq!(error.budget_bytes, TILE_BYTES);
        assert_eq!(history.resident_bytes(), before);
        assert!(history.can_redo());
        assert!(!history.can_undo());
        assert_eq!(document.layer_ids().len(), 2);
        document.remove_layer(imported_layer).unwrap();
    }
}
