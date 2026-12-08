#[derive(Debug, Clone)]
pub struct Viewport {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub rotation_deg: f32,
    pub screen_w: u32,
    pub screen_h: u32,
}

impl Viewport {
    /// Creates a 1:1 viewport with the canvas origin at the top-left of the screen.
    pub fn new(screen_w: u32, screen_h: u32) -> Self {
        Self {
            pan_x: -(screen_w as f32) * 0.5,
            pan_y: -(screen_h as f32) * 0.5,
            zoom: 1.0,
            rotation_deg: 0.0,
            screen_w,
            screen_h,
        }
    }

    pub fn canvas_to_screen(&self, cx: f32, cy: f32) -> (f32, f32) {
        let (sin, cos) = self.rotation_deg.to_radians().sin_cos();
        let rx = cx * cos - cy * sin;
        let ry = cx * sin + cy * cos;
        (
            rx * self.zoom + self.pan_x + self.screen_w as f32 * 0.5,
            ry * self.zoom + self.pan_y + self.screen_h as f32 * 0.5,
        )
    }

    pub fn screen_to_canvas(&self, sx: f32, sy: f32) -> (f32, f32) {
        let zoom = if self.zoom.is_finite() && self.zoom > 0.0 {
            self.zoom
        } else {
            1.0
        };
        let dx = (sx - self.screen_w as f32 * 0.5 - self.pan_x) / zoom;
        let dy = (sy - self.screen_h as f32 * 0.5 - self.pan_y) / zoom;
        let (sin, cos) = (-self.rotation_deg).to_radians().sin_cos();
        (dx * cos - dy * sin, dx * sin + dy * cos)
    }

    /// Fits the whole canvas inside the current screen with a small visual margin.
    /// The canvas remains centred for both portrait and landscape layouts.
    pub fn fit_canvas(&mut self, canvas_w: u32, canvas_h: u32) {
        if canvas_w == 0 || canvas_h == 0 || self.screen_w == 0 || self.screen_h == 0 {
            return;
        }

        self.zoom = (self.screen_w as f32 / canvas_w as f32)
            .min(self.screen_h as f32 / canvas_h as f32)
            .mul_add(0.9, 0.0)
            .clamp(1.0 / 1024.0, 64.0);
        self.pan_x = -(canvas_w as f32 * self.zoom) * 0.5;
        self.pan_y = -(canvas_h as f32 * self.zoom) * 0.5;
        self.rotation_deg = 0.0;
    }

    pub fn apply_pan(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() {
            self.pan_x += dx;
        }
        if dy.is_finite() {
            self.pan_y += dy;
        }
    }

    /// Zooms around a screen-space pivot without moving the canvas point under that pivot.
    pub fn apply_zoom(&mut self, factor: f32, pivot_sx: f32, pivot_sy: f32) {
        if !factor.is_finite() || factor <= 0.0 || !pivot_sx.is_finite() || !pivot_sy.is_finite() {
            return;
        }
        let (canvas_x, canvas_y) = self.screen_to_canvas(pivot_sx, pivot_sy);
        self.zoom = (self.zoom * factor).clamp(1.0 / 1024.0, 64.0);
        let (new_sx, new_sy) = self.canvas_to_screen(canvas_x, canvas_y);
        self.pan_x += pivot_sx - new_sx;
        self.pan_y += pivot_sy - new_sy;
    }

    pub fn apply_rotation(&mut self, delta_deg: f32) {
        if !delta_deg.is_finite() {
            return;
        }
        self.rotation_deg = (self.rotation_deg + delta_deg).rem_euclid(360.0);
    }

    /// Rotates around a screen-space pivot without moving the canvas point under it.
    pub fn apply_rotation_at(&mut self, delta_deg: f32, pivot_sx: f32, pivot_sy: f32) {
        if !delta_deg.is_finite() || !pivot_sx.is_finite() || !pivot_sy.is_finite() {
            return;
        }
        let (canvas_x, canvas_y) = self.screen_to_canvas(pivot_sx, pivot_sy);
        self.apply_rotation(delta_deg);
        let (new_sx, new_sy) = self.canvas_to_screen(canvas_x, canvas_y);
        self.pan_x += pivot_sx - new_sx;
        self.pan_y += pivot_sy - new_sy;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) {
        assert!((a - b).abs() < 0.001, "expected {a} ≈ {b}");
    }

    #[test]
    fn one_to_one_viewport_places_canvas_origin_at_screen_origin() {
        let viewport = Viewport::new(100, 80);
        let (left, top) = viewport.canvas_to_screen(0.0, 0.0);
        let (right, bottom) = viewport.canvas_to_screen(100.0, 80.0);
        approx_eq(left, 0.0);
        approx_eq(top, 0.0);
        approx_eq(right, 100.0);
        approx_eq(bottom, 80.0);
        assert_eq!(viewport.screen_to_canvas(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn fit_canvas_centres_the_whole_canvas_inside_the_view() {
        let mut viewport = Viewport::new(100, 100);
        viewport.screen_w = 200;
        viewport.screen_h = 100;
        viewport.fit_canvas(100, 100);

        approx_eq(viewport.zoom, 0.9);
        let (left, top) = viewport.canvas_to_screen(0.0, 0.0);
        let (right, bottom) = viewport.canvas_to_screen(100.0, 100.0);
        approx_eq(left, 55.0);
        approx_eq(top, 5.0);
        approx_eq(right, 145.0);
        approx_eq(bottom, 95.0);
        let (centre_x, centre_y) = viewport.screen_to_canvas(100.0, 50.0);
        approx_eq(centre_x, 50.0);
        approx_eq(centre_y, 50.0);
    }

    #[test]
    fn zoom_keeps_the_canvas_point_under_the_pivot_stationary() {
        let mut viewport = Viewport::new(400, 300);
        let pivot = (135.0, 88.0);
        let before = viewport.screen_to_canvas(pivot.0, pivot.1);
        viewport.apply_zoom(2.5, pivot.0, pivot.1);
        let after = viewport.screen_to_canvas(pivot.0, pivot.1);
        approx_eq(before.0, after.0);
        approx_eq(before.1, after.1);
    }

    #[test]
    fn maximum_size_canvas_can_fit_a_phone_sized_viewport() {
        let mut viewport = Viewport::new(360, 640);
        viewport.fit_canvas(32_768, 32_768);
        assert!(viewport.zoom < 1.0 / 32.0);
        let (centre_x, centre_y) = viewport.screen_to_canvas(180.0, 320.0);
        approx_eq(centre_x, 16_384.0);
        approx_eq(centre_y, 16_384.0);
    }

    #[test]
    fn rotation_keeps_the_canvas_point_under_the_pivot_stationary() {
        let mut viewport = Viewport::new(400, 300);
        let pivot = (82.0, 219.0);
        let before = viewport.screen_to_canvas(pivot.0, pivot.1);
        viewport.apply_rotation_at(37.0, pivot.0, pivot.1);
        let after = viewport.screen_to_canvas(pivot.0, pivot.1);
        approx_eq(before.0, after.0);
        approx_eq(before.1, after.1);
    }

    #[test]
    fn screen_and_canvas_coordinates_round_trip_after_pan_zoom_and_rotation() {
        let mut viewport = Viewport::new(400, 300);
        viewport.apply_pan(42.0, -17.0);
        viewport.apply_zoom(1.75, 120.0, 190.0);
        viewport.apply_rotation(28.0);

        let point = (123.5, 76.25);
        let screen = viewport.canvas_to_screen(point.0, point.1);
        let canvas = viewport.screen_to_canvas(screen.0, screen.1);
        approx_eq(point.0, canvas.0);
        approx_eq(point.1, canvas.1);
    }
}
