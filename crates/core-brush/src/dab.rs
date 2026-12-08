use crate::brush::{Brush, BrushKind, BrushTip};
use core_raster::geometry::{PixelRect, TileRange, clip_to_canvas};
use core_raster::{TILE_SIZE, TileCoord, TileStore, TileStoreMutationError};

#[inline]
pub fn paint_dab(
    store: &mut TileStore,
    cw: u32,
    ch: u32,
    brush: &Brush,
    cx: f32,
    cy: f32,
    pressure: f32,
) -> Result<(), TileStoreMutationError> {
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
        None => return Ok(()),
    };

    let alpha_base = (brush.flow * brush.opacity * pressure).clamp(0.0, 1.0);
    if alpha_base <= 0.0 {
        return Ok(());
    }

    let erase = matches!(brush.kind, BrushKind::Eraser);
    // Smudge samples the existing premultiplied canvas colour at the dab centre
    // before any destination pixels are changed.
    let source = if erase {
        None
    } else {
        let color = if brush.tip == BrushTip::Smudge {
            let sample_x = cx.floor().clamp(0.0, cw.saturating_sub(1) as f32) as u32;
            let sample_y = cy.floor().clamp(0.0, ch.saturating_sub(1) as f32) as u32;
            store.pixel(sample_x, sample_y)
        } else {
            core_raster::premultiply(brush.color)
        };
        if color[3] == 0 {
            return Ok(());
        }
        Some([
            color[0] as f32 / 255.0,
            color[1] as f32 / 255.0,
            color[2] as f32 / 255.0,
            color[3] as f32 / 255.0,
        ])
    };

    let radius_squared = radius * radius;
    let hardness = brush.hardness.clamp(0.0, 1.0);
    let soft_start = radius * hardness;
    let soft_start_squared = soft_start * soft_start;
    let (angle_sin, angle_cos) = if brush.tip == BrushTip::Chisel {
        brush.angle_degrees.to_radians().sin_cos()
    } else {
        (0.0, 1.0)
    };
    let chisel_minor_radius = (radius * 0.28).max(0.5);

    let Some(tile_range) = TileRange::covering(clip) else {
        return Ok(());
    };
    let clip_end_x = clip.x + clip.width;
    let clip_end_y = clip.y + clip.height;

    // Traverse the clipped dab a tile at a time. This removes per-pixel
    // HashMap lookups and repeated Arc::make_mut calls from the hot path.
    for tile_y in tile_range.y0..tile_range.y1 {
        for tile_x in tile_range.x0..tile_range.x1 {
            let coord = TileCoord::new(tile_x, tile_y);

            // Erasing an unallocated tile is a no-op; keep the store sparse.
            if erase && !store.contains(coord) {
                continue;
            }

            let tile_origin_x = tile_x * TILE_SIZE;
            let tile_origin_y = tile_y * TILE_SIZE;
            let x0 = clip.x.max(tile_origin_x);
            let y0 = clip.y.max(tile_origin_y);
            let x1 = clip_end_x.min(tile_origin_x + TILE_SIZE);
            let y1 = clip_end_y.min(tile_origin_y + TILE_SIZE);

            // Acquire the mutable tile only once and only after finding a
            // covered pixel, so bounding-box-only tiles remain unallocated.
            let mut tile = None;

            for py in y0..y1 {
                for px in x0..x1 {
                    let dx = px as f32 - cx;
                    let dy = py as f32 - cy;
                    let distance_squared = dx * dx + dy * dy;
                    let normalized_distance = match brush.tip {
                        BrushTip::Chisel => {
                            let rotated_x = dx * angle_cos + dy * angle_sin;
                            let rotated_y = -dx * angle_sin + dy * angle_cos;
                            let ellipse = rotated_x * rotated_x / radius_squared
                                + rotated_y * rotated_y
                                    / (chisel_minor_radius * chisel_minor_radius);
                            if ellipse > 1.0 {
                                continue;
                            }
                            ellipse.sqrt()
                        }
                        BrushTip::Airbrush
                        | BrushTip::Pencil
                        | BrushTip::Watercolor
                        | BrushTip::Spray
                        | BrushTip::DryBrush
                        | BrushTip::Marker => {
                            if distance_squared > radius_squared {
                                continue;
                            }
                            distance_squared.sqrt() / radius
                        }
                        BrushTip::Round | BrushTip::Smudge => {
                            if distance_squared > radius_squared {
                                continue;
                            }
                            if distance_squared <= soft_start_squared {
                                0.0
                            } else {
                                distance_squared.sqrt() / radius
                            }
                        }
                    };

                    // Texture is anchored to canvas coordinates, not dab timing,
                    // so repeated frames and stroke replay remain deterministic.
                    let grain = if matches!(
                        brush.tip,
                        BrushTip::Pencil
                            | BrushTip::Watercolor
                            | BrushTip::Spray
                            | BrushTip::DryBrush
                    ) {
                        let (grain_x, grain_y) = if brush.tip == BrushTip::DryBrush {
                            (px / 3, py / 3)
                        } else {
                            (px, py)
                        };
                        let grain_hash = (grain_x.wrapping_mul(0x9E37_79B9)
                            ^ grain_y.wrapping_mul(0x85EB_CA6B))
                        .rotate_left(13);
                        (grain_hash >> 24) as f32 / 255.0
                    } else {
                        0.0
                    };
                    let edge_alpha = match brush.tip {
                        BrushTip::Airbrush => {
                            let falloff = 1.0 - normalized_distance;
                            falloff * falloff
                        }
                        BrushTip::Pencil => {
                            let base = if normalized_distance <= hardness {
                                1.0
                            } else {
                                (1.0 - normalized_distance) / (1.0 - hardness + 1e-6)
                            };
                            base * (0.72 + grain * 0.28)
                        }
                        BrushTip::Watercolor => {
                            let base = if normalized_distance <= hardness {
                                1.0
                            } else {
                                (1.0 - normalized_distance) / (1.0 - hardness + 1e-6)
                            };
                            base * (0.82 + grain * 0.18)
                        }
                        BrushTip::Spray => {
                            // Sparse particles with a soft radial envelope; fixed
                            // canvas-space noise avoids temporal flicker.
                            if grain < 0.68 {
                                0.0
                            } else {
                                let falloff = 1.0 - normalized_distance;
                                falloff * falloff * (0.55 + grain * 0.45)
                            }
                        }
                        BrushTip::DryBrush => {
                            let base = if normalized_distance <= hardness {
                                1.0
                            } else {
                                (1.0 - normalized_distance) / (1.0 - hardness + 1e-6)
                            };
                            let broken_coverage = if grain < 0.30 {
                                0.06
                            } else {
                                0.52 + grain * 0.48
                            };
                            base * broken_coverage
                        }
                        BrushTip::Marker => {
                            // Felt markers retain a broad, even interior and
                            // only feather the outer edge.
                            if normalized_distance <= hardness.max(0.72) {
                                1.0
                            } else {
                                (1.0 - normalized_distance) / (1.0 - hardness.max(0.72) + 1e-6)
                            }
                        }
                        BrushTip::Round | BrushTip::Chisel | BrushTip::Smudge => {
                            if normalized_distance <= hardness {
                                1.0
                            } else {
                                (1.0 - normalized_distance) / (1.0 - hardness + 1e-6)
                            }
                        }
                    };
                    let coverage =
                        (edge_alpha * alpha_base * 255.0).round().clamp(0.0, 255.0) as u8;
                    if coverage == 0 {
                        continue;
                    }

                    if tile.is_none() {
                        tile = Some(store.try_tile_mut(coord)?);
                    }
                    let tile = tile
                        .as_deref_mut()
                        .ok_or(core_raster::TileStoreMutationError::InvariantViolation)?;

                    let local_x = (px - tile_origin_x) as usize;
                    let local_y = (py - tile_origin_y) as usize;
                    let offset = (local_y * TILE_SIZE as usize + local_x) * 4;
                    let data = tile.as_bytes();
                    let destination = [
                        data[offset],
                        data[offset + 1],
                        data[offset + 2],
                        data[offset + 3],
                    ];

                    let output = if erase {
                        // Destination-out: scale premultiplied RGB and alpha by
                        // the same remaining coverage factor.
                        let remaining = 1.0 - coverage as f32 / 255.0;
                        let new_alpha = (destination[3] as f32 * remaining)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        let scale = if destination[3] > 0 {
                            new_alpha as f32 / destination[3] as f32
                        } else {
                            0.0
                        };
                        [
                            (destination[0] as f32 * scale).round() as u8,
                            (destination[1] as f32 * scale).round() as u8,
                            (destination[2] as f32 * scale).round() as u8,
                            new_alpha,
                        ]
                    } else {
                        let source = source
                            .ok_or(core_raster::TileStoreMutationError::InvariantViolation)?;
                        let coverage_f = coverage as f32 / 255.0;
                        let source_alpha = source[3] * coverage_f;
                        let destination_alpha = destination[3] as f32 / 255.0;
                        let inverse_source_alpha = 1.0 - source_alpha;
                        let out_alpha = source_alpha + destination_alpha * inverse_source_alpha;

                        let blend_channel = |src: f32, dst: u8| -> u8 {
                            let premultiplied =
                                src * coverage_f + (dst as f32 / 255.0) * inverse_source_alpha;
                            (premultiplied * 255.0).round().clamp(0.0, 255.0) as u8
                        };

                        [
                            blend_channel(source[0], destination[0]),
                            blend_channel(source[1], destination[1]),
                            blend_channel(source[2], destination[2]),
                            (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                        ]
                    };

                    tile.as_bytes_mut()[offset..offset + 4].copy_from_slice(&output);
                }
            }
        }
    }
    Ok(())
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
                let coverage = (alpha * alpha_base * 255.0).round().clamp(0.0, 255.0) as u8;
                if coverage == 0 {
                    continue;
                }

                if erase {
                    let old = store.pixel(px, py);
                    let remaining = 1.0 - coverage as f32 / 255.0;
                    let new_alpha = (old[3] as f32 * remaining).round().clamp(0.0, 255.0) as u8;
                    let scale = if old[3] > 0 {
                        new_alpha as f32 / old[3] as f32
                    } else {
                        0.0
                    };
                    store.try_set_pixel(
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
                    store.try_set_pixel(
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
                store.try_set_pixel(x, y, core_raster::premultiply(color))?;
            }
        }
        store
    }

    #[test]
    fn hard_and_soft_round_dabs_match_the_legacy_pixel_output() {
        for hardness in [1.0, 0.9, 0.5, 0.0] {
            let brush = Brush {
                size: 17.5,
                hardness,
                opacity: 0.73,
                flow: 0.64,
                color: [173, 61, 219, 201],
                ..Brush::default()
            };

            let mut expected = patterned_store(64, 56);
            let mut actual = expected.clone();
            legacy_paint_dab(&mut expected, 64, 56, &brush, 31.25, 27.75, 0.83);
            paint_dab(&mut actual, 64, 56, &brush, 31.25, 27.75, 0.83).unwrap();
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
            let brush = Brush {
                kind: BrushKind::Eraser,
                size: 15.0,
                hardness,
                opacity: 0.58,
                flow: 0.82,
                ..Brush::default()
            };

            let mut expected = patterned_store(48, 48);
            let mut actual = expected.clone();
            legacy_paint_dab(&mut expected, 48, 48, &brush, 24.5, 22.25, 0.91);
            paint_dab(&mut actual, 48, 48, &brush, 24.5, 22.25, 0.91).unwrap();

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
        let brush = Brush {
            opacity: 0.0,
            ..Brush::default()
        };
        paint_dab(&mut store, 64, 64, &brush, 20.0, 20.0, 1.0).unwrap();
        assert!(store.is_empty());
    }

    #[test]
    fn half_opacity_red_dab_is_stored_as_premultiplied_rgba() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 2.0,
            hardness: 1.0,
            opacity: 0.5,
            flow: 1.0,
            color: [255, 0, 0, 255],
            ..Brush::default()
        };

        paint_dab(&mut store, 8, 8, &brush, 2.0, 2.0, 1.0).unwrap();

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
        let brush = Brush {
            kind: BrushKind::Eraser,
            size: 2.0,
            hardness: 1.0,
            opacity: 0.5,
            ..Brush::default()
        };

        paint_dab(&mut store, 8, 8, &brush, 2.0, 2.0, 1.0).unwrap();

        let pixel = store.pixel(2, 2);
        assert_eq!(pixel, [64, 0, 0, 64]);
    }

    #[test]
    fn tile_local_dabs_match_legacy_output_across_tile_boundaries() {
        let brush = Brush {
            size: 29.5,
            hardness: 0.63,
            opacity: 0.71,
            flow: 0.82,
            color: [31, 177, 229, 193],
            ..Brush::default()
        };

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
            legacy_paint_dab(&mut expected, 600, 600, &brush, center_x, center_y, 0.77);
            paint_dab(&mut actual, 600, 600, &brush, center_x, center_y, 0.77).unwrap();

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

        let brush = Brush {
            size: 30.0,
            hardness: 1.0,
            color: [255, 255, 255, 255],
            ..Brush::default()
        };
        paint_dab(&mut store, 768, 256, &brush, 256.0, 128.0, 1.0).unwrap();

        // The dab touches tiles (0,0) and (1,0); tile (2,0) remains shared.
        assert_eq!(store.shared_tiles(), 1);
        assert_ne!(store.pixel(250, 128), before.pixel(250, 128));
        assert_ne!(store.pixel(260, 128), before.pixel(260, 128));
        assert_eq!(store.pixel(520, 128), before.pixel(520, 128));
    }

    #[test]
    fn erasing_an_unallocated_region_keeps_the_store_sparse() {
        let mut store = TileStore::new();
        let brush = Brush {
            kind: BrushKind::Eraser,
            size: 48.0,
            hardness: 0.5,
            ..Brush::default()
        };
        paint_dab(&mut store, 768, 768, &brush, 256.0, 256.0, 1.0).unwrap();
        assert!(store.is_empty());
    }
    #[test]
    fn transparent_brush_color_does_not_allocate_or_copy_tiles() {
        let mut store = TileStore::new();
        store.set_pixel(20, 20, [180, 40, 90, 255]);
        let before = store.snapshot();

        let brush = Brush {
            color: [255, 0, 0, 0],
            ..Brush::default()
        };
        paint_dab(&mut store, 256, 256, &brush, 20.0, 20.0, 1.0).unwrap();

        assert_eq!(store.pixel(20, 20), before.pixel(20, 20));
        assert_eq!(
            store.shared_tiles(),
            1,
            "transparent paint must not trigger COW"
        );
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn procedural_tip_families_paint_pixels() {
        for tip in [
            BrushTip::Round,
            BrushTip::Chisel,
            BrushTip::Pencil,
            BrushTip::Airbrush,
            BrushTip::Watercolor,
            BrushTip::Spray,
            BrushTip::DryBrush,
            BrushTip::Marker,
        ] {
            let mut store = TileStore::new();
            let brush = Brush {
                tip,
                size: 18.0,
                hardness: 0.55,
                color: [40, 120, 220, 255],
                ..Brush::default()
            };
            paint_dab(&mut store, 64, 64, &brush, 32.0, 32.0, 1.0).unwrap();
            assert!(!store.is_empty(), "{tip:?} should produce a visible dab");
        }
    }

    #[test]
    fn spray_and_dry_brush_are_deterministic_and_visibly_textured() {
        for tip in [BrushTip::Spray, BrushTip::DryBrush] {
            let brush = Brush {
                tip,
                size: 36.0,
                hardness: 0.45,
                opacity: 1.0,
                flow: 1.0,
                color: [210, 90, 35, 255],
                ..Brush::default()
            };
            let mut first = TileStore::new();
            let mut second = TileStore::new();
            paint_dab(&mut first, 64, 64, &brush, 32.0, 32.0, 1.0).unwrap();
            paint_dab(&mut second, 64, 64, &brush, 32.0, 32.0, 1.0).unwrap();

            let mut covered = 0usize;
            let mut partial = 0usize;
            for y in 0..64 {
                for x in 0..64 {
                    let a = first.pixel(x, y);
                    let b = second.pixel(x, y);
                    assert_eq!(a, b, "{tip:?} must be deterministic at ({x}, {y})");
                    if a[3] > 0 {
                        covered += 1;
                    }
                    if a[3] > 0 && a[3] < 255 {
                        partial += 1;
                    }
                    assert!(a[0] <= a[3] && a[1] <= a[3] && a[2] <= a[3]);
                }
            }
            assert!(covered > 8, "{tip:?} should paint visible texture");
            assert!(partial > 0, "{tip:?} should retain partial coverage");
        }
    }

    #[test]
    fn spray_is_sparser_than_a_solid_round_dab() {
        let common = Brush {
            size: 36.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            color: [255, 255, 255, 255],
            ..Brush::default()
        };
        let mut round = TileStore::new();
        let mut spray = TileStore::new();
        paint_dab(&mut round, 64, 64, &common, 32.0, 32.0, 1.0).unwrap();
        paint_dab(
            &mut spray,
            64,
            64,
            &Brush {
                tip: BrushTip::Spray,
                ..common
            },
            32.0,
            32.0,
            1.0,
        )
        .unwrap();
        let count = |store: &TileStore| {
            (0..64)
                .flat_map(|y| (0..64).map(move |x| (x, y)))
                .filter(|(x, y)| store.pixel(*x, *y)[3] > 0)
                .count()
        };
        assert!(count(&spray) < count(&round));
    }

    #[test]
    fn smudge_dab_spreads_the_sampled_canvas_colour() {
        let mut store = TileStore::new();
        store.set_pixel(32, 32, [0, 200, 0, 255]);
        let brush = Brush {
            tip: BrushTip::Smudge,
            size: 16.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            ..Brush::default()
        };

        paint_dab(&mut store, 64, 64, &brush, 32.0, 32.0, 1.0).unwrap();

        assert_eq!(store.pixel(35, 32), [0, 200, 0, 255]);
    }
}
