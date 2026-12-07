use crate::brush::{Brush, BrushKind};
use core_raster::geometry::{PixelRect, clip_to_canvas};
use core_raster::tile_store::TileStore;

#[inline]
pub fn paint_dab(
    store: &mut TileStore,
    cw: u32,
    ch: u32,
    brush: &Brush,
    cx: f32,
    cy: f32,
    pressure: f32,
) {
    let radius = (brush.size * 0.5 * pressure.max(0.01)).max(0.5);
    let rc = radius.ceil() as i32;
    let rect = PixelRect {
        x: (cx - radius).floor() as i32 - 1,
        y: (cy - radius).floor() as i32 - 1,
        width: rc as u32 * 2 + 2,
        height: rc as u32 * 2 + 2,
    };
    let clip = match clip_to_canvas(rect, cw, ch) {
        Some(clip) => clip,
        None => return,
    };

    let alpha_base = (brush.flow * brush.opacity * pressure).clamp(0.0, 1.0);
    if alpha_base <= 0.0 {
        return;
    }

    let radius_squared = radius * radius;
    let hardness = brush.hardness.clamp(0.0, 1.0);
    let soft_start = radius * hardness;
    let soft_start_squared = soft_start * soft_start;
    let soft_edge_width = radius - soft_start;
    let erase = matches!(brush.kind, BrushKind::Eraser);

    // Brush color is constant for the entire dab. Premultiply it once, not once per pixel.
    // Erasing is destination-out and does not use a source color at all.
    let source = if erase {
        None
    } else {
        let color = core_raster::premultiply(brush.color);
        Some([
            color[0] as f32 / 255.0,
            color[1] as f32 / 255.0,
            color[2] as f32 / 255.0,
            color[3] as f32 / 255.0,
        ])
    };

    for py in clip.y..clip.y + clip.height {
        for px in clip.x..clip.x + clip.width {
            let dx = px as f32 - cx;
            let dy = py as f32 - cy;
            let distance_squared = dx * dx + dy * dy;
            if distance_squared > radius_squared {
                continue;
            }

            // The hard interior always has full geometric coverage. Avoid sqrt there;
            // with hardness=1 this removes every per-pixel square root in the dab.
            let edge_alpha = if distance_squared <= soft_start_squared {
                1.0
            } else {
                let distance = distance_squared.sqrt();
                1.0 - (distance - soft_start) / (soft_edge_width + 1e-6)
            };
            let coverage = (edge_alpha * alpha_base * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            if coverage == 0 {
                continue;
            }

            let coverage_f = coverage as f32 / 255.0;
            let destination = store.pixel(px, py);

            if erase {
                let remaining = 1.0 - coverage_f;
                let new_alpha = (destination[3] as f32 * remaining)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let scale = if destination[3] > 0 {
                    new_alpha as f32 / destination[3] as f32
                } else {
                    0.0
                };
                store.set_pixel(
                    px,
                    py,
                    [
                        (destination[0] as f32 * scale).round() as u8,
                        (destination[1] as f32 * scale).round() as u8,
                        (destination[2] as f32 * scale).round() as u8,
                        new_alpha,
                    ],
                );
            } else {
                let source = source.expect("non-eraser dabs have a premultiplied source");
                let source_alpha = source[3] * coverage_f;
                let destination_alpha = destination[3] as f32 / 255.0;
                let inverse_source_alpha = 1.0 - source_alpha;
                let out_alpha = source_alpha + destination_alpha * inverse_source_alpha;

                let blend_channel = |src: f32, dst: u8| -> u8 {
                    let premultiplied =
                        src * coverage_f + (dst as f32 / 255.0) * inverse_source_alpha;
                    (premultiplied * 255.0).round().clamp(0.0, 255.0) as u8
                };

                store.set_pixel(
                    px,
                    py,
                    [
                        blend_channel(source[0], destination[0]),
                        blend_channel(source[1], destination[1]),
                        blend_channel(source[2], destination[2]),
                        (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                    ],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Brush;
    use core_raster::{TileCoord, TileStore};

    // Kept as a test-only oracle while the dab hot path is optimized.
    fn legacy_paint_dab(
        store: &mut TileStore,
        cw: u32,
        ch: u32,
        brush: &Brush,
        cx: f32,
        cy: f32,
        pressure: f32,
    ) {
        let radius = (brush.size * 0.5 * pressure.max(0.01)).max(0.5);
        let rc = radius.ceil() as i32;
        let rect = PixelRect {
            x: (cx - radius).floor() as i32 - 1,
            y: (cy - radius).floor() as i32 - 1,
            width: rc as u32 * 2 + 2,
            height: rc as u32 * 2 + 2,
        };
        let clip = match clip_to_canvas(rect, cw, ch) {
            Some(clip) => clip,
            None => return,
        };
        let alpha_base = (brush.flow * brush.opacity * pressure).clamp(0.0, 1.0);
        let radius_squared = radius * radius;
        let hardness = brush.hardness.clamp(0.0, 1.0);
        let erase = matches!(brush.kind, BrushKind::Eraser);

        for py in clip.y..clip.y + clip.height {
            for px in clip.x..clip.x + clip.width {
                let dx = px as f32 - cx;
                let dy = py as f32 - cy;
                let distance_squared = dx * dx + dy * dy;
                if distance_squared > radius_squared {
                    continue;
                }
                let distance = distance_squared.sqrt();
                let soft_start = radius * hardness;
                let alpha = if distance <= soft_start {
                    1.0
                } else {
                    1.0 - (distance - soft_start) / (radius - soft_start + 1e-6)
                };
                let coverage = (alpha * alpha_base * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                if coverage == 0 {
                    continue;
                }

                if erase {
                    let old = store.pixel(px, py);
                    let remaining = 1.0 - coverage as f32 / 255.0;
                    let new_alpha = (old[3] as f32 * remaining)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    let scale = if old[3] > 0 {
                        new_alpha as f32 / old[3] as f32
                    } else {
                        0.0
                    };
                    store.set_pixel(
                        px,
                        py,
                        [
                            (old[0] as f32 * scale).round() as u8,
                            (old[1] as f32 * scale).round() as u8,
                            (old[2] as f32 * scale).round() as u8,
                            new_alpha,
                        ],
                    );
                } else {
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
                    store.set_pixel(
                        px,
                        py,
                        [
                            blend_channel(source[0], destination[0]),
                            blend_channel(source[1], destination[1]),
                            blend_channel(source[2], destination[2]),
                            (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                        ],
                    );
                }
            }
        }
    }

    fn patterned_store(width: u32, height: u32) -> TileStore {
        let mut store = TileStore::new();
        for y in (0..height).step_by(2) {
            for x in (0..width).step_by(3) {
                let alpha = ((x * 17 + y * 11) % 224 + 32) as u8;
                let color = [
                    ((x * 7) % 255) as u8,
                    ((y * 13) % 255) as u8,
                    ((x + y * 3) % 255) as u8,
                    alpha,
                ];
                store.set_pixel(x, y, core_raster::premultiply(color));
            }
        }
        store
    }

    #[test]
    fn hard_and_soft_round_dabs_match_the_legacy_pixel_output() {
        for hardness in [1.0, 0.9, 0.5, 0.0] {
            let mut brush = Brush::default();
            brush.size = 17.5;
            brush.hardness = hardness;
            brush.opacity = 0.73;
            brush.flow = 0.64;
            brush.color = [173, 61, 219, 201];

            let mut expected = patterned_store(64, 56);
            let mut actual = expected.clone();
            legacy_paint_dab(&mut expected, 64, 56, &brush, 31.25, 27.75, 0.83);
            paint_dab(&mut actual, 64, 56, &brush, 31.25, 27.75, 0.83);
            assert_eq!(
                actual.sorted_coords(),
                expected.sorted_coords(),
                "tile set differs for hardness={hardness}",
            );
            for y in 0..56 {
                for x in 0..64 {
                    assert_eq!(
                        actual.pixel(x, y),
                        expected.pixel(x, y),
                        "pixel ({x},{y}) differs for hardness={hardness}",
                    );
                }
            }
        }
    }

    #[test]
    fn eraser_dabs_match_the_legacy_pixel_output() {
        for hardness in [1.0, 0.7, 0.0] {
            let mut brush = Brush::default();
            brush.kind = BrushKind::Eraser;
            brush.size = 15.0;
            brush.hardness = hardness;
            brush.opacity = 0.58;
            brush.flow = 0.82;

            let mut expected = patterned_store(48, 48);
            let mut actual = expected.clone();
            legacy_paint_dab(&mut expected, 48, 48, &brush, 24.5, 22.25, 0.91);
            paint_dab(&mut actual, 48, 48, &brush, 24.5, 22.25, 0.91);

            for y in 0..48 {
                for x in 0..48 {
                    assert_eq!(
                        actual.pixel(x, y),
                        expected.pixel(x, y),
                        "eraser pixel ({x},{y}) differs for hardness={hardness}",
                    );
                }
            }
        }
    }

    #[test]
    fn zero_opacity_dab_allocates_no_tiles() {
        let mut store = TileStore::new();
        let mut brush = Brush::default();
        brush.opacity = 0.0;
        paint_dab(&mut store, 64, 64, &brush, 20.0, 20.0, 1.0);
        assert!(store.is_empty());
    }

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

    #[test]
    fn tile_local_dabs_match_legacy_output_across_tile_boundaries() {
        let mut brush = Brush::default();
        brush.size = 29.5;
        brush.hardness = 0.63;
        brush.opacity = 0.71;
        brush.flow = 0.82;
        brush.color = [31, 177, 229, 193];

        for (center_x, center_y) in [
            (255.5, 255.5),
            (256.0, 256.0),
            (510.25, 300.75),
            (300.5, 512.25),
            (1.0, 1.0),
            (598.0, 598.0),
        ] {
            let mut expected = patterned_store(600, 600);
            let mut actual = expected.clone();
            legacy_paint_dab(
                &mut expected, 600, 600, &brush, center_x, center_y, 0.77,
            );
            paint_dab(
                &mut actual, 600, 600, &brush, center_x, center_y, 0.77,
            );

            assert_eq!(actual.sorted_coords(), expected.sorted_coords());
            for y in 0..600 {
                for x in 0..600 {
                    assert_eq!(
                        actual.pixel(x, y),
                        expected.pixel(x, y),
                        "tile-boundary pixel ({x},{y}) differs for dab center ({center_x},{center_y})",
                    );
                }
            }
        }
    }

    #[test]
    fn tile_local_dab_performs_copy_on_write_only_for_touched_tiles() {
        let mut store = TileStore::new();
        store.set_pixel(250, 128, [220, 40, 30, 255]);
        store.set_pixel(260, 128, [30, 80, 220, 255]);
        store.set_pixel(520, 128, [20, 200, 80, 255]);
        let before = store.snapshot();
        assert_eq!(store.shared_tiles(), 3);

        let mut brush = Brush::default();
        brush.size = 30.0;
        brush.hardness = 1.0;
        brush.color = [255, 255, 255, 255];
        paint_dab(&mut store, 768, 256, &brush, 256.0, 128.0, 1.0);

        // The dab touches tiles (0,0) and (1,0); tile (2,0) remains shared.
        assert_eq!(store.shared_tiles(), 1);
        assert_ne!(store.pixel(250, 128), before.pixel(250, 128));
        assert_ne!(store.pixel(260, 128), before.pixel(260, 128));
        assert_eq!(store.pixel(520, 128), before.pixel(520, 128));
    }

    #[test]
    fn erasing_an_unallocated_region_keeps_the_store_sparse() {
        let mut store = TileStore::new();
        let mut brush = Brush::default();
        brush.kind = BrushKind::Eraser;
        brush.size = 48.0;
        brush.hardness = 0.5;
        paint_dab(&mut store, 768, 768, &brush, 256.0, 256.0, 1.0);
        assert!(store.is_empty());
    }
}
