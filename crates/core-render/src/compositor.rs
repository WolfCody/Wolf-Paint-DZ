use std::sync::Arc;

use core_model::raster_layer::LayerId;
use core_raster::{Tile, TileCoord, TileStore, TILE_SIZE};
use crate::viewport::Viewport;

/// The small tile window that can contribute pixels to the current viewport.
#[derive(Clone, Copy)]
struct TileWindow {
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
}

impl TileWindow {
    fn for_viewport(
        cw: u32,
        ch: u32,
        vp: &Viewport,
        zoom: f32,
        sin: f32,
        cos: f32,
    ) -> Option<Self> {
        if cw == 0 || ch == 0 || vp.screen_w == 0 || vp.screen_h == 0 {
            return None;
        }

        // screen_to_canvas is an affine transform, so the four viewport corners
        // bound every canvas coordinate touched by any output pixel.
        let right = vp.screen_w as f32 - 0.5;
        let bottom = vp.screen_h as f32 - 0.5;
        let corners = [
            (0.5, 0.5),
            (right, 0.5),
            (0.5, bottom),
            (right, bottom),
        ];

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for (sx, sy) in corners {
            let dx = (sx - vp.screen_w as f32 * 0.5 - vp.pan_x) / zoom;
            let dy = (sy - vp.screen_h as f32 * 0.5 - vp.pan_y) / zoom;
            let cx = dx * cos - dy * sin;
            let cy = dx * sin + dy * cos;
            min_x = min_x.min(cx);
            min_y = min_y.min(cy);
            max_x = max_x.max(cx);
            max_y = max_y.max(cy);
        }

        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return None;
        }

        // Add a one-pixel guard band around floating-point boundaries. Saturating
        // arithmetic also keeps extreme, but finite, viewport pans from overflowing.
        let canvas_min_x = ((min_x.floor() as i64).saturating_sub(1)).max(0).min(cw as i64);
        let canvas_min_y = ((min_y.floor() as i64).saturating_sub(1)).max(0).min(ch as i64);
        let canvas_max_x = (max_x.floor() as i64).saturating_add(1).min(cw as i64 - 1);
        let canvas_max_y = (max_y.floor() as i64).saturating_add(1).min(ch as i64 - 1);

        if canvas_min_x > canvas_max_x || canvas_min_y > canvas_max_y {
            return None;
        }

        let x0 = canvas_min_x as u32 / TILE_SIZE;
        let y0 = canvas_min_y as u32 / TILE_SIZE;
        let x1 = canvas_max_x as u32 / TILE_SIZE;
        let y1 = canvas_max_y as u32 / TILE_SIZE;

        Some(Self {
            x0,
            y0,
            width: x1 - x0 + 1,
            height: y1 - y0 + 1,
        })
    }

    #[inline]
    fn tile_index(self, px: u32, py: u32) -> Option<usize> {
        let tile_x = px / TILE_SIZE;
        let tile_y = py / TILE_SIZE;
        if tile_x < self.x0 || tile_y < self.y0 {
            return None;
        }
        let relative_x = tile_x - self.x0;
        let relative_y = tile_y - self.y0;
        if relative_x >= self.width || relative_y >= self.height {
            return None;
        }
        Some(relative_y as usize * self.width as usize + relative_x as usize)
    }
}

/// A reusable lookup for one visible layer. Arc clones are temporary and are cleared
/// after the frame, while the Vec allocation itself is retained for the next frame.
#[derive(Default)]
struct LayerTileCache {
    opacity: f32,
    tiles: Vec<Option<Arc<Tile>>>,
}

impl LayerTileCache {
    fn prepare(&mut self, store: &TileStore, opacity: f32, window: TileWindow) {
        self.opacity = opacity;
        self.tiles.clear();

        let tile_count = window.width as usize * window.height as usize;
        if self.tiles.capacity() < tile_count {
            self.tiles.reserve(tile_count);
        }

        for tile_y in window.y0..window.y0 + window.height {
            for tile_x in window.x0..window.x0 + window.width {
                self.tiles.push(store.shared_tile(TileCoord::new(tile_x, tile_y)).cloned());
            }
        }
    }

    #[inline]
    fn pixel_at(&self, tile_index: usize, pixel_offset: usize) -> Option<&[u8]> {
        let tile = self.tiles.get(tile_index)?.as_ref()?;
        Some(&tile.as_bytes()[pixel_offset..pixel_offset + 4])
    }

    fn release_tiles(&mut self) {
        // Drop Arc references after compositing so the renderer does not force the next
        // brush write to copy a tile through copy-on-write. Vec capacity is preserved.
        self.tiles.clear();
    }
}

/// Per-session scratch storage for compositing. Its allocations survive across frames.
#[derive(Default)]
pub struct RenderWorkspace {
    layers: Vec<LayerTileCache>,
    active_layers: usize,
}

impl RenderWorkspace {
    pub fn cached_layer_slots(&self) -> usize {
        self.layers.len()
    }

    pub fn cached_tile_capacity(&self) -> usize {
        self.layers.iter().map(|layer| layer.tiles.capacity()).sum()
    }

    fn release_tiles(&mut self) {
        for layer in &mut self.layers {
            layer.release_tiles();
        }
        self.active_layers = 0;
    }
}

/// Composites premultiplied sRGB layer pixels into a straight-alpha RGBA8 screen buffer.
///
/// The caller owns a RenderWorkspace across frames to avoid reallocating layer and tile
/// lookup vectors for each redraw.
pub fn composite_iter<'a, I>(
    layers: I,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
)
where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    let (sw, sh) = (vp.screen_w as usize, vp.screen_h as usize);
    assert_eq!(out.len(), sw * sh * 4);
    out.fill(0);

    // Always drop any Arc references left by an interrupted/early-returned previous
    // frame. This prevents stale render snapshots from causing brush COW copies.
    workspace.release_tiles();

    // Rotation is constant for the entire frame. Computing sin/cos inside
    // Viewport::screen_to_canvas for every output pixel made this a hot-loop cost.
    let zoom = if vp.zoom.is_finite() && vp.zoom > 0.0 { vp.zoom } else { 1.0 };
    let (sin, cos) = (-vp.rotation_deg).to_radians().sin_cos();
    let Some(window) = TileWindow::for_viewport(cw, ch, vp, zoom, sin, cos) else {
        return;
    };

    // Filter hidden/zero-opacity layers once and build compact visible-tile lookups.
    // Reuse each layer's allocation from the previous frame rather than collecting new Vecs.
    let mut active_layers = 0usize;
    for (_, store, visible, opacity) in layers {
        let opacity = opacity.clamp(0.0, 1.0);
        if !visible || opacity <= 0.0 {
            continue;
        }

        if active_layers == workspace.layers.len() {
            workspace.layers.push(LayerTileCache::default());
        }
        workspace.layers[active_layers].prepare(store, opacity, window);
        active_layers += 1;
    }
    workspace.active_layers = active_layers;

    if active_layers == 0 {
        return;
    }

    for sy in 0..sh {
        let screen_y = sy as f32 + 0.5;
        let dy = (screen_y - vp.screen_h as f32 * 0.5 - vp.pan_y) / zoom;
        // The vertical transform is constant for every pixel in this row. Precompute
        // its rotated components once instead of multiplying them for every layer pixel.
        let dy_sin = dy * sin;
        let dy_cos = dy * cos;

        for sx in 0..sw {
            let screen_x = sx as f32 + 0.5;
            let dx = (screen_x - vp.screen_w as f32 * 0.5 - vp.pan_x) / zoom;
            let cx = dx * cos - dy_sin;
            let cy = dx * sin + dy_cos;
            let px = cx.floor() as i64;
            let py = cy.floor() as i64;
            if px < 0 || py < 0 || px >= cw as i64 || py >= ch as i64 {
                continue;
            }

            let (px, py) = (px as u32, py as u32);
            // Every layer uses the same tile window and the same pixel offset. Resolve
            // both once per screen pixel instead of repeating integer divisions per layer.
            let Some(tile_index) = window.tile_index(px, py) else {
                continue;
            };
            let pixel_offset =
                (((py % TILE_SIZE) as usize) * TILE_SIZE as usize + (px % TILE_SIZE) as usize) * 4;
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);

            for layer in &workspace.layers[..active_layers] {
                let Some(pixel) = layer.pixel_at(tile_index, pixel_offset) else {
                    continue;
                };
                let source_alpha = pixel[3] as f32 / 255.0 * layer.opacity;
                if source_alpha <= 0.0 {
                    continue;
                }
                let inverse = 1.0 - source_alpha;

                // Stored RGB is already premultiplied, so layer opacity scales it once.
                r = pixel[0] as f32 / 255.0 * layer.opacity + r * inverse;
                g = pixel[1] as f32 / 255.0 * layer.opacity + g * inverse;
                b = pixel[2] as f32 / 255.0 * layer.opacity + b * inverse;
                a = source_alpha + a * inverse;
            }

            let index = (sy * sw + sx) * 4;
            if a > 1e-6 {
                out[index] = (r / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[index + 1] = (g / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[index + 2] = (b / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[index + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    workspace.release_tiles();
}

/// Convenience wrapper for tests and one-off renders.
pub fn composite(
    layers: &[(LayerId, &TileStore, bool, f32)],
    cw: u32,
    ch: u32,
    vp: &Viewport,
    out: &mut [u8],
) {
    composite_iter(layers.iter().copied(), cw, ch, vp, &mut RenderWorkspace::default(), out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_raster::TileStore;

    #[test]
    fn one_semitransparent_premultiplied_pixel_is_unpremultiplied_once() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];
        composite(&[(LayerId(1), &store, true, 1.0)], 1, 1, &viewport, &mut out);
        assert_eq!(out, [255, 0, 0, 128]);
    }

    #[test]
    fn layer_opacity_scales_premultiplied_rgb_and_alpha_together() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];
        composite(&[(LayerId(1), &store, true, 0.5)], 1, 1, &viewport, &mut out);
        assert_eq!(out, [255, 0, 0, 64]);
    }

    #[test]
    fn optimized_transform_and_tile_window_match_the_reference() {
        let mut bottom = TileStore::new();
        let mut top = TileStore::new();
        let mut hidden = TileStore::new();
        for y in (0..320).step_by(3) {
            for x in (0..384).step_by(4) {
                bottom.set_pixel(x, y, [90, 12, 4, 255]);
                if (x + y) % 5 == 0 {
                    top.set_pixel(x, y, [0, 0, 128, 128]);
                }
                hidden.set_pixel(x, y, [0, 255, 0, 255]);
            }
        }

        for (x, y) in [(255, 255), (256, 255), (255, 256), (256, 256), (383, 319)] {
            bottom.set_pixel(x, y, [37, 89, 143, 255]);
        }

        let layers = [
            (LayerId(1), &bottom, true, 1.0),
            (LayerId(2), &top, true, 0.65),
            (LayerId(3), &hidden, false, 1.0),
        ];

        for (zoom, rotation, pan_x, pan_y) in [
            (0.73, 31.0, 11.25, -8.5),
            (1.4, 0.0, -21.0, 15.0),
            (2.0, 271.0, 5.0, 9.0),
            (0.42, 89.0, -37.5, 21.25),
            (1.0, 180.0, -120.0, -96.0),
        ] {
            let mut viewport = Viewport::new(64, 48);
            viewport.zoom = zoom;
            viewport.rotation_deg = rotation;
            viewport.pan_x = pan_x;
            viewport.pan_y = pan_y;

            let mut actual = vec![0u8; 64 * 48 * 4];
            let mut expected = vec![0u8; 64 * 48 * 4];
            composite(&layers, 384, 320, &viewport, &mut actual);

            for sy in 0..48usize {
                for sx in 0..64usize {
                    let (cx, cy) = viewport.screen_to_canvas(sx as f32 + 0.5, sy as f32 + 0.5);
                    let px = cx.floor() as i64;
                    let py = cy.floor() as i64;
                    if px < 0 || py < 0 || px >= 384 || py >= 320 {
                        continue;
                    }
                    let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    for &(_, store, visible, opacity) in &layers {
                        if !visible {
                            continue;
                        }
                        let pixel = store.pixel(px as u32, py as u32);
                        let layer_opacity = opacity.clamp(0.0, 1.0);
                        let source_alpha = pixel[3] as f32 / 255.0 * layer_opacity;
                        if source_alpha <= 0.0 {
                            continue;
                        }
                        let inverse = 1.0 - source_alpha;
                        r = pixel[0] as f32 / 255.0 * layer_opacity + r * inverse;
                        g = pixel[1] as f32 / 255.0 * layer_opacity + g * inverse;
                        b = pixel[2] as f32 / 255.0 * layer_opacity + b * inverse;
                        a = source_alpha + a * inverse;
                    }
                    let index = (sy * 64 + sx) * 4;
                    if a > 1e-6 {
                        expected[index] = (r / a * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 1] = (g / a * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 2] = (b / a * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            assert_eq!(actual, expected, "render mismatch for zoom={zoom}, rotation={rotation}");
        }
    }

    #[test]
    fn viewport_fully_outside_the_canvas_renders_transparent_pixels() {
        let store = TileStore::new();
        let mut viewport = Viewport::new(32, 24);
        viewport.apply_pan(100_000.0, 100_000.0);
        let mut out = vec![7u8; 32 * 24 * 4];
        composite(&[(LayerId(1), &store, true, 1.0)], 64, 64, &viewport, &mut out);
        assert!(out.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn workspace_retains_vector_capacity_but_releases_tile_arcs_after_each_frame() {
        let mut store = TileStore::new();
        store.set_pixel(10, 10, [255, 0, 0, 255]);
        store.set_pixel(300, 10, [0, 0, 255, 255]);
        assert_eq!(store.shared_tiles(), 0);

        let layers = [(LayerId(1), &store, true, 1.0)];
        let mut viewport = Viewport::new(32, 32);
        viewport.zoom = 1.0;
        let mut workspace = RenderWorkspace::default();
        let mut out = vec![0u8; 32 * 32 * 4];

        composite_iter(layers.iter().copied(), 512, 512, &viewport, &mut workspace, &mut out);
        assert_eq!(workspace.cached_layer_slots(), 1);
        let first_capacity = workspace.cached_tile_capacity();
        assert!(first_capacity > 0);
        assert_eq!(store.shared_tiles(), 0, "render workspace must release its Arc tile refs");

        composite_iter(layers.iter().copied(), 512, 512, &viewport, &mut workspace, &mut out);
        assert_eq!(workspace.cached_tile_capacity(), first_capacity);
        assert_eq!(store.shared_tiles(), 0, "no Arc refs may survive a frame");
    }
}
