//! High-precision per-stroke coverage accumulation.
//!
//! Each dab updates a temporary RGBA8 preview and accumulates its effective
//! coverage in sparse u16 tiles. At stroke end the preview is discarded and
//! the high-precision result is composited onto the pre-stroke document once.

use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use core_raster::geometry::{PixelRect, TileRange, clip_to_canvas};
use core_raster::{TILE_BYTES, TILE_SIZE, TileAllocation, TileCoord, TileStore};

use crate::brush::{
    Brush, BrushKind, BrushTip, MAX_BRUSH_SIZE, MAX_STYLUS_TILT_RADIANS, MIN_BRUSH_SIZE,
    StylusInput, TiltDynamics,
};
use crate::{StrokeError, StrokeTileSnapshot};

const COVERAGE_MAX: u32 = u16::MAX as u32;
const COVERAGE_ROUNDING: u64 = (COVERAGE_MAX as u64) / 2;
const TILE_PIXELS: usize = TILE_SIZE as usize * TILE_SIZE as usize;

// A tile stays sparse while only a small portion of its pixels receive coverage.
// Once the number of touched pixels crosses this threshold, random updates are cheaper
// in a dense u16 array. The dirty-index list is retained in both modes so commit never
// scans all 65,536 entries for a tiny mark.
const DENSE_COVERAGE_THRESHOLD: usize = 2048;
/// Extra per-tile colour plane reserved only by Smudge strokes.
const SMUDGE_COLOR_TILE_RESERVATION_BYTES: usize = TILE_PIXELS * std::mem::size_of::<[u8; 3]>();

/// Default per-stroke reservation budget: 64 MiB.
pub(crate) const DEFAULT_ACTIVE_STROKE_BUDGET_BYTES: usize = 64 * 1024 * 1024;

/// Conservative worst-case reservation for one touched coverage tile.
/// Includes a dense u16 plane, the compact dirty bitset and sparse-map overhead.
pub(crate) const COVERAGE_TILE_RESERVATION_BYTES: usize = TILE_PIXELS * std::mem::size_of::<u16>()
    + (TILE_PIXELS.div_ceil(64) * std::mem::size_of::<u64>())
    + 16 * 1024;

/// One preview tile may require a new RGBA8 allocation due to copy-on-write.
pub(crate) const PREVIEW_TILE_RESERVATION_BYTES: usize = TILE_BYTES;

/// Default aggregate reservation limit for active strokes across the Rust Android engine.
pub const DEFAULT_ENGINE_ACTIVE_STROKE_BUDGET_BYTES: usize = 128 * 1024 * 1024;

/// A rejected request against the engine-wide active-stroke memory budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrokeMemoryBudgetExceeded {
    pub requested_bytes: usize,
    pub budget_bytes: usize,
}

/// Shared reservation budget for temporary stroke coverage and preview bookkeeping.
///
/// This is a conservative reservation budget, not a process-RSS limit.
pub struct StrokeMemoryBudget {
    limit_bytes: usize,
    used_bytes: AtomicUsize,
}

impl StrokeMemoryBudget {
    pub fn new(limit_bytes: usize) -> Self {
        Self {
            limit_bytes,
            used_bytes: AtomicUsize::new(0),
        }
    }

    pub fn limit_bytes(&self) -> usize {
        self.limit_bytes
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes.load(Ordering::Acquire)
    }

    fn reserve(
        self: &Arc<Self>,
        bytes: usize,
    ) -> Result<StrokeMemoryReservation, StrokeMemoryBudgetExceeded> {
        let previous = self
            .used_bytes
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes)
                    .filter(|requested| *requested <= self.limit_bytes)
            });
        match previous {
            Ok(_) => Ok(StrokeMemoryReservation {
                budget: Arc::clone(self),
                bytes,
            }),
            Err(used) => Err(StrokeMemoryBudgetExceeded {
                requested_bytes: used.saturating_add(bytes),
                budget_bytes: self.limit_bytes,
            }),
        }
    }
}

struct StrokeMemoryReservation {
    budget: Arc<StrokeMemoryBudget>,
    bytes: usize,
}

impl Drop for StrokeMemoryReservation {
    fn drop(&mut self) {
        let previous = self
            .budget
            .used_bytes
            .fetch_sub(self.bytes, Ordering::AcqRel);
        debug_assert!(
            previous >= self.bytes,
            "stroke memory reservation accounting underflow"
        );
    }
}

const DIRTY_WORDS: usize = TILE_PIXELS / u64::BITS as usize;

#[derive(Clone)]
enum CoverageValues {
    Sparse(HashMap<u16, u16>),
    Dense {
        pixels: Vec<u16>,
        dirty_bits: Vec<u64>,
    },
}

impl Default for CoverageValues {
    fn default() -> Self {
        Self::Sparse(HashMap::new())
    }
}

#[derive(Clone, Default)]
struct CoverageTile {
    values: CoverageValues,
    smudge_colors: Option<Vec<[u8; 3]>>,
}

impl CoverageTile {
    #[inline]
    fn accumulate(&mut self, index: u16, sample: u16) -> Result<(), StrokeError> {
        let promote_to_dense = match &mut self.values {
            CoverageValues::Sparse(values) => match values.get_mut(&index) {
                Some(previous) => {
                    *previous = accumulate_coverage(*previous, sample);
                    false
                }
                None => {
                    values
                        .try_reserve(1)
                        .map_err(|_| StrokeError::AllocationFailed)?;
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
        if promote_to_dense {
            self.promote_to_dense()?;
        }
        Ok(())
    }

    #[inline]
    #[cfg(test)]
    fn get(&self, index: u16) -> u16 {
        match &self.values {
            CoverageValues::Sparse(values) => values.get(&index).copied().unwrap_or(0),
            CoverageValues::Dense { pixels, .. } => pixels[index as usize],
        }
    }

    #[cfg(test)]
    fn is_dense(&self) -> bool {
        matches!(&self.values, CoverageValues::Dense { .. })
    }

    #[cfg(test)]
    fn dirty_count(&self) -> usize {
        match &self.values {
            CoverageValues::Sparse(values) => values.len(),
            CoverageValues::Dense { dirty_bits, .. } => dirty_bits
                .iter()
                .map(|word| word.count_ones() as usize)
                .sum(),
        }
    }

    /// Allocated payload/capacity estimate for this tile.
    /// Sparse-map bucket/control metadata and allocator headers are excluded.
    fn allocated_bytes(&self) -> usize {
        let coverage_bytes = match &self.values {
            CoverageValues::Sparse(values) => values
                .capacity()
                .saturating_mul(std::mem::size_of::<(u16, u16)>()),
            CoverageValues::Dense { pixels, dirty_bits } => pixels
                .len()
                .saturating_mul(std::mem::size_of::<u16>())
                .saturating_add(dirty_bits.len().saturating_mul(std::mem::size_of::<u64>())),
        };
        coverage_bytes.saturating_add(self.smudge_colors.as_ref().map_or(0, |colors| {
            colors
                .capacity()
                .saturating_mul(std::mem::size_of::<[u8; 3]>())
        }))
    }

    #[inline]
    fn coverage(&self, index: u16) -> u16 {
        match &self.values {
            CoverageValues::Sparse(values) => values.get(&index).copied().unwrap_or(0),
            CoverageValues::Dense { pixels, .. } => pixels[index as usize],
        }
    }

    #[inline]
    fn has_smudge_colors(&self) -> bool {
        self.smudge_colors.is_some()
    }

    fn ensure_smudge_colors(&mut self) -> Result<(), StrokeError> {
        if self.smudge_colors.is_some() {
            return Ok(());
        }
        let mut colors = Vec::new();
        colors
            .try_reserve_exact(TILE_PIXELS)
            .map_err(|_| StrokeError::AllocationFailed)?;
        colors.resize(TILE_PIXELS, [0; 3]);
        self.smudge_colors = Some(colors);
        Ok(())
    }

    fn accumulate_smudge_color(
        &mut self,
        index: u16,
        previous_coverage: u16,
        current_coverage: u16,
        sample_coverage: u16,
        source_color: [u8; 3],
    ) {
        if current_coverage == 0 {
            return;
        }
        let Some(colors) = self.smudge_colors.as_mut() else {
            return;
        };
        let previous = previous_coverage as u64;
        let current = current_coverage as u64;
        let sample = sample_coverage as u64;
        let old_weight = previous * (COVERAGE_MAX as u64 - sample) / COVERAGE_MAX as u64;
        if old_weight == 0 {
            colors[index as usize] = source_color;
            return;
        }
        let old = colors[index as usize];
        colors[index as usize] = std::array::from_fn(|channel| {
            ((old[channel] as u64 * old_weight
                + source_color[channel] as u64 * sample
                + current / 2)
                / current)
                .min(255) as u8
        });
    }

    #[inline]
    fn smudge_color(&self, index: usize) -> Option<[u8; 3]> {
        self.smudge_colors
            .as_ref()
            .and_then(|colors| colors.get(index).copied())
    }

    fn promote_to_dense(&mut self) -> Result<(), StrokeError> {
        let CoverageValues::Sparse(sparse) = &self.values else {
            return Ok(());
        };
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(TILE_PIXELS)
            .map_err(|_| StrokeError::AllocationFailed)?;
        pixels.resize(TILE_PIXELS, 0u16);
        let mut dirty_bits = Vec::new();
        dirty_bits
            .try_reserve_exact(DIRTY_WORDS)
            .map_err(|_| StrokeError::AllocationFailed)?;
        dirty_bits.resize(DIRTY_WORDS, 0u64);
        for (&index, &coverage) in sparse {
            let index = index as usize;
            pixels[index] = coverage;
            dirty_bits[index / u64::BITS as usize] |= 1u64 << (index % u64::BITS as usize);
        }
        self.values = CoverageValues::Dense { pixels, dirty_bits };
        Ok(())
    }

    /// Visit each covered pixel once. Sparse tiles enumerate map entries; dense
    /// tiles enumerate set bits and never scan their zero-coverage cells.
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

fn map_tile_mutation_error(error: core_raster::TileStoreMutationError) -> StrokeError {
    match error {
        core_raster::TileStoreMutationError::BudgetExceeded(error) => {
            StrokeError::TileMemoryBudgetExceeded {
                requested_bytes: error.requested_bytes,
                budget_bytes: error.budget_bytes,
            }
        }
        core_raster::TileStoreMutationError::Allocation(_) => StrokeError::AllocationFailed,
        core_raster::TileStoreMutationError::InvariantViolation => {
            StrokeError::TileStoreInvariantViolation
        }
    }
}

pub(crate) struct StrokeBuffer {
    tiles: HashMap<TileCoord, CoverageTile>,
    // Original tile handles are captured only when the live RGBA8 preview first
    // writes to a tile. This replaces a full TileStore snapshot for each stroke.
    preview_before: HashMap<TileCoord, Option<Arc<TileAllocation>>>,
    budget_bytes: usize,
    reserved_bytes: usize,
    shared_budget: Option<Arc<StrokeMemoryBudget>>,
    shared_reservations: Vec<StrokeMemoryReservation>,
}

impl Default for StrokeBuffer {
    fn default() -> Self {
        Self::with_budget(DEFAULT_ACTIVE_STROKE_BUDGET_BYTES)
    }
}

impl StrokeBuffer {
    /// Creates a stroke buffer with a per-stroke reservation budget only.
    pub(crate) fn with_budget(budget_bytes: usize) -> Self {
        Self::with_budgets(budget_bytes, None)
    }

    /// Creates a stroke buffer subject to both per-stroke and engine-wide budgets.
    pub(crate) fn with_shared_budget(
        budget_bytes: usize,
        shared_budget: Arc<StrokeMemoryBudget>,
    ) -> Self {
        Self::with_budgets(budget_bytes, Some(shared_budget))
    }

    fn with_budgets(budget_bytes: usize, shared_budget: Option<Arc<StrokeMemoryBudget>>) -> Self {
        Self {
            tiles: HashMap::new(),
            preview_before: HashMap::new(),
            budget_bytes,
            reserved_bytes: 0,
            shared_budget,
            shared_reservations: Vec::new(),
        }
    }

    /// Returns the conservative reservation already committed by this stroke.
    #[cfg(test)]
    pub(crate) fn reserved_bytes(&self) -> usize {
        self.reserved_bytes
    }

    /// Reserves the worst-case memory for one not-yet-reserved tile.
    ///
    /// This helper borrows only the accounting field, not the whole StrokeBuffer,
    /// so the raster loop can keep a mutable coverage-tile reference alive without
    /// violating Rust's aliasing rules.
    #[inline]
    fn reserve_bytes(
        reserved_bytes: &mut usize,
        budget_bytes: usize,
        shared_budget: Option<&Arc<StrokeMemoryBudget>>,
        shared_reservations: &mut Vec<StrokeMemoryReservation>,
        bytes: usize,
    ) -> Result<(), StrokeError> {
        let requested_bytes = (*reserved_bytes).saturating_add(bytes);
        if requested_bytes > budget_bytes {
            return Err(StrokeError::MemoryBudgetExceeded {
                requested_bytes,
                budget_bytes,
            });
        }

        // Acquire the aggregate lease before mutating the local counter. On rejection,
        // the caller can roll back the complete live preview without partial accounting.
        let reservation = shared_budget
            .map(|budget| {
                budget
                    .reserve(bytes)
                    .map_err(|error| StrokeError::EngineMemoryBudgetExceeded {
                        requested_bytes: error.requested_bytes,
                        budget_bytes: error.budget_bytes,
                    })
            })
            .transpose()?;

        if let Some(reservation) = reservation {
            shared_reservations
                .try_reserve(1)
                .map_err(|_| StrokeError::AllocationFailed)?;
            shared_reservations.push(reservation);
        }
        *reserved_bytes = requested_bytes;
        Ok(())
    }

    #[inline]
    fn reserve_tile_bytes(
        reserved_bytes: &mut usize,
        budget_bytes: usize,
        shared_budget: Option<&Arc<StrokeMemoryBudget>>,
        shared_reservations: &mut Vec<StrokeMemoryReservation>,
    ) -> Result<(), StrokeError> {
        let tile_reservation =
            COVERAGE_TILE_RESERVATION_BYTES.saturating_add(PREVIEW_TILE_RESERVATION_BYTES);
        Self::reserve_bytes(
            reserved_bytes,
            budget_bytes,
            shared_budget,
            shared_reservations,
            tile_reservation,
        )
    }

    /// Capacity-based payload estimate for all coverage tiles.
    /// Outer/inner hash-table control bytes and allocator metadata are excluded.
    pub(crate) fn resident_bytes(&self) -> usize {
        let tile_slots = self
            .tiles
            .capacity()
            .saturating_mul(std::mem::size_of::<(TileCoord, CoverageTile)>());
        let coverage_bytes = self
            .tiles
            .values()
            .map(CoverageTile::allocated_bytes)
            .fold(tile_slots, usize::saturating_add);
        let snapshot_slots = self
            .preview_before
            .capacity()
            .saturating_mul(std::mem::size_of::<(TileCoord, Option<Arc<TileAllocation>>)>());
        let reservation_slots = self
            .shared_reservations
            .capacity()
            .saturating_mul(std::mem::size_of::<StrokeMemoryReservation>());
        coverage_bytes
            .saturating_add(snapshot_slots)
            .saturating_add(reservation_slots)
    }

    /// Number of tiles whose pre-preview values are retained.
    pub(crate) fn snapshot_tile_count(&self) -> usize {
        self.preview_before.len()
    }

    /// Additional tile payload retained by active preview snapshots.
    pub(crate) fn snapshot_bytes_against(&self, current: &TileStore) -> usize {
        self.preview_before
            .iter()
            .filter(|(coord, before)| {
                let Some(before) = before.as_ref() else {
                    return false;
                };
                !current
                    .shared_tile(**coord)
                    .is_some_and(|now| Arc::ptr_eq(before, now))
            })
            .count()
            .saturating_mul(TILE_BYTES)
    }

    /// Restores only tiles mutated by the live preview. Untouched document tiles
    /// are never enumerated or cloned.
    pub(crate) fn cancel(self, store: &mut TileStore) {
        for (coord, before) in self.preview_before {
            match before {
                Some(tile) => {
                    store.insert(coord, tile);
                }
                None => {
                    store.remove(coord);
                }
            }
        }
    }

    pub(crate) fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)] // The dab hot path receives explicit geometry and brush inputs to avoid temporary allocations.
    pub(crate) fn accumulate_dab_and_preview(
        &mut self,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        cx: f32,
        cy: f32,
        pressure: f32,
    ) -> Result<(), StrokeError> {
        self.accumulate_dab_and_preview_with_stylus_input(
            store,
            canvas_w,
            canvas_h,
            brush,
            cx,
            cy,
            pressure,
            StylusInput::default(),
        )
    }

    #[allow(clippy::too_many_arguments)] // Keep stylus axes explicit without allocating a temporary input bundle.
    pub(crate) fn accumulate_dab_and_preview_with_stylus_input(
        &mut self,
        store: &mut TileStore,
        canvas_w: u32,
        canvas_h: u32,
        brush: &Brush,
        cx: f32,
        cy: f32,
        pressure: f32,
        stylus_input: StylusInput,
    ) -> Result<(), StrokeError> {
        if !cx.is_finite()
            || !cy.is_finite()
            || !pressure.is_finite()
            || !brush.size.is_finite()
            || !brush.hardness.is_finite()
            || !brush.opacity.is_finite()
            || !brush.flow.is_finite()
            || !brush.angle_degrees.is_finite()
            || !brush.tilt_dynamics.is_valid()
        {
            return Ok(());
        }

        let pressure = brush.pressure_curve.apply(pressure).clamp(0.01, 1.0);
        let stylus_input = stylus_input.sanitized();
        let tilt_dynamics_valid = brush.tilt_dynamics.is_valid();
        let tilt_strength = if brush.tilt_dynamics.enabled && tilt_dynamics_valid {
            (stylus_input.tilt_radians / MAX_STYLUS_TILT_RADIANS).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let use_stylus_ellipse = tilt_strength > f32::EPSILON;
        let stylus_minor_axis_ratio = if use_stylus_ellipse {
            1.0 - tilt_strength * (1.0 - brush.tilt_dynamics.minimum_minor_axis_ratio)
        } else {
            1.0
        };
        let (orientation_sin, orientation_cos) = stylus_input.orientation_radians.sin_cos();
        // Android orientation 0 points up; +PI/2 points right in screen coordinates.
        let stylus_axis = (orientation_sin, -orientation_cos);
        let stylus_normal = (orientation_cos, orientation_sin);
        // Brush is a public core type, so callers outside the Android UI can
        // provide arbitrary finite sizes. Keep raster geometry inside the same
        // range enforced by EditorRuntime before converting it to integer bounds.
        let brush_size = brush.size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
        let radius = (brush_size * 0.5 * pressure).max(0.5);
        let radius_ceil = radius.ceil() as u32;
        let rect = PixelRect {
            // Float-to-int casts saturate, but subtracting the one-pixel margin
            // from i32::MIN would still overflow in debug builds.
            x: ((cx - radius).floor() as i32).saturating_sub(1),
            y: ((cy - radius).floor() as i32).saturating_sub(1),
            width: radius_ceil.saturating_mul(2).saturating_add(2),
            height: radius_ceil.saturating_mul(2).saturating_add(2),
        };
        let Some(clip) = clip_to_canvas(rect, canvas_w, canvas_h) else {
            return Ok(());
        };

        let alpha_base = (brush.flow * brush.opacity * pressure).clamp(0.0, 1.0);
        if alpha_base <= 0.0 {
            return Ok(());
        }

        let erase = matches!(brush.kind, BrushKind::Eraser);
        let source = if erase {
            None
        } else {
            let colour = if brush.tip == BrushTip::Smudge {
                let sample_x = cx.floor().clamp(0.0, canvas_w.saturating_sub(1) as f32) as u32;
                let sample_y = cy.floor().clamp(0.0, canvas_h.saturating_sub(1) as f32) as u32;
                store.pixel(sample_x, sample_y)
            } else {
                core_raster::premultiply(brush.color)
            };
            if colour[3] == 0 {
                return Ok(());
            }
            Some(colour)
        };
        let smudge_source_color = source
            .filter(|_| brush.tip == BrushTip::Smudge)
            .map(|colour| {
                let alpha = colour[3] as u32;
                let unpremultiply =
                    |channel: u8| ((channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
                [
                    unpremultiply(colour[0]),
                    unpremultiply(colour[1]),
                    unpremultiply(colour[2]),
                ]
            });

        let radius_squared = radius * radius;
        let hardness = brush.hardness.clamp(0.0, 1.0);
        let stylus_input = stylus_input.sanitized();
        let tilt_settings = if brush.tilt_dynamics.is_valid() {
            brush.tilt_dynamics
        } else {
            TiltDynamics::default()
        };
        let tilt_enabled = tilt_settings.enabled && stylus_input.tilt_radians > f32::EPSILON;
        let tilt_amount = if tilt_enabled {
            (stylus_input.tilt_radians / MAX_STYLUS_TILT_RADIANS).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tilt_minor_ratio = 1.0 - (1.0 - tilt_settings.minimum_minor_axis_ratio) * tilt_amount;
        let use_ellipse = tilt_enabled || brush.tip == BrushTip::Chisel;
        let shape_angle = if tilt_enabled {
            // Android orientation is 0=up and +PI/2=right; convert to
            // the renderer's 0=right, positive-clockwise screen coordinates.
            stylus_input.orientation_radians - std::f32::consts::FRAC_PI_2
        } else if brush.tip == BrushTip::Chisel && brush.angle_degrees.is_finite() {
            brush.angle_degrees.to_radians()
        } else {
            0.0
        };
        let (angle_sin, angle_cos) = shape_angle.sin_cos();
        let minor_radius = if tilt_enabled {
            radius * tilt_minor_ratio
        } else if brush.tip == BrushTip::Chisel {
            (radius * 0.28).max(0.5)
        } else {
            radius
        };
        let Some(tile_range) = TileRange::covering(clip) else {
            return Ok(());
        };

        let clip_end_x = clip.x + clip.width;
        let clip_end_y = clip.y + clip.height;
        // Smudge uses the sampled canvas alpha; other tips use brush colour alpha.
        let source_alpha = if erase {
            1.0
        } else {
            source.map_or(0.0, |colour| colour[3] as f32 / 255.0)
        };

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

                // A tile is charged once, even if a dab first produces preview-only
                // coverage that rounds to zero in the high-precision buffer.
                let mut tile_reserved =
                    self.tiles.contains_key(&coord) || self.preview_before.contains_key(&coord);
                let mut smudge_colors_ready = self
                    .tiles
                    .get(&coord)
                    .is_some_and(CoverageTile::has_smudge_colors);
                let mut coverage_tile: Option<&mut CoverageTile> = None;
                let mut preview_pixels: Option<&mut [u8]> = None;

                for py in y0..y1 {
                    for px in x0..x1 {
                        let dx = px as f32 - cx;
                        let dy = py as f32 - cy;
                        let distance_squared = dx * dx + dy * dy;
                        let normalized_distance = if use_ellipse {
                            let rotated_x = dx * angle_cos + dy * angle_sin;
                            let rotated_y = -dx * angle_sin + dy * angle_cos;
                            let ellipse = rotated_x * rotated_x / radius_squared
                                + rotated_y * rotated_y / (minor_radius * minor_radius);
                            if ellipse > 1.0 {
                                continue;
                            }
                            ellipse.sqrt()
                        } else {
                            if distance_squared > radius_squared {
                                continue;
                            }
                            distance_squared.sqrt() / radius
                        };

                        // Grain is anchored to document pixels, not dab timing, so
                        // replay and live preview remain deterministic.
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
                                let marker_hardness = hardness.max(0.72);
                                if normalized_distance <= marker_hardness {
                                    1.0
                                } else {
                                    (1.0 - normalized_distance) / (1.0 - marker_hardness + 1e-6)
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
                        let edge_alpha = edge_alpha.clamp(0.0, 1.0);
                        if edge_alpha <= 0.0 {
                            continue;
                        }

                        let index = ((py - origin_y) as usize * TILE_SIZE as usize)
                            + (px - origin_x) as usize;
                        let sample = (edge_alpha * alpha_base * source_alpha).clamp(0.0, 1.0);
                        let sample_u16 = (sample * COVERAGE_MAX as f32).round() as u16;

                        // Preview coverage is calculated before acquiring either
                        // mutable tile reference, so a failed reservation cannot
                        // leave half-mutated pixel state behind.
                        let preview_coverage =
                            (edge_alpha * alpha_base * 255.0).round().clamp(0.0, 255.0) as u8;
                        if !tile_reserved && (sample_u16 > 0 || preview_coverage > 0) {
                            Self::reserve_tile_bytes(
                                &mut self.reserved_bytes,
                                self.budget_bytes,
                                self.shared_budget.as_ref(),
                                &mut self.shared_reservations,
                            )?;
                            tile_reserved = true;
                        }

                        if sample_u16 > 0 {
                            if brush.tip == BrushTip::Smudge && !erase && !smudge_colors_ready {
                                Self::reserve_bytes(
                                    &mut self.reserved_bytes,
                                    self.budget_bytes,
                                    self.shared_budget.as_ref(),
                                    &mut self.shared_reservations,
                                    SMUDGE_COLOR_TILE_RESERVATION_BYTES,
                                )?;
                                if coverage_tile.is_none() {
                                    if !self.tiles.contains_key(&coord) {
                                        self.tiles
                                            .try_reserve(1)
                                            .map_err(|_| StrokeError::AllocationFailed)?;
                                    }
                                    coverage_tile = Some(self.tiles.entry(coord).or_default());
                                }
                                coverage_tile
                                    .as_deref_mut()
                                    .ok_or(StrokeError::TileStoreInvariantViolation)?
                                    .ensure_smudge_colors()?;
                                smudge_colors_ready = true;
                            }
                            if coverage_tile.is_none() {
                                if !self.tiles.contains_key(&coord) {
                                    self.tiles
                                        .try_reserve(1)
                                        .map_err(|_| StrokeError::AllocationFailed)?;
                                }
                                coverage_tile = Some(self.tiles.entry(coord).or_default());
                            }
                            let tile = coverage_tile
                                .as_deref_mut()
                                .ok_or(StrokeError::TileStoreInvariantViolation)?;
                            let previous_coverage = tile.coverage(index as u16);
                            tile.accumulate(index as u16, sample_u16)?;
                            let current_coverage = tile.coverage(index as u16);
                            if let Some(source_color) = smudge_source_color {
                                tile.accumulate_smudge_color(
                                    index as u16,
                                    previous_coverage,
                                    current_coverage,
                                    sample_u16,
                                    source_color,
                                );
                            }
                        }

                        // Keep the live preview responsive using the existing
                        // RGBA8 dab blend. The u16 result replaces this preview
                        // when the stroke is committed.
                        if preview_coverage == 0 {
                            continue;
                        }

                        if preview_pixels.is_none() {
                            if !self.preview_before.contains_key(&coord) {
                                self.preview_before
                                    .try_reserve(1)
                                    .map_err(|_| StrokeError::AllocationFailed)?;
                            }
                            self.preview_before
                                .entry(coord)
                                .or_insert_with(|| store.shared_tile(coord).cloned());
                            preview_pixels = Some(
                                store
                                    .try_tile_mut(coord)
                                    .map_err(map_tile_mutation_error)?
                                    .as_bytes_mut(),
                            );
                        }
                        let pixels = preview_pixels
                            .as_deref_mut()
                            .ok_or(StrokeError::TileStoreInvariantViolation)?;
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
                                .clamp(0.0, 255.0)
                                as u8;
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
                            let source = source.ok_or(StrokeError::TileStoreInvariantViolation)?;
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
        Ok(())
    }

    /// Applies u16 coverage to the pre-stroke pixels.
    ///
    /// Every tile that can be changed is first made uniquely mutable through
    /// TileStore's shared budget. If any reservation fails, the complete live
    /// preview is rolled back before the error escapes.
    pub(crate) fn commit(
        mut self,
        store: &mut TileStore,
        brush: &Brush,
    ) -> Result<Vec<StrokeTileSnapshot>, StrokeError> {
        let erase = matches!(brush.kind, BrushKind::Eraser);

        // Build every temporary list and reserve the output before touching
        // the document. Allocation failure rolls the live preview back.
        let mut tile_coords = Vec::new();
        if tile_coords.try_reserve_exact(self.tiles.len()).is_err() {
            self.cancel(store);
            return Err(StrokeError::AllocationFailed);
        }
        tile_coords.extend(self.tiles.keys().copied());

        let missing_snapshots = tile_coords
            .iter()
            .filter(|coord| !self.preview_before.contains_key(coord))
            .count();
        if self.preview_before.try_reserve(missing_snapshots).is_err() {
            self.cancel(store);
            return Err(StrokeError::AllocationFailed);
        }
        for coord in tile_coords.iter().copied() {
            self.preview_before
                .entry(coord)
                .or_insert_with(|| store.shared_tile(coord).cloned());
        }

        let mut preview_only = Vec::new();
        if preview_only
            .try_reserve_exact(self.preview_before.len())
            .is_err()
        {
            self.cancel(store);
            return Err(StrokeError::AllocationFailed);
        }
        preview_only.extend(
            self.preview_before
                .keys()
                .copied()
                .filter(|coord| !self.tiles.contains_key(coord)),
        );

        let mut preview_coords = Vec::new();
        if preview_coords
            .try_reserve_exact(self.preview_before.len())
            .is_err()
        {
            self.cancel(store);
            return Err(StrokeError::AllocationFailed);
        }

        let mut committed = Vec::new();
        if committed.try_reserve_exact(self.tiles.len()).is_err() {
            self.cancel(store);
            return Err(StrokeError::AllocationFailed);
        }

        // Preflight all committed tiles before changing any pixel. COW clones
        // count as new unique allocations; a failure restores all earlier clones.
        for coord in tile_coords.iter().copied() {
            if erase && !store.contains(coord) {
                continue;
            }
            if let Err(error) = store.try_tile_mut(coord) {
                self.cancel(store);
                return Err(map_tile_mutation_error(error));
            }
        }

        // Drop preview-only mutations first. Restoring the original Arc releases
        // the temporary preview allocation and its tile-budget reservation.
        for coord in preview_only {
            match self.preview_before.remove(&coord).flatten() {
                Some(tile) => {
                    store.insert(coord, tile);
                }
                None => {
                    store.remove(coord);
                }
            }
        }

        // Restore pre-stroke pixels through the fallible API. Keep the snapshots
        // available until the complete commit succeeds so any later failure can
        // roll back every tile, including tiles already processed in this loop.
        preview_coords.extend(self.preview_before.keys().copied());
        for coord in preview_coords {
            let before = self.preview_before.get(&coord).cloned().unwrap_or(None);
            let pixels = match store.try_tile_mut(coord) {
                Ok(tile) => tile.as_bytes_mut(),
                Err(error) => {
                    self.cancel(store);
                    return Err(map_tile_mutation_error(error));
                }
            };
            match before {
                Some(snapshot) => pixels.copy_from_slice(snapshot.as_bytes()),
                None => pixels.fill(0),
            }
        }

        // Keep the original snapshots in self until all pixels are committed.
        // This lets cancel() restore the complete pre-stroke document if an
        // invariant unexpectedly fails after preflight.
        let tiles = std::mem::take(&mut self.tiles);
        for (coord, coverage) in tiles {
            if erase && !store.contains(coord) {
                continue;
            }

            let before = self.preview_before.get(&coord).cloned().unwrap_or(None);
            let pixels = match store.try_tile_mut(coord) {
                Ok(tile) => tile.as_bytes_mut(),
                Err(error) => {
                    self.cancel(store);
                    return Err(map_tile_mutation_error(error));
                }
            };
            coverage.for_each_nonzero(|index, coverage_value| {
                let offset = index * 4;
                let destination = [
                    pixels[offset],
                    pixels[offset + 1],
                    pixels[offset + 2],
                    pixels[offset + 3],
                ];
                let factor = coverage_value as f32 / COVERAGE_MAX as f32;
                let inverse = 1.0 - factor;

                let output = if erase {
                    [
                        (destination[0] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                        (destination[1] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                        (destination[2] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                        (destination[3] as f32 * inverse).round().clamp(0.0, 255.0) as u8,
                    ]
                } else {
                    let source_color = if brush.tip == BrushTip::Smudge {
                        coverage.smudge_color(index).unwrap_or([
                            brush.color[0],
                            brush.color[1],
                            brush.color[2],
                        ])
                    } else {
                        [brush.color[0], brush.color[1], brush.color[2]]
                    };
                    [
                        (source_color[0] as f32 * factor + destination[0] as f32 * inverse)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (source_color[1] as f32 * factor + destination[1] as f32 * inverse)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (source_color[2] as f32 * factor + destination[2] as f32 * inverse)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (factor * 255.0 + destination[3] as f32 * inverse)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                    ]
                };

                pixels[offset..offset + 4].copy_from_slice(&output);
            });

            committed.push(StrokeTileSnapshot { coord, before });
        }

        committed.sort_unstable_by_key(|snapshot| (snapshot.coord.y, snapshot.coord.x));
        Ok(committed)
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
            buffer
                .accumulate_dab_and_preview(&mut store, 64, 64, &brush, 20.0, 20.0, 1.0)
                .unwrap();
        }

        assert_eq!(store.pixel(20, 20)[3], 0);
        assert_eq!(buffer.tile_count(), 1);
        assert!(buffer.resident_bytes() > 0);
        assert!(
            buffer.resident_bytes() < TILE_PIXELS * std::mem::size_of::<u16>(),
            "a one-pixel mark should remain below a dense 128 KiB u16 tile",
        );

        store = TileStore::new();
        let _committed_tiles = buffer.commit(&mut store, &brush);

        let alpha = store.pixel(20, 20)[3];
        assert!(
            (80..=90).contains(&alpha),
            "expected accumulated alpha near 85, got {alpha}"
        );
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
            buffer
                .accumulate_dab_and_preview(&mut store, 64, 64, &brush, 20.0, 20.0, 1.0)
                .unwrap();
        }
        assert_eq!(store.pixel(20, 20), [128, 0, 0, 128]);

        store = before.clone();
        let _snapshots = buffer.commit(&mut store, &brush);
        let pixel = store.pixel(20, 20);
        assert!(
            (84..=87).contains(&pixel[3]),
            "unexpected high-precision erase result: {pixel:?}"
        );
        assert!(pixel[0] <= pixel[3]);
        assert_eq!(pixel[1], 0);
        assert_eq!(pixel[2], 0);
    }

    #[test]
    fn transparent_paint_and_erasing_missing_tiles_allocate_no_coverage() {
        let mut store = TileStore::new();
        let mut transparent = Brush::default();
        transparent.color[3] = 0;
        let mut buffer = StrokeBuffer::default();

        buffer
            .accumulate_dab_and_preview(&mut store, 64, 64, &transparent, 20.0, 20.0, 1.0)
            .unwrap();
        let eraser = Brush {
            kind: BrushKind::Eraser,
            ..Brush::default()
        };
        buffer
            .accumulate_dab_and_preview(&mut store, 64, 64, &eraser, 20.0, 20.0, 1.0)
            .unwrap();

        assert!(buffer.tiles.is_empty());
        assert!(store.is_empty());
    }

    fn render_tip_preview(tip: BrushTip) -> TileStore {
        let mut store = TileStore::new();
        if tip == BrushTip::Smudge {
            store.set_pixel(32, 32, [128, 0, 0, 128]);
        }
        let brush = Brush {
            tip,
            size: 20.0,
            hardness: 0.75,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview(&mut store, 64, 64, &brush, 32.0, 32.0, 1.0)
            .expect("procedural tip should render");
        store
    }

    #[test]
    fn every_procedural_tip_is_used_by_the_high_precision_stroke_buffer() {
        let tips = [
            BrushTip::Round,
            BrushTip::Chisel,
            BrushTip::Pencil,
            BrushTip::Airbrush,
            BrushTip::Watercolor,
            BrushTip::Spray,
            BrushTip::DryBrush,
            BrushTip::Marker,
        ];

        for tip in tips {
            let first = render_tip_preview(tip);
            let second = render_tip_preview(tip);
            let first_center = first.pixel(32, 32);
            assert!(
                first_center[3] > 0,
                "{tip:?} should produce visible coverage at the dab center"
            );
            assert_eq!(
                first_center,
                second.pixel(32, 32),
                "{tip:?} must be deterministic for identical canvas input"
            );
        }
    }

    #[test]
    fn chisel_tip_uses_its_rotated_elliptical_footprint_in_strokes() {
        let mut store = TileStore::new();
        let brush = Brush {
            tip: BrushTip::Chisel,
            angle_degrees: 0.0,
            size: 20.0,
            hardness: 1.0,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview(&mut store, 64, 64, &brush, 32.0, 32.0, 1.0)
            .expect("chisel dab should render");

        assert!(store.pixel(41, 32)[3] > 0, "major axis should be covered");
        assert_eq!(store.pixel(32, 37)[3], 0, "minor axis should stay narrow");
    }

    fn render_tilted_round_dab(tilt_radians: f32, orientation_radians: f32) -> TileStore {
        let mut store = TileStore::new();
        let brush = Brush {
            tip: BrushTip::Round,
            size: 20.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            tilt_dynamics: crate::brush::TiltDynamics {
                enabled: true,
                minimum_minor_axis_ratio: 0.35,
            },
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview_with_stylus_input(
                &mut store,
                64,
                64,
                &brush,
                32.0,
                32.0,
                1.0,
                StylusInput {
                    tilt_radians,
                    orientation_radians,
                },
            )
            .expect("tilt-aware dab should render");
        store
    }

    #[test]
    fn stylus_tilt_narrows_dab_footprint_along_minor_axis() {
        let upright = render_tilted_round_dab(0.0, 0.0);
        let tilted_up = render_tilted_round_dab(MAX_STYLUS_TILT_RADIANS, 0.0);

        assert!(
            upright.pixel(40, 32)[3] > 0,
            "upright sample stays circular"
        );
        assert!(
            upright.pixel(32, 40)[3] > 0,
            "upright sample stays circular"
        );
        assert_eq!(
            tilted_up.pixel(40, 32)[3],
            0,
            "tilt toward screen-up narrows the horizontal minor axis"
        );
        assert!(
            tilted_up.pixel(32, 40)[3] > 0,
            "the major axis follows the stylus inclination"
        );
    }

    #[test]
    fn stylus_orientation_rotates_the_tilted_footprint() {
        let tilted_up = render_tilted_round_dab(MAX_STYLUS_TILT_RADIANS, 0.0);
        let tilted_right =
            render_tilted_round_dab(MAX_STYLUS_TILT_RADIANS, std::f32::consts::FRAC_PI_2);

        assert!(tilted_up.pixel(32, 40)[3] > 0);
        assert_eq!(tilted_up.pixel(40, 32)[3], 0);
        assert!(tilted_right.pixel(40, 32)[3] > 0);
        assert_eq!(tilted_right.pixel(32, 40)[3], 0);
    }

    #[test]
    fn smudge_tip_commits_sampled_canvas_colour_instead_of_brush_colour() {
        let mut store = TileStore::new();
        store.set_pixel(32, 32, [128, 0, 0, 128]);
        store.set_pixel(33, 32, [0, 128, 0, 128]);
        let brush = Brush {
            tip: BrushTip::Smudge,
            color: [0, 0, 255, 255],
            size: 4.0,
            hardness: 1.0,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview(&mut store, 64, 64, &brush, 32.0, 32.0, 1.0)
            .expect("smudge dab should render");
        assert!(buffer.resident_bytes() >= SMUDGE_COLOR_TILE_RESERVATION_BYTES);
        buffer
            .commit(&mut store, &brush)
            .expect("smudge colour should commit");

        let target = store.pixel(33, 32);
        assert!(target[0] > 0, "target should receive sampled red");
        assert_eq!(target[2], 0, "configured blue must not replace sampled red");
    }

    #[test]
    fn smudge_color_plane_reservation_failure_does_not_mutate_the_canvas() {
        let mut store = TileStore::new();
        store.set_pixel(32, 32, [128, 0, 0, 128]);
        let before = store.pixel(32, 32);
        let brush = Brush {
            tip: BrushTip::Smudge,
            size: 4.0,
            ..Brush::default()
        };
        let base_reservation = COVERAGE_TILE_RESERVATION_BYTES + PREVIEW_TILE_RESERVATION_BYTES;
        let mut buffer =
            StrokeBuffer::with_budget(base_reservation + SMUDGE_COLOR_TILE_RESERVATION_BYTES - 1);

        let result = buffer.accumulate_dab_and_preview(&mut store, 64, 64, &brush, 32.0, 32.0, 1.0);
        assert!(matches!(
            result,
            Err(StrokeError::MemoryBudgetExceeded { .. })
        ));
        buffer.cancel(&mut store);
        assert_eq!(store.pixel(32, 32), before);
    }

    #[test]
    fn enabled_stylus_tilt_uses_orientation_and_narrows_the_minor_axis() {
        let mut store = TileStore::new();
        let brush = Brush {
            tip: BrushTip::Round,
            size: 20.0,
            hardness: 1.0,
            tilt_dynamics: TiltDynamics {
                enabled: true,
                minimum_minor_axis_ratio: 0.2,
            },
            ..Brush::default()
        };
        let stylus = StylusInput {
            tilt_radians: MAX_STYLUS_TILT_RADIANS,
            orientation_radians: std::f32::consts::FRAC_PI_2,
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview_with_stylus_input(
                &mut store, 64, 64, &brush, 32.0, 32.0, 1.0, stylus,
            )
            .expect("tilt-shaped dab should render");

        assert!(
            store.pixel(41, 32)[3] > 0,
            "stylus orientation points right"
        );
        assert_eq!(store.pixel(32, 37)[3], 0, "minor axis should be narrow");
    }

    #[test]
    fn disabled_stylus_tilt_preserves_the_selected_round_footprint() {
        let mut store = TileStore::new();
        let brush = Brush {
            tip: BrushTip::Round,
            size: 20.0,
            hardness: 1.0,
            ..Brush::default()
        };
        let stylus = StylusInput {
            tilt_radians: MAX_STYLUS_TILT_RADIANS,
            orientation_radians: std::f32::consts::FRAC_PI_2,
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview_with_stylus_input(
                &mut store, 64, 64, &brush, 32.0, 32.0, 1.0, stylus,
            )
            .expect("default round dab should render");

        assert!(store.pixel(41, 32)[3] > 0);
        assert!(store.pixel(32, 37)[3] > 0);
    }

    #[test]
    fn spray_tip_uses_stable_canvas_anchored_sparse_particles() {
        let first = render_tip_preview(BrushTip::Spray);
        let second = render_tip_preview(BrushTip::Spray);
        assert!(first.pixel(32, 32)[3] > 0);
        assert_eq!(
            first.pixel(35, 32)[3],
            0,
            "the deterministic grain should leave a hole"
        );
        for y in 22..=42 {
            for x in 22..=42 {
                assert_eq!(
                    first.pixel(x, y),
                    second.pixel(x, y),
                    "spray output changed at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn smudge_source_colours_are_averaged_by_added_coverage() {
        let mut tile = CoverageTile::default();
        tile.ensure_smudge_colors().unwrap();

        let previous = tile.coverage(7);
        tile.accumulate(7, 1_000).unwrap();
        let current = tile.coverage(7);
        tile.accumulate_smudge_color(7, previous, current, 1_000, [255, 0, 0]);

        let previous = current;
        tile.accumulate(7, 1_000).unwrap();
        let current = tile.coverage(7);
        tile.accumulate_smudge_color(7, previous, current, 1_000, [0, 0, 255]);

        let colour = tile.smudge_color(7).unwrap();
        assert!((120..=135).contains(&colour[0]));
        assert_eq!(colour[1], 0);
        assert!((120..=135).contains(&colour[2]));
    }

    #[test]
    fn sparse_coverage_tiles_store_only_touched_pixels() {
        let mut tile = CoverageTile::default();
        for index in [0u16, 255, 256, 4095, 65_535] {
            tile.accumulate(index, 12_345).unwrap();
        }

        assert!(!tile.is_dense());
        assert_eq!(tile.dirty_count(), 5);
        assert!(tile.allocated_bytes() < TILE_PIXELS * std::mem::size_of::<u16>());
        assert_eq!(tile.get(255), 12_345);
        assert_eq!(tile.get(254), 0);

        // Updating an existing pixel must not duplicate its dirty index.
        tile.accumulate(255, 12_345).unwrap();
        assert_eq!(tile.dirty_count(), 5);
        assert!(tile.get(255) > 12_345);
    }

    #[test]
    fn dense_coverage_promotion_preserves_values_and_dirty_indices() {
        let mut tile = CoverageTile::default();
        for index in 0..DENSE_COVERAGE_THRESHOLD {
            tile.accumulate(index as u16, 20_000).unwrap();
        }
        assert!(tile.is_dense());
        assert_eq!(tile.dirty_count(), DENSE_COVERAGE_THRESHOLD);
        assert_eq!(tile.get(0), 20_000);
        assert_eq!(tile.get((DENSE_COVERAGE_THRESHOLD - 1) as u16), 20_000);
        assert_eq!(tile.get(DENSE_COVERAGE_THRESHOLD as u16), 0);

        // Dense commits still visit only the pixels recorded in the dirty list.
        tile.accumulate(0, 20_000).unwrap();
        assert_eq!(tile.dirty_count(), DENSE_COVERAGE_THRESHOLD);
        assert!(tile.get(0) > 20_000);
    }

    #[test]
    fn dense_coverage_uses_compact_dirty_bitset_and_preserves_values() {
        let mut tile = CoverageTile::default();
        for index in 0..DENSE_COVERAGE_THRESHOLD {
            tile.accumulate(index as u16, 20_000).unwrap();
        }

        assert!(tile.is_dense());
        assert_eq!(tile.dirty_count(), DENSE_COVERAGE_THRESHOLD);
        assert_eq!(tile.get(0), 20_000);
        assert_eq!(tile.get((DENSE_COVERAGE_THRESHOLD - 1) as u16), 20_000);
        assert_eq!(tile.get(DENSE_COVERAGE_THRESHOLD as u16), 0);
        assert!(
            tile.allocated_bytes() < TILE_PIXELS * std::mem::size_of::<u16>() * 2,
            "dense dirty bitset should be far smaller than a second u16 index plane",
        );

        tile.accumulate(0, 20_000).unwrap();
        assert_eq!(tile.dirty_count(), DENSE_COVERAGE_THRESHOLD);
        assert!(tile.get(0) > 20_000);
    }

    #[test]
    fn small_stroke_coverage_stays_sparse_until_a_tile_is_actually_dense() {
        let mut store = TileStore::new();
        let brush = Brush {
            size: 12.0,
            hardness: 0.8,
            ..Brush::default()
        };
        let mut buffer = StrokeBuffer::default();
        buffer
            .accumulate_dab_and_preview(&mut store, 8000, 8000, &brush, 128.0, 128.0, 1.0)
            .unwrap();

        assert_eq!(buffer.tiles.len(), 1);
        let coverage = buffer.tiles.values().next().unwrap();
        assert!(!coverage.is_dense());
        assert!(coverage.dirty_count() < DENSE_COVERAGE_THRESHOLD);
        assert!(
            coverage.allocated_bytes() < TILE_PIXELS * std::mem::size_of::<u16>(),
            "small brush marks should not allocate a dense 128 KiB coverage tile",
        );
    }

    #[test]
    fn sparse_and_dense_coverage_representations_commit_identical_pixels() {
        let brush = Brush {
            size: 100.0,
            hardness: 0.5,
            opacity: 0.73,
            flow: 0.82,
            color: [130, 70, 220, 190],
            ..Brush::default()
        };

        let mut sparse_tile = CoverageTile::default();
        for index in 0..512u16 {
            sparse_tile.accumulate(index, 30_000).unwrap();
        }
        assert!(!sparse_tile.is_dense());

        let mut dense_tile = sparse_tile.clone();
        dense_tile.promote_to_dense().unwrap();
        assert!(dense_tile.is_dense());

        let coord = TileCoord::new(0, 0);
        let mut sparse_buffer = StrokeBuffer::default();
        let mut dense_buffer = StrokeBuffer::default();
        sparse_buffer.tiles.insert(coord, sparse_tile);
        dense_buffer.tiles.insert(coord, dense_tile);

        let mut sparse_store = TileStore::new();
        let mut dense_store = TileStore::new();
        for y in 0..32 {
            for x in 0..32 {
                let colour = [((x * 7) % 255) as u8, ((y * 9) % 255) as u8, 80, 200];
                let pixel = core_raster::premultiply(colour);
                sparse_store.set_pixel(x, y, pixel);
                dense_store.set_pixel(x, y, pixel);
            }
        }

        let _sparse_committed = sparse_buffer.commit(&mut sparse_store, &brush);
        let _dense_committed = dense_buffer.commit(&mut dense_store, &brush);

        for y in 0..256 {
            for x in 0..256 {
                assert_eq!(
                    sparse_store.pixel(x, y),
                    dense_store.pixel(x, y),
                    "sparse and dense coverage representations differ at ({x},{y})",
                );
            }
        }
    }

    #[test]
    fn stroke_buffer_memory_accounting_reports_sparse_and_dense_payloads() {
        let mut sparse_buffer = StrokeBuffer::default();
        let mut sparse_tile = CoverageTile::default();
        for index in 0..128u16 {
            sparse_tile.accumulate(index, 10_000).unwrap();
        }
        assert!(!sparse_tile.is_dense());
        sparse_buffer
            .tiles
            .insert(TileCoord::new(0, 0), sparse_tile);
        let sparse_bytes = sparse_buffer.resident_bytes();

        let mut dense_buffer = StrokeBuffer::default();
        let mut dense_tile = CoverageTile::default();
        for index in 0..DENSE_COVERAGE_THRESHOLD as u16 {
            dense_tile.accumulate(index, 10_000).unwrap();
        }
        assert!(dense_tile.is_dense());
        dense_buffer.tiles.insert(TileCoord::new(0, 0), dense_tile);
        let dense_bytes = dense_buffer.resident_bytes();

        assert!(sparse_bytes > 0);
        assert!(dense_bytes > sparse_bytes);
        assert_eq!(sparse_buffer.tile_count(), 1);
        assert_eq!(dense_buffer.tile_count(), 1);
        assert!(dense_bytes >= TILE_PIXELS * std::mem::size_of::<u16>());
    }
    #[test]
    fn memory_budget_rejects_growth_and_cancel_restores_existing_tiles() {
        let mut store = TileStore::new();
        store.set_pixel(250, 128, [220, 40, 30, 255]);
        store.set_pixel(260, 128, [30, 80, 220, 255]);
        let before = store.snapshot();

        let budget = COVERAGE_TILE_RESERVATION_BYTES + PREVIEW_TILE_RESERVATION_BYTES;
        let mut buffer = StrokeBuffer::with_budget(budget);
        let brush = Brush {
            size: 400.0,
            hardness: 1.0,
            ..Brush::default()
        };

        let result =
            buffer.accumulate_dab_and_preview(&mut store, 512, 256, &brush, 256.0, 128.0, 1.0);

        assert!(matches!(
            result,
            Err(StrokeError::MemoryBudgetExceeded { .. })
        ));
        assert!(buffer.reserved_bytes() <= budget);
        assert_eq!(
            buffer.snapshot_tile_count(),
            1,
            "the first preview tile must have an original-tile rollback snapshot",
        );
        buffer.cancel(&mut store);

        assert_eq!(store.pixel(250, 128), before.pixel(250, 128));
        assert_eq!(store.pixel(260, 128), before.pixel(260, 128));
        assert_eq!(store.len(), before.len());
    }
}
