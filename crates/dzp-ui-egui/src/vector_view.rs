//! Presentation-only viewport geometry and pinch ownership for the vector canvas.

use core_vector::Bounds;
#[cfg(target_os = "android")]
use eframe::egui;
use egui::{Pos2, Rect, Vec2, vec2};

const MIN_ZOOM: f32 = 1.0;
const MAX_ZOOM: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VectorView {
    zoom: f32,
    offset: Vec2,
}

impl Default for VectorView {
    fn default() -> Self {
        Self {
            zoom: MIN_ZOOM,
            offset: Vec2::ZERO,
        }
    }
}

impl VectorView {
    pub(crate) fn is_fit(self) -> bool {
        self.zoom == MIN_ZOOM
    }

    pub(crate) fn canvas(&mut self, area: Rect, document: Vec2) -> (Rect, f32) {
        let available = (area.size() - Vec2::splat(16.0)).max(Vec2::splat(1.0));
        let fit = (available.x / document.x).min(available.y / document.y);
        let scale = fit * self.zoom;
        let size = document * scale;
        let max_offset = ((size - available) * 0.5).max(Vec2::ZERO);
        self.offset = self.offset.clamp(-max_offset, max_offset);
        (
            Rect::from_center_size(area.center() + self.offset, size),
            scale,
        )
    }

    /// Move the document point under yesterday's touch center to today's center.
    /// The only exception is clamping at fit or the document edges.
    pub(crate) fn navigate(
        &mut self,
        area: Rect,
        document: Vec2,
        previous: Pos2,
        center: Pos2,
        ratio: f32,
    ) {
        if !previous.is_finite() || !center.is_finite() || !ratio.is_finite() || ratio <= 0.0 {
            return;
        }
        let (from, _) = self.canvas(area, document);
        let new_zoom = (self.zoom * ratio).clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset = center + (from.center() - previous) * (new_zoom / self.zoom) - area.center();
        self.zoom = new_zoom;
        self.canvas(area, document);
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) struct PreviewRegion {
    pub(crate) bounds: Bounds,
    pub(crate) raster_size: [u32; 2],
}

impl PreviewRegion {
    pub(crate) fn visible(
        canvas: Rect,
        area: Rect,
        document: Vec2,
        pixels_per_point: f32,
    ) -> Option<Self> {
        let clip = canvas.intersect(area);
        if clip.width() < 1.0 || clip.height() < 1.0 {
            return None;
        }
        let to_doc = |screen: Pos2| {
            ((screen - canvas.min) / canvas.size() * document).clamp(Vec2::ZERO, document)
        };
        let min = to_doc(clip.min);
        let max = to_doc(clip.max);
        let ideal = clip.size() * pixels_per_point.clamp(1.0, 8.0);
        let factor = (1024.0 / ideal.x.max(ideal.y)).min(1.0);
        let output = (ideal * factor).max(vec2(1.0, 1.0));
        Some(Self {
            bounds: Bounds::new(
                f64::from(min.x),
                f64::from(min.y),
                f64::from(max.x),
                f64::from(max.y),
            )
            .ok()?,
            raster_size: [output.x.round() as u32, output.y.round() as u32],
        })
    }

    pub(crate) fn on_screen(self, canvas: Rect, document: Vec2) -> Rect {
        let project = |p: core_vector::Point| {
            canvas.min + vec2(p.x as f32, p.y as f32) / document * canvas.size()
        };
        Rect::from_min_max(project(self.bounds.min()), project(self.bounds.max()))
    }
}

/// Once a multi-touch gesture has been seen, single-finger editing remains
/// forbidden until every touch has lifted. A third contact cancels navigation.
#[derive(Default)]
pub(crate) struct PinchGate {
    held: bool,
    owns_pan: bool,
}

impl PinchGate {
    pub(crate) fn update(&mut self, any_touches: bool, pinch: Option<(usize, bool)>) -> bool {
        if !any_touches {
            *self = Self::default();
            return false;
        }
        match pinch {
            Some((2, inside)) if !self.held => {
                self.held = true;
                self.owns_pan = inside;
            }
            Some((2, _)) => (),
            Some(_) => {
                self.held = true;
                self.owns_pan = false;
            }
            None if self.held => self.owns_pan = false,
            None => (),
        }
        self.owns_pan
    }

    pub(crate) fn blocks_editing(&self) -> bool {
        self.held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focal_point_tracks_pinching_fingers_without_mutating_the_document() {
        let area = Rect::from_min_size(Pos2::new(5.0, 80.0), vec2(360.0, 480.0));
        let document = vec2(360.0, 480.0);
        let mut view = VectorView::default();
        let (old, old_scale) = view.canvas(area, document);
        let previous = area.center() + vec2(25.0, -35.0);
        let center = previous + vec2(-12.0, 16.0);
        let expected = (previous - old.min) / old_scale;
        view.navigate(area, document, previous, center, 2.0);
        let (current, scale) = view.canvas(area, document);
        assert!((((center - current.min) / scale) - expected).length() < 0.001);
        assert!(scale > old_scale);
        let crop = PreviewRegion::visible(current, area, document, 3.0).unwrap();
        assert!(
            crop.raster_size
                .into_iter()
                .all(|size| (1..=1024).contains(&size))
        );
        assert!(crop.bounds.width() < f64::from(document.x));
        assert!(
            (crop.on_screen(current, document).size() - current.intersect(area).size()).length()
                < 0.01
        );
    }

    #[test]
    fn fit_and_rotation_keep_canvas_reachable_even_after_extreme_pan() {
        let mut view = VectorView::default();
        let portrait = Rect::from_min_size(Pos2::ZERO, vec2(360.0, 650.0));
        let landscape = Rect::from_min_size(Pos2::ZERO, vec2(660.0, 280.0));
        let document = vec2(1920.0, 1080.0);
        view.navigate(
            portrait,
            document,
            portrait.center(),
            portrait.center() + vec2(9999.0, -9999.0),
            8.0,
        );
        let (canvas, _) = view.canvas(landscape, document);
        assert!(canvas.intersects(landscape));
        view.navigate(
            landscape,
            document,
            landscape.center(),
            landscape.center(),
            0.01,
        );
        let (canvas, _) = view.canvas(landscape, document);
        assert!(view.is_fit());
        assert!(landscape.contains_rect(canvas));
        assert_eq!(canvas.center(), landscape.center());
    }

    #[test]
    fn pinch_releases_only_after_the_last_finger_and_rejects_extra_contacts() {
        let mut gate = PinchGate::default();
        assert!(gate.update(true, Some((2, true))));
        assert!(!gate.update(true, None));
        assert!(gate.blocks_editing());
        assert!(!gate.update(true, Some((2, true))));
        gate.update(false, None);
        assert!(!gate.blocks_editing());
        assert!(!gate.update(true, Some((2, false))));
        assert!(!gate.update(true, Some((2, true))));
        gate.update(false, None);
        assert!(gate.update(true, Some((2, true))));
        assert!(!gate.update(true, Some((3, true))));
        assert!(!gate.update(true, Some((2, true))));
    }
}
