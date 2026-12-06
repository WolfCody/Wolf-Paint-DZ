use crate::brush::{Brush, BrushKind};
use core_raster::tile_store::TileStore;
use core_raster::geometry::{clip_to_canvas, PixelRect};

pub fn paint_dab(store: &mut TileStore, cw: u32, ch: u32, brush: &Brush, cx: f32, cy: f32, pressure: f32) {
    let radius = (brush.size * 0.5 * pressure.max(0.01)).max(0.5);
    let rc = radius.ceil() as i32;
    let rect = PixelRect {
        x: (cx - radius).floor() as i32 - 1,
        y: (cy - radius).floor() as i32 - 1,
        width: rc as u32 * 2 + 2,
        height: rc as u32 * 2 + 2,
    };
    let clip = match clip_to_canvas(rect, cw, ch) { Some(c) => c, None => return };
    let alpha_base = (brush.flow * brush.opacity * pressure).clamp(0.0, 1.0);
    let r2 = radius * radius;
    let hard = brush.hardness.clamp(0.0, 1.0);
    let erase = matches!(brush.kind, BrushKind::Eraser);

    for py in clip.y..clip.y + clip.height {
        for px in clip.x..clip.x + clip.width {
            let dx = px as f32 - cx;
            let dy = py as f32 - cy;
            let dist2 = dx * dx + dy * dy;
            if dist2 > r2 { continue; }
            let dist = dist2.sqrt();
            let soft_start = radius * hard;
            let alpha = if dist <= soft_start {
                1.0
            } else {
                1.0 - (dist - soft_start) / (radius - soft_start + 1e-6)
            };
            let coverage = (alpha * alpha_base * 255.0).round().clamp(0.0, 255.0) as u8;
            if coverage == 0 { continue; }

            if erase {
                let old = store.pixel(px, py);
                let remaining = 1.0 - coverage as f32 / 255.0;
                let new_alpha = (old[3] as f32 * remaining).round().clamp(0.0, 255.0) as u8;
                let scale = if old[3] > 0 { new_alpha as f32 / old[3] as f32 } else { 0.0 };
                store.set_pixel(px, py, [
                    (old[0] as f32 * scale).round() as u8,
                    (old[1] as f32 * scale).round() as u8,
                    (old[2] as f32 * scale).round() as u8,
                    new_alpha,
                ]);
            } else {
                // TileStore pixels are premultiplied RGBA. Convert brush color once, then
                // apply the dab coverage to both its premultiplied RGB and source alpha.
                let destination = store.pixel(px, py);
                let source = core_raster::premultiply(brush.color);
                let coverage_f = coverage as f32 / 255.0;
                let source_alpha = source[3] as f32 / 255.0 * coverage_f;
                let destination_alpha = destination[3] as f32 / 255.0;
                let inverse_source_alpha = 1.0 - source_alpha;
                let out_alpha = source_alpha + destination_alpha * inverse_source_alpha;
                let blend_channel = |src: u8, dst: u8| -> u8 {
                    let premultiplied = src as f32 / 255.0 * coverage_f
                        + dst as f32 / 255.0 * inverse_source_alpha;
                    (premultiplied * 255.0).round().clamp(0.0, 255.0) as u8
                };
                store.set_pixel(px, py, [
                    blend_channel(source[0], destination[0]),
                    blend_channel(source[1], destination[1]),
                    blend_channel(source[2], destination[2]),
                    (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                ]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_raster::{TileCoord, TileStore};

    #[test]
    fn half_opacity_red_dab_is_stored_as_premultiplied_rgba() {
        let mut store = TileStore::new();
        let mut brush = Brush::default();
        brush.size = 2.0;
        brush.hardness = 1.0;
        brush.opacity = 0.5;
        brush.flow = 1.0;
        brush.color = [255, 0, 0, 255];

        paint_dab(&mut store, 8, 8, &brush, 2.0, 2.0, 1.0);

        let pixel = store.pixel(2, 2);
        assert_eq!(pixel, [128, 0, 0, 128]);
        assert!(pixel[0] <= pixel[3]);
        assert!(pixel[1] <= pixel[3]);
        assert!(pixel[2] <= pixel[3]);
        assert!(store.contains(TileCoord::new(0, 0)));
    }

    #[test]
    fn erasing_reduces_premultiplied_channels_with_alpha() {
        let mut store = TileStore::new();
        store.set_pixel(2, 2, [128, 0, 0, 128]);
        let mut brush = Brush::default();
        brush.kind = BrushKind::Eraser;
        brush.size = 2.0;
        brush.hardness = 1.0;
        brush.opacity = 0.5;

        paint_dab(&mut store, 8, 8, &brush, 2.0, 2.0, 1.0);

        let pixel = store.pixel(2, 2);
        assert_eq!(pixel, [64, 0, 0, 64]);
    }
}
