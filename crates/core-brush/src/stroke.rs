use crate::brush::Brush;
use crate::dab::paint_dab;
use core_raster::tile_store::TileStore;

pub struct StrokeState {
    last_x: f32,
    last_y: f32,
    last_pressure: f32,
    distance_acc: f32,
}

impl StrokeState {
    pub fn begin(
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
    ) -> Self {
        let pressure = pressure.clamp(0.01, 1.0);
        paint_dab(store, canvas_w, canvas_h, brush, x, y, pressure);
        Self {
            last_x: x,
            last_y: y,
            last_pressure: pressure,
            distance_acc: 0.0,
        }
    }

    /// Resamples the pointer path at brush-spacing intervals and interpolates pressure
    /// between input samples. This makes fast stylus movement independent of event rate.
    pub fn move_to(
        &mut self,
        x: f32,
        y: f32,
        pressure: f32,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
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
                paint_dab(store, canvas_w, canvas_h, brush, x, y, pressure);
            }
            self.last_pressure = pressure;
            return;
        }

        let spacing = (brush.size * brush.spacing).clamp(0.5, 128.0);
        let mut distance_to_next_dab = spacing - self.distance_acc;
        while distance_to_next_dab <= distance {
            let t = (distance_to_next_dab / distance).clamp(0.0, 1.0);
            let dab_x = self.last_x + dx * t;
            let dab_y = self.last_y + dy * t;
            let dab_pressure = self.last_pressure + (pressure - self.last_pressure) * t;
            paint_dab(
                store,
                canvas_w,
                canvas_h,
                brush,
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

    /// Paints the last input coordinate when it falls between resampling intervals,
    /// avoiding a visible gap at the end of a quick stroke.
    pub fn end(
        self,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
    ) {
        if self.distance_acc > 0.001 {
            paint_dab(
                store,
                canvas_w,
                canvas_h,
                brush,
                self.last_x,
                self.last_y,
                self.last_pressure,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Brush;

    #[test]
    fn interpolates_pressure_between_resampled_dabs() {
        let mut store = TileStore::new();
        let mut brush = Brush::default();
        brush.size = 20.0;
        brush.spacing = 0.25;
        brush.hardness = 1.0;

        let mut stroke = StrokeState::begin(10.0, 20.0, 0.2, &mut store, 64, 64, &brush);
        stroke.move_to(30.0, 20.0, 1.0, &mut store, 64, 64, &brush);
        stroke.end(&mut store, 64, 64, &brush);

        // The interpolated dabs at x=15 and x=20 reach y=23; pressure also
        // changes opacity and neighbouring dabs overlap, so the exact alpha is not 255.
        assert!(store.pixel(15, 23)[3] > 0);
        // The first dab used pressure 0.2 and a 2 px radius. No later interpolated
        // dab reaches this point, so it remains transparent.
        assert_eq!(store.pixel(10, 23)[3], 0);
    }

    #[test]
    fn paints_the_last_input_point_even_when_it_is_between_spacing_steps() {
        let mut store = TileStore::new();
        let mut brush = Brush::default();
        brush.size = 20.0;
        brush.spacing = 0.25;
        brush.hardness = 1.0;

        let mut stroke = StrokeState::begin(10.0, 20.0, 1.0, &mut store, 64, 64, &brush);
        stroke.move_to(32.0, 20.0, 1.0, &mut store, 64, 64, &brush);
        stroke.end(&mut store, 64, 64, &brush);

        assert_eq!(store.pixel(32, 20)[3], 255);
    }
}
