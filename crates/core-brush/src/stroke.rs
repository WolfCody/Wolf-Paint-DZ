use crate::brush::Brush;
use crate::stroke_buffer::StrokeBuffer;
use core_raster::tile_store::TileStore;
use core_raster::TileCoord;

pub struct StrokeState {
    last_x: f32,
    last_y: f32,
    last_pressure: f32,
    distance_acc: f32,
    brush: Brush,
    buffer: StrokeBuffer,
}

impl StrokeState {
    /// Capacity-based byte estimate for the active stroke's sparse/dense u16 coverage storage.
    pub fn coverage_buffer_bytes(&self) -> usize {
        self.buffer.resident_bytes()
    }

    /// Number of tiles with allocated high-precision coverage.
    pub fn coverage_tile_count(&self) -> usize {
        self.buffer.tile_count()
    }

    pub fn begin(
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
    ) -> Self {
        let brush = brush.clone();
        let pressure = pressure.clamp(0.01, 1.0);
        let mut buffer = StrokeBuffer::default();
        buffer.accumulate_dab_and_preview(store, canvas_w, canvas_h, &brush, x, y, pressure);
        Self {
            last_x: x,
            last_y: y,
            last_pressure: pressure,
            distance_acc: 0.0,
            brush,
            buffer,
        }
    }

    /// Resamples the pointer path at the brush-spacing interval captured when
    /// the stroke began. Brush settings are frozen for this stroke so coverage
    /// accumulation uses one consistent source colour and blend mode.
    pub fn move_to(
        &mut self,
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
    ) {
        if !x.is_finite() || !y.is_finite() || !pressure.is_finite() {
            return;
        }

        let pressure = pressure.clamp(0.01, 1.0);
        let dx = x - self.last_x;
        let dy = y - self.last_y;
        let distance = (dx * dx + dy * dy).sqrt();

        if distance <= f32::EPSILON {
            if (pressure - self.last_pressure).abs() >= 0.02 {
                self.buffer.accumulate_dab_and_preview(
                    store, canvas_w, canvas_h, &self.brush, x, y, pressure,
                );
            }
            self.last_pressure = pressure;
            return;
        }

        let spacing = (self.brush.size * self.brush.spacing).clamp(0.5, 128.0);
        let mut distance_to_next_dab = spacing - self.distance_acc;
        while distance_to_next_dab <= distance {
            let t = (distance_to_next_dab / distance).clamp(0.0, 1.0);
            let dab_x = self.last_x + dx * t;
            let dab_y = self.last_y + dy * t;
            let dab_pressure = self.last_pressure + (pressure - self.last_pressure) * t;
            self.buffer.accumulate_dab_and_preview(
                store,
                canvas_w,
                canvas_h,
                &self.brush,
                dab_x,
                dab_y,
                dab_pressure.clamp(0.01, 1.0),
            );
            distance_to_next_dab += spacing;
        }

        self.distance_acc = (self.distance_acc + distance) % spacing;
        self.last_x = x;
        self.last_y = y;
        self.last_pressure = pressure;
    }

    /// Replaces the live RGBA8 preview with one composite from the u16 coverage
    /// buffer, so the finished stroke is based on the original layer pixels.
    /// Returns only the tiles that received committed coverage, in row-major order.
    pub fn end(
        mut self,
        store: &mut TileStore,
        before: &TileStore,
        canvas_w: u32,
        canvas_h: u32,
    ) -> Vec<TileCoord> {
        if self.distance_acc > 0.001 {
            self.buffer.accumulate_dab_and_preview(
                store,
                canvas_w,
                canvas_h,
                &self.brush,
                self.last_x,
                self.last_y,
                self.last_pressure,
            );
        }

        *store = before.clone();
        self.buffer.commit(store, &self.brush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Brush;

    #[test]
    fn interpolates_pressure_between_resampled_dabs() {
        let mut store = TileStore::new();
        let before = store.snapshot();
        let mut brush = Brush::default();
        brush.size = 20.0;
        brush.spacing = 0.25;
        brush.hardness = 1.0;

        let mut stroke = StrokeState::begin(10.0, 20.0, 0.2, &mut store, 64, 64, &brush);
        stroke.move_to(30.0, 20.0, 1.0, &mut store, 64, 64);
        let _changed_tiles = stroke.end(&mut store, &before, 64, 64);

        // The interpolated dabs at x=15 and x=20 reach y=23; pressure also
        // changes opacity and neighbouring dabs overlap, so the exact alpha is not 255.
        assert!(store.pixel(15, 23)[3] > 0);
        assert_eq!(store.pixel(10, 23)[3], 0);
    }

    #[test]
    fn paints_the_last_input_point_even_when_it_is_between_spacing_steps() {
        let mut store = TileStore::new();
        let before = store.snapshot();
        let mut brush = Brush::default();
        brush.size = 20.0;
        brush.spacing = 0.25;
        brush.hardness = 1.0;

        let mut stroke = StrokeState::begin(10.0, 20.0, 1.0, &mut store, 64, 64, &brush);
        stroke.move_to(32.0, 20.0, 1.0, &mut store, 64, 64);
        let _changed_tiles = stroke.end(&mut store, &before, 64, 64);

        assert_eq!(store.pixel(32, 20)[3], 255);
    }

    #[test]
    fn stroke_preview_is_visible_before_end_and_final_pixels_use_u16_coverage() {
        let mut store = TileStore::new();
        let before = store.snapshot();
        let brush = Brush {
            size: 2.0,
            hardness: 1.0,
            opacity: 0.5,
            flow: 0.5,
            ..Brush::default()
        };

        let stroke = StrokeState::begin(20.0, 20.0, 1.0, &mut store, 64, 64, &brush);
        assert!(store.pixel(20, 20)[3] > 0, "live preview must remain responsive");

        // A subsequent pressure sample contributes to the same high-precision buffer.
        let mut stroke = stroke;
        stroke.move_to(21.0, 20.0, 1.0, &mut store, 64, 64);
        let _changed_tiles = stroke.end(&mut store, &before, 64, 64);

        assert!(store.pixel(20, 20)[3] > 0);
        assert!(store.pixel(21, 20)[3] > 0);
    }

    #[test]
    fn brush_settings_are_snapshotted_when_a_stroke_begins() {
        let mut store = TileStore::new();
        let before = store.snapshot();
        let mut brush = Brush::default();
        brush.size = 4.0;
        brush.hardness = 1.0;
        brush.color = [255, 0, 0, 255];

        let mut stroke = StrokeState::begin(10.0, 10.0, 1.0, &mut store, 64, 64, &brush);
        brush.color = [0, 0, 255, 255];
        stroke.move_to(14.0, 10.0, 1.0, &mut store, 64, 64);
        let _changed_tiles = stroke.end(&mut store, &before, 64, 64);

        let pixel = store.pixel(14, 10);
        assert!(pixel[0] > 0, "the stroke retains its initial red colour");
        assert_eq!(pixel[2], 0, "mid-stroke settings changes affect only the next stroke");
    }
    #[test]
    fn stroke_end_returns_sorted_touched_tiles_only() {
        let mut store = TileStore::new();
        let before = store.snapshot();
        let brush = Brush {
            size: 20.0,
            hardness: 1.0,
            ..Brush::default()
        };

        let stroke = StrokeState::begin(255.0, 128.0, 1.0, &mut store, 512, 256, &brush);
        let changed_tiles = stroke.end(&mut store, &before, 512, 256);

        assert_eq!(
            changed_tiles,
            vec![TileCoord::new(0, 0), TileCoord::new(1, 0)],
        );
    }

    #[test]
    fn active_stroke_exposes_coverage_memory_usage() {
        let mut store = TileStore::new();
        let brush = Brush::default();
        let stroke = StrokeState::begin(20.0, 20.0, 1.0, &mut store, 64, 64, &brush);

        assert_eq!(stroke.coverage_tile_count(), 1);
        assert!(stroke.coverage_buffer_bytes() > 0);
        assert!(stroke.coverage_buffer_bytes() < 256 * 256 * 2);
    }

}
