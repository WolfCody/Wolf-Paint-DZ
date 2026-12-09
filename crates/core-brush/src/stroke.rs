use crate::brush::{Brush, StylusInput};
use crate::stroke_buffer::{DEFAULT_ACTIVE_STROKE_BUDGET_BYTES, StrokeBuffer, StrokeMemoryBudget};
use crate::{StrokeError, StrokeTileSnapshot};
use core_raster::tile_store::TileStore;
use std::sync::Arc;

const MIN_DAB_SCREEN_SPACING: f32 = 0.5;
const MAX_DABS_PER_MOVE: usize = 4096;
const MIN_ZOOM: f32 = 1.0 / 1024.0;
const MAX_ZOOM: f32 = 64.0;

fn effective_dab_spacing(brush: &Brush, zoom: f32, distance: f32, distance_acc: f32) -> f32 {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    };
    let configured = brush.size * brush.spacing;
    let configured = if configured.is_finite() {
        configured.clamp(0.5, 128.0)
    } else {
        0.5
    };
    let pixel_limited = MIN_DAB_SCREEN_SPACING / zoom;
    let path_limited = (distance + distance_acc).max(0.0) / MAX_DABS_PER_MOVE as f32;
    configured.max(pixel_limited).max(path_limited).max(0.5)
}

pub struct StrokeState {
    last_x: f32,
    last_y: f32,
    last_pressure: f32,
    last_stylus_input: StylusInput,
    distance_acc: f32,
    last_spacing: f32,
    brush: Brush,
    buffer: StrokeBuffer,
}

impl StrokeState {
    /// Capacity-based estimate for sparse/dense coverage and touched-tile snapshot metadata.
    pub fn coverage_buffer_bytes(&self) -> usize {
        self.buffer.resident_bytes()
    }

    /// Number of tiles with allocated high-precision coverage.
    pub fn coverage_tile_count(&self) -> usize {
        self.buffer.tile_count()
    }

    /// Number of original tile handles retained for live-preview rollback.
    pub fn snapshot_tile_count(&self) -> usize {
        self.buffer.snapshot_tile_count()
    }

    /// Detached tile payloads retained for rollback of the live preview.
    pub fn snapshot_bytes_against(&self, current: &TileStore) -> usize {
        self.buffer.snapshot_bytes_against(current)
    }

    /// Cancels the stroke by restoring only tiles changed by the live preview.
    pub fn cancel(self, store: &mut TileStore) {
        self.buffer.cancel(store);
    }

    pub fn begin(
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
    ) -> Result<Self, StrokeError> {
        Self::begin_internal(
            x,
            y,
            pressure,
            StylusInput::default(),
            store,
            canvas_w,
            canvas_h,
            brush,
            DEFAULT_ACTIVE_STROKE_BUDGET_BYTES,
            None,
        )
    }

    /// Starts a stroke with an initial native stylus orientation sample.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_with_stylus_input(
        x: f32,
        y: f32,
        pressure: f32,
        stylus_input: StylusInput,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
    ) -> Result<Self, StrokeError> {
        Self::begin_internal(
            x,
            y,
            pressure,
            stylus_input,
            store,
            canvas_w,
            canvas_h,
            brush,
            DEFAULT_ACTIVE_STROKE_BUDGET_BYTES,
            None,
        )
    }

    /// Starts a stroke subject to an engine-wide reservation budget as well as
    /// the default per-stroke cap. All strokes created with the same budget share it.
    #[allow(clippy::too_many_arguments)] // Mirrors the raster stroke input contract without allocating a parameter bundle.
    pub fn begin_with_shared_budget(
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        shared_budget: Arc<StrokeMemoryBudget>,
    ) -> Result<Self, StrokeError> {
        Self::begin_internal(
            x,
            y,
            pressure,
            StylusInput::default(),
            store,
            canvas_w,
            canvas_h,
            brush,
            DEFAULT_ACTIVE_STROKE_BUDGET_BYTES,
            Some(shared_budget),
        )
    }

    /// Starts a stylus stroke while reserving from the engine-wide active-stroke budget.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_with_shared_budget_and_stylus_input(
        x: f32,
        y: f32,
        pressure: f32,
        stylus_input: StylusInput,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        shared_budget: Arc<StrokeMemoryBudget>,
    ) -> Result<Self, StrokeError> {
        Self::begin_internal(
            x,
            y,
            pressure,
            stylus_input,
            store,
            canvas_w,
            canvas_h,
            brush,
            DEFAULT_ACTIVE_STROKE_BUDGET_BYTES,
            Some(shared_budget),
        )
    }

    /// Test-only constructor for exercising per-stroke reservation failures.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)] // Test helper exposes the exact budget/geometry inputs under test.
    pub(crate) fn begin_with_budget(
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        budget_bytes: usize,
    ) -> Result<Self, StrokeError> {
        Self::begin_internal(
            x,
            y,
            pressure,
            StylusInput::default(),
            store,
            canvas_w,
            canvas_h,
            brush,
            budget_bytes,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)] // Shared internal constructor keeps the hot stroke setup allocation-free.
    fn begin_internal(
        x: f32,
        y: f32,
        pressure: f32,
        stylus_input: StylusInput,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        budget_bytes: usize,
        shared_budget: Option<Arc<StrokeMemoryBudget>>,
    ) -> Result<Self, StrokeError> {
        let brush = brush.clone();
        let pressure = pressure.clamp(0.01, 1.0);
        let stylus_input = stylus_input.sanitized();
        let mut buffer = match shared_budget {
            Some(shared_budget) => StrokeBuffer::with_shared_budget(budget_bytes, shared_budget),
            None => StrokeBuffer::with_budget(budget_bytes),
        };
        if let Err(error) = buffer.accumulate_dab_and_preview_with_stylus_input(
            store,
            canvas_w,
            canvas_h,
            &brush,
            x,
            y,
            pressure,
            stylus_input,
        ) {
            buffer.cancel(store);
            return Err(error);
        }

        Ok(Self {
            last_x: x,
            last_y: y,
            last_pressure: pressure,
            last_stylus_input: stylus_input,
            distance_acc: 0.0,
            last_spacing: effective_dab_spacing(&brush, 1.0, 0.0, 0.0),
            brush,
            buffer,
        })
    }

    fn rollback_after_error(&mut self, store: &mut TileStore) {
        std::mem::take(&mut self.buffer).cancel(store);
    }

    /// Resamples a path using the legacy 1:1 viewport scale.
    ///
    /// Callers that know the active viewport should prefer [`Self::move_to_with_zoom`]
    /// so sub-pixel strokes are not oversampled when the canvas is zoomed far out.
    pub fn move_to(
        &mut self,
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
    ) -> Result<(), StrokeError> {
        self.move_to_with_zoom([x, y], pressure, store, [canvas_w, canvas_h], 1.0)
    }

    /// Resamples a pointer path using the current canvas zoom.
    ///
    /// The spacing is never smaller than half a screen pixel, and one input
    /// segment is capped at [`MAX_DABS_PER_MOVE`] samples. If a segment is
    /// unusually long, its spacing is increased for that segment instead of
    /// allowing the UI thread to execute an unbounded dab loop.
    pub fn move_to_with_zoom(
        &mut self,
        position: [f32; 2],
        pressure: f32,
        store: &mut TileStore,
        canvas_size: [u32; 2],
        zoom: f32,
    ) -> Result<(), StrokeError> {
        self.move_to_with_zoom_and_stylus_input(
            position,
            pressure,
            StylusInput::default(),
            store,
            canvas_size,
            zoom,
        )
    }

    /// Resamples pointer geometry and tilt axes together so every generated dab
    /// reflects the interpolated physical stylus orientation.
    pub fn move_to_with_zoom_and_stylus_input(
        &mut self,
        position: [f32; 2],
        pressure: f32,
        stylus_input: StylusInput,
        store: &mut TileStore,
        canvas_size: [u32; 2],
        zoom: f32,
    ) -> Result<(), StrokeError> {
        let [x, y] = position;
        let [canvas_w, canvas_h] = canvas_size;
        if !x.is_finite() || !y.is_finite() || !pressure.is_finite() {
            return Ok(());
        }

        let pressure = pressure.clamp(0.01, 1.0);
        let stylus_input = stylus_input.sanitized();
        let dx = x - self.last_x;
        let dy = y - self.last_y;
        let distance = dx.hypot(dy);

        // Finite endpoints can still produce an infinite delta (for example,
        // opposite-sign values near f32::MAX). Re-anchor instead of entering a
        // non-terminating resampling loop or feeding NaNs into raster geometry.
        if !distance.is_finite() {
            self.last_x = x;
            self.last_y = y;
            self.last_pressure = pressure;
            self.last_stylus_input = stylus_input;
            self.distance_acc = 0.0;
            self.last_spacing = effective_dab_spacing(&self.brush, zoom, 0.0, 0.0);
            return Ok(());
        }

        if distance <= f32::EPSILON {
            if ((pressure - self.last_pressure).abs() >= 0.02
                || stylus_input != self.last_stylus_input)
                && let Err(error) = self.buffer.accumulate_dab_and_preview_with_stylus_input(
                    store,
                    canvas_w,
                    canvas_h,
                    &self.brush,
                    x,
                    y,
                    pressure,
                    stylus_input,
                )
            {
                self.rollback_after_error(store);
                return Err(error);
            }
            self.last_pressure = pressure;
            self.last_stylus_input = stylus_input;
            return Ok(());
        }

        let spacing = effective_dab_spacing(&self.brush, zoom, distance, self.distance_acc);
        if !self.last_spacing.is_finite()
            || self.last_spacing <= 0.0
            || (spacing - self.last_spacing).abs() > f32::EPSILON * spacing.max(self.last_spacing)
        {
            // distance_acc is measured in canvas pixels, not as a fraction of
            // the previous spacing. Restart the phase when zoom or the safety
            // cap changes the step so an old remainder cannot create stacked
            // dabs at the next input point.
            self.distance_acc = 0.0;
        }
        self.last_spacing = spacing;
        let mut distance_to_next_dab = spacing - self.distance_acc;
        while distance_to_next_dab <= distance {
            let t = (distance_to_next_dab / distance).clamp(0.0, 1.0);
            let dab_x = self.last_x + dx * t;
            let dab_y = self.last_y + dy * t;
            let dab_pressure = self.last_pressure + (pressure - self.last_pressure) * t;
            let dab_stylus_input = self.last_stylus_input.interpolate(stylus_input, t);
            if let Err(error) = self.buffer.accumulate_dab_and_preview_with_stylus_input(
                store,
                canvas_w,
                canvas_h,
                &self.brush,
                dab_x,
                dab_y,
                dab_pressure.clamp(0.01, 1.0),
                dab_stylus_input,
            ) {
                self.rollback_after_error(store);
                return Err(error);
            }
            distance_to_next_dab += spacing;
        }

        self.distance_acc = (self.distance_acc + distance) % spacing;
        self.last_x = x;
        self.last_y = y;
        self.last_pressure = pressure;
        self.last_stylus_input = stylus_input;
        Ok(())
    }

    /// Replaces the live RGBA8 preview with one composite from the u16 coverage
    /// buffer, so the finished stroke is based on the original layer pixels.
    pub fn end(
        mut self,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
    ) -> Result<Vec<StrokeTileSnapshot>, StrokeError> {
        if self.distance_acc > 0.001
            && let Err(error) = self.buffer.accumulate_dab_and_preview_with_stylus_input(
                store,
                canvas_w,
                canvas_h,
                &self.brush,
                self.last_x,
                self.last_y,
                self.last_pressure,
                self.last_stylus_input,
            )
        {
            self.buffer.cancel(store);
            return Err(error);
        }

        self.buffer.commit(store, &self.brush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Brush;
    use core_raster::TileCoord;

    #[test]
    fn finite_extreme_negative_coordinates_do_not_overflow_pixel_rect_origin() {
        let mut store = TileStore::new();
        let brush = Brush::default();

        let stroke = StrokeState::begin(-f32::MAX, -f32::MAX, 1.0, &mut store, 64, 64, &brush)
            .expect("finite coordinates outside the canvas should be ignored safely");

        assert!(store.is_empty());
        stroke.cancel(&mut store);
    }

    #[test]
    fn oversized_finite_brush_is_clamped_before_integer_bounds_are_built() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: f32::MAX,
            hardness: 1.0,
            ..Brush::default()
        };

        let stroke = StrokeState::begin(32.0, 32.0, 1.0, &mut store, 64, 64, &brush)
            .expect("finite oversized brush should be bounded safely");

        assert_eq!(store.pixel(32, 32)[3], 255);
        stroke.cancel(&mut store);
        assert!(store.is_empty());
    }

    #[test]
    fn zoom_out_keeps_dab_spacing_at_least_half_a_screen_pixel() {
        let brush = Brush {
            size: 1.0,
            spacing: 0.25,
            ..Brush::default()
        };

        let at_one_to_one = effective_dab_spacing(&brush, 1.0, 0.0, 0.0);
        let at_minimum_zoom = effective_dab_spacing(&brush, MIN_ZOOM, 0.0, 0.0);
        let zoomed_in = effective_dab_spacing(&brush, 8.0, 0.0, 0.0);

        assert!((at_one_to_one - 0.5).abs() <= f32::EPSILON);
        assert!((at_minimum_zoom * MIN_ZOOM - MIN_DAB_SCREEN_SPACING).abs() < 0.0001);
        assert!((zoomed_in - 0.5).abs() <= f32::EPSILON);
    }

    #[test]
    fn changing_zoom_restarts_spacing_phase_in_canvas_units() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 1.0,
            spacing: 0.25,
            ..Brush::default()
        };
        let mut stroke = StrokeState::begin(20.0, 20.0, 1.0, &mut store, 64, 64, &brush).unwrap();

        // Simulate a partial interval at 1:1, then zoom far out before the next
        // sample. A canvas-space remainder must not be scaled as a percentage.
        stroke.distance_acc = 0.25;
        stroke.last_spacing = 0.5;
        stroke
            .move_to_with_zoom([30.0, 20.0], 1.0, &mut store, [64, 64], MIN_ZOOM)
            .unwrap();

        assert!((stroke.last_spacing - 512.0).abs() < 0.001);
        assert!((stroke.distance_acc - 10.0).abs() < 0.001);
    }

    #[test]
    fn a_single_pointer_segment_cannot_exceed_the_dab_work_limit() {
        let brush = Brush {
            size: 1.0,
            spacing: 0.25,
            ..Brush::default()
        };
        let distance = 1_000_000.0;
        let spacing = effective_dab_spacing(&brush, 1.0, distance, 0.0);

        assert!(
            (distance / spacing).ceil() <= MAX_DABS_PER_MOVE as f32,
            "a pathological segment must be capped at {MAX_DABS_PER_MOVE} dabs",
        );
    }

    #[test]
    fn overflowing_finite_pointer_delta_reanchors_without_drawing() {
        let mut store = TileStore::new();
        let brush = Brush::default();
        let mut stroke = StrokeState::begin(0.0, 0.0, 1.0, &mut store, 64, 64, &brush).unwrap();

        stroke
            .move_to_with_zoom([f32::MAX, f32::MAX], 1.0, &mut store, [64, 64], MIN_ZOOM)
            .unwrap();

        assert_eq!(stroke.last_x, f32::MAX);
        assert_eq!(stroke.last_y, f32::MAX);
        assert_eq!(stroke.distance_acc, 0.0);
        assert_eq!(store.pixel(0, 0)[3], 255);
    }

    #[test]
    fn interpolates_pressure_between_resampled_dabs() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 20.0,
            spacing: 0.25,
            hardness: 1.0,
            ..Brush::default()
        };

        let mut stroke = StrokeState::begin(10.0, 20.0, 0.2, &mut store, 64, 64, &brush).unwrap();
        stroke.move_to(30.0, 20.0, 1.0, &mut store, 64, 64).unwrap();
        let _committed_tiles = stroke.end(&mut store, 64, 64).unwrap();

        // The interpolated dabs at x=15 and x=20 reach y=23; pressure also
        // changes opacity and neighbouring dabs overlap, so the exact alpha is not 255.
        assert!(store.pixel(15, 23)[3] > 0);
        assert_eq!(store.pixel(10, 23)[3], 0);
    }

    #[test]
    fn paints_the_last_input_point_even_when_it_is_between_spacing_steps() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 20.0,
            spacing: 0.25,
            hardness: 1.0,
            ..Brush::default()
        };

        let mut stroke = StrokeState::begin(10.0, 20.0, 1.0, &mut store, 64, 64, &brush).unwrap();
        stroke.move_to(32.0, 20.0, 1.0, &mut store, 64, 64).unwrap();
        stroke.end(&mut store, 64, 64).unwrap();

        assert_eq!(store.pixel(32, 20)[3], 255);
    }

    #[test]
    fn stroke_preview_is_visible_before_end_and_final_pixels_use_u16_coverage() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 2.0,
            hardness: 1.0,
            opacity: 0.5,
            flow: 0.5,
            ..Brush::default()
        };

        let stroke = StrokeState::begin(20.0, 20.0, 1.0, &mut store, 64, 64, &brush).unwrap();
        assert!(
            store.pixel(20, 20)[3] > 0,
            "live preview must remain responsive"
        );

        // A subsequent pressure sample contributes to the same high-precision buffer.
        let mut stroke = stroke;
        stroke.move_to(21.0, 20.0, 1.0, &mut store, 64, 64).unwrap();
        stroke.end(&mut store, 64, 64).unwrap();

        assert!(store.pixel(20, 20)[3] > 0);
        assert!(store.pixel(21, 20)[3] > 0);
    }

    #[test]
    fn brush_settings_are_snapshotted_when_a_stroke_begins() {
        let mut store = TileStore::new();
        let mut brush = Brush {
            size: 4.0,
            hardness: 1.0,
            color: [255, 0, 0, 255],
            ..Brush::default()
        };

        let mut stroke = StrokeState::begin(10.0, 10.0, 1.0, &mut store, 64, 64, &brush).unwrap();
        brush.color = [0, 0, 255, 255];
        assert_eq!(brush.color, [0, 0, 255, 255]);
        stroke.move_to(14.0, 10.0, 1.0, &mut store, 64, 64).unwrap();
        stroke.end(&mut store, 64, 64).unwrap();

        let pixel = store.pixel(14, 10);
        assert!(pixel[0] > 0, "the stroke retains its initial red colour");
        assert_eq!(
            pixel[2], 0,
            "mid-stroke settings changes affect only the next stroke"
        );
    }

    #[test]
    fn stroke_end_returns_sorted_tile_snapshots_only() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 20.0,
            hardness: 1.0,
            ..Brush::default()
        };

        // This dab straddles the x=256 tile boundary.
        let stroke = StrokeState::begin(255.0, 128.0, 1.0, &mut store, 512, 256, &brush).unwrap();
        let changed_tiles = stroke.end(&mut store, 512, 256).unwrap();

        assert_eq!(
            changed_tiles
                .iter()
                .map(|snapshot| snapshot.coord)
                .collect::<Vec<_>>(),
            vec![TileCoord::new(0, 0), TileCoord::new(1, 0)],
        );
        assert!(
            changed_tiles
                .iter()
                .all(|snapshot| snapshot.before.is_none())
        );
    }

    #[test]
    fn cancellation_removes_preview_tiles_that_did_not_exist_before_the_stroke() {
        let mut store = TileStore::new();
        store.set_pixel(10, 10, [255, 0, 0, 255]);
        let brush = Brush::default();

        let stroke = StrokeState::begin(300.0, 100.0, 1.0, &mut store, 512, 256, &brush).unwrap();
        assert!(store.contains(TileCoord::new(1, 0)));
        stroke.cancel(&mut store);

        assert_eq!(store.len(), 1);
        assert_eq!(store.pixel(10, 10), [255, 0, 0, 255]);
        assert!(!store.contains(TileCoord::new(1, 0)));
    }

    #[test]
    fn begin_rejects_a_stroke_that_exceeds_its_budget_and_restores_preview() {
        use crate::stroke_buffer::{
            COVERAGE_TILE_RESERVATION_BYTES, PREVIEW_TILE_RESERVATION_BYTES,
        };

        let mut store = TileStore::new();
        store.set_pixel(250, 128, [220, 40, 30, 255]);
        store.set_pixel(260, 128, [30, 80, 220, 255]);
        let before = store.snapshot();
        let brush = Brush {
            size: 400.0,
            hardness: 1.0,
            ..Brush::default()
        };
        let one_tile_budget = COVERAGE_TILE_RESERVATION_BYTES + PREVIEW_TILE_RESERVATION_BYTES;

        let result = StrokeState::begin_with_budget(
            256.0,
            128.0,
            1.0,
            &mut store,
            512,
            256,
            &brush,
            one_tile_budget,
        );

        assert!(matches!(
            result,
            Err(StrokeError::MemoryBudgetExceeded { .. })
        ));
        assert_eq!(store.pixel(250, 128), before.pixel(250, 128));
        assert_eq!(store.pixel(260, 128), before.pixel(260, 128));
        assert_eq!(store.len(), before.len());
    }

    #[test]
    fn move_rolls_back_the_whole_stroke_when_a_new_tile_exceeds_budget() {
        use crate::stroke_buffer::{
            COVERAGE_TILE_RESERVATION_BYTES, PREVIEW_TILE_RESERVATION_BYTES,
        };

        let mut store = TileStore::new();
        store.set_pixel(250, 128, [220, 40, 30, 255]);
        store.set_pixel(260, 128, [30, 80, 220, 255]);
        let before = store.snapshot();
        let brush = Brush {
            size: 18.0,
            spacing: 0.25,
            hardness: 1.0,
            ..Brush::default()
        };
        let one_tile_budget = COVERAGE_TILE_RESERVATION_BYTES + PREVIEW_TILE_RESERVATION_BYTES;

        let mut stroke = StrokeState::begin_with_budget(
            240.0,
            128.0,
            1.0,
            &mut store,
            512,
            256,
            &brush,
            one_tile_budget,
        )
        .unwrap();
        let result = stroke.move_to(270.0, 128.0, 1.0, &mut store, 512, 256);

        assert!(matches!(
            result,
            Err(StrokeError::MemoryBudgetExceeded { .. })
        ));
        assert_eq!(store.pixel(250, 128), before.pixel(250, 128));
        assert_eq!(store.pixel(260, 128), before.pixel(260, 128));
        assert_eq!(store.len(), before.len());
    }

    #[test]
    fn shared_tile_budget_rejects_cow_preview_and_restores_original_pixels() {
        use core_raster::{TILE_BYTES, TileMemoryBudget};
        use std::sync::Arc;

        let budget = Arc::new(TileMemoryBudget::new(TILE_BYTES));
        let mut store = TileStore::with_budget(Arc::clone(&budget));
        store.set_pixel(20, 20, [255, 0, 0, 255]);
        let brush = Brush {
            size: 8.0,
            hardness: 1.0,
            ..Brush::default()
        };

        let result = StrokeState::begin(20.0, 20.0, 1.0, &mut store, 256, 256, &brush);

        assert!(matches!(
            result,
            Err(StrokeError::TileMemoryBudgetExceeded { .. })
        ));
        assert_eq!(store.pixel(20, 20), [255, 0, 0, 255]);
        assert_eq!(store.len(), 1);
        assert_eq!(budget.used_bytes(), TILE_BYTES);
    }

    #[test]
    fn active_stroke_exposes_coverage_memory_usage() {
        let mut store = TileStore::new();
        let brush = Brush::default();
        let stroke = StrokeState::begin(20.0, 20.0, 1.0, &mut store, 64, 64, &brush).unwrap();

        assert_eq!(stroke.coverage_tile_count(), 1);
        assert!(stroke.coverage_buffer_bytes() > 0);
        assert!(stroke.coverage_buffer_bytes() < 256 * 256 * 2);
    }

    #[test]
    fn engine_wide_active_stroke_budget_is_shared_and_released_after_cancel_and_commit() {
        use crate::stroke_buffer::{
            COVERAGE_TILE_RESERVATION_BYTES, PREVIEW_TILE_RESERVATION_BYTES,
        };
        use std::sync::Arc;

        let one_tile = COVERAGE_TILE_RESERVATION_BYTES + PREVIEW_TILE_RESERVATION_BYTES;
        let budget = Arc::new(StrokeMemoryBudget::new(one_tile));
        let brush = Brush {
            size: 4.0,
            hardness: 1.0,
            ..Brush::default()
        };
        let mut first_store = TileStore::new();
        let mut second_store = TileStore::new();

        let first = StrokeState::begin_with_shared_budget(
            20.0,
            20.0,
            1.0,
            &mut first_store,
            64,
            64,
            &brush,
            Arc::clone(&budget),
        )
        .unwrap();
        assert_eq!(budget.used_bytes(), one_tile);
        assert!(
            first_store.pixel(20, 20)[3] > 0,
            "first live preview should be visible"
        );

        let second = StrokeState::begin_with_shared_budget(
            20.0,
            20.0,
            1.0,
            &mut second_store,
            64,
            64,
            &brush,
            Arc::clone(&budget),
        );
        assert!(matches!(
            second,
            Err(StrokeError::EngineMemoryBudgetExceeded {
                requested_bytes,
                budget_bytes,
            }) if requested_bytes == one_tile * 2 && budget_bytes == one_tile
        ));
        assert_eq!(
            second_store.len(),
            0,
            "rejected stroke must not mutate its document"
        );

        // Cancel releases the shared lease and restores the preview.
        first.cancel(&mut first_store);
        assert_eq!(budget.used_bytes(), 0);
        assert!(first_store.is_empty());

        // The released reservation can be reused by a different document; commit
        // also releases it after the temporary coverage has been applied.
        let second = StrokeState::begin_with_shared_budget(
            20.0,
            20.0,
            1.0,
            &mut second_store,
            64,
            64,
            &brush,
            Arc::clone(&budget),
        )
        .unwrap();
        assert_eq!(budget.used_bytes(), one_tile);
        second.end(&mut second_store, 64, 64).unwrap();
        assert_eq!(budget.used_bytes(), 0);
        assert!(second_store.pixel(20, 20)[3] > 0);
    }

    #[test]
    fn concurrent_strokes_cannot_overbook_the_engine_wide_budget() {
        use crate::stroke_buffer::{
            COVERAGE_TILE_RESERVATION_BYTES, PREVIEW_TILE_RESERVATION_BYTES,
        };
        use std::sync::{Arc, Barrier};
        use std::thread;

        let one_tile = COVERAGE_TILE_RESERVATION_BYTES + PREVIEW_TILE_RESERVATION_BYTES;
        let budget = Arc::new(StrokeMemoryBudget::new(one_tile));
        let barrier = Arc::new(Barrier::new(2));
        let brush = Brush {
            size: 4.0,
            hardness: 1.0,
            ..Brush::default()
        };

        let workers = (0..2)
            .map(|_| {
                let budget = Arc::clone(&budget);
                let barrier = Arc::clone(&barrier);
                let brush = brush.clone();
                thread::spawn(move || {
                    let mut store = TileStore::new();
                    barrier.wait();
                    let stroke = StrokeState::begin_with_shared_budget(
                        20.0, 20.0, 1.0, &mut store, 64, 64, &brush, budget,
                    );
                    let accepted = stroke.is_ok();
                    // Keep any successful reservation alive until both workers have
                    // attempted their allocation; this makes the contention assertion
                    // deterministic rather than scheduler-order dependent.
                    barrier.wait();
                    drop(stroke);
                    accepted
                })
            })
            .collect::<Vec<_>>();

        let accepted = workers
            .into_iter()
            .map(|worker| worker.join().expect("stroke worker must not panic"))
            .filter(|accepted| *accepted)
            .count();

        assert_eq!(
            accepted, 1,
            "atomic engine budget should admit only one tile reservation"
        );
        assert_eq!(
            budget.used_bytes(),
            0,
            "dropped stroke state must release its lease"
        );
    }
}
