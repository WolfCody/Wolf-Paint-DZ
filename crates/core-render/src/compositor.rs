use std::sync::Arc;

use crate::image_import::ImageImportSession;
use crate::viewport::Viewport;
use core_model::raster_layer::LayerId;
use core_raster::{TILE_SIZE, TileAllocation, TileCoord, TileStore};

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
        let corners = [(0.5, 0.5), (right, 0.5), (0.5, bottom), (right, bottom)];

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
        let canvas_min_x = ((min_x.floor() as i64).saturating_sub(1))
            .max(0)
            .min(cw as i64);
        let canvas_min_y = ((min_y.floor() as i64).saturating_sub(1))
            .max(0)
            .min(ch as i64);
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
    tiles: Vec<Option<Arc<TileAllocation>>>,
    #[cfg(test)]
    last_prepare_used_occupied_scan: bool,
}

impl LayerTileCache {
    fn prepare(
        &mut self,
        store: &TileStore,
        opacity: f32,
        window: TileWindow,
        visible_mask: &mut [u8],
    ) -> bool {
        self.opacity = opacity;
        self.tiles.clear();

        let tile_count = window.width as usize * window.height as usize;
        if self.tiles.capacity() < tile_count && self.tiles.try_reserve_exact(tile_count).is_err() {
            return false;
        }
        self.tiles.resize(tile_count, None);
        debug_assert_eq!(visible_mask.len(), tile_count);

        // A very sparse layer is cheaper to enumerate by its allocated HashMap
        // entries than to probe every possible tile coordinate in the viewport.
        // For denser layers, retain direct coordinate lookups over the window.
        let scan_occupied_tiles = store.tile_index_capacity().saturating_mul(2) < tile_count;
        #[cfg(test)]
        {
            self.last_prepare_used_occupied_scan = scan_occupied_tiles;
        }

        if scan_occupied_tiles {
            let window_x1 = window.x0 + window.width;
            let window_y1 = window.y0 + window.height;
            for (coord, tile) in store.iter_occupied_tiles() {
                if coord.x < window.x0
                    || coord.y < window.y0
                    || coord.x >= window_x1
                    || coord.y >= window_y1
                {
                    continue;
                }

                let relative_x = (coord.x - window.x0) as usize;
                let relative_y = (coord.y - window.y0) as usize;
                let index = relative_y * window.width as usize + relative_x;
                self.tiles[index] = Some(Arc::clone(tile));
                visible_mask[index] = 1;
            }
        } else {
            for relative_y in 0..window.height {
                for relative_x in 0..window.width {
                    let coord = TileCoord::new(window.x0 + relative_x, window.y0 + relative_y);
                    let index = relative_y as usize * window.width as usize + relative_x as usize;
                    if let Some(tile) = store.shared_tile(coord) {
                        self.tiles[index] = Some(Arc::clone(tile));
                        visible_mask[index] = 1;
                    }
                }
            }
        }
        true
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
    visible_tiles: Vec<TileCoord>,
    // One byte per visible-window tile. Layer-cache preparation marks occupied
    // slots as it fills them, avoiding a second per-slot scan across all layers.
    visible_tile_mask: Vec<u8>,
    // Inverse viewport transform terms prepared once per screen axis. Each output
    // pixel combines one x term and one y term instead of dividing and rebuilding
    // the full affine transform inside the hot pixel loop.
    screen_x_offsets: Vec<(f32, f32)>,
    screen_y_offsets: Vec<f32>,
    last_frame_used_sparse_scan: bool,
    allocation_failed: bool,
}

impl RenderWorkspace {
    pub fn cached_layer_slots(&self) -> usize {
        self.layers.len()
    }

    pub fn cached_tile_capacity(&self) -> usize {
        self.layers.iter().map(|layer| layer.tiles.capacity()).sum()
    }

    /// Retained vector-capacity bytes owned by this workspace.
    ///
    /// Cached Arc values are cleared after every frame; this counts their slots,
    /// not the underlying tile pixel buffers.
    pub fn scratch_bytes(&self) -> usize {
        let layer_slots = self
            .layers
            .capacity()
            .saturating_mul(std::mem::size_of::<LayerTileCache>());
        let tile_slots = self
            .layers
            .iter()
            .map(|layer| {
                layer
                    .tiles
                    .capacity()
                    .saturating_mul(std::mem::size_of::<Option<Arc<TileAllocation>>>())
            })
            .fold(0usize, usize::saturating_add);
        let visible_tile_slots = self
            .visible_tiles
            .capacity()
            .saturating_mul(std::mem::size_of::<TileCoord>());
        let visible_mask_slots = self
            .visible_tile_mask
            .capacity()
            .saturating_mul(std::mem::size_of::<u8>());
        let screen_x_slots = self
            .screen_x_offsets
            .capacity()
            .saturating_mul(std::mem::size_of::<(f32, f32)>());
        let screen_y_slots = self
            .screen_y_offsets
            .capacity()
            .saturating_mul(std::mem::size_of::<f32>());
        layer_slots
            .saturating_add(tile_slots)
            .saturating_add(visible_tile_slots)
            .saturating_add(visible_mask_slots)
            .saturating_add(screen_x_slots)
            .saturating_add(screen_y_slots)
    }

    /// Whether the last completed frame used tile-bounded rather than full-screen scanning.
    pub fn last_frame_used_sparse_scan(&self) -> bool {
        self.last_frame_used_sparse_scan
    }

    /// True when a fallible scratch-buffer reservation failed during the last frame.
    pub fn allocation_failed(&self) -> bool {
        self.allocation_failed
    }

    fn release_tiles(&mut self) {
        for layer in &mut self.layers {
            layer.release_tiles();
        }
        self.visible_tiles.clear();
        self.active_layers = 0;
    }
}

#[inline]
fn composite_pixel(
    layers: &[LayerTileCache],
    window: TileWindow,
    px: u32,
    py: u32,
    output_index: usize,
    out: &mut [u8],
    opaque_backdrop: bool,
) {
    // All layers share the same visible tile window. Resolve the tile slot and
    // byte offset once per screen pixel, not once for every composited layer.
    let Some(tile_index) = window.tile_index(px, py) else {
        return;
    };
    let pixel_offset =
        (((py % TILE_SIZE) as usize) * TILE_SIZE as usize + (px % TILE_SIZE) as usize) * 4;
    let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);

    for layer in layers {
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

    if a > 1e-6 {
        // r/g/b are already premultiplied by alpha throughout the over-composition
        // above. Keep them premultiplied in the output too: Android ARGB_8888's
        // copyPixelsFromBuffer layout is RGBA bytes on our little-endian ABIs.
        // This avoids three divisions here and a full-frame unpremultiply/re-premultiply
        // pass in Kotlin's Bitmap.setPixels path.
        // In editor mode the target pixel already contains an opaque page/workspace
        // backdrop. Blend the premultiplied layer result directly into it instead of
        // writing a transparent frame and traversing the whole screen a second time.
        let backdrop = if opaque_backdrop { 1.0 - a } else { 0.0 };
        out[output_index] = ((r + backdrop) * 255.0).round().clamp(0.0, 255.0) as u8;
        out[output_index + 1] = ((g + backdrop) * 255.0).round().clamp(0.0, 255.0) as u8;
        out[output_index + 2] = ((b + backdrop) * 255.0).round().clamp(0.0, 255.0) as u8;
        out[output_index + 3] = if opaque_backdrop {
            255
        } else {
            (a * 255.0).round().clamp(0.0, 255.0) as u8
        };
    }
}

#[inline]
#[allow(clippy::too_many_arguments)] // Private per-pixel hot path keeps scalar inputs explicit.
fn composite_pixel_interpolated(
    layers: &[LayerTileCache],
    window: TileWindow,
    cw: u32,
    ch: u32,
    canvas_x: f32,
    canvas_y: f32,
    output_index: usize,
    out: &mut [u8],
    opaque_backdrop: bool,
) {
    if !canvas_x.is_finite()
        || !canvas_y.is_finite()
        || canvas_x < 0.0
        || canvas_y < 0.0
        || canvas_x >= cw as f32
        || canvas_y >= ch as f32
    {
        return;
    }
    let sample_x = (canvas_x - 0.5).clamp(0.0, (cw - 1) as f32);
    let sample_y = (canvas_y - 0.5).clamp(0.0, (ch - 1) as f32);
    let x0 = sample_x.floor() as u32;
    let y0 = sample_y.floor() as u32;
    let x1 = x0.saturating_add(1).min(cw - 1);
    let y1 = y0.saturating_add(1).min(ch - 1);
    let tx = sample_x - x0 as f32;
    let ty = sample_y - y0 as f32;
    let samples = [
        (x0, y0, (1.0 - tx) * (1.0 - ty)),
        (x1, y0, tx * (1.0 - ty)),
        (x0, y1, (1.0 - tx) * ty),
        (x1, y1, tx * ty),
    ];
    let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for layer in layers {
        let mut sample = [0.0f32; 4];
        for (px, py, weight) in samples {
            if weight <= 0.0 {
                continue;
            }
            let Some(tile_index) = window.tile_index(px, py) else {
                continue;
            };
            let offset =
                (((py % TILE_SIZE) as usize) * TILE_SIZE as usize + (px % TILE_SIZE) as usize) * 4;
            let Some(pixel) = layer.pixel_at(tile_index, offset) else {
                continue;
            };
            for channel in 0..4 {
                sample[channel] += pixel[channel] as f32 * weight;
            }
        }
        let alpha = sample[3] / 255.0 * layer.opacity;
        if alpha <= 0.0 {
            continue;
        }
        let inverse = 1.0 - alpha;
        r = sample[0] / 255.0 * layer.opacity + r * inverse;
        g = sample[1] / 255.0 * layer.opacity + g * inverse;
        b = sample[2] / 255.0 * layer.opacity + b * inverse;
        a = alpha + a * inverse;
    }
    if a > 1e-6 {
        // In editor mode the target pixel already contains an opaque page/workspace
        // backdrop. Blend the premultiplied layer result directly into it instead of
        // writing a transparent frame and traversing the whole screen a second time.
        let backdrop = if opaque_backdrop { 1.0 - a } else { 0.0 };
        out[output_index] = ((r + backdrop) * 255.0).round().clamp(0.0, 255.0) as u8;
        out[output_index + 1] = ((g + backdrop) * 255.0).round().clamp(0.0, 255.0) as u8;
        out[output_index + 2] = ((b + backdrop) * 255.0).round().clamp(0.0, 255.0) as u8;
        out[output_index + 3] = if opaque_backdrop {
            255
        } else {
            (a * 255.0).round().clamp(0.0, 255.0) as u8
        };
    }
}

/// Screen-pixel bounds for a transformed canvas tile. The bounds are conservative:
/// sparse rendering checks the inverse-mapped canvas tile coordinate before compositing,
/// so extra pixels in the rotated rectangle are harmless.
fn tile_screen_bounds(
    coord: TileCoord,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    zoom: f32,
    forward_sin: f32,
    forward_cos: f32,
) -> Option<(usize, usize, usize, usize)> {
    let canvas_left = (coord.x * TILE_SIZE) as f32;
    let canvas_top = (coord.y * TILE_SIZE) as f32;
    let canvas_right = ((coord.x + 1) * TILE_SIZE).min(cw) as f32;
    let canvas_bottom = ((coord.y + 1) * TILE_SIZE).min(ch) as f32;
    if canvas_left >= canvas_right || canvas_top >= canvas_bottom {
        return None;
    }

    let center_x = vp.screen_w as f32 * 0.5;
    let center_y = vp.screen_h as f32 * 0.5;
    let corners = [
        (canvas_left, canvas_top),
        (canvas_right, canvas_top),
        (canvas_left, canvas_bottom),
        (canvas_right, canvas_bottom),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for (cx, cy) in corners {
        let sx = (cx * forward_cos - cy * forward_sin) * zoom + vp.pan_x + center_x;
        let sy = (cx * forward_sin + cy * forward_cos) * zoom + vp.pan_y + center_y;
        min_x = min_x.min(sx);
        min_y = min_y.min(sy);
        max_x = max_x.max(sx);
        max_y = max_y.max(sy);
    }

    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return None;
    }

    // Expand by a small guard band so rounding at transformed tile edges cannot
    // omit a pixel centre. The tile-coordinate check below rejects the extra area.
    let left = ((min_x - 0.5).floor() as i64)
        .saturating_sub(1)
        .clamp(0, vp.screen_w as i64) as usize;
    let top = ((min_y - 0.5).floor() as i64)
        .saturating_sub(1)
        .clamp(0, vp.screen_h as i64) as usize;
    let right = ((max_x - 0.5).ceil() as i64)
        .saturating_add(2)
        .clamp(0, vp.screen_w as i64) as usize;
    let bottom = ((max_y - 0.5).ceil() as i64)
        .saturating_add(2)
        .clamp(0, vp.screen_h as i64) as usize;

    (left < right && top < bottom).then_some((left, top, right, bottom))
}

/// Initialize the editor's opaque page/workspace without allocating a canvas-sized layer.
#[inline]
#[allow(clippy::too_many_arguments)] // The caller precomputes these offsets for the render hot path.
fn initialize_editor_backdrop(
    cw: u32,
    ch: u32,
    sw: usize,
    sh: usize,
    sin: f32,
    cos: f32,
    screen_x_offsets: &[(f32, f32)],
    screen_y_offsets: &[f32],
    region: (usize, usize, usize, usize),
    out: &mut [u8],
) {
    let (left, top, right, bottom) = region;
    for (sy, &dy) in screen_y_offsets
        .iter()
        .enumerate()
        .take(bottom.min(sh))
        .skip(top)
    {
        for (sx, &(x_cos, x_sin)) in screen_x_offsets
            .iter()
            .enumerate()
            .take(right.min(sw))
            .skip(left)
        {
            let canvas_x = x_cos - dy * sin;
            let canvas_y = x_sin + dy * cos;
            let index = (sy * sw + sx) * 4;
            let value = if cw > 0
                && ch > 0
                && canvas_x >= 0.0
                && canvas_y >= 0.0
                && canvas_x < cw as f32
                && canvas_y < ch as f32
            {
                255
            } else {
                128
            };
            out[index] = value;
            out[index + 1] = value;
            out[index + 2] = value;
            out[index + 3] = 255;
        }
    }
}

/// Composites premultiplied sRGB layer pixels into a premultiplied RGBA8 screen buffer.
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
) where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    composite_iter_with_sampling(layers, cw, ch, vp, workspace, out, false);
}

/// Bilinear sampling is performed on premultiplied RGBA pixels in Rust.
pub fn composite_iter_with_sampling<'a, I>(
    layers: I,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
    interpolate: bool,
) where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    composite_iter_with_sampling_mode(layers, cw, ch, vp, workspace, out, interpolate, false, None);
}

#[allow(clippy::too_many_arguments)] // Render options are intentionally explicit at this internal boundary.
fn composite_iter_with_sampling_mode<'a, I>(
    layers: I,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
    interpolate: bool,
    opaque_backdrop: bool,
    dirty_rect: Option<(u32, u32, u32, u32)>,
) where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    workspace.allocation_failed = false;
    let (sw, sh) = (vp.screen_w as usize, vp.screen_h as usize);
    assert_eq!(out.len(), sw * sh * 4);
    let (dirty_left, dirty_top, dirty_right, dirty_bottom) = dirty_rect
        .map(|(x, y, width, height)| {
            let left = (x as usize).min(sw);
            let top = (y as usize).min(sh);
            let right = (x as usize).saturating_add(width as usize).min(sw);
            let bottom = (y as usize).saturating_add(height as usize).min(sh);
            (left, top, right, bottom)
        })
        .unwrap_or((0, 0, sw, sh));
    if dirty_left >= dirty_right || dirty_top >= dirty_bottom {
        return;
    }
    if !opaque_backdrop {
        for sy in dirty_top..dirty_bottom {
            let start = (sy * sw + dirty_left) * 4;
            let end = (sy * sw + dirty_right) * 4;
            out[start..end].fill(0);
        }
    }

    // Always drop any Arc references left by an interrupted/early-returned previous
    // frame. This prevents stale render snapshots from causing brush COW copies.
    workspace.release_tiles();

    // Rotation is constant for the entire frame. Computing sin/cos inside
    // Viewport::screen_to_canvas for every output pixel made this a hot-loop cost.
    let zoom = if vp.zoom.is_finite() && vp.zoom > 0.0 {
        vp.zoom
    } else {
        1.0
    };
    let (sin, cos) = (-vp.rotation_deg).to_radians().sin_cos();

    // Preserve the exact inverse-transform operation order used by the reference
    // mapping, but calculate each axis term once. The inner pixel loops now need
    // only one subtraction, one addition and no division per output pixel.
    workspace.screen_x_offsets.clear();
    if workspace.screen_x_offsets.capacity() < sw
        && workspace.screen_x_offsets.try_reserve_exact(sw).is_err()
    {
        workspace.allocation_failed = true;
        workspace.release_tiles();
        return;
    }
    for sx in 0..sw {
        let screen_x = sx as f32 + 0.5;
        let dx = (screen_x - vp.screen_w as f32 * 0.5 - vp.pan_x) / zoom;
        workspace.screen_x_offsets.push((dx * cos, dx * sin));
    }

    workspace.screen_y_offsets.clear();
    if workspace.screen_y_offsets.capacity() < sh
        && workspace.screen_y_offsets.try_reserve_exact(sh).is_err()
    {
        workspace.allocation_failed = true;
        workspace.release_tiles();
        return;
    }
    for sy in 0..sh {
        let screen_y = sy as f32 + 0.5;
        let dy = (screen_y - vp.screen_h as f32 * 0.5 - vp.pan_y) / zoom;
        workspace.screen_y_offsets.push(dy);
    }

    let Some(window) = TileWindow::for_viewport(cw, ch, vp, zoom, sin, cos) else {
        if opaque_backdrop {
            initialize_editor_backdrop(
                cw,
                ch,
                sw,
                sh,
                sin,
                cos,
                &workspace.screen_x_offsets,
                &workspace.screen_y_offsets,
                (dirty_left, dirty_top, dirty_right, dirty_bottom),
                out,
            );
        }
        return;
    };

    // Prepare one byte per tile slot for the union of occupied layer tiles.
    // Each LayerTileCache marks its occupied slots while it is being populated;
    // this avoids a second O(window_tiles × visible_layers) pass after preparation.
    let tile_count = window.width as usize * window.height as usize;
    workspace.visible_tile_mask.clear();
    if workspace.visible_tile_mask.capacity() < tile_count
        && workspace
            .visible_tile_mask
            .try_reserve_exact(tile_count)
            .is_err()
    {
        workspace.allocation_failed = true;
        workspace.release_tiles();
        return;
    }
    workspace.visible_tile_mask.resize(tile_count, 0);
    workspace.visible_tile_mask.fill(0);

    workspace.visible_tiles.clear();
    if workspace.visible_tiles.capacity() < tile_count
        && workspace
            .visible_tiles
            .try_reserve_exact(tile_count)
            .is_err()
    {
        workspace.allocation_failed = true;
        workspace.release_tiles();
        return;
    }

    // Filter hidden/zero-opacity layers once and build compact visible-tile lookups.
    // Reuse each layer's allocation from the previous frame rather than collecting new Vecs.
    let mut active_layers = 0usize;
    for (_, store, visible, opacity) in layers {
        let opacity = opacity.clamp(0.0, 1.0);
        if !visible || opacity <= 0.0 {
            continue;
        }

        if active_layers == workspace.layers.len() {
            if workspace.layers.try_reserve(1).is_err() {
                workspace.allocation_failed = true;
                workspace.release_tiles();
                return;
            }
            workspace.layers.push(LayerTileCache::default());
        }
        if !workspace.layers[active_layers].prepare(
            store,
            opacity,
            window,
            &mut workspace.visible_tile_mask,
        ) {
            workspace.allocation_failed = true;
            workspace.release_tiles();
            return;
        }
        active_layers += 1;
    }
    workspace.active_layers = active_layers;
    workspace.last_frame_used_sparse_scan = false;

    if active_layers == 0 {
        if opaque_backdrop {
            initialize_editor_backdrop(
                cw,
                ch,
                sw,
                sh,
                sin,
                cos,
                &workspace.screen_x_offsets,
                &workspace.screen_y_offsets,
                (dirty_left, dirty_top, dirty_right, dirty_bottom),
                out,
            );
        }
        workspace.release_tiles();
        return;
    }

    // Convert the shared visibility mask to row-major coordinates once. This is
    // O(window_tiles), with no nested .any() lookup across the active layers.
    workspace.visible_tiles.clear();
    for (index, is_visible) in workspace.visible_tile_mask.iter().copied().enumerate() {
        if is_visible != 0 {
            let relative_x = index % window.width as usize;
            let relative_y = index / window.width as usize;
            workspace.visible_tiles.push(TileCoord::new(
                window.x0 + relative_x as u32,
                window.y0 + relative_y as u32,
            ));
        }
    }

    if workspace.visible_tiles.is_empty() {
        if opaque_backdrop {
            initialize_editor_backdrop(
                cw,
                ch,
                sw,
                sh,
                sin,
                cos,
                &workspace.screen_x_offsets,
                &workspace.screen_y_offsets,
                (dirty_left, dirty_top, dirty_right, dirty_bottom),
                out,
            );
        }
        workspace.release_tiles();
        return;
    }

    // Dense canvases are cheaper to scan once. Sparse canvases use one conservative
    // screen-space rectangle per occupied tile and test the inverse-mapped tile owner.
    let use_sparse_scan =
        !interpolate && workspace.visible_tiles.len().saturating_mul(2) < tile_count;
    workspace.last_frame_used_sparse_scan = use_sparse_scan;
    let visible_layers = &workspace.layers[..active_layers];

    if use_sparse_scan {
        if opaque_backdrop {
            // Sparse rendering touches only the screen rectangles of occupied tiles,
            // so initialize the untouched page/workspace pixels in one shared pass.
            initialize_editor_backdrop(
                cw,
                ch,
                sw,
                sh,
                sin,
                cos,
                &workspace.screen_x_offsets,
                &workspace.screen_y_offsets,
                (dirty_left, dirty_top, dirty_right, dirty_bottom),
                out,
            );
        }
        let (forward_sin, forward_cos) = vp.rotation_deg.to_radians().sin_cos();
        for coord in workspace.visible_tiles.iter().copied() {
            let Some((tile_left, tile_top, tile_right, tile_bottom)) =
                tile_screen_bounds(coord, cw, ch, vp, zoom, forward_sin, forward_cos)
            else {
                continue;
            };
            let left = tile_left.max(dirty_left);
            let top = tile_top.max(dirty_top);
            let right = tile_right.min(dirty_right);
            let bottom = tile_bottom.min(dirty_bottom);

            for sy in top..bottom {
                let dy = workspace.screen_y_offsets[sy];
                for sx in left..right {
                    let (x_cos, x_sin) = workspace.screen_x_offsets[sx];
                    let cx = x_cos - dy * sin;
                    let cy = x_sin + dy * cos;
                    let px = cx.floor() as i64;
                    let py = cy.floor() as i64;
                    if px < 0 || py < 0 || px >= cw as i64 || py >= ch as i64 {
                        continue;
                    }

                    let (px, py) = (px as u32, py as u32);
                    if px / TILE_SIZE != coord.x || py / TILE_SIZE != coord.y {
                        continue;
                    }
                    composite_pixel(
                        visible_layers,
                        window,
                        px,
                        py,
                        (sy * sw + sx) * 4,
                        out,
                        opaque_backdrop,
                    );
                }
            }
        }
    } else {
        for sy in dirty_top..dirty_bottom {
            let dy = workspace.screen_y_offsets[sy];
            for sx in dirty_left..dirty_right {
                let (x_cos, x_sin) = workspace.screen_x_offsets[sx];
                let cx = x_cos - dy * sin;
                let cy = x_sin + dy * cos;
                let output_index = (sy * sw + sx) * 4;
                if opaque_backdrop {
                    // Dense rendering already visits every screen pixel. Set its
                    // page/workspace backing here and composite the layer stack over
                    // it in this same loop, eliminating a separate frame traversal.
                    let value = if cx >= 0.0 && cy >= 0.0 && cx < cw as f32 && cy < ch as f32 {
                        255
                    } else {
                        128
                    };
                    out[output_index] = value;
                    out[output_index + 1] = value;
                    out[output_index + 2] = value;
                    out[output_index + 3] = 255;
                }
                let px = cx.floor() as i64;
                let py = cy.floor() as i64;
                if px < 0 || py < 0 || px >= cw as i64 || py >= ch as i64 {
                    continue;
                }
                if interpolate {
                    composite_pixel_interpolated(
                        visible_layers,
                        window,
                        cw,
                        ch,
                        cx,
                        cy,
                        output_index,
                        out,
                        opaque_backdrop,
                    );
                } else {
                    composite_pixel(
                        visible_layers,
                        window,
                        px as u32,
                        py as u32,
                        output_index,
                        out,
                        opaque_backdrop,
                    );
                }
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
    composite_iter(
        layers.iter().copied(),
        cw,
        ch,
        vp,
        &mut RenderWorkspace::default(),
        out,
    );
}

/// Editor-only presentation pass: opaque workspace outside the document and a white
/// backing surface inside it. The backing is never written to document tiles, so a
/// large blank canvas remains sparse and PNG/export paths can stay transparent.
pub fn composite_editor_iter<'a, I>(
    layers: I,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
) where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    composite_editor_iter_with_sampling(layers, cw, ch, vp, None, workspace, out, false);
}

/// Composites only the requested screen-space rectangle into an existing opaque frame.
/// Image-transform previews retain the full-frame reference path because their transient
/// corner handles can overlap any part of the viewport.
#[allow(clippy::too_many_arguments)]
pub fn composite_editor_iter_with_sampling_rect<'a, I>(
    layers: I,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    image_import: Option<&ImageImportSession>,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
    interpolate: bool,
    dirty_rect: (u32, u32, u32, u32),
) where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    if image_import.is_some() {
        composite_editor_iter_with_sampling(
            layers,
            cw,
            ch,
            vp,
            image_import,
            workspace,
            out,
            interpolate,
        );
        return;
    }
    composite_iter_with_sampling_mode(
        layers,
        cw,
        ch,
        vp,
        workspace,
        out,
        interpolate,
        true,
        Some(dirty_rect),
    );
}

/// Draw a thin transient line into an opaque editor frame, clipping to a bounded range.
fn draw_import_line(
    out: &mut [u8],
    screen_w: usize,
    screen_h: usize,
    from: (f32, f32),
    to: (f32, f32),
    color: [u8; 4],
    radius: i32,
) {
    if screen_w == 0
        || screen_h == 0
        || !from.0.is_finite()
        || !from.1.is_finite()
        || !to.0.is_finite()
        || !to.1.is_finite()
    {
        return;
    }
    let max_x = (screen_w as i32).saturating_mul(2);
    let max_y = (screen_h as i32).saturating_mul(2);
    let mut x0 = (from.0.round() as i32).clamp(-max_x, max_x);
    let mut y0 = (from.1.round() as i32).clamp(-max_y, max_y);
    let x1 = (to.0.round() as i32).clamp(-max_x, max_x);
    let y1 = (to.1.round() as i32).clamp(-max_y, max_y);
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut error = dx + dy;

    loop {
        for offset_y in -radius..=radius {
            for offset_x in -radius..=radius {
                let px = x0 + offset_x;
                let py = y0 + offset_y;
                if px < 0 || py < 0 || px >= screen_w as i32 || py >= screen_h as i32 {
                    continue;
                }
                let index = (py as usize * screen_w + px as usize) * 4;
                out[index..index + 4].copy_from_slice(&color);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let twice_error = 2 * error;
        if twice_error >= dy {
            error += dy;
            x0 += sx;
        }
        if twice_error <= dx {
            error += dx;
            y0 += sy;
        }
    }
}

fn draw_import_corner_handle(out: &mut [u8], screen_w: usize, screen_h: usize, center: (f32, f32)) {
    if !center.0.is_finite() || !center.1.is_finite() {
        return;
    }
    let cx = center.0.round() as i32;
    let cy = center.1.round() as i32;
    let outer_radius = 8_i32;
    let inner_radius_sq = 25_i32;
    for y in -outer_radius..=outer_radius {
        for x in -outer_radius..=outer_radius {
            let distance_sq = x * x + y * y;
            if distance_sq > outer_radius * outer_radius {
                continue;
            }
            let px = cx + x;
            let py = cy + y;
            if px < 0 || py < 0 || px >= screen_w as i32 || py >= screen_h as i32 {
                continue;
            }
            let color = if distance_sq <= inner_radius_sq {
                [245, 249, 255, 255]
            } else {
                [42, 150, 255, 255]
            };
            let index = (py as usize * screen_w + px as usize) * 4;
            out[index..index + 4].copy_from_slice(&color);
        }
    }
}

/// Transient transform affordances belong only to the opaque editor frame.
fn draw_image_import_handles(vp: &Viewport, image_import: &ImageImportSession, out: &mut [u8]) {
    let screen_w = vp.screen_w as usize;
    let screen_h = vp.screen_h as usize;
    if screen_w == 0 || screen_h == 0 || out.len() != screen_w * screen_h * 4 {
        return;
    }
    let corners = image_import
        .destination()
        .points()
        .map(|point| vp.canvas_to_screen(point.x as f32, point.y as f32));
    for index in 0..4 {
        draw_import_line(
            out,
            screen_w,
            screen_h,
            corners[index],
            corners[(index + 1) % 4],
            [30, 115, 220, 255],
            1,
        );
    }
    for corner in corners {
        draw_import_corner_handle(out, screen_w, screen_h, corner);
    }
}

/// Opaque editor frame with optional temporary image preview and Rust-side pixel interpolation.
#[allow(clippy::too_many_arguments)] // This is the public renderer entry point; each argument is an independent input/output.
pub fn composite_editor_iter_with_sampling<'a, I>(
    layers: I,
    cw: u32,
    ch: u32,
    vp: &Viewport,
    image_import: Option<&ImageImportSession>,
    workspace: &mut RenderWorkspace,
    out: &mut [u8],
    interpolate: bool,
) where
    I: IntoIterator<Item = (LayerId, &'a TileStore, bool, f32)>,
{
    if image_import.is_none() {
        composite_iter_with_sampling_mode(
            layers,
            cw,
            ch,
            vp,
            workspace,
            out,
            interpolate,
            true,
            None,
        );
        return;
    }

    // Preserve the preview's existing topmost compositing order. While an image preview
    // is active, the reference path composites the document first and overlays the source
    // image afterwards; keep that behavior until preview composition is integrated into
    // the same per-pixel layer loop.
    composite_iter_with_sampling(layers, cw, ch, vp, workspace, out, interpolate);
    if workspace.allocation_failed {
        return;
    }

    let sw = vp.screen_w as usize;
    let sh = vp.screen_h as usize;
    if sw == 0 || sh == 0 {
        return;
    }

    let zoom = if vp.zoom.is_finite() && vp.zoom > 0.0 {
        vp.zoom
    } else {
        1.0
    };
    let (sin, cos) = (-vp.rotation_deg).to_radians().sin_cos();
    let half_w = vp.screen_w as f32 * 0.5;
    let half_h = vp.screen_h as f32 * 0.5;

    // Reuse the compositor's retained x-axis lookup allocation. Precomputing the
    // rotated x terms avoids two divisions per output pixel in this display pass.
    workspace.screen_x_offsets.clear();
    if workspace.screen_x_offsets.capacity() < sw
        && workspace.screen_x_offsets.try_reserve_exact(sw).is_err()
    {
        workspace.allocation_failed = true;
        return;
    }
    for sx in 0..sw {
        let dx = (sx as f32 + 0.5 - half_w - vp.pan_x) / zoom;
        workspace.screen_x_offsets.push((dx * cos, dx * sin));
    }

    // The full output frame must have a defined opaque background even when the
    // document has no allocated tiles. Keep the backing display-only: no white
    // canvas-sized tile store or second document image is created.
    for sy in 0..sh {
        let dy = (sy as f32 + 0.5 - half_h - vp.pan_y) / zoom;
        for sx in 0..sw {
            let (x_cos, x_sin) = workspace.screen_x_offsets[sx];
            let canvas_x = x_cos - dy * sin;
            let canvas_y = x_sin + dy * cos;
            let index = (sy * sw + sx) * 4;

            if canvas_x >= 0.0 && canvas_y >= 0.0 && canvas_x < cw as f32 && canvas_y < ch as f32 {
                // composite_iter stores premultiplied RGBA. Composite that result
                // over white and make the display frame opaque.
                let alpha = out[index + 3] as f32 / 255.0;
                let backdrop = 255.0 * (1.0 - alpha);
                out[index] = (out[index] as f32 + backdrop).round().clamp(0.0, 255.0) as u8;
                out[index + 1] = (out[index + 1] as f32 + backdrop).round().clamp(0.0, 255.0) as u8;
                out[index + 2] = (out[index + 2] as f32 + backdrop).round().clamp(0.0, 255.0) as u8;
                out[index + 3] = 255;

                if let Some(source) = image_import.and_then(|preview| {
                    preview.sample_document_point(f64::from(canvas_x), f64::from(canvas_y))
                }) {
                    // The image source is premultiplied RGBA8; blend it over the
                    // opaque document page without writing to any raster tile.
                    let inverse = 1.0 - source[3] as f32 / 255.0;
                    out[index] = (source[0] as f32 + out[index] as f32 * inverse)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    out[index + 1] = (source[1] as f32 + out[index + 1] as f32 * inverse)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    out[index + 2] = (source[2] as f32 + out[index + 2] as f32 * inverse)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    out[index + 3] = 255;
                }
            } else {
                // Neutral #808080 editor workspace, outside the document bounds.
                out[index] = 128;
                out[index + 1] = 128;
                out[index + 2] = 128;
                out[index + 3] = 255;
            }
        }
    }

    if let Some(image_import) = image_import {
        draw_image_import_handles(vp, image_import, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_raster::TileStore;

    #[test]
    fn editor_pass_shows_white_empty_canvas_on_gray_workspace_without_tiles() {
        let viewport = {
            let mut value = Viewport::new(20, 20);
            value.fit_canvas(2, 2);
            value
        };
        let layers: [(LayerId, &TileStore, bool, f32); 0] = [];
        let mut out = vec![0u8; 20 * 20 * 4];

        composite_editor_iter(
            layers,
            2,
            2,
            &viewport,
            &mut RenderWorkspace::default(),
            &mut out,
        );

        assert_eq!(
            &out[0..4],
            &[128, 128, 128, 255],
            "outside the canvas is #808080"
        );
        let center = (10 * 20 + 10) * 4;
        assert_eq!(
            &out[center..center + 4],
            &[255, 255, 255, 255],
            "an empty canvas is white and centred"
        );
    }

    #[test]
    fn editor_pass_composites_transparent_paint_over_white_backing() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];

        composite_editor_iter(
            [(LayerId(1), &store, true, 1.0)],
            1,
            1,
            &viewport,
            &mut RenderWorkspace::default(),
            &mut out,
        );

        assert_eq!(out, [255, 127, 127, 255]);
    }

    #[test]
    fn layer_cache_uses_occupied_iteration_for_sparse_layers_and_lookup_for_dense_layers() {
        let mut sparse_store = TileStore::new();
        sparse_store.set_pixel(2 * TILE_SIZE + 8, 2 * TILE_SIZE + 8, [255, 0, 0, 255]);
        let sparse_window = TileWindow {
            x0: 1,
            y0: 1,
            width: 4,
            height: 3,
        };
        let mut sparse_cache = LayerTileCache::default();
        let mut sparse_visibility = vec![0u8; 12];
        sparse_cache.prepare(&sparse_store, 1.0, sparse_window, &mut sparse_visibility);

        assert!(sparse_cache.last_prepare_used_occupied_scan);
        assert_eq!(sparse_cache.tiles.len(), 12);
        assert_eq!(
            sparse_cache
                .tiles
                .iter()
                .filter(|tile| tile.is_some())
                .count(),
            1,
        );
        // (2, 2) is at relative column 1, row 1 in the row-major 4x3 window.
        assert!(sparse_cache.tiles[5].is_some());
        assert_eq!(sparse_visibility, vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);

        let mut dense_store = TileStore::new();
        for tile_y in 1..3 {
            for tile_x in 1..3 {
                dense_store
                    .tile_mut(TileCoord::new(tile_x, tile_y))
                    .fill([0, 0, 255, 255]);
            }
        }
        let dense_window = TileWindow {
            x0: 1,
            y0: 1,
            width: 2,
            height: 2,
        };
        let mut dense_cache = LayerTileCache::default();
        let mut dense_visibility = vec![0u8; 4];
        dense_cache.prepare(&dense_store, 1.0, dense_window, &mut dense_visibility);

        assert!(!dense_cache.last_prepare_used_occupied_scan);
        assert_eq!(dense_cache.tiles.len(), 4);
        assert!(dense_cache.tiles.iter().all(Option::is_some));
        assert_eq!(dense_visibility, vec![1, 1, 1, 1]);
    }

    #[test]
    fn visibility_mask_accumulates_a_row_major_union_across_visible_layers() {
        let mut bottom = TileStore::new();
        let mut top = TileStore::new();
        let mut hidden = TileStore::new();

        for coord in [TileCoord::new(1, 0), TileCoord::new(0, 1)] {
            bottom.tile_mut(coord).fill([255, 0, 0, 255]);
        }
        for coord in [TileCoord::new(0, 1), TileCoord::new(1, 1)] {
            top.tile_mut(coord).fill([0, 0, 255, 255]);
        }
        hidden.tile_mut(TileCoord::new(0, 0)).fill([0, 255, 0, 255]);

        let window = TileWindow {
            x0: 0,
            y0: 0,
            width: 2,
            height: 2,
        };
        let mut mask = vec![0u8; 4];
        let mut bottom_cache = LayerTileCache::default();
        let mut top_cache = LayerTileCache::default();

        bottom_cache.prepare(&bottom, 1.0, window, &mut mask);
        top_cache.prepare(&top, 1.0, window, &mut mask);
        // Hidden layers are filtered by composite_iter and never mark the mask.

        assert_eq!(mask, vec![0, 1, 1, 1]);
        let visible_coords: Vec<_> = mask
            .iter()
            .enumerate()
            .filter_map(|(index, visible)| {
                (*visible != 0).then_some(TileCoord::new(
                    window.x0 + (index % window.width as usize) as u32,
                    window.y0 + (index / window.width as usize) as u32,
                ))
            })
            .collect();
        assert_eq!(
            visible_coords,
            vec![
                TileCoord::new(1, 0),
                TileCoord::new(0, 1),
                TileCoord::new(1, 1),
            ],
        );
        assert_eq!(bottom_cache.tiles.len(), 4);
        assert_eq!(top_cache.tiles.len(), 4);
    }

    #[test]
    fn semitransparent_pixels_remain_premultiplied_in_the_output() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];
        composite(
            &[(LayerId(1), &store, true, 1.0)],
            1,
            1,
            &viewport,
            &mut out,
        );
        assert_eq!(out, [128, 0, 0, 128]);
    }

    #[test]
    fn layer_opacity_scales_premultiplied_rgb_and_alpha_together() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];
        composite(
            &[(LayerId(1), &store, true, 0.5)],
            1,
            1,
            &viewport,
            &mut out,
        );
        assert_eq!(out, [64, 0, 0, 64]);
    }

    #[test]
    fn layered_semitransparent_output_preserves_premultiplied_rgba() {
        let mut bottom = TileStore::new();
        let mut top = TileStore::new();
        bottom.set_pixel(0, 0, [80, 0, 0, 128]);
        top.set_pixel(0, 0, [0, 0, 64, 128]);
        let viewport = Viewport::new(1, 1);
        let layers = [
            (LayerId(1), &bottom, true, 1.0),
            (LayerId(2), &top, true, 1.0),
        ];
        let mut out = [0u8; 4];
        composite(&layers, 1, 1, &viewport, &mut out);
        assert_eq!(out, [40, 0, 64, 192]);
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
                        expected[index] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            assert_eq!(
                actual, expected,
                "render mismatch for zoom={zoom}, rotation={rotation}"
            );
        }
    }

    #[test]
    fn viewport_fully_outside_the_canvas_renders_transparent_pixels() {
        let store = TileStore::new();
        let mut viewport = Viewport::new(32, 24);
        viewport.apply_pan(100_000.0, 100_000.0);
        let mut out = vec![7u8; 32 * 24 * 4];
        composite(
            &[(LayerId(1), &store, true, 1.0)],
            64,
            64,
            &viewport,
            &mut out,
        );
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

        composite_iter(
            layers.iter().copied(),
            512,
            512,
            &viewport,
            &mut workspace,
            &mut out,
        );
        assert_eq!(workspace.cached_layer_slots(), 1);
        let first_capacity = workspace.cached_tile_capacity();
        assert!(first_capacity > 0);
        assert_eq!(
            store.shared_tiles(),
            0,
            "render workspace must release its Arc tile refs"
        );

        composite_iter(
            layers.iter().copied(),
            512,
            512,
            &viewport,
            &mut workspace,
            &mut out,
        );
        assert_eq!(workspace.cached_tile_capacity(), first_capacity);
        assert_eq!(store.shared_tiles(), 0, "no Arc refs may survive a frame");
    }

    #[test]
    fn sparse_tile_scan_matches_reference_for_rotated_and_zoomed_views() {
        let target = TileCoord::new(4, 4);
        let mut store = TileStore::new();
        store.tile_mut(target).fill([25, 120, 240, 255]);
        let layers = [(LayerId(1), &store, true, 1.0)];
        let mut workspace = RenderWorkspace::default();

        for rotation in [0.0_f32, 31.0, 89.0, 179.0, 271.0] {
            let zoom = 0.12;
            let canvas_center_x = (target.x as f32 + 0.5) * TILE_SIZE as f32;
            let canvas_center_y = (target.y as f32 + 0.5) * TILE_SIZE as f32;
            let (forward_sin, forward_cos) = rotation.to_radians().sin_cos();

            let mut viewport = Viewport::new(96, 72);
            viewport.zoom = zoom;
            viewport.rotation_deg = rotation;
            viewport.pan_x =
                -(canvas_center_x * forward_cos - canvas_center_y * forward_sin) * zoom;
            viewport.pan_y =
                -(canvas_center_x * forward_sin + canvas_center_y * forward_cos) * zoom;

            let mut actual = vec![0u8; 96 * 72 * 4];
            let mut expected = vec![0u8; 96 * 72 * 4];
            composite_iter(
                layers.iter().copied(),
                4096,
                4096,
                &viewport,
                &mut workspace,
                &mut actual,
            );
            assert!(
                workspace.last_frame_used_sparse_scan(),
                "sparse path should be selected for a single occupied tile at {rotation} degrees",
            );

            for sy in 0..72usize {
                for sx in 0..96usize {
                    let (cx, cy) = viewport.screen_to_canvas(sx as f32 + 0.5, sy as f32 + 0.5);
                    let px = cx.floor() as i64;
                    let py = cy.floor() as i64;
                    if px >= 0
                        && py >= 0
                        && px < 4096
                        && py < 4096
                        && px as u32 / TILE_SIZE == target.x
                        && py as u32 / TILE_SIZE == target.y
                    {
                        let index = (sy * 96 + sx) * 4;
                        expected[index..index + 4].copy_from_slice(&[25, 120, 240, 255]);
                    }
                }
            }

            assert_eq!(
                actual, expected,
                "sparse output differs at rotation={rotation}"
            );
            assert_eq!(
                store.shared_tiles(),
                0,
                "tile Arcs must be released after every sparse frame"
            );
        }
    }

    #[test]
    fn empty_visible_tile_window_returns_transparent_output_without_full_scan() {
        let store = TileStore::new();
        let layers = [(LayerId(1), &store, true, 1.0)];
        let viewport = Viewport::new(320, 480);
        let mut workspace = RenderWorkspace::default();
        let mut output = vec![0x7Fu8; 320 * 480 * 4];

        composite_iter(
            layers.iter().copied(),
            4096,
            4096,
            &viewport,
            &mut workspace,
            &mut output,
        );

        assert!(output.iter().all(|byte| *byte == 0));
        assert!(workspace.cached_layer_slots() > 0);
        assert!(workspace.visible_tiles.is_empty());
    }
    #[test]
    fn scratch_bytes_include_retained_layer_and_tile_lookup_capacity() {
        let store = TileStore::new();
        let layers = [(LayerId(1), &store, true, 1.0)];
        let viewport = Viewport::new(32, 32);
        let mut workspace = RenderWorkspace::default();
        let mut out = vec![0u8; 32 * 32 * 4];

        assert_eq!(workspace.scratch_bytes(), 0);
        composite_iter(
            layers.iter().copied(),
            512,
            512,
            &viewport,
            &mut workspace,
            &mut out,
        );
        assert!(workspace.scratch_bytes() > 0);
    }

    #[test]
    fn editor_sparse_path_preserves_opaque_page_and_workspace_backdrops() {
        let mut store = TileStore::new();
        store.set_pixel(130, 130, [128, 0, 0, 128]);
        let layers = [(LayerId(1), &store, true, 1.0)];
        let mut viewport = Viewport::new(64, 64);
        viewport.zoom = 0.2;
        viewport.pan_x = -25.6;
        viewport.pan_y = -25.6;

        let mut workspace = RenderWorkspace::default();
        let mut out = vec![0u8; 64 * 64 * 4];
        composite_editor_iter(layers, 768, 768, &viewport, &mut workspace, &mut out);

        assert!(
            workspace.last_frame_used_sparse_scan(),
            "one visible tile in a four-tile viewport should use sparse rendering",
        );
        let outside = 0usize;
        assert_eq!(&out[outside..outside + 4], &[128, 128, 128, 255]);
        let blank_page = (16 * 64 + 16) * 4;
        assert_eq!(&out[blank_page..blank_page + 4], &[255, 255, 255, 255]);
        let painted = (32 * 64 + 32) * 4;
        assert_eq!(&out[painted..painted + 4], &[255, 127, 127, 255]);
    }

    #[test]
    fn editor_interpolated_dense_path_blends_layers_over_white_backdrop() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];

        composite_editor_iter_with_sampling(
            [(LayerId(1), &store, true, 1.0)],
            1,
            1,
            &viewport,
            None,
            &mut RenderWorkspace::default(),
            &mut out,
            true,
        );

        assert_eq!(out, [255, 127, 127, 255]);
    }

    #[test]
    fn dirty_editor_composition_matches_full_frame_and_preserves_pixels_outside_rect() {
        let mut store = TileStore::new();
        let viewport = {
            let mut value = Viewport::new(64, 64);
            value.fit_canvas(64, 64);
            value
        };
        let mut previous = vec![0u8; 64 * 64 * 4];
        composite_editor_iter_with_sampling(
            [(LayerId(1), &store, true, 1.0)],
            64,
            64,
            &viewport,
            None,
            &mut RenderWorkspace::default(),
            &mut previous,
            false,
        );

        store.set_pixel(31, 31, [255, 0, 0, 255]);
        let mut expected = vec![0u8; 64 * 64 * 4];
        composite_editor_iter_with_sampling(
            [(LayerId(1), &store, true, 1.0)],
            64,
            64,
            &viewport,
            None,
            &mut RenderWorkspace::default(),
            &mut expected,
            false,
        );

        let mut bounds = None::<(usize, usize, usize, usize)>;
        for y in 0..64usize {
            for x in 0..64usize {
                let offset = (y * 64 + x) * 4;
                if previous[offset..offset + 4] != expected[offset..offset + 4] {
                    bounds = Some(match bounds {
                        Some((left, top, right, bottom)) => {
                            (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1))
                        }
                        None => (x, y, x + 1, y + 1),
                    });
                }
            }
        }
        let (left, top, right, bottom) = bounds.expect("the paint edit must affect the frame");
        let x = left.saturating_sub(1) as u32;
        let y = top.saturating_sub(1) as u32;
        let width = (right as u32).saturating_sub(x);
        let height = (bottom as u32).saturating_sub(y);
        let mut partial = previous;
        composite_editor_iter_with_sampling_rect(
            [(LayerId(1), &store, true, 1.0)],
            64,
            64,
            &viewport,
            None,
            &mut RenderWorkspace::default(),
            &mut partial,
            false,
            (x, y, width, height),
        );
        assert_eq!(partial, expected);
    }
}
