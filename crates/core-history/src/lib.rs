use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use core_model::raster_layer::LayerId;
use core_model::{Document, DocumentLayerSnapshot, TileAllocation, TileCoord};

pub const DEFAULT_BUDGET: usize = 256 * 1024 * 1024;

/// Process-wide accounting for retained Undo/Redo tile snapshots.
pub struct HistoryMemoryBudget {
    budget_bytes: usize,
    used_bytes: AtomicUsize,
}

impl HistoryMemoryBudget {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            used_bytes: AtomicUsize::new(0),
        }
    }

    pub fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes.load(Ordering::Acquire)
    }

    /// Atomically replaces reservations owned by one history with a new entry.
    /// No other history is disturbed if the replacement cannot fit.
    fn try_replace(&self, release_bytes: usize, reserve_bytes: usize) -> bool {
        let mut current = self.used_bytes.load(Ordering::Acquire);
        loop {
            let Some(base) = current.checked_sub(release_bytes) else {
                return false;
            };
            let Some(next) = base.checked_add(reserve_bytes) else {
                return false;
            };
            if next > self.budget_bytes {
                return false;
            }
            match self.used_bytes.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(observed) => current = observed,
            }
        }
    }

    fn release(&self, bytes: usize) {
        if bytes == 0 {
            return;
        }
        let mut current = self.used_bytes.load(Ordering::Acquire);
        loop {
            let next = current.saturating_sub(bytes);
            match self.used_bytes.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return,
                Err(observed) => current = observed,
            }
        }
    }
}

/// All default DrawingSessions share one 256 MiB process-wide history budget.
pub fn shared_history_memory_budget() -> Arc<HistoryMemoryBudget> {
    static SHARED: OnceLock<Arc<HistoryMemoryBudget>> = OnceLock::new();
    Arc::clone(SHARED.get_or_init(|| Arc::new(HistoryMemoryBudget::new(DEFAULT_BUDGET))))
}
const TILE_BYTES: usize = core_model::TILE_SIZE as usize * core_model::TILE_SIZE as usize * 4;

pub struct TileSnapshot {
    pub layer: LayerId,
    pub coord: TileCoord,
    pub before: Option<Arc<TileAllocation>>,
}

pub struct StrokeEntry {
    pub tiles: Vec<TileSnapshot>,
}

/// Failure to reserve an atomic layer-creation history action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryPushError {
    pub requested_bytes: usize,
    pub budget_bytes: usize,
}

enum HistoryEntry {
    Tiles(StrokeEntry),
    CreatedLayer(DocumentLayerSnapshot),
    MergedLayer {
        lower_layer: LayerId,
        upper_layer: LayerId,
        lower_snapshot: Option<DocumentLayerSnapshot>,
        upper_snapshot: Option<DocumentLayerSnapshot>,
        valid: bool,
    },
}

impl HistoryEntry {
    fn cost_bytes(&self) -> usize {
        match self {
            Self::Tiles(entry) => entry.cost_bytes(),
            Self::CreatedLayer(layer) => layer.store.len().saturating_mul(TILE_BYTES),
            Self::MergedLayer {
                lower_snapshot,
                upper_snapshot,
                ..
            } => lower_snapshot
                .as_ref()
                .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES))
                .saturating_add(
                    upper_snapshot
                        .as_ref()
                        .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES)),
                ),
        }
    }

    fn remove_layer(&mut self, layer: LayerId) {
        match self {
            Self::Tiles(entry) => entry.remove_layer(layer),
            Self::CreatedLayer(snapshot) if snapshot.metadata.id == layer => {
                // A deleted imported layer can no longer be restored by history.
                snapshot.metadata.id = LayerId(0);
            }
            Self::CreatedLayer(_) => {}
            Self::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            } => {
                if *lower_layer == layer || *upper_layer == layer {
                    *valid = false;
                }
                if lower_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.metadata.id == layer)
                    || upper_snapshot
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.metadata.id == layer)
                {
                    *valid = false;
                }
            }
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Tiles(entry) => entry.tiles.is_empty(),
            Self::CreatedLayer(snapshot) => snapshot.metadata.id.0 == 0,
            Self::MergedLayer { valid, .. } => !valid,
        }
    }
}

impl StrokeEntry {
    fn cost_bytes(&self) -> usize {
        self.tiles.len().saturating_mul(TILE_BYTES)
    }

    fn remove_layer(&mut self, layer: LayerId) {
        self.tiles.retain(|snapshot| snapshot.layer != layer);
    }
}

pub struct History {
    past: VecDeque<HistoryEntry>,
    future: Vec<HistoryEntry>,
    budget: usize,
    past_used: usize,
    future_used: usize,
    shared_budget: Arc<HistoryMemoryBudget>,
}

impl History {
    pub fn new(budget: usize) -> Self {
        Self::with_shared_budget(budget, Arc::new(HistoryMemoryBudget::new(budget)))
    }

    pub fn with_shared_budget(budget: usize, shared_budget: Arc<HistoryMemoryBudget>) -> Self {
        Self {
            past: VecDeque::new(),
            future: Vec::new(),
            budget,
            past_used: 0,
            future_used: 0,
            shared_budget,
        }
    }

    pub fn default_budget() -> Self {
        Self::with_shared_budget(DEFAULT_BUDGET, shared_history_memory_budget())
    }

    /// Conservative bytes attributed to retained before/after tile snapshots.
    /// Shared Arc tile allocations may be counted more than once.
    pub fn resident_bytes(&self) -> usize {
        self.past_used.saturating_add(self.future_used)
    }

    /// Configured history budget in bytes.
    pub fn budget_bytes(&self) -> usize {
        self.budget
    }

    /// Clears both stacks and releases their shared process-wide reservations.
    pub fn clear(&mut self) {
        let retained = self.resident_bytes();
        self.past.clear();
        self.future.clear();
        self.past_used = 0;
        self.future_used = 0;
        self.shared_budget.release(retained);
    }

    pub fn push(&mut self, entry: StrokeEntry) -> bool {
        if entry.tiles.is_empty() {
            return false;
        }

        let cost = entry.cost_bytes();
        if cost > self.budget {
            return false;
        }

        // Plan all local evictions without changing either stack. A failed
        // shared-budget reservation must not destroy the current Undo/Redo state.
        let future_release = self.future_used;
        let mut past_release = 0usize;
        let mut evict_count = 0usize;
        while self
            .past_used
            .saturating_sub(past_release)
            .saturating_add(cost)
            > self.budget
        {
            let Some(candidate) = self.past.get(evict_count) else {
                return false;
            };
            past_release = past_release.saturating_add(candidate.cost_bytes());
            evict_count += 1;
        }

        let shared_limit = self.shared_budget.budget_bytes();
        let release_bytes = loop {
            let Some(release) = future_release.checked_add(past_release) else {
                return false;
            };
            let used = self.shared_budget.used_bytes();
            let projected = used
                .checked_sub(release)
                .and_then(|base| base.checked_add(cost));
            if projected.is_some_and(|next| next <= shared_limit) {
                break release;
            }
            let Some(candidate) = self.past.get(evict_count) else {
                return false;
            };
            past_release = past_release.saturating_add(candidate.cost_bytes());
            evict_count += 1;
        };

        // Ensure the final queue insertion cannot allocate after the shared
        // accounting transaction has committed.
        if self.past.try_reserve(1).is_err() {
            return false;
        }
        if !self.shared_budget.try_replace(release_bytes, cost) {
            // Another session changed the shared reservation during preflight.
            return false;
        }

        self.future.clear();
        self.future_used = 0;
        for _ in 0..evict_count {
            let _ = self.past.pop_front();
        }
        self.past_used = self.past_used.saturating_sub(past_release);
        self.past_used = self.past_used.saturating_add(cost);
        self.past.push_back(HistoryEntry::Tiles(entry));
        true
    }

    /// Records a stroke that has already changed the live document.
    /// If it cannot be retained, invalidate both stacks so stale Undo/Redo entries
    /// cannot be applied on top of an unrecorded edit.
    pub fn push_committed_stroke(&mut self, entry: StrokeEntry) -> bool {
        if entry.tiles.is_empty() {
            return true;
        }
        if self.push(entry) {
            return true;
        }
        self.clear();
        false
    }

    /// Retains a just-created raster layer as one atomic Undo/Redo operation.
    ///
    /// Unlike the regular stroke path, this reserves the replacement budget before
    /// discarding the Redo branch or evicting old Undo entries. A failed reservation
    /// leaves both stacks and their accounting byte-for-byte unchanged.
    pub fn push_created_layer(
        &mut self,
        layer: DocumentLayerSnapshot,
    ) -> Result<(), HistoryPushError> {
        let entry = HistoryEntry::CreatedLayer(layer);
        let cost = entry.cost_bytes();
        if cost > self.budget {
            return Err(HistoryPushError {
                requested_bytes: cost,
                budget_bytes: self.budget,
            });
        }

        let future_release = self.future_used;
        let mut past_release = 0usize;
        let mut evict_count = 0usize;

        // First satisfy this session's cap without changing the live queues.
        while self
            .past_used
            .saturating_sub(past_release)
            .saturating_add(cost)
            > self.budget
        {
            let Some(candidate) = self.past.get(evict_count) else {
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: self.budget,
                });
            };
            past_release = past_release.saturating_add(candidate.cost_bytes());
            evict_count += 1;
        }

        // Reserve queue capacity before changing the shared memory accounting.
        self.past.try_reserve(1).map_err(|_| HistoryPushError {
            requested_bytes: cost,
            budget_bytes: self.budget,
        })?;

        // The shared process cap may require further eviction from this history.
        // Never evict another document's entries and never partially clear this one.
        let shared_limit = self.shared_budget.budget_bytes();
        let total_release = loop {
            let Some(release) = future_release.checked_add(past_release) else {
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: shared_limit,
                });
            };
            let used = self.shared_budget.used_bytes();
            let projected = used
                .checked_sub(release)
                .and_then(|base| base.checked_add(cost));
            if projected.is_some_and(|next| next <= shared_limit) {
                if self.shared_budget.try_replace(release, cost) {
                    break release;
                }
                // A concurrent session changed the shared reservation while the
                // preflight was running. Refuse without mutating this history.
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: shared_limit,
                });
            }
            let Some(candidate) = self.past.get(evict_count) else {
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: shared_limit,
                });
            };
            past_release = past_release.saturating_add(candidate.cost_bytes());
            evict_count += 1;
        };

        debug_assert_eq!(total_release, future_release.saturating_add(past_release));
        self.future.clear();
        self.future_used = 0;
        for _ in 0..evict_count {
            let _ = self.past.pop_front();
        }
        self.past_used = self.past_used.saturating_sub(past_release);
        self.past_used = self.past_used.saturating_add(cost);
        self.past.push_back(entry);
        Ok(())
    }

    /// Retains the lower-layer tile delta and removed upper-layer snapshot as one action.
    /// A failed reservation leaves the existing Undo/Redo stacks unchanged.
    pub fn push_merged_layer(
        &mut self,
        lower_layer: LayerId,
        upper_layer: LayerId,
        lower_snapshot: DocumentLayerSnapshot,
        upper_snapshot: DocumentLayerSnapshot,
    ) -> Result<(), HistoryPushError> {
        if lower_snapshot.metadata.id != lower_layer
            || upper_snapshot.metadata.id != upper_layer
        {
            return Err(HistoryPushError {
                requested_bytes: usize::MAX,
                budget_bytes: self.budget,
            });
        }
        let entry = HistoryEntry::MergedLayer {
            lower_layer,
            upper_layer,
            lower_snapshot: Some(lower_snapshot),
            upper_snapshot: Some(upper_snapshot),
            valid: true,
        };
        let cost = entry.cost_bytes();
        if cost > self.budget {
            return Err(HistoryPushError {
                requested_bytes: cost,
                budget_bytes: self.budget,
            });
        }

        let future_release = self.future_used;
        let mut past_release = 0usize;
        let mut evict_count = 0usize;
        while self
            .past_used
            .saturating_sub(past_release)
            .saturating_add(cost)
            > self.budget
        {
            let Some(candidate) = self.past.get(evict_count) else {
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: self.budget,
                });
            };
            past_release = past_release.saturating_add(candidate.cost_bytes());
            evict_count += 1;
        }

        self.past.try_reserve(1).map_err(|_| HistoryPushError {
            requested_bytes: cost,
            budget_bytes: self.budget,
        })?;

        let shared_limit = self.shared_budget.budget_bytes();
        let total_release = loop {
            let Some(release) = future_release.checked_add(past_release) else {
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: shared_limit,
                });
            };
            let used = self.shared_budget.used_bytes();
            let projected = used
                .checked_sub(release)
                .and_then(|base| base.checked_add(cost));
            if projected.is_some_and(|next| next <= shared_limit) {
                if self.shared_budget.try_replace(release, cost) {
                    break release;
                }
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: shared_limit,
                });
            }
            let Some(candidate) = self.past.get(evict_count) else {
                return Err(HistoryPushError {
                    requested_bytes: cost,
                    budget_bytes: shared_limit,
                });
            };
            past_release = past_release.saturating_add(candidate.cost_bytes());
            evict_count += 1;
        };

        debug_assert_eq!(total_release, future_release.saturating_add(past_release));
        self.future.clear();
        self.future_used = 0;
        for _ in 0..evict_count {
            let _ = self.past.pop_front();
        }
        self.past_used = self.past_used.saturating_sub(past_release);
        self.past_used = self.past_used.saturating_add(cost);
        self.past.push_back(entry);
        Ok(())
    }

    /// Discards the uncommitted tail entry if the model commit unexpectedly fails.
    pub fn discard_last_merged_layer(
        &mut self,
        lower_layer: LayerId,
        upper_layer: LayerId,
    ) -> bool {
        let matches = matches!(
            self.past.back(),
            Some(HistoryEntry::MergedLayer {
                lower_layer: stored_lower,
                upper_layer: stored_upper,
                ..
            }) if *stored_lower == lower_layer && *stored_upper == upper_layer
        );
        if !matches {
            return false;
        }
        let Some(entry) = self.past.pop_back() else {
            return false;
        };
        let cost = entry.cost_bytes();
        self.past_used = self.past_used.saturating_sub(cost);
        self.shared_budget.release(cost);
        true
    }

    pub fn undo_merged_upper_layer_id(&self) -> Option<LayerId> {
        match self.past.back()? {
            HistoryEntry::MergedLayer {
                upper_layer,
                valid: true,
                ..
            } => Some(*upper_layer),
            _ => None,
        }
    }

    pub fn redo_merged_lower_layer_id(&self) -> Option<LayerId> {
        match self.future.last()? {
            HistoryEntry::MergedLayer {
                lower_layer,
                valid: true,
                ..
            } => Some(*lower_layer),
            _ => None,
        }
    }

    pub fn undo_created_layer_id(&self) -> Option<LayerId> {
        match self.past.back()? {
            HistoryEntry::CreatedLayer(snapshot) if snapshot.metadata.id.0 != 0 => {
                Some(snapshot.metadata.id)
            }
            _ => None,
        }
    }

    pub fn redo_created_layer_id(&self) -> Option<LayerId> {
        match self.future.last()? {
            HistoryEntry::CreatedLayer(snapshot) if snapshot.metadata.id.0 != 0 => {
                Some(snapshot.metadata.id)
            }
            _ => None,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn remove_layer(&mut self, layer: LayerId) {
        let previous_used = self.resident_bytes();
        for entry in &mut self.past {
            entry.remove_layer(layer);
        }
        for entry in &mut self.future {
            entry.remove_layer(layer);
        }
        self.past.retain(|entry| !entry.is_empty());
        self.future.retain(|entry| !entry.is_empty());
        self.recalculate_used();
        self.shared_budget
            .release(previous_used.saturating_sub(self.resident_bytes()));
    }

    fn undo_merged_layer(&mut self, document: &mut Document) -> bool {
        if self.future.try_reserve(1).is_err() {
            return false;
        }
        let Some(entry) = self.past.pop_back() else {
            return false;
        };
        let HistoryEntry::MergedLayer {
            lower_layer,
            upper_layer,
            mut lower_snapshot,
            mut upper_snapshot,
            valid,
        } = entry
        else {
            self.past.push_back(entry);
            return false;
        };
        let previous_cost = lower_snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES))
            .saturating_add(
                upper_snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES)),
            );
        if !valid || lower_snapshot.is_none() || upper_snapshot.is_none() {
            self.past_used = self.past_used.saturating_sub(previous_cost);
            self.shared_budget.release(previous_cost);
            return false;
        }

        // Undo restores both complete layer snapshots, including layer metadata.
        // The merged lower store is the one snapshot retained for the Redo branch.
        let Some(merged_lower) = document.layer_store(lower_layer) else {
            self.past.push_back(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        };
        if document.layer_store(upper_layer).is_some() {
            self.past.push_back(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }
        let next_cost = merged_lower.len().saturating_mul(TILE_BYTES);
        if next_cost > self.budget
            || self.future_used.saturating_add(next_cost) > self.budget
            || !self.shared_budget.try_replace(previous_cost, next_cost)
        {
            self.past.push_back(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }

        if document
            .exchange_layer_snapshot(upper_layer, &mut upper_snapshot)
            .is_err()
        {
            let _ = self.shared_budget.try_replace(next_cost, previous_cost);
            self.past.push_back(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }
        if document
            .exchange_layer_snapshot(lower_layer, &mut lower_snapshot)
            .is_err()
        {
            let rollback = document.exchange_layer_snapshot(upper_layer, &mut upper_snapshot);
            debug_assert!(
                rollback.is_ok(),
                "Merge Down Undo must restore the removed upper layer"
            );
            let _ = self.shared_budget.try_replace(next_cost, previous_cost);
            self.past.push_back(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }

        let actual_cost = lower_snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES))
            .saturating_add(
                upper_snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES)),
            );
        debug_assert_eq!(actual_cost, next_cost);
        self.past_used = self.past_used.saturating_sub(previous_cost);
        self.future_used = self.future_used.saturating_add(actual_cost);
        self.future.push(HistoryEntry::MergedLayer {
            lower_layer,
            upper_layer,
            lower_snapshot,
            upper_snapshot,
            valid,
        });
        true
    }

    fn redo_merged_layer(&mut self, document: &mut Document) -> bool {
        if self.past.try_reserve(1).is_err() {
            return false;
        }
        let Some(entry) = self.future.pop() else {
            return false;
        };
        let HistoryEntry::MergedLayer {
            lower_layer,
            upper_layer,
            mut lower_snapshot,
            mut upper_snapshot,
            valid,
        } = entry
        else {
            self.future.push(entry);
            return false;
        };
        let previous_cost = lower_snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES))
            .saturating_add(
                upper_snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES)),
            );
        if !valid || lower_snapshot.is_none() || upper_snapshot.is_some() {
            self.future.push(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }

        let Some(lower) = document.layer_store(lower_layer) else {
            self.future.push(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        };
        let Some(upper) = document.layer_store(upper_layer) else {
            self.future.push(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        };
        let next_cost = lower_snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES))
            .saturating_add(upper.len().saturating_mul(TILE_BYTES));
        if next_cost > self.budget
            || self.past_used.saturating_add(next_cost) > self.budget
            || !self.shared_budget.try_replace(previous_cost, next_cost)
        {
            self.future.push(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }

        // These exchanges replace live layers in-place, so their metadata and tile
        // stores are restored without allocating new pixel payloads.
        if document
            .exchange_layer_snapshot(upper_layer, &mut upper_snapshot)
            .is_err()
        {
            let _ = self.shared_budget.try_replace(next_cost, previous_cost);
            self.future.push(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }
        if document
            .exchange_layer_snapshot(lower_layer, &mut lower_snapshot)
            .is_err()
        {
            let rollback = document.exchange_layer_snapshot(upper_layer, &mut upper_snapshot);
            debug_assert!(
                rollback.is_ok(),
                "Merge Down Redo must restore the live upper layer"
            );
            let _ = self.shared_budget.try_replace(next_cost, previous_cost);
            self.future.push(HistoryEntry::MergedLayer {
                lower_layer,
                upper_layer,
                lower_snapshot,
                upper_snapshot,
                valid,
            });
            return false;
        }

        let actual_cost = lower_snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES))
            .saturating_add(
                upper_snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.store.len().saturating_mul(TILE_BYTES)),
            );
        debug_assert_eq!(actual_cost, next_cost);
        self.future_used = self.future_used.saturating_sub(previous_cost);
        self.past_used = self.past_used.saturating_add(actual_cost);
        self.past.push_back(HistoryEntry::MergedLayer {
            lower_layer,
            upper_layer,
            lower_snapshot,
            upper_snapshot,
            valid,
        });
        true
    }

    pub fn undo(&mut self, document: &mut Document) -> bool {
        if matches!(self.past.back(), Some(HistoryEntry::MergedLayer { .. })) {
            return self.undo_merged_layer(document);
        }
        if let Some(layer_id) = self.undo_created_layer_id() {
            // Reserve the destination stack before mutating the document.
            if self.future.try_reserve(1).is_err() {
                return false;
            }

            let Ok(snapshot) = document.take_layer_snapshot(layer_id) else {
                return false;
            };
            let Some(HistoryEntry::CreatedLayer(stored)) = self.past.back_mut() else {
                let _ = document.restore_layer_snapshot(&snapshot);
                return false;
            };
            *stored = snapshot;
            let Some(entry) = self.past.pop_back() else {
                return false;
            };
            let cost = entry.cost_bytes();
            self.past_used = self.past_used.saturating_sub(cost);
            self.future_used = self.future_used.saturating_add(cost);
            self.future.push(entry);
            return true;
        }

        // Reserve before swapping pixels. If reservation fails, both the
        // document and the Undo stack remain unchanged.
        if self.future.try_reserve(1).is_err() {
            return false;
        }
        let Some(HistoryEntry::Tiles(entry)) = self.past.pop_back() else {
            return false;
        };
        let Some(inverse) = swap_tiles(&entry, document) else {
            // pop_back retained the existing capacity, so this restoration
            // cannot allocate.
            self.past.push_back(HistoryEntry::Tiles(entry));
            return false;
        };

        let previous_cost = entry.cost_bytes();
        self.past_used = self.past_used.saturating_sub(previous_cost);
        let inverse_cost = inverse.cost_bytes();
        if !inverse.tiles.is_empty() {
            self.future_used = self.future_used.saturating_add(inverse_cost);
            self.future.push(HistoryEntry::Tiles(inverse));
        }
        self.shared_budget
            .release(previous_cost.saturating_sub(inverse_cost));
        true
    }

    pub fn redo(&mut self, document: &mut Document) -> bool {
        if matches!(self.future.last(), Some(HistoryEntry::MergedLayer { .. })) {
            return self.redo_merged_layer(document);
        }
        if let Some(layer_id) = self.redo_created_layer_id() {
            // Reserve the destination stack before restoring the layer.
            if self.past.try_reserve(1).is_err() {
                return false;
            }
            let Some(HistoryEntry::CreatedLayer(snapshot)) = self.future.last() else {
                return false;
            };
            if snapshot.metadata.id != layer_id
                || document.restore_layer_snapshot(snapshot).is_err()
            {
                return false;
            }
            let Some(entry) = self.future.pop() else {
                return false;
            };
            let cost = entry.cost_bytes();
            self.future_used = self.future_used.saturating_sub(cost);
            self.past_used = self.past_used.saturating_add(cost);
            self.past.push_back(entry);
            return true;
        }

        // The inverse tile snapshots and destination queue capacity are both
        // prepared before any document pixels are changed.
        if self.past.try_reserve(1).is_err() {
            return false;
        }
        let Some(HistoryEntry::Tiles(entry)) = self.future.pop() else {
            return false;
        };
        let Some(inverse) = swap_tiles(&entry, document) else {
            self.future.push(HistoryEntry::Tiles(entry));
            return false;
        };

        let previous_cost = entry.cost_bytes();
        self.future_used = self.future_used.saturating_sub(previous_cost);
        let inverse_cost = inverse.cost_bytes();
        if !inverse.tiles.is_empty() {
            self.past_used = self.past_used.saturating_add(inverse_cost);
            self.past.push_back(HistoryEntry::Tiles(inverse));
        }
        self.shared_budget
            .release(previous_cost.saturating_sub(inverse_cost));
        true
    }

    fn recalculate_used(&mut self) {
        self.past_used = self.past.iter().fold(0usize, |total, entry| {
            total.saturating_add(entry.cost_bytes())
        });
        self.future_used = self.future.iter().fold(0usize, |total, entry| {
            total.saturating_add(entry.cost_bytes())
        });
    }
}

impl Drop for History {
    fn drop(&mut self) {
        self.shared_budget.release(self.resident_bytes());
    }
}

fn swap_tiles(entry: &StrokeEntry, document: &mut Document) -> Option<StrokeEntry> {
    let mut inverse = Vec::new();
    inverse.try_reserve_exact(entry.tiles.len()).ok()?;

    // Count missing index entries per layer, then reserve all map capacity
    // before restoring any tile. A failed reservation leaves pixels untouched.
    let mut reserve_by_layer = Vec::<(LayerId, usize)>::new();
    reserve_by_layer.try_reserve_exact(entry.tiles.len()).ok()?;
    for snapshot in &entry.tiles {
        let store = document.layer_store_mut(snapshot.layer)?;
        if snapshot.before.is_some() && !store.contains(snapshot.coord) {
            if let Some((_, count)) = reserve_by_layer
                .iter_mut()
                .find(|(layer, _)| *layer == snapshot.layer)
            {
                *count = count.checked_add(1)?;
            } else {
                reserve_by_layer.push((snapshot.layer, 1));
            }
        }
    }

    for (layer, additional) in reserve_by_layer {
        document
            .layer_store_mut(layer)?
            .try_reserve_additional_tiles(additional)
            .ok()?;
    }

    for snapshot in &entry.tiles {
        let store = document.layer_store_mut(snapshot.layer)?;
        let current = store.shared_tile(snapshot.coord).cloned();
        match &snapshot.before {
            Some(tile) => {
                store.insert(snapshot.coord, Arc::clone(tile));
            }
            None => {
                store.remove(snapshot.coord);
            }
        }
        inverse.push(TileSnapshot {
            layer: snapshot.layer,
            coord: snapshot.coord,
            before: current,
        });
    }

    Some(StrokeEntry { tiles: inverse })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{CanvasSize, DocumentMode};

    fn document() -> (Document, LayerId) {
        let canvas = CanvasSize::new(512, 512).unwrap();
        let mut document = Document::new("history-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        (document, layer)
    }

    #[test]
    fn shared_budget_caps_history_across_sessions_and_releases_on_drop() {
        let (_, layer) = document();
        let budget = Arc::new(HistoryMemoryBudget::new(TILE_BYTES));
        let entry = |x| StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(x, 0),
                before: None,
            }],
        };

        let mut first = History::with_shared_budget(TILE_BYTES, Arc::clone(&budget));
        let mut second = History::with_shared_budget(TILE_BYTES, Arc::clone(&budget));
        assert!(first.push(entry(0)));
        assert_eq!(budget.used_bytes(), TILE_BYTES);

        // The second session cannot exceed the process-wide cap; it has no local
        // history to evict, so the new entry is rejected without over-reserving.
        assert!(!second.push(entry(1)));
        assert_eq!(budget.used_bytes(), TILE_BYTES);

        drop(first);
        assert_eq!(budget.used_bytes(), 0);
        assert!(second.push(entry(2)));
        assert_eq!(budget.used_bytes(), TILE_BYTES);
        drop(second);
        assert_eq!(budget.used_bytes(), 0);
    }

    #[test]
    fn rejected_shared_budget_push_preserves_existing_undo_entries() {
        let (_, layer) = document();
        let shared = Arc::new(HistoryMemoryBudget::new(TILE_BYTES));
        let mut history = History::with_shared_budget(TILE_BYTES * 2, Arc::clone(&shared));
        let one_tile = || StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(0, 0),
                before: None,
            }],
        };
        let two_tiles = || StrokeEntry {
            tiles: vec![
                TileSnapshot {
                    layer,
                    coord: TileCoord::new(0, 0),
                    before: None,
                },
                TileSnapshot {
                    layer,
                    coord: TileCoord::new(1, 0),
                    before: None,
                },
            ],
        };

        assert!(history.push(one_tile()));
        assert!(!history.push(two_tiles()));

        assert!(history.can_undo());
        assert_eq!(history.resident_bytes(), TILE_BYTES);
        assert_eq!(shared.used_bytes(), TILE_BYTES);
    }

    #[test]
    fn rejected_committed_stroke_clears_stale_undo_and_redo_entries() {
        let (mut document, layer) = document();
        let shared = Arc::new(HistoryMemoryBudget::new(TILE_BYTES));
        let mut history = History::with_shared_budget(TILE_BYTES * 2, Arc::clone(&shared));

        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        assert!(history.push(StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(0, 0),
                before: None,
            }],
        }));
        assert!(history.undo(&mut document));
        assert!(history.can_redo());
        assert_eq!(document.layer_store(layer).unwrap().pixel(10, 10)[3], 0);

        // A new committed stroke touches two tiles while the old Redo snapshot
        // occupies the entire shared history budget.
        document.set_pixel(layer.0, 20, 20, 0xFF00_FF00).unwrap();
        document.set_pixel(layer.0, 300, 20, 0xFF00_FF00).unwrap();
        assert!(!history.push_committed_stroke(StrokeEntry {
            tiles: vec![
                TileSnapshot {
                    layer,
                    coord: TileCoord::new(0, 0),
                    before: None,
                },
                TileSnapshot {
                    layer,
                    coord: TileCoord::new(1, 0),
                    before: None,
                },
            ],
        }));

        assert!(!history.can_undo());
        assert!(!history.can_redo());
        assert_eq!(history.resident_bytes(), 0);
        assert_eq!(shared.used_bytes(), 0);
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(20, 20),
            [0, 255, 0, 255]
        );
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(300, 20),
            [0, 255, 0, 255]
        );
    }

    #[test]
    fn rejected_shared_budget_push_preserves_existing_redo_entries() {
        let (mut document, layer) = document();
        let shared = Arc::new(HistoryMemoryBudget::new(TILE_BYTES));
        let mut history = History::with_shared_budget(TILE_BYTES * 2, Arc::clone(&shared));
        let one_tile = || StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(0, 0),
                before: None,
            }],
        };
        let two_tiles = || StrokeEntry {
            tiles: vec![
                TileSnapshot {
                    layer,
                    coord: TileCoord::new(0, 0),
                    before: None,
                },
                TileSnapshot {
                    layer,
                    coord: TileCoord::new(1, 0),
                    before: None,
                },
            ],
        };

        assert!(history.push(one_tile()));
        assert!(history.undo(&mut document));
        assert!(history.can_redo());
        assert!(!history.push(two_tiles()));

        assert!(history.can_redo());
        assert_eq!(history.resident_bytes(), TILE_BYTES);
        assert_eq!(shared.used_bytes(), TILE_BYTES);
    }

    #[test]
    fn shared_budget_releases_redo_branch_when_a_new_edit_is_pushed() {
        let (mut document, layer) = document();
        let budget = Arc::new(HistoryMemoryBudget::new(TILE_BYTES * 2));
        let mut history = History::with_shared_budget(TILE_BYTES * 2, Arc::clone(&budget));
        let entry = |x| StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(x, 0),
                before: None,
            }],
        };

        assert!(history.push(entry(0)));
        assert_eq!(budget.used_bytes(), TILE_BYTES);
        assert!(history.undo(&mut document));
        assert_eq!(budget.used_bytes(), TILE_BYTES);
        assert!(history.push(entry(1)));
        assert_eq!(budget.used_bytes(), TILE_BYTES);
        assert_eq!(history.resident_bytes(), TILE_BYTES);
    }

    #[test]
    fn undo_and_redo_restore_document_owned_tiles() {
        let (mut document, layer) = document();
        let before = document.layer_store(layer).unwrap().snapshot();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        let coord = TileCoord::new(0, 0);
        let entry = StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord,
                before: before.shared_tile(coord).cloned(),
            }],
        };
        let mut history = History::new(DEFAULT_BUDGET);
        assert!(history.push(entry));
        assert!(history.undo(&mut document));
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(10, 10),
            [0, 0, 0, 0]
        );
        assert!(history.can_redo());
        assert!(history.redo(&mut document));
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(10, 10),
            [255, 0, 0, 255]
        );
    }

    #[test]
    fn removing_a_layer_removes_its_undo_entries() {
        let (mut document, layer) = document();
        let entry = StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(0, 0),
                before: None,
            }],
        };
        let mut history = History::new(DEFAULT_BUDGET);
        assert!(history.push(entry));
        history.remove_layer(layer);
        document.remove_layer(layer).unwrap();
        assert!(!history.can_undo());
        assert!(!history.undo(&mut document));
    }

    #[test]
    fn oversized_entries_are_not_retained_beyond_budget() {
        let (mut document, layer) = document();
        let before = document.layer_store(layer).unwrap().snapshot();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_FFFF).unwrap();
        let entry = StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(0, 0),
                before: before.shared_tile(TileCoord::new(0, 0)).cloned(),
            }],
        };
        let mut history = History::new(0);
        assert!(!history.push(entry));
        assert!(!history.can_undo());
    }
    #[test]
    fn budget_eviction_discards_oldest_undo_entries_without_shifting_the_queue() {
        let (_, layer) = document();
        let entry = |x| StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(x, 0),
                before: None,
            }],
        };
        let mut history = History::new(TILE_BYTES * 2);

        assert!(history.push(entry(0)));
        assert!(history.push(entry(1)));
        assert!(history.push(entry(2)));

        assert_eq!(history.past.len(), 2);
        let HistoryEntry::Tiles(first) = history.past.front().unwrap() else {
            panic!("expected tile history");
        };
        let HistoryEntry::Tiles(last) = history.past.back().unwrap() else {
            panic!("expected tile history");
        };
        assert_eq!(first.tiles[0].coord, TileCoord::new(1, 0));
        assert_eq!(last.tiles[0].coord, TileCoord::new(2, 0));
        assert_eq!(history.resident_bytes(), TILE_BYTES * 2);
    }

    #[test]
    fn new_edit_discards_redo_snapshots_and_updates_the_budget_incrementally() {
        let (mut document, layer) = document();
        let mut history = History::new(TILE_BYTES * 3);
        let before = document.layer_store(layer).unwrap().snapshot();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        let coord = TileCoord::new(0, 0);

        assert!(history.push(StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord,
                before: before.shared_tile(coord).cloned(),
            }],
        }));
        assert_eq!(history.resident_bytes(), TILE_BYTES);

        assert!(history.undo(&mut document));
        assert!(history.can_redo());
        assert_eq!(history.resident_bytes(), TILE_BYTES);

        assert!(history.push(StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord: TileCoord::new(1, 0),
                before: None,
            }],
        }));
        assert!(!history.can_redo());
        assert_eq!(history.past.len(), 1);
        assert_eq!(history.future.len(), 0);
        assert_eq!(history.resident_bytes(), TILE_BYTES);
    }

    #[test]
    fn resident_bytes_follow_snapshots_through_undo_and_redo() {
        let (mut document, layer) = document();
        let mut history = History::new(DEFAULT_BUDGET);
        let before = document.layer_store(layer).unwrap().snapshot();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        let coord = TileCoord::new(0, 0);

        assert!(history.push(StrokeEntry {
            tiles: vec![TileSnapshot {
                layer,
                coord,
                before: before.shared_tile(coord).cloned()
            }],
        }));
        assert_eq!(history.resident_bytes(), TILE_BYTES);
        assert_eq!(history.budget_bytes(), DEFAULT_BUDGET);

        assert!(history.undo(&mut document));
        assert_eq!(
            history.resident_bytes(),
            TILE_BYTES,
            "redo retains the inverse snapshot"
        );
        assert!(history.redo(&mut document));
        assert_eq!(history.resident_bytes(), TILE_BYTES);
    }
}
