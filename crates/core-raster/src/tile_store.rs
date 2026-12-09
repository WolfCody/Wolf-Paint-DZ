//! Sparse tile storage with copy-on-write snapshots and a shared payload budget.

use std::collections::HashMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::geometry::TileCoord;
use crate::tile::{Rgba, TILE_BYTES, TILE_SIZE, TRANSPARENT, Tile};

/// A shared, process/engine-wide budget for unique RGBA tile payloads.
///
/// Only the 256 KiB pixel payload of each live tile allocation is counted.
/// HashMap capacity, Arc headers, allocator metadata, active u16 stroke coverage,
/// render workspaces and Android presentation buffers are accounted separately.
#[derive(Debug)]
pub struct TileMemoryBudget {
    limit_bytes: usize,
    used_bytes: AtomicUsize,
}

impl TileMemoryBudget {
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

    fn reserve(self: &Arc<Self>, bytes: usize) -> Result<TileReservation, TileBudgetExceeded> {
        let mut used = self.used_bytes.load(Ordering::Relaxed);
        loop {
            let Some(requested) = used.checked_add(bytes) else {
                return Err(TileBudgetExceeded {
                    requested_bytes: usize::MAX,
                    budget_bytes: self.limit_bytes,
                });
            };
            if requested > self.limit_bytes {
                return Err(TileBudgetExceeded {
                    requested_bytes: requested,
                    budget_bytes: self.limit_bytes,
                });
            }
            match self.used_bytes.compare_exchange_weak(
                used,
                requested,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    return Ok(TileReservation {
                        budget: Arc::clone(self),
                        bytes,
                    });
                }
                Err(actual) => used = actual,
            }
        }
    }
}

/// A rejected tile allocation request. requested_bytes is the aggregate
/// reservation that would be live after the allocation, not the tile size alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileBudgetExceeded {
    pub requested_bytes: usize,
    pub budget_bytes: usize,
}

impl fmt::Display for TileBudgetExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "raster tile allocation would use {} bytes, exceeding the {}-byte tile budget",
            self.requested_bytes, self.budget_bytes
        )
    }
}

impl std::error::Error for TileBudgetExceeded {}

/// Failure to obtain mutable access to a raster tile.
///
/// The error distinguishes payload-budget exhaustion from failure to grow the
/// sparse tile index, so callers can report resource pressure without panicking.
#[derive(Debug)]
pub enum TileStoreMutationError {
    BudgetExceeded(TileBudgetExceeded),
    Allocation(std::collections::TryReserveError),
    InvariantViolation,
}

impl fmt::Display for TileStoreMutationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BudgetExceeded(error) => fmt::Display::fmt(error, f),
            Self::Allocation(error) => {
                write!(f, "unable to reserve sparse tile index memory: {error}")
            }
            Self::InvariantViolation => {
                write!(f, "raster tile store mutable-access invariant was violated")
            }
        }
    }
}

impl std::error::Error for TileStoreMutationError {}

impl From<TileBudgetExceeded> for TileStoreMutationError {
    fn from(error: TileBudgetExceeded) -> Self {
        Self::BudgetExceeded(error)
    }
}

struct TileReservation {
    budget: Arc<TileMemoryBudget>,
    bytes: usize,
}

impl Drop for TileReservation {
    fn drop(&mut self) {
        self.budget
            .used_bytes
            .fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

/// One unique physical tile allocation. Stores, history snapshots and render
/// caches share this wrapper through Arc, so the budget lease is held exactly
/// once until the final reference is dropped.
pub struct TileAllocation {
    tile: Tile,
    _reservation: Option<TileReservation>,
}

impl TileAllocation {
    fn transparent(budget: Option<&Arc<TileMemoryBudget>>) -> Result<Self, TileStoreMutationError> {
        // The reservation is released automatically if the pixel payload
        // allocation fails before this TileAllocation is constructed.
        let reservation = budget
            .map(|budget| budget.reserve(TILE_BYTES))
            .transpose()?;
        let tile = Tile::try_transparent().map_err(TileStoreMutationError::Allocation)?;
        Ok(Self {
            tile,
            _reservation: reservation,
        })
    }

    fn copy_for_write(
        &self,
        budget: Option<&Arc<TileMemoryBudget>>,
    ) -> Result<Self, TileStoreMutationError> {
        // Reserve the second live payload before copying. If Vec reservation
        // fails, the local lease is dropped and the original Arc stays intact.
        let reservation = budget
            .map(|budget| budget.reserve(TILE_BYTES))
            .transpose()?;
        let tile = self
            .tile
            .try_clone()
            .map_err(TileStoreMutationError::Allocation)?;
        Ok(Self {
            tile,
            _reservation: reservation,
        })
    }
}

impl Deref for TileAllocation {
    type Target = Tile;

    fn deref(&self) -> &Self::Target {
        &self.tile
    }
}

impl DerefMut for TileAllocation {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.tile
    }
}

/// Failure to import a serialized tile payload into a sparse store.
#[derive(Debug)]
pub enum TileStoreInsertError {
    InvalidLength { expected: usize, actual: usize },
    DuplicateCoordinate,
    Allocation(std::collections::TryReserveError),
    BudgetExceeded(TileBudgetExceeded),
}

/// The pixels of one raster layer.
///
/// * Sparse: a tile exists only after a visible pixel is written.
/// * Copy-on-write: snapshots share Arc<TileAllocation>; only the first write to
///   a shared tile creates a new, separately budgeted pixel allocation.
/// * Accounting: resident_bytes reports logical payload referenced by this
///   store. TileMemoryBudget reports unique live payload allocations shared
///   across stores, documents and history within one Engine.
pub struct TileStore {
    tiles: HashMap<TileCoord, Arc<TileAllocation>>,
    memory_budget: Option<Arc<TileMemoryBudget>>,
}

impl Clone for TileStore {
    fn clone(&self) -> Self {
        Self {
            tiles: self.tiles.clone(),
            memory_budget: self.memory_budget.clone(),
        }
    }
}

impl Default for TileStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TileStore {
    /// Creates an unbounded store, primarily for standalone model tests.
    pub fn new() -> TileStore {
        Self {
            tiles: HashMap::new(),
            memory_budget: None,
        }
    }

    /// Creates a store governed by a shared Engine-level tile payload budget.
    pub fn with_budget(memory_budget: Arc<TileMemoryBudget>) -> TileStore {
        Self {
            tiles: HashMap::new(),
            memory_budget: Some(memory_budget),
        }
    }

    pub fn budget_usage(&self) -> Option<(usize, usize)> {
        self.memory_budget
            .as_ref()
            .map(|budget| (budget.used_bytes(), budget.limit_bytes()))
    }

    /// Number of allocated tiles referenced by this store.
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    /// HashMap capacity used to estimate the cost of iterating occupied entries.
    pub fn tile_index_capacity(&self) -> usize {
        self.tiles.capacity()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Logical memory of tile payloads referenced by this store.
    /// Shared COW allocations are intentionally counted by each store.
    pub fn resident_bytes(&self) -> usize {
        self.tiles.len().saturating_mul(TILE_BYTES)
    }

    pub fn contains(&self, coord: TileCoord) -> bool {
        self.tiles.contains_key(&coord)
    }

    pub fn tile(&self, coord: TileCoord) -> Option<&Tile> {
        self.tiles.get(&coord).map(|allocation| &allocation.tile)
    }

    /// Shared allocation handle, for example to retain a history snapshot.
    pub fn shared_tile(&self, coord: TileCoord) -> Option<&Arc<TileAllocation>> {
        self.tiles.get(&coord)
    }

    /// Iterates allocated tiles without sorting or materializing a coordinate list.
    /// The iteration order is the underlying HashMap order and is intentionally
    /// not suitable for deterministic serialization.
    pub fn iter_occupied_tiles(&self) -> impl Iterator<Item = (TileCoord, &Arc<TileAllocation>)> {
        self.tiles
            .iter()
            .map(|(coord, allocation)| (*coord, allocation))
    }

    /// Returns a deterministic union of the occupied tile coordinates from two stores.
    pub fn try_union_coords(
        &self,
        other: &TileStore,
    ) -> Result<Vec<TileCoord>, std::collections::TryReserveError> {
        let capacity = self.tiles.len().saturating_add(other.tiles.len());
        let mut coordinates = Vec::new();
        coordinates.try_reserve(capacity)?;
        coordinates.extend(self.tiles.keys().copied());
        coordinates.extend(other.tiles.keys().copied());
        coordinates.sort_unstable_by_key(|coord| (coord.y, coord.x));
        coordinates.dedup();
        Ok(coordinates)
    }

    /// Creates an empty store using the same shared payload budget as this store.
    pub fn empty_like(&self) -> TileStore {
        TileStore {
            tiles: HashMap::new(),
            memory_budget: self.memory_budget.clone(),
        }
    }

    /// Composites another store above this store and returns a new sparse store.
    ///
    /// Source and destination are premultiplied RGBA8. Their opacities are applied
    /// before source-over composition, matching the editor compositor. All output
    /// allocation goes through the same shared tile-memory budget; on any failure
    /// the two input stores remain unchanged and the partial output is dropped.
    pub fn try_composite_over(
        &self,
        over: &TileStore,
        destination_opacity: f32,
        source_opacity: f32,
    ) -> Result<TileStore, TileStoreMutationError> {
        let destination_opacity = if destination_opacity.is_finite() {
            destination_opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let source_opacity = if source_opacity.is_finite() {
            source_opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let coordinates = self
            .try_union_coords(over)
            .map_err(TileStoreMutationError::Allocation)?;
        let mut output = self.empty_like();

        for coord in coordinates {
            let Some((origin_x, origin_y)) = coord.origin() else {
                continue;
            };
            let tile = output.try_tile_mut(coord)?;
            for local_y in 0..TILE_SIZE {
                let Some(y) = origin_y.checked_add(local_y) else {
                    continue;
                };
                for local_x in 0..TILE_SIZE {
                    let Some(x) = origin_x.checked_add(local_x) else {
                        continue;
                    };
                    let destination = self.pixel(x, y);
                    let source = over.pixel(x, y);
                    let source_alpha = f32::from(source[3]) / 255.0 * source_opacity;
                    let destination_alpha = f32::from(destination[3]) / 255.0 * destination_opacity;
                    let inverse_source = 1.0 - source_alpha;
                    let alpha = source_alpha + destination_alpha * inverse_source;

                    let pixel = if alpha <= f32::EPSILON {
                        [0, 0, 0, 0]
                    } else {
                        let channel = |index: usize| {
                            ((f32::from(source[index]) / 255.0 * source_opacity
                                + f32::from(destination[index]) / 255.0
                                    * destination_opacity
                                    * inverse_source)
                                * 255.0)
                                .round()
                                .clamp(0.0, 255.0) as u8
                        };
                        [
                            channel(0),
                            channel(1),
                            channel(2),
                            (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                        ]
                    };
                    tile.set(local_x, local_y, pixel);
                }
            }
            output.prune_transparent(coord);
        }

        Ok(output)
    }

    /// Mutable access that reports a budget error instead of allocating past the cap.
    ///
    /// A missing tile reserves one payload. A shared tile reserves a second payload
    /// before copy-on-write. On failure the store and all existing pixels are unchanged.
    /// Fallibly reserve sparse-index capacity before a transactional history restore.
    ///
    /// This reserves map slots only; tile payload memory remains owned by its
    /// existing Arc allocations and is not charged again.
    pub fn try_reserve_additional_tiles(
        &mut self,
        additional: usize,
    ) -> Result<(), TileStoreMutationError> {
        self.tiles
            .try_reserve(additional)
            .map_err(TileStoreMutationError::Allocation)
    }

    pub fn try_tile_mut(&mut self, coord: TileCoord) -> Result<&mut Tile, TileStoreMutationError> {
        let needs_allocation = match self.tiles.get(&coord) {
            Some(allocation) => Arc::strong_count(allocation) > 1,
            None => true,
        };

        if needs_allocation {
            // Reserve the HashMap slot before allocating the tile payload. This
            // keeps the operation fallible all the way through and prevents a
            // successful payload reservation from being followed by an
            // infallible index growth on the drawing hot path.
            if !self.tiles.contains_key(&coord) {
                self.tiles
                    .try_reserve(1)
                    .map_err(TileStoreMutationError::Allocation)?;
            }

            let replacement = match self.tiles.get(&coord) {
                Some(shared) => shared.copy_for_write(self.memory_budget.as_ref())?,
                None => TileAllocation::transparent(self.memory_budget.as_ref())?,
            };
            self.tiles.insert(coord, Arc::new(replacement));
        }

        let allocation = self
            .tiles
            .get_mut(&coord)
            .and_then(Arc::get_mut)
            .ok_or(TileStoreMutationError::InvariantViolation)?;
        Ok(&mut allocation.tile)
    }

    /// Compatibility access for unbounded/test callers. Engine drawing paths use
    /// try_tile_mut so a memory limit is returned to Kotlin as a typed resource error.
    pub fn tile_mut(&mut self, coord: TileCoord) -> &mut Tile {
        self.try_tile_mut(coord)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Imports one exact, premultiplied RGBA8 tile payload under the same
    /// Engine-wide allocation budget used by live painting. The map and payload
    /// allocations are reserved before the store is mutated.
    pub fn try_insert_tile_bytes(
        &mut self,
        coord: TileCoord,
        bytes: &[u8],
    ) -> Result<bool, TileStoreInsertError> {
        if bytes.len() != TILE_BYTES {
            return Err(TileStoreInsertError::InvalidLength {
                expected: TILE_BYTES,
                actual: bytes.len(),
            });
        }
        if self.tiles.contains_key(&coord) {
            return Err(TileStoreInsertError::DuplicateCoordinate);
        }
        self.tiles
            .try_reserve(1)
            .map_err(TileStoreInsertError::Allocation)?;
        let reservation = self
            .memory_budget
            .as_ref()
            .map(|budget| budget.reserve(TILE_BYTES))
            .transpose()
            .map_err(TileStoreInsertError::BudgetExceeded)?;
        let tile = Tile::try_from_bytes(bytes)
            .map_err(TileStoreInsertError::Allocation)?
            .ok_or(TileStoreInsertError::InvalidLength {
                expected: TILE_BYTES,
                actual: bytes.len(),
            })?;
        if tile.is_transparent() {
            return Ok(false);
        }
        let allocation = TileAllocation {
            tile,
            _reservation: reservation,
        };
        self.tiles.insert(coord, Arc::new(allocation));
        Ok(true)
    }

    /// Stores a shared tile allocation (for example when undo restores one).
    /// The returned allocation may be released when the caller drops it.
    pub fn insert(
        &mut self,
        coord: TileCoord,
        tile: Arc<TileAllocation>,
    ) -> Option<Arc<TileAllocation>> {
        self.tiles.insert(coord, tile)
    }

    pub fn remove(&mut self, coord: TileCoord) -> Option<Arc<TileAllocation>> {
        self.tiles.remove(&coord)
    }

    /// Frees the tile if it is fully transparent; returns whether it was freed.
    pub fn prune_transparent(&mut self, coord: TileCoord) -> bool {
        let freeable = self
            .tiles
            .get(&coord)
            .is_some_and(|allocation| allocation.is_transparent());
        if freeable {
            self.tiles.remove(&coord);
        }
        freeable
    }

    pub fn prune_all_transparent(&mut self) -> usize {
        let before = self.tiles.len();
        self.tiles
            .retain(|_, allocation| !allocation.is_transparent());
        before - self.tiles.len()
    }

    /// A COW snapshot copies map entries and Arc handles only, not pixel payloads.
    pub fn snapshot(&self) -> TileStore {
        self.clone()
    }

    /// Fallible COW snapshot that reports tile-index allocation failure.
    /// Pixel payload allocations remain shared and do not consume another tile budget.
    pub fn try_snapshot(&self) -> Result<TileStore, std::collections::TryReserveError> {
        let mut tiles = HashMap::new();
        tiles.try_reserve(self.tiles.len())?;
        for (coord, allocation) in &self.tiles {
            tiles.insert(*coord, Arc::clone(allocation));
        }
        Ok(TileStore {
            tiles,
            memory_budget: self.memory_budget.clone(),
        })
    }

    /// Number of tile payload allocations shared with another owner.
    pub fn shared_tiles(&self) -> usize {
        self.tiles
            .values()
            .filter(|allocation| Arc::strong_count(allocation) > 1)
            .count()
    }

    /// Conservative logical bytes retained by this snapshot but no longer
    /// referenced by the corresponding coordinates in current.
    pub fn detached_snapshot_bytes_against(&self, current: &TileStore) -> usize {
        let mut detached_tiles = 0usize;
        for (coord, snapshot_tile) in &self.tiles {
            match current.tiles.get(coord) {
                Some(current_tile) if Arc::ptr_eq(snapshot_tile, current_tile) => {}
                _ => detached_tiles = detached_tiles.saturating_add(1),
            }
        }
        detached_tiles.saturating_mul(TILE_BYTES)
    }

    /// Coordinates in row-major order: top-to-bottom, left-to-right.
    pub fn sorted_coords(&self) -> Vec<TileCoord> {
        let mut coords: Vec<TileCoord> = self.tiles.keys().copied().collect();
        coords.sort_by_key(|coord| (coord.y, coord.x));
        coords
    }

    /// Color of a canvas pixel; transparent where no tile exists. Never allocates.
    pub fn pixel(&self, px: u32, py: u32) -> Rgba {
        let (coord, local_x, local_y) = TileCoord::locate(px, py);
        match self.tiles.get(&coord) {
            Some(allocation) => allocation.get(local_x, local_y).unwrap_or(TRANSPARENT),
            None => TRANSPARENT,
        }
    }

    /// Fallible pixel write. Transparent writes into missing tiles remain allocation-free.
    pub fn try_set_pixel(
        &mut self,
        px: u32,
        py: u32,
        color: Rgba,
    ) -> Result<(), TileStoreMutationError> {
        let (coord, local_x, local_y) = TileCoord::locate(px, py);
        if color[3] == 0 && !self.tiles.contains_key(&coord) {
            return Ok(());
        }
        self.try_tile_mut(coord)?.set(local_x, local_y, color);
        Ok(())
    }

    /// Compatibility write for unbounded/test callers.
    pub fn set_pixel(&mut self, px: u32, py: u32, color: Rgba) {
        self.try_set_pixel(px, py, color)
            .unwrap_or_else(|error| panic!("{error}"));
    }
}

impl fmt::Debug for TileStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "TileStore {{ tiles: {}, resident_bytes: {} }}",
            self.len(),
            self.resident_bytes()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile::TILE_SIZE;

    const RED: Rgba = [255, 0, 0, 255];
    const BLUE: Rgba = [0, 0, 255, 255];

    #[test]
    fn an_empty_store_holds_nothing_and_reads_transparent() {
        let store = TileStore::new();
        assert_eq!((store.len(), store.resident_bytes()), (0, 0));
        assert!(store.is_empty());
        assert_eq!(store.pixel(0, 0), TRANSPARENT);
        assert_eq!(store.pixel(7999, 7999), TRANSPARENT);
        assert!(store.tile(TileCoord::new(0, 0)).is_none());
    }

    #[test]
    fn source_over_composition_matches_layer_opacity_and_premultiplied_alpha() {
        let mut destination = TileStore::new();
        let mut source = TileStore::new();
        destination.set_pixel(12, 19, [0, 0, 255, 255]);
        source.set_pixel(12, 19, [128, 0, 0, 128]);

        let merged = destination
            .try_composite_over(&source, 0.5, 0.75)
            .expect("bounded composition should succeed");

        // Keep the exact f32 rounding used by the editor's layer compositor.
        assert_eq!(merged.pixel(12, 19), [96, 0, 79, 176]);
        assert_eq!(destination.pixel(12, 19), [0, 0, 255, 255]);
        assert_eq!(source.pixel(12, 19), [128, 0, 0, 128]);
    }

    #[test]
    fn source_over_composition_prunes_fully_transparent_tiles() {
        let destination = TileStore::new();
        let source = TileStore::new();
        let merged = destination
            .try_composite_over(&source, 1.0, 1.0)
            .expect("empty stores should compose");

        assert!(merged.is_empty());
        assert_eq!(merged.resident_bytes(), 0);
    }

    #[test]
    fn source_over_budget_failure_preserves_both_input_stores() {
        let budget = Arc::new(TileMemoryBudget::new(TILE_BYTES * 2));
        let mut destination = TileStore::with_budget(Arc::clone(&budget));
        let mut source = TileStore::with_budget(Arc::clone(&budget));
        destination.set_pixel(0, 0, RED);
        source.set_pixel(TILE_SIZE, 0, BLUE);
        let before_destination = destination.pixel(0, 0);
        let before_source = source.pixel(TILE_SIZE, 0);

        let result = destination.try_composite_over(&source, 1.0, 1.0);
        assert!(matches!(
            result,
            Err(TileStoreMutationError::BudgetExceeded(_))
        ));
        assert_eq!(destination.pixel(0, 0), before_destination);
        assert_eq!(source.pixel(TILE_SIZE, 0), before_source);
        assert_eq!(budget.used_bytes(), TILE_BYTES * 2);
    }

    #[test]
    fn reading_never_allocates() {
        let store = TileStore::new();
        for y in (0..8000).step_by(97) {
            for x in (0..8000).step_by(101) {
                assert_eq!(store.pixel(x, y), TRANSPARENT);
            }
        }
        assert!(store.is_empty());
    }

    #[test]
    fn writing_a_transparent_pixel_into_a_missing_tile_allocates_nothing() {
        let mut store = TileStore::new();
        store.set_pixel(10, 10, TRANSPARENT);
        store.set_pixel(5000, 5000, [200, 100, 50, 0]); // alpha 0: counts as transparent
        assert!(store.is_empty());
    }

    #[test]
    fn the_first_visible_pixel_allocates_exactly_one_tile() {
        let mut store = TileStore::new();
        store.set_pixel(300, 10, RED);
        assert_eq!(store.len(), 1);
        assert_eq!(store.resident_bytes(), 262_144);
        assert!(store.contains(TileCoord::new(1, 0)));
        assert_eq!(store.pixel(300, 10), RED);
        assert_eq!(store.pixel(301, 10), TRANSPARENT); // same tile, neighbouring pixel
        assert_eq!(store.pixel(10, 10), TRANSPARENT); // another tile, not allocated by the read
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn many_pixels_in_one_tile_stay_in_one_tile() {
        let mut store = TileStore::new();
        for i in 0..TILE_SIZE {
            store.set_pixel(i, i, RED);
        }
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn pixels_on_both_sides_of_a_tile_edge_use_two_tiles() {
        let mut store = TileStore::new();
        store.set_pixel(255, 0, RED);
        store.set_pixel(256, 0, BLUE);
        assert_eq!(store.len(), 2);
        assert_eq!((store.pixel(255, 0), store.pixel(256, 0)), (RED, BLUE));
        assert_eq!(
            store.tile(TileCoord::new(0, 0)).unwrap().get(255, 0),
            Some(RED)
        );
        assert_eq!(
            store.tile(TileCoord::new(1, 0)).unwrap().get(0, 0),
            Some(BLUE)
        );
    }

    #[test]
    fn tile_mut_allocates_a_transparent_tile_and_prune_frees_it() {
        let mut store = TileStore::new();
        let coord = TileCoord::new(2, 3);
        assert!(store.tile_mut(coord).is_transparent());
        assert_eq!(store.len(), 1);
        assert!(store.prune_transparent(coord));
        assert!(store.is_empty());
        assert!(!store.prune_transparent(coord), "nothing left to prune");
    }

    #[test]
    fn prune_keeps_tiles_with_visible_pixels() {
        let mut store = TileStore::new();
        store.set_pixel(1, 1, RED);
        assert!(!store.prune_transparent(TileCoord::new(0, 0)));
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn erasing_the_only_pixel_leaves_a_tile_that_prune_removes() {
        let mut store = TileStore::new();
        store.set_pixel(1, 1, RED);
        store.set_pixel(1, 1, TRANSPARENT); // existing tile: written, not pruned automatically
        assert_eq!(store.len(), 1);
        assert_eq!(store.prune_all_transparent(), 1);
        assert!(store.is_empty());
    }

    #[test]
    fn prune_all_counts_only_the_transparent_tiles() {
        let mut store = TileStore::new();
        store.set_pixel(1, 1, RED);
        store.tile_mut(TileCoord::new(5, 5));
        store.tile_mut(TileCoord::new(6, 6));
        assert_eq!(store.len(), 3);
        assert_eq!(store.prune_all_transparent(), 2);
        assert_eq!(store.len(), 1);
        assert_eq!(store.pixel(1, 1), RED);
    }

    #[test]
    fn a_snapshot_is_not_changed_by_later_writes_and_only_the_touched_tile_is_copied() {
        let mut store = TileStore::new();
        store.set_pixel(10, 10, RED); // tile (0, 0)
        store.set_pixel(300, 10, BLUE); // tile (1, 0)
        let snapshot = store.snapshot();
        assert_eq!(store.shared_tiles(), 2);

        store.set_pixel(10, 10, [1, 2, 3, 255]);
        assert_eq!(
            snapshot.pixel(10, 10),
            RED,
            "the snapshot must keep the old pixel"
        );
        assert_eq!(store.pixel(10, 10), [1, 2, 3, 255]);

        let untouched_a = store.shared_tile(TileCoord::new(1, 0)).unwrap();
        let untouched_b = snapshot.shared_tile(TileCoord::new(1, 0)).unwrap();
        assert!(
            Arc::ptr_eq(untouched_a, untouched_b),
            "an untouched tile stays shared"
        );
        let touched_a = store.shared_tile(TileCoord::new(0, 0)).unwrap();
        let touched_b = snapshot.shared_tile(TileCoord::new(0, 0)).unwrap();
        assert!(
            !Arc::ptr_eq(touched_a, touched_b),
            "the touched tile was copied"
        );
        assert_eq!(store.shared_tiles(), 1);
    }

    #[test]
    fn writing_to_an_unshared_tile_does_not_copy_it() {
        let mut store = TileStore::new();
        store.set_pixel(10, 10, RED);
        let before = Arc::as_ptr(store.shared_tile(TileCoord::new(0, 0)).unwrap());
        store.set_pixel(11, 10, BLUE);
        let after = Arc::as_ptr(store.shared_tile(TileCoord::new(0, 0)).unwrap());
        assert_eq!(before, after, "an unshared tile is written in place");
    }

    #[test]
    fn dropping_the_snapshot_makes_the_tiles_private_again() {
        let mut store = TileStore::new();
        store.set_pixel(10, 10, RED);
        let snapshot = store.snapshot();
        assert_eq!(store.shared_tiles(), 1);
        drop(snapshot);
        assert_eq!(store.shared_tiles(), 0);
    }

    #[test]
    fn snapshot_of_the_snapshot_and_independent_histories() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, RED);
        let first = store.snapshot();
        store.set_pixel(0, 0, BLUE);
        let second = store.snapshot();
        store.set_pixel(0, 0, [9, 9, 9, 255]);
        assert_eq!(first.pixel(0, 0), RED);
        assert_eq!(second.pixel(0, 0), BLUE);
        assert_eq!(store.pixel(0, 0), [9, 9, 9, 255]);
    }

    #[test]
    fn insert_and_remove_restore_a_saved_tile() {
        // what undo does: put the old tile back
        let mut store = TileStore::new();
        store.set_pixel(10, 10, RED);
        let coord = TileCoord::new(0, 0);
        let saved = Arc::clone(store.shared_tile(coord).unwrap());
        store.set_pixel(10, 10, BLUE);
        let replaced = store.insert(coord, saved).unwrap();
        assert_eq!(replaced.get(10, 10), Some(BLUE));
        assert_eq!(store.pixel(10, 10), RED);
        assert!(store.remove(coord).is_some());
        assert!(store.remove(coord).is_none());
    }

    #[test]
    fn sorted_coords_are_row_major_and_deterministic() {
        let mut store = TileStore::new();
        for (x, y) in [(600, 600), (10, 10), (300, 10), (10, 300), (300, 300)] {
            store.set_pixel(x, y, RED);
        }
        let expected = vec![
            TileCoord::new(0, 0),
            TileCoord::new(1, 0),
            TileCoord::new(0, 1),
            TileCoord::new(1, 1),
            TileCoord::new(2, 2),
        ];
        assert_eq!(store.sorted_coords(), expected);
        assert_eq!(store.sorted_coords(), expected);
    }

    #[test]
    fn a_large_canvas_with_100_touched_tiles_holds_about_25_mib_not_256_million_bytes() {
        // the acceptance idea of the plan: an 8000 x 8000 canvas (256,000,000 bytes if dense) with 100 touched tiles
        let dense_bytes: usize = 8000 * 8000 * 4;
        let mut store = TileStore::new();
        for i in 0..10u32 {
            for j in 0..10u32 {
                store.set_pixel(i * 800 + 400, j * 800 + 400, RED);
            }
        }
        assert_eq!(store.len(), 100);
        assert_eq!(store.resident_bytes(), 100 * 262_144);
        assert_eq!(store.resident_bytes(), 26_214_400);
        assert!(store.resident_bytes() < dense_bytes / 9);
    }

    #[test]
    fn debug_output_is_short() {
        let mut store = TileStore::new();
        store.set_pixel(1, 1, RED);
        assert_eq!(
            format!("{store:?}"),
            "TileStore { tiles: 1, resident_bytes: 262144 }"
        );
    }

    #[test]
    fn the_store_can_be_moved_between_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<TileStore>();
        let mut store = TileStore::new();
        store.set_pixel(5, 5, RED);
        let snapshot = store.snapshot();
        let handle = std::thread::spawn(move || snapshot.pixel(5, 5));
        store.set_pixel(5, 5, BLUE);
        assert_eq!(handle.join().unwrap(), RED);
        assert_eq!(store.pixel(5, 5), BLUE);
    }
    #[test]
    fn detached_snapshot_bytes_count_only_tiles_that_diverged_from_current_store() {
        let mut original = TileStore::new();
        original.set_pixel(10, 10, RED); // tile (0, 0)
        original.set_pixel(300, 10, BLUE); // tile (1, 0)
        let before = original.snapshot();
        let mut current = original.snapshot();

        assert_eq!(before.detached_snapshot_bytes_against(&current), 0);

        // First tile becomes a separate COW allocation; second is removed from
        // the current store but remains retained by the snapshot.
        current.set_pixel(10, 10, [1, 2, 3, 255]);
        current.remove(TileCoord::new(1, 0));
        current.set_pixel(600, 10, RED); // a new tile does not belong to the snapshot

        assert_eq!(
            before.detached_snapshot_bytes_against(&current),
            2 * TILE_BYTES
        );
    }

    #[test]
    fn fallible_snapshot_shares_tile_payload_without_double_charging_budget() {
        let budget = Arc::new(TileMemoryBudget::new(TILE_BYTES));
        let mut store = TileStore::with_budget(Arc::clone(&budget));
        store.try_set_pixel(10, 10, RED).unwrap();
        assert_eq!(budget.used_bytes(), TILE_BYTES);

        let snapshot = store.try_snapshot().unwrap();
        assert_eq!(snapshot.pixel(10, 10), RED);
        assert_eq!(snapshot.shared_tiles(), 1);
        assert_eq!(budget.used_bytes(), TILE_BYTES);

        assert!(store.try_set_pixel(10, 10, BLUE).is_err());
        assert_eq!(store.pixel(10, 10), RED);
        assert_eq!(budget.used_bytes(), TILE_BYTES);
        drop(snapshot);
        assert_eq!(budget.used_bytes(), TILE_BYTES);
    }
}
