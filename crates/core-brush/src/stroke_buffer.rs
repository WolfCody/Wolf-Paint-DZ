//! High-precision per-stroke coverage accumulation.
//!
//! Each dab updates a temporary RGBA8 preview and accumulates its effective
//! coverage in sparse u16 tiles. At stroke end the preview is discarded and
//! the high-precision result is composited onto the pre-stroke document once.

use std::collections::HashMap;

use core_raster::geometry::{clip_to_canvas, PixelRect, TileRange};
use core_raster::{TileCoord, TileStore, TILE_SIZE};

use crate::brush::{Brush, BrushKind};

const COVERAGE_MAX: u32 = u16::MAX as u32;
const COVERAGE_ROUNDING: u64 = (COVERAGE_MAX as u64) / 2;
const TILE_PIXELS: usize = TILE_SIZE as usize * TILE_SIZE as usize;
const DENSE_COVERAGE_THRESHOLD: usize = 2048;
const DIRTY_WORDS: usize = TILE_PIXELS / u64::BITS as usize;

enum CoverageValues {
    Sparse(HashMap<u16, u16>),
    Dense {
        pixels: Box<[u16]>,
        dirty_bits: Box<[u64]>,
    },
}

impl Default for CoverageValues {
    fn default() -> Self {
        Self::Sparse(HashMap::new())
    }
}

#[derive(Default)]
struct CoverageTile {
    values: CoverageValues,
}

impl CoverageTile {
    #[inline]
    fn accumulate(&mut self, index: u16, sample: u16) {
        let promote = match &mut self.values {
            CoverageValues::Sparse(values) => match values.get_mut(&index) {
                Some(previous) => {
                    *previous = accumulate_coverage(*previous, sample);
                    false
                }
                None => {
                    values.insert(index, sample);
                    values.len() >= DENSE_COVERAGE_THRESHOLD
                }
            },
            CoverageValues::Dense { pixels, dirty_bits } => {
                let index = index as usize;
                dirty_bits[index / u64::BITS as usize] |= 1u64 << (index % u64::BITS as usize);
                pixels[index] = accumulate_coverage(pixels[index], sample);
                false
            }
        };

        if promote {
            self.promote_to_dense();
        }
    }

    /// Converts the sparse map to a dense plane plus a compact 1-bit dirty map.
    fn promote_to_dense(&mut self) {
        let previous = std::mem::replace(
            &mut self.values,
            CoverageValues::Sparse(HashMap::new()),
        );
        let CoverageValues::Sparse(sparse) = previous else {
            self.values = previous;
            return;
        };

        let mut pixels = vec![0u16; TILE_PIXELS].into_boxed_slice();
        let mut dirty_bits = vec![0u64; DIRTY_WORDS].into_boxed_slice();
        for (index, coverage) in sparse {
            let index = index as usize;
            pixels[index] = coverage;
            dirty_bits[index / u64::BITS as usize] |= 1u64 << (index % u64::BITS as usize);
        }
        self.values = CoverageValues::Dense { pixels, dirty_bits };
    }

    #[inline]
    fn get(&self, index: u16) -> u16 {
        match &self.values {
            CoverageValues::Sparse(values) => values.get(&index).copied().unwrap_or(0),
            CoverageValues::Dense { pixels, .. } => pixels[index as usize],
        }
    }

    #[inline]
    fn is_dense(&self) -> bool {
        matches!(&self.values, CoverageValues::Dense { .. })
    }

    fn covered_pixel_count(&self) -> usize {
        match &self.values {
            CoverageValues::Sparse(values) => values.len(),
            CoverageValues::Dense { dirty_bits, .. } => {
                dirty_bits.iter().map(|word| word.count_ones() as usize).sum()
            }
        }
    }

    /// Logical payload bytes; excludes HashMap buckets and allocator metadata.
    fn payload_bytes(&self) -> usize {
        match &self.values {
            CoverageValues::Sparse(values) => {
                values.len().saturating_mul(std::mem::size_of::<(u16, u16)>())
            }
            CoverageValues::Dense { pixels, dirty_bits } => pixels
                .len()
                .saturating_mul(std::mem::size_of::<u16>())
                .saturating_add(dirty_bits.len().saturating_mul(std::mem::size_of::<u64>())),
        }
    }

    /// Visits every covered pixel exactly once without scanning zero-coverage cells.
    fn for_each_nonzero(&self, mut visit: impl FnMut(usize, u16)) {
        match &self.values {
            CoverageValues::Sparse(values) => {
                for (&index, &coverage) in values {
                    if coverage > 0 {
                        visit(index as usize, coverage);
                    }
                }
            }
            CoverageValues::Dense { pixels, dirty_bits } => {
                for (word_index, &word) in dirty_bits.iter().enumerate() {
                    let mut remaining = word;
                    while remaining != 0 {
                        let bit = remaining.trailing_zeros() as usize;
                        let index = word_index * u64::BITS as usize + bit;
                        visit(index, pixels[index]);
                        remaining &= remaining - 1;
                    }
                }
            }
        }
    }
}

#[inline]
fn accumulate_coverage(previous: u16, sample: u16) -> u16 {
    let previous = previous as u64;
    let remaining = COVERAGE_MAX as u64 - previous;
    let addition = (remaining * sample as u64 + COVERAGE_ROUNDING) / COVERAGE_MAX as u64;
    (previous + addition).min(COVERAGE_MAX as u64) as u16
}

#[derive(Default)]
pub(crate) struct StrokeBuffer {
    tiles: HashMap<TileCoord, CoverageTile>,
}

impl StrokeBuffer {
    /// Logical coverage payload bytes; HashMap buckets and allocator overhead are excluded.
    pub(crate) fn resident_bytes(&self) -> usize {
        self.tiles.values()
            .map(CoverageTile::payload_bytes)
            .fold(0usize, usize::saturating_add)
    }

    /// Number of allocated coverage tiles.
    pub(crate) fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    pub(crate) fn accumulate_dab_and_preview(
        &mut self,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        cx: f32,
        cy: f32,
        pressure: f32,
    ) {
        if !cx.is_finite()
            || !cy.is_finite()
            || !pressure.is_finite()
            || !brush.size.is_finite()
            || !brush.hardness.is_finite()
            || !brush.opacity.is_finite()
            || !brush.flow.is_finite()
        {
            return;
        }

        let pressure = pressure.clamp(0.01, 1.0);
        let radius = (brush.size * 0.5 * pressure).max(0.5);
        let radius_ceil = radius.ceil() as i32;
        let rect = PixelRect {
            x: (cx - radius).floor() as i32 - 1,
            y: (cy - radius).floor() as i32 - 1,
            width: radius_ceil as u32 * 2 + 2,
            height: radius_ceil as u32 * 2 + 2,
        };
        let Some(clip) = clip_to_canvas(rect, canvas_w, canvas_h) else {
            return;
        };

        let alpha_base = (brush.flow * brush.opacity * pressure).clamp(0.0, 1.0);
        if alpha_base <= 0.0 {
            return;
        }

        let erase = matches!(brush.kind, BrushKind::Eraser);
        let source = if erase {
            None
        } else {
            let colour = core_raster::premultiply(brush.color);
            if colour[3] == 0 {
                return;
            }
            Some(colour)
        };

        let radius_squared = radius * radius;
        let hardness = brush.hardness.clamp(0.0, 1.0);
        let soft_start = radius * hardness;
        let soft_start_squared = soft_start * soft_start;
        let soft_edge_width = radius - soft_start;
        let Some(tile_range) = TileRange::covering(clip) else {
            return;
        };

        let clip_end_x = clip.x + clip.width;
        let clip_end_y = clip.y + clip.height;

        for tile_y in tile_range.y0..tile_range.y1 {
            for tile_x in tile_range.x0..tile_range.x1 {
                let coord = TileCoord::new(tile_x, tile_y);
                if erase && !store.contains(coord) {
                    continue;
                }

                let origin_x = tile_x * TILE_SIZE;
                let origin_y = tile_y * TILE_SIZE;
                let x0 = clip.x.max(origin_x);
                let y0 = clip.y.max(origin_y);
                let x1 = clip_end_x.min(origin_x + TILE_SIZE);
                let y1 = clip_end_y.min(origin_y + TILE_SIZE);

                let mut coverage_tile: Option<&mut CoverageTile> = None;
                let mut preview_pixels: Option<&mut [u8]> = None;

                for py in y0..y1 {
                    for px in x0..x1 {
                        let dx = px as f32 - cx;
                        let dy = py as f32 - cy;
                        let distance_squared = dx * dx + dy * dy;
                        if distance_squared > radius_squared {
                            continue;
                        }

                        let edge_alpha = if distance_squared <= soft_start_squared {
                            1.0
                        } else {
                            let distance = distance_squared.sqrt();
                            1.0 - (distance - soft_start) / (soft_edge_width + 1e-6)
                        };
                        let edge_alpha = edge_alpha.clamp(0.0, 1.0);
                        if edge_alpha <= 0.0 {
                            continue;
                        }

                        let index = ((py - origin_y) as usize * TILE_SIZE as usize)
                            + (px - origin_x) as usize;
                        let source_alpha = if erase {
                            1.0
                        } else {
                            brush.color[3] as f32 / 255.0
                        };
                        let sample = (edge_alpha * alpha_base * source_alpha).clamp(0.0, 1.0);
                        let sample_u16 = (sample * COVERAGE_MAX as f32).round() as u16;
                        if sample_u16 > 0 {
                            if coverage_tile.is_none() {
                                coverage_tile = Some(self.tiles.entry(coord).or_default());
                            }
                            coverage_tile
                                .as_deref_mut()
                                .expect("coverage tile is acquired for non-zero samples")
                                .accumulate(index as u16, sample_u16);
                        }

                        // Keep the live preview responsive using the existing
                        // RGBA8 dab blend. The u16 result replaces this preview
                        // when the stroke is committed.
                        let preview_coverage =
                            (edge_alpha * alpha_base * 255.0).round().clamp(0.0, 255.0) as u8;
                        if preview_coverage == 0 {
                            continue;
                        }

                        if preview_pixels.is_none() {
                            preview_pixels = Some(store.tile_mut(coord).as_bytes_mut());
                        }
                        let pixels = preview_pixels
                            .as_deref_mut()
                            .expect("preview tile is acquired for visible coverage");
                        let offset = index * 4;
                        let destination = [
                            pixels[offset],
                            pixels[offset + 1],
                            pixels[offset + 2],
                            pixels[offset + 3],
                        ];

                        let output = if erase {
                            let remaining = 1.0 - preview_coverage as f32 / 255.0;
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
                            let source = source.expect("paint dab has a premultiplied source");
                            let coverage = preview_coverage as f32 / 255.0;
                            let source_alpha = source[3] as f32 / 255.0 * coverage;
                            let destination_alpha = destination[3] as f32 / 255.0;
                            let inverse_source_alpha = 1.0 - source_alpha;
                            let out_alpha = source_alpha + destination_alpha * inverse_source_alpha;

                            let blend_channel = |src: u8, dst: u8| -> u8 {
                                let premultiplied = src as f32 / 255.0 * coverage
                                    + dst as f32 / 255.0 * inverse_source_alpha;
                                (premultiplied * 255.0).round().clamp(0.0, 255.0) as u8
                            };
                            [
                                blend_channel(source[0], destination[0]),
                                blend_channel(source[1], destination[1]),
                                blend_channel(source[2], destination[2]),
                                (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                            ]
                        };

                        pixels[offset..offset + 4].copy_from_slice(&output);
                    }
                }
            }
        }
    }

    /// Applies the accumulated u16 mask to the pre-stroke document once.
    pub(crate) fn commit(self, store: &mut TileStore, brush: &Brush) {
        let erase = matches!(brush.kind, BrushKind::Eraser);

        for (coord, coverage_tile) in self.tiles {
            if erase && !store.contains(coord) {
                continue;
            }

            // One mutable tile acquisition per affected tile, including COW.
            let tile = store.tile_mut(coord);
            let pixels = tile.as_bytes_mut();

            // Sparse tiles iterate their HashMap entries. Dense tiles enumerate set
            // bits in a compact bitmap. Neither path scans uncovered pixels.
            coverage_tile.for_each_nonzero(|index, coverage| {
                let offset = index * 4;
                let destination = [
                    pixels[offset],
                    pixels[offset + 1],
                    pixels[offset + 2],
                    pixels[offset + 3],
                ];
                let factor = coverage as f32 / COVERAGE_MAX as f32;
                let inverse = 1.0 - factor;

                let output = if erase {
                    [
                        (destination[0] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                        (destination[1] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                        (destination[2] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                        (destination[3] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                    ]
                } else {
                    [
                        (brush.color[0] as f32 * factor + destination[0] as f32 * inverse)
                            .round().clamp(0.0, 255.0) as u8,
                        (brush.color[1] as f32 * factor + destination[1] as f32 * inverse)
                            .round().clamp(0.0, 255.0) as u8,
                        (brush.color[2] as f32 * factor + destination[2] as f32 * inverse)
                            .round().clamp(0.0, 255.0) as u8,
                        (factor * 255.0 + destination[3] as f32 * inverse)
                            .round().clamp(0.0, 255.0) as u8,
                    ]
                };

                pixels[offset..offset + 4].copy_from_slice(&output);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::{Brush, BrushKind};

    #[test]
    fn sub_8_bit_dabs_accumulate_and_commit_once() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 2.0,
            hardness: 1.0,
            opacity: 0.01,
            flow: 0.1,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();

        for _ in 0..400 {
            buffer.accumulate_dab_and_preview(
                &mut store, 64, 64, &brush, 20.0, 20.0, 1.0,
            );
        }

        assert_eq!(store.pixel(20, 20)[3], 0);
        assert_eq!(buffer.tiles.len(), 1);
        assert!(buffer.resident_bytes() > 0);
        assert!(buffer.resident_bytes() < TILE_PIXELS * std::mem::size_of::<u16>());

        store = TileStore::new();
        buffer.commit(&mut store, &brush);

        let alpha = store.pixel(20, 20)[3];
        assert!((80..=90).contains(&alpha), "expected accumulated alpha near 85, got {alpha}");
    }

    #[test]
    fn eraser_uses_high_precision_union_without_allocating_missing_tiles() {
        let mut store = TileStore::new();
        store.set_pixel(20, 20, [128, 0, 0, 128]);
        let before = store.snapshot();
        let brush = Brush {
            kind: BrushKind::Eraser,
            size: 2.0,
            hardness: 1.0,
            opacity: 0.01,
            flow: 0.1,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();

        for _ in 0..400 {
            buffer.accumulate_dab_and_preview(
                &mut store, 64, 64, &brush, 20.0, 20.0, 1.0,
            );
        }
        assert_eq!(store.pixel(20, 20), [128, 0, 0, 128]);

        store = before.clone();
        buffer.commit(&mut store, &brush);
        let pixel = store.pixel(20, 20);
        assert!((84..=87).contains(&pixel[3]), "unexpected high-precision erase result: {pixel:?}");
        assert!(pixel[0] <= pixel[3]);
        assert_eq!(pixel[1], 0);
        assert_eq!(pixel[2], 0);
    }


    #[test]
    fn sparse_and_dense_coverage_commit_identical_pixels() {
        let mut sparse = CoverageTile::default();
        let mut dense = CoverageTile::default();
        let samples = [
            (0u16, 12_345u16),
            (255, 18_765),
            (256, 23_456),
            (4095, 34_567),
            (65_535, 45_678),
        ];
        for (index, sample) in samples {
            sparse.accumulate(index, sample);
            dense.accumulate(index, sample);
        }
        dense.promote_to_dense();

        assert!(!sparse.is_dense());
        assert!(dense.is_dense());
        for (index, _) in samples {
            assert_eq!(sparse.get(index), dense.get(index));
        }
        assert!(sparse.payload_bytes() < dense.payload_bytes());

        let coord = TileCoord::new(0, 0);
        let mut sparse_buffer = StrokeBuffer::default();
        sparse_buffer.tiles.insert(coord, sparse);
        let mut dense_buffer = StrokeBuffer::default();
        dense_buffer.tiles.insert(coord, dense);

        let brush = Brush {
            color: [130, 70, 220, 190],
            ..Brush::default()
        };
        let mut initial = TileStore::new();
        initial.set_pixel(0, 0, [90, 20, 10, 128]);
        initial.set_pixel(255, 255, [0, 50, 20, 80]);
        let mut sparse_store = initial.snapshot();
        let mut dense_store = initial.snapshot();

        sparse_buffer.commit(&mut sparse_store, &brush);
        dense_buffer.commit(&mut dense_store, &brush);

        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                assert_eq!(
                    sparse_store.pixel(x, y),
                    dense_store.pixel(x, y),
                    "sparse and dense commit differ at ({x},{y})",
                );
            }
        }
    }

    #[test]
    fn dense_coverage_uses_a_compact_dirty_bitset_and_preserves_values() {
        let mut tile = CoverageTile::default();
        for index in 0..DENSE_COVERAGE_THRESHOLD {
            tile.accumulate(index as u16, 20_000);
        }

        assert!(tile.is_dense());
        assert_eq!(tile.covered_pixel_count(), DENSE_COVERAGE_THRESHOLD);
        assert_eq!(tile.get(0), 20_000);
        assert_eq!(tile.get((DENSE_COVERAGE_THRESHOLD - 1) as u16), 20_000);
        assert_eq!(tile.get(DENSE_COVERAGE_THRESHOLD as u16), 0);
        assert!(
            tile.payload_bytes() < TILE_PIXELS * std::mem::size_of::<u16>() * 2,
            "dense dirty bitset must be smaller than a second u16 index plane",
        );
        tile.accumulate(0, 20_000);
        assert_eq!(tile.covered_pixel_count(), DENSE_COVERAGE_THRESHOLD);
        assert!(tile.get(0) > 20_000);
    }

    #[test]
    fn a_small_stroke_reports_sparse_coverage_memory() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 12.0,
            hardness: 0.8,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();
        buffer.accumulate_dab_and_preview(&mut store, 8000, 8000, &brush, 128.0, 128.0, 1.0);

        assert_eq!(buffer.tile_count(), 1);
        assert!(buffer.resident_bytes() > 0);
        assert!(
            buffer.resident_bytes() < TILE_PIXELS * std::mem::size_of::<u16>(),
            "small brush marks should use less payload than a dense 128 KiB coverage tile",
        );
        let coverage = buffer.tiles.values().next().unwrap();
        assert!(!coverage.is_dense());
        assert!(coverage.covered_pixel_count() < DENSE_COVERAGE_THRESHOLD);
    }


    #[test]
    fn transparent_paint_and_erasing_missing_tiles_allocate_no_coverage() {
        let mut store = TileStore::new();
        let mut transparent = Brush::default();
        transparent.color[3] = 0;
        let mut buffer = StrokeBuffer::default();

        buffer.accumulate_dab_and_preview(
            &mut store, 64, 64, &transparent, 20.0, 20.0, 1.0,
        );
        let mut eraser = Brush::default();
        eraser.kind = BrushKind::Eraser;
        buffer.accumulate_dab_and_preview(
            &mut store, 64, 64, &eraser, 20.0, 20.0, 1.0,
        );

        assert!(buffer.tiles.is_empty());
        assert!(store.is_empty());
    }
    #[test]
    fn resident_bytes_report_the_allocated_u16_tile_payload() {
        let mut store = TileStore::new();
        let brush = Brush::default();
        let mut buffer = StrokeBuffer::default();
        assert_eq!(buffer.resident_bytes(), 0);
        assert_eq!(buffer.tile_count(), 0);

        buffer.accumulate_dab_and_preview(&mut store, 64, 64, &brush, 20.0, 20.0, 1.0);
        assert_eq!(buffer.tile_count(), 1);
        assert!(buffer.resident_bytes() > 0);
        assert!(buffer.resident_bytes() < TILE_PIXELS * std::mem::size_of::<u16>());
    }

}
