//! Document model: canvas geometry, sparse raster layers and document metadata.

use crate::error::{Result, RpxError};
use crate::raster_layer::{LayerId, LayerMeta};
use core_raster::{
    TileCoord, TileMemoryBudget, TileStore, TileStoreInsertError, TileStoreMutationError,
};
use std::sync::Arc;

pub const TILE_SIZE: u32 = 256;
pub const MAX_CANVAS_DIMENSION: u32 = 32_768;
pub const MAX_CANVAS_PIXELS: u64 = 1 << 30;
pub const BYTES_PER_PIXEL: u64 = 4;
pub const MAX_NAME_CHARS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentMode {
    Raster,
    Vector,
}

impl DocumentMode {
    pub fn to_wire(self) -> i32 {
        match self {
            DocumentMode::Raster => 0,
            DocumentMode::Vector => 1,
        }
    }
    pub fn from_wire(value: i32) -> Result<Self> {
        match value {
            0 => Ok(Self::Raster),
            1 => Ok(Self::Vector),
            other => Err(RpxError::InvalidArgument(format!(
                "unknown document mode {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileGrid {
    pub tiles_x: u32,
    pub tiles_y: u32,
}

impl TileGrid {
    pub fn total(&self) -> u64 {
        u64::from(self.tiles_x) * u64::from(self.tiles_y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasSize {
    width: u32,
    height: u32,
}

impl CanvasSize {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(RpxError::InvalidArgument(
                "canvas width and height must be positive".into(),
            ));
        }
        let pixels = u64::from(width) * u64::from(height);
        if width > MAX_CANVAS_DIMENSION
            || height > MAX_CANVAS_DIMENSION
            || pixels > MAX_CANVAS_PIXELS
        {
            return Err(RpxError::CanvasTooLarge {
                width,
                height,
                max_dimension: MAX_CANVAS_DIMENSION,
                max_pixels: MAX_CANVAS_PIXELS,
            });
        }
        Ok(Self { width, height })
    }

    pub fn from_signed(width: i32, height: i32) -> Result<Self> {
        let width = u32::try_from(width)
            .map_err(|_| RpxError::InvalidArgument(format!("negative canvas width {width}")))?;
        let height = u32::try_from(height)
            .map_err(|_| RpxError::InvalidArgument(format!("negative canvas height {height}")))?;
        Self::new(width, height)
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn pixel_count(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
    pub fn dense_rgba_bytes(&self) -> u64 {
        self.pixel_count() * BYTES_PER_PIXEL
    }
    pub fn tile_grid(&self) -> TileGrid {
        TileGrid {
            tiles_x: self.width.div_ceil(TILE_SIZE),
            tiles_y: self.height.div_ceil(TILE_SIZE),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentInfo {
    pub mode: DocumentMode,
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub tiles_total: u64,
    pub tiles_allocated: u64,
    pub dense_rgba_bytes: u64,
}

impl DocumentInfo {
    pub const WIRE_VERSION: i64 = 1;
    pub const WIRE_LEN: usize = 10;

    pub fn to_wire(&self) -> [i64; Self::WIRE_LEN] {
        [
            Self::WIRE_VERSION,
            i64::from(self.mode.to_wire()),
            i64::from(self.width),
            i64::from(self.height),
            i64::from(self.tile_size),
            i64::from(self.tiles_x),
            i64::from(self.tiles_y),
            self.tiles_total as i64,
            self.tiles_allocated as i64,
            self.dense_rgba_bytes as i64,
        ]
    }
}

/// A bounded snapshot of one layer used by atomic layer-level Undo/Redo.
#[derive(Debug)]
pub struct DocumentLayerSnapshot {
    pub metadata: LayerMeta,
    pub index: usize,
    pub store: TileStore,
}

/// Prepared, allocation-complete state for a Merge Down operation.
/// The fields are private so a prepared merge cannot be modified by the UI.
pub struct PreparedLayerMerge {
    lower_layer: LayerId,
    upper_layer: LayerId,
    merged_store: TileStore,
    merged_visible: bool,
}

/// The document is the single source of truth for layer metadata and raster pixels.
#[derive(Debug)]
pub struct Document {
    name: String,
    mode: DocumentMode,
    canvas: CanvasSize,
    next_layer_id: u64,
    pub layer_order: Vec<crate::raster_layer::LayerId>,
    pub layers:
        std::collections::HashMap<crate::raster_layer::LayerId, crate::raster_layer::LayerMeta>,
    stores: std::collections::HashMap<crate::raster_layer::LayerId, TileStore>,
    tile_memory_budget: Option<Arc<TileMemoryBudget>>,
}

impl Document {
    /// Creates an unbudgeted document for model-only callers and tests.
    pub fn new(name: &str, mode: DocumentMode, canvas: CanvasSize) -> Result<Self> {
        Self::new_internal(name, mode, canvas, None)
    }

    /// Creates a document whose unique raster-tile payloads are charged to a
    /// shared Engine budget. COW snapshots keep their original allocation lease.
    pub fn new_with_tile_memory_budget(
        name: &str,
        mode: DocumentMode,
        canvas: CanvasSize,
        budget: Arc<TileMemoryBudget>,
    ) -> Result<Self> {
        Self::new_internal(name, mode, canvas, Some(budget))
    }

    fn new_internal(
        name: &str,
        mode: DocumentMode,
        canvas: CanvasSize,
        tile_memory_budget: Option<Arc<TileMemoryBudget>>,
    ) -> Result<Self> {
        let name = name.trim();
        if name.is_empty() {
            return Err(RpxError::InvalidArgument(
                "document name must not be empty".into(),
            ));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(RpxError::InvalidArgument(format!(
                "document name is longer than {MAX_NAME_CHARS} characters"
            )));
        }
        if name.chars().any(char::is_control) {
            return Err(RpxError::InvalidArgument(
                "document name must not contain control characters".into(),
            ));
        }
        if mode == DocumentMode::Vector {
            return Err(RpxError::Unsupported(
                "core-model::Document stores raster tiles only; use core-vector::VectorDocument for vector scenes",
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            mode,
            canvas,
            next_layer_id: 1,
            layer_order: Vec::new(),
            layers: std::collections::HashMap::new(),
            stores: std::collections::HashMap::new(),
            tile_memory_budget,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn mode(&self) -> DocumentMode {
        self.mode
    }
    pub fn canvas(&self) -> CanvasSize {
        self.canvas
    }

    /// Makes a fallible copy-on-write candidate for atomic recovery replay.
    /// Tile payloads remain shared until a recovered delta replaces them.
    pub(crate) fn try_clone_for_recovery(&self) -> Result<Self> {
        let mut name = String::new();
        name.try_reserve_exact(self.name.len()).map_err(|error| {
            RpxError::Internal(format!("unable to reserve recovery document name: {error}"))
        })?;
        name.push_str(&self.name);

        let mut layer_order = Vec::new();
        layer_order
            .try_reserve_exact(self.layer_order.len())
            .map_err(|error| {
                RpxError::Internal(format!("unable to reserve recovery layer order: {error}"))
            })?;
        layer_order.extend_from_slice(&self.layer_order);

        let mut layers = std::collections::HashMap::new();
        layers.try_reserve(self.layers.len()).map_err(|error| {
            RpxError::Internal(format!(
                "unable to reserve recovery layer metadata: {error}"
            ))
        })?;
        for (id, metadata) in &self.layers {
            layers.insert(*id, metadata.try_clone()?);
        }

        let mut stores = std::collections::HashMap::new();
        stores.try_reserve(self.stores.len()).map_err(|error| {
            RpxError::Internal(format!("unable to reserve recovery layer stores: {error}"))
        })?;
        for (id, store) in &self.stores {
            let snapshot = store.try_snapshot().map_err(|error| {
                RpxError::Internal(format!(
                    "unable to snapshot recovery tiles for layer {}: {error}",
                    id.0
                ))
            })?;
            stores.insert(*id, snapshot);
        }

        Ok(Self {
            name,
            mode: self.mode,
            canvas: self.canvas,
            next_layer_id: self.next_layer_id,
            layer_order,
            layers,
            stores,
            tile_memory_budget: self.tile_memory_budget.as_ref().map(Arc::clone),
        })
    }

    pub fn add_layer(&mut self, name: &str) -> Result<crate::raster_layer::LayerId> {
        use crate::raster_layer::{LayerId, LayerMeta};

        // Do not impose an arbitrary document-wide layer count. Reserve the
        // metadata/order containers explicitly so allocation failure is returned
        // before semantic document state is mutated.
        let id = LayerId(self.next_layer_id);
        let next_layer_id = self
            .next_layer_id
            .checked_add(1)
            .ok_or_else(|| RpxError::Internal("layer ID space exhausted".into()))?;
        let meta = LayerMeta::new(id, name)?;

        self.layers.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve layer metadata: {error}"))
        })?;
        self.stores.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve layer tile store: {error}"))
        })?;
        self.layer_order.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve layer order: {error}"))
        })?;

        let store = match &self.tile_memory_budget {
            Some(budget) => TileStore::with_budget(Arc::clone(budget)),
            None => TileStore::new(),
        };
        self.layers.insert(id, meta);
        self.stores.insert(id, store);
        self.layer_order.push(id);
        self.next_layer_id = next_layer_id;
        Ok(id)
    }

    /// Duplicates a layer using copy-on-write tile storage and inserts the copy above it.
    /// The duplicate preserves visibility, lock state and opacity but receives a fresh stable ID.
    pub fn duplicate_layer(&mut self, id: LayerId, name: &str) -> Result<LayerId> {
        let source = self
            .layers
            .get(&id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        let source_index = self
            .layer_index(id)
            .ok_or_else(|| RpxError::Internal(format!("layer {} has no order entry", id.0)))?;
        let mut metadata = source.try_clone()?;
        let store = self
            .stores
            .get(&id)
            .ok_or_else(|| RpxError::Internal(format!("layer {} has no tile store", id.0)))?
            .try_snapshot()
            .map_err(|error| {
                RpxError::Internal(format!(
                    "unable to snapshot layer {} for duplication: {error}",
                    id.0
                ))
            })?;

        let duplicate_id = LayerId(self.next_layer_id);
        let next_layer_id = self
            .next_layer_id
            .checked_add(1)
            .ok_or_else(|| RpxError::Internal("layer ID space exhausted".into()))?;
        metadata.id = duplicate_id;
        metadata.rename(name)?;

        self.layers.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!(
                "unable to reserve duplicated layer metadata: {error}"
            ))
        })?;
        self.stores.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!(
                "unable to reserve duplicated layer storage: {error}"
            ))
        })?;
        self.layer_order.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve duplicated layer order: {error}"))
        })?;

        self.layers.insert(duplicate_id, metadata);
        self.stores.insert(duplicate_id, store);
        self.layer_order.insert(source_index + 1, duplicate_id);
        self.next_layer_id = next_layer_id;
        Ok(duplicate_id)
    }

    pub fn remove_layer(&mut self, id: crate::raster_layer::LayerId) -> Result<()> {
        let _ = self.take_layer_snapshot(id)?;
        Ok(())
    }

    /// Returns the current bottom-to-top index of a layer.
    pub fn layer_index(&self, id: LayerId) -> Option<usize> {
        self.layer_order
            .iter()
            .position(|candidate| *candidate == id)
    }

    /// Retains an immutable COW snapshot of a layer without changing the document.
    pub fn snapshot_layer(&self, id: LayerId) -> Result<DocumentLayerSnapshot> {
        let metadata = self
            .layers
            .get(&id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?
            .try_clone()?;
        let index = self
            .layer_index(id)
            .ok_or_else(|| RpxError::Internal(format!("layer {} has no order entry", id.0)))?;
        let store = self
            .stores
            .get(&id)
            .ok_or_else(|| RpxError::Internal(format!("layer {} has no tile store", id.0)))?
            .try_snapshot()
            .map_err(|error| {
                RpxError::Internal(format!(
                    "unable to snapshot layer {} tile index: {error}",
                    id.0
                ))
            })?;
        Ok(DocumentLayerSnapshot {
            metadata,
            index,
            store,
        })
    }

    /// Removes a layer and moves its complete current state into a snapshot.
    pub fn take_layer_snapshot(&mut self, id: LayerId) -> Result<DocumentLayerSnapshot> {
        let index = self
            .layer_index(id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        if !self.layers.contains_key(&id) || !self.stores.contains_key(&id) {
            return Err(RpxError::Internal(format!(
                "layer {} is missing metadata or tile storage",
                id.0
            )));
        }
        let metadata = self
            .layers
            .remove(&id)
            .ok_or_else(|| RpxError::Internal(format!("layer {} metadata disappeared", id.0)))?;
        let store = self
            .stores
            .remove(&id)
            .ok_or_else(|| RpxError::Internal(format!("layer {} tile store disappeared", id.0)))?;
        self.layer_order.remove(index);
        Ok(DocumentLayerSnapshot {
            metadata,
            index,
            store,
        })
    }

    /// Builds a budgeted, transactional Merge Down candidate for adjacent raster layers.
    /// The lower layer is the destination and the upper layer is composited over it.
    pub fn prepare_layer_merge(
        &self,
        lower_id: LayerId,
        upper_id: LayerId,
    ) -> Result<PreparedLayerMerge> {
        if self.mode != DocumentMode::Raster {
            return Err(RpxError::InvalidArgument(
                "Merge Down is available only for raster documents".into(),
            ));
        }
        let lower_index = self
            .layer_index(lower_id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", lower_id.0)))?;
        let upper_index = self
            .layer_index(upper_id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", upper_id.0)))?;
        if upper_index != lower_index + 1 {
            return Err(RpxError::InvalidArgument(
                "Merge Down requires the active layer to sit directly above its destination".into(),
            ));
        }

        let lower = self.layers.get(&lower_id).ok_or_else(|| {
            RpxError::Internal(format!("layer {} metadata is missing", lower_id.0))
        })?;
        let upper = self.layers.get(&upper_id).ok_or_else(|| {
            RpxError::Internal(format!("layer {} metadata is missing", upper_id.0))
        })?;
        if lower.locked || upper.locked {
            return Err(RpxError::InvalidArgument(
                "unlock both layers before merging them".into(),
            ));
        }
        if !lower.opacity.is_finite()
            || !(0.0..=1.0).contains(&lower.opacity)
            || !upper.opacity.is_finite()
            || !(0.0..=1.0).contains(&upper.opacity)
        {
            return Err(RpxError::InvalidArgument(
                "layer opacity is invalid; refusing to merge".into(),
            ));
        }

        let lower_store = self.stores.get(&lower_id).ok_or_else(|| {
            RpxError::Internal(format!("layer {} tile store is missing", lower_id.0))
        })?;
        let upper_store = self.stores.get(&upper_id).ok_or_else(|| {
            RpxError::Internal(format!("layer {} tile store is missing", upper_id.0))
        })?;
        let destination_opacity = if lower.visible { lower.opacity } else { 0.0 };
        let source_opacity = if upper.visible { upper.opacity } else { 0.0 };
        let merged_store = lower_store
            .try_composite_over(upper_store, destination_opacity, source_opacity)
            .map_err(|error| match error {
                TileStoreMutationError::BudgetExceeded(error) => RpxError::ResourceLimit {
                    requested_bytes: error.requested_bytes,
                    budget_bytes: error.budget_bytes,
                },
                TileStoreMutationError::Allocation(error) => RpxError::Internal(format!(
                    "unable to allocate merged raster tile storage: {error}"
                )),
                TileStoreMutationError::InvariantViolation => RpxError::Internal(
                    "merged raster tile store violated its mutable-access invariant".into(),
                ),
            })?;

        Ok(PreparedLayerMerge {
            lower_layer: lower_id,
            upper_layer: upper_id,
            merged_store,
            merged_visible: lower.visible || upper.visible,
        })
    }

    /// Commits a previously prepared merge. All validation is completed before
    /// the document is changed; the remaining operations only move existing state.
    pub fn commit_layer_merge(&mut self, prepared: PreparedLayerMerge) -> Result<()> {
        let lower_index = self.layer_index(prepared.lower_layer).ok_or_else(|| {
            RpxError::InvalidArgument("merge destination layer disappeared".into())
        })?;
        let upper_index = self
            .layer_index(prepared.upper_layer)
            .ok_or_else(|| RpxError::InvalidArgument("merge source layer disappeared".into()))?;
        if upper_index != lower_index + 1
            || !self.layers.contains_key(&prepared.lower_layer)
            || !self.layers.contains_key(&prepared.upper_layer)
            || !self.stores.contains_key(&prepared.lower_layer)
            || !self.stores.contains_key(&prepared.upper_layer)
        {
            return Err(RpxError::InvalidArgument(
                "the layer stack changed before Merge Down could commit".into(),
            ));
        }

        self.layers.remove(&prepared.upper_layer);
        self.stores.remove(&prepared.upper_layer);
        self.layer_order.remove(upper_index);
        self.stores
            .insert(prepared.lower_layer, prepared.merged_store);
        if let Some(lower) = self.layers.get_mut(&prepared.lower_layer) {
            lower.visible = prepared.merged_visible;
            lower.opacity = 1.0;
        }
        Ok(())
    }

    /// Exchanges a live layer with an optional snapshot.
    ///
    /// Some(snapshot) restores or replaces a layer; None removes the live layer.
    /// The snapshot slot receives the previous live state, making the operation
    /// reversible without cloning tile payloads.
    pub fn exchange_layer_snapshot(
        &mut self,
        id: LayerId,
        snapshot: &mut Option<DocumentLayerSnapshot>,
    ) -> Result<()> {
        if snapshot
            .as_ref()
            .is_some_and(|candidate| candidate.metadata.id != id)
        {
            return Err(RpxError::InvalidArgument(
                "layer snapshot ID does not match the exchange target".into(),
            ));
        }
        let current_exists = self.layer_index(id).is_some();
        if snapshot.is_none() && !current_exists {
            return Err(RpxError::InvalidArgument(format!(
                "layer {} is absent from both the document and its history snapshot",
                id.0
            )));
        }
        if snapshot.is_some() && !current_exists {
            self.layers.try_reserve(1).map_err(|error| {
                RpxError::Internal(format!(
                    "unable to reserve exchanged layer metadata: {error}"
                ))
            })?;
            self.stores.try_reserve(1).map_err(|error| {
                RpxError::Internal(format!(
                    "unable to reserve exchanged layer storage: {error}"
                ))
            })?;
            self.layer_order.try_reserve(1).map_err(|error| {
                RpxError::Internal(format!("unable to reserve exchanged layer order: {error}"))
            })?;
        }

        let previous = if current_exists {
            Some(self.take_layer_snapshot(id)?)
        } else {
            None
        };
        if let Some(target) = snapshot.take() {
            let index = target.index.min(self.layer_order.len());
            self.layers.insert(id, target.metadata);
            self.stores.insert(id, target.store);
            self.layer_order.insert(index, id);
        }
        *snapshot = previous;
        Ok(())
    }

    /// Restores a layer snapshot at its original document order without reusing IDs.
    /// All fallible container reservations happen before semantic state is mutated.
    pub fn restore_layer_snapshot(&mut self, snapshot: &DocumentLayerSnapshot) -> Result<()> {
        let id = snapshot.metadata.id;
        if self.layers.contains_key(&id) || self.stores.contains_key(&id) {
            return Err(RpxError::InvalidArgument(format!(
                "layer {} already exists",
                id.0
            )));
        }
        let restore_index = snapshot.index.min(self.layer_order.len());
        let next_layer_id =
            id.0.checked_add(1)
                .ok_or_else(|| RpxError::Internal("layer ID space exhausted".into()))?;
        let mut metadata = snapshot.metadata.try_clone()?;
        if !snapshot.metadata.opacity.is_finite()
            || !(0.0..=1.0).contains(&snapshot.metadata.opacity)
        {
            return Err(RpxError::InvalidArgument(
                "layer snapshot opacity is invalid".into(),
            ));
        }
        metadata.visible = snapshot.metadata.visible;
        metadata.locked = snapshot.metadata.locked;
        metadata.opacity = snapshot.metadata.opacity;
        self.layers.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!(
                "unable to reserve restored layer metadata: {error}"
            ))
        })?;
        self.stores.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve restored layer storage: {error}"))
        })?;
        self.layer_order.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve restored layer order: {error}"))
        })?;
        let store = snapshot.store.try_snapshot().map_err(|error| {
            RpxError::Internal(format!(
                "unable to restore layer {} tile index: {error}",
                id.0
            ))
        })?;
        self.layers.insert(id, metadata);
        self.stores.insert(id, store);
        self.layer_order.insert(restore_index, id);
        self.next_layer_id = self.next_layer_id.max(next_layer_id);
        Ok(())
    }

    /// Renames a layer after validating and trimming its new name.
    pub fn rename_layer(&mut self, id: crate::raster_layer::LayerId, name: &str) -> Result<()> {
        let layer = self
            .layers
            .get_mut(&id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        layer.rename(name)
    }

    /// Moves a layer to a zero-based index in bottom-to-top document order.
    ///
    /// Index 0 is the bottom-most layer; the last index is the top-most layer.
    /// Pixel storage, metadata and stable layer IDs are unchanged.
    pub fn move_layer(
        &mut self,
        id: crate::raster_layer::LayerId,
        target_index: usize,
    ) -> Result<()> {
        let current_index = self
            .layer_order
            .iter()
            .position(|layer| *layer == id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        if target_index >= self.layer_order.len() {
            return Err(RpxError::InvalidArgument(format!(
                "target layer index {target_index} is out of range"
            )));
        }
        if current_index == target_index {
            return Ok(());
        }
        let moved = self.layer_order.remove(current_index);
        self.layer_order.insert(target_index, moved);
        Ok(())
    }

    pub fn layer(
        &self,
        id: crate::raster_layer::LayerId,
    ) -> Option<&crate::raster_layer::LayerMeta> {
        self.layers.get(&id)
    }

    pub fn layer_mut(
        &mut self,
        id: crate::raster_layer::LayerId,
    ) -> Option<&mut crate::raster_layer::LayerMeta> {
        self.layers.get_mut(&id)
    }

    pub fn layer_ids(&self) -> &[crate::raster_layer::LayerId] {
        &self.layer_order
    }

    pub fn layer_store(&self, id: crate::raster_layer::LayerId) -> Option<&TileStore> {
        self.stores.get(&id)
    }

    pub fn layer_store_mut(&mut self, id: crate::raster_layer::LayerId) -> Option<&mut TileStore> {
        self.stores.get_mut(&id)
    }

    /// Adds one layer while restoring a stable ID from a validated project archive.
    /// This is crate-private: external callers must use normal monotonic add_layer IDs.
    pub(crate) fn add_project_layer(
        &mut self,
        id: LayerId,
        name: &str,
        visible: bool,
        locked: bool,
        opacity: f32,
    ) -> Result<()> {
        if id.0 == 0 || self.layers.contains_key(&id) || self.stores.contains_key(&id) {
            return Err(RpxError::InvalidArgument(format!(
                "project contains an invalid or duplicate layer ID {}",
                id.0
            )));
        }
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(RpxError::InvalidArgument(
                "project layer opacity is invalid".into(),
            ));
        }
        let next_layer_id = id.0.checked_add(1).ok_or_else(|| {
            RpxError::InvalidArgument("project layer ID space is exhausted".into())
        })?;
        let mut metadata = LayerMeta::new(id, name)?;
        metadata.visible = visible;
        metadata.locked = locked;
        metadata.opacity = opacity;

        self.layers.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve project layer metadata: {error}"))
        })?;
        self.stores.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve project layer storage: {error}"))
        })?;
        self.layer_order.try_reserve(1).map_err(|error| {
            RpxError::Internal(format!("unable to reserve project layer order: {error}"))
        })?;

        let store = match &self.tile_memory_budget {
            Some(budget) => TileStore::with_budget(Arc::clone(budget)),
            None => TileStore::new(),
        };
        self.layers.insert(id, metadata);
        self.stores.insert(id, store);
        self.layer_order.push(id);
        self.next_layer_id = self.next_layer_id.max(next_layer_id);
        Ok(())
    }

    /// Restores one validated, exact-size tile payload into a project candidate.
    /// Any failure is returned before the caller publishes the candidate document.
    pub(crate) fn insert_project_tile(
        &mut self,
        layer: LayerId,
        coord: TileCoord,
        bytes: &[u8],
    ) -> Result<()> {
        let grid = self.canvas.tile_grid();
        if coord.x >= grid.tiles_x || coord.y >= grid.tiles_y {
            return Err(RpxError::InvalidArgument(format!(
                "project tile coordinate ({}, {}) is outside the canvas tile grid",
                coord.x, coord.y
            )));
        }
        let store = self.stores.get_mut(&layer).ok_or_else(|| {
            RpxError::InvalidArgument(format!("project tile references missing layer {}", layer.0))
        })?;
        match store.try_insert_tile_bytes(coord, bytes) {
            Ok(true) => Ok(()),
            Ok(false) => Err(RpxError::InvalidArgument(
                "project archive contains an unnecessary fully-transparent tile".into(),
            )),
            Err(TileStoreInsertError::BudgetExceeded(error)) => Err(RpxError::ResourceLimit {
                requested_bytes: error.requested_bytes,
                budget_bytes: error.budget_bytes,
            }),
            Err(TileStoreInsertError::Allocation(error)) => Err(RpxError::Internal(format!(
                "unable to reserve project tile storage: {error}"
            ))),
            Err(TileStoreInsertError::InvalidLength { expected, actual }) => {
                Err(RpxError::InvalidArgument(format!(
                    "project tile has {actual} bytes; expected {expected}"
                )))
            }
            Err(TileStoreInsertError::DuplicateCoordinate) => Err(RpxError::InvalidArgument(
                "project archive contains a duplicate tile coordinate".into(),
            )),
        }
    }

    /// Writes an ARGB8888 pixel into an existing raster layer.
    /// Returns false for coordinates outside the canvas; invalid layers are errors.
    pub fn set_pixel(&mut self, layer_id: u64, px: u32, py: u32, argb: u32) -> Result<bool> {
        let id = crate::raster_layer::LayerId(layer_id);
        let layer = self
            .layers
            .get(&id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {layer_id} not found")))?;
        if layer.locked {
            return Err(RpxError::InvalidArgument(format!(
                "layer {layer_id} is locked"
            )));
        }
        if px >= self.canvas.width() || py >= self.canvas.height() {
            return Ok(false);
        }
        let straight = [
            ((argb >> 16) & 0xFF) as u8,
            ((argb >> 8) & 0xFF) as u8,
            (argb & 0xFF) as u8,
            ((argb >> 24) & 0xFF) as u8,
        ];
        let store = self.stores.get_mut(&id).ok_or_else(|| {
            RpxError::Internal("layer metadata exists without a raster tile store".into())
        })?;
        store
            .try_set_pixel(px, py, core_raster::premultiply(straight))
            .map_err(|error| match error {
                core_raster::TileStoreMutationError::BudgetExceeded(error) => {
                    RpxError::ResourceLimit {
                        requested_bytes: error.requested_bytes,
                        budget_bytes: error.budget_bytes,
                    }
                }
                core_raster::TileStoreMutationError::Allocation(error) => RpxError::Internal(
                    format!("unable to reserve raster tile index memory: {error}"),
                ),
                core_raster::TileStoreMutationError::InvariantViolation => RpxError::Internal(
                    "raster tile store mutable-access invariant was violated".into(),
                ),
            })?;
        Ok(true)
    }

    pub fn tiles_allocated(&self) -> u64 {
        self.stores.values().map(|store| store.len() as u64).sum()
    }

    /// Logical pixel-storage bytes held by the document's layer stores.
    ///
    /// Copy-on-write tiles shared with history snapshots are counted here and
    /// in history accounting as well; this is a conservative budget estimate,
    /// not a unique-allocation or process-RSS measurement.
    pub fn resident_tile_bytes(&self) -> usize {
        self.stores
            .values()
            .map(TileStore::resident_bytes)
            .fold(0usize, usize::saturating_add)
    }

    /// Engine-wide unique tile-payload usage and limit, when this document is
    /// attached to a budgeted Engine. Unlike resident_tile_bytes, shared Arc
    /// allocations are counted exactly once across documents and snapshots.
    pub fn tile_memory_usage(&self) -> Option<(usize, usize)> {
        self.tile_memory_budget
            .as_ref()
            .map(|budget| (budget.used_bytes(), budget.limit_bytes()))
    }

    pub fn set_layer_visible(
        &mut self,
        id: crate::raster_layer::LayerId,
        visible: bool,
    ) -> Result<()> {
        let layer = self
            .layer_mut(id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        layer.visible = visible;
        Ok(())
    }

    pub fn set_layer_opacity(
        &mut self,
        id: crate::raster_layer::LayerId,
        opacity: f32,
    ) -> Result<()> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(RpxError::InvalidArgument(
                "layer opacity must be finite and between 0 and 1".into(),
            ));
        }
        let layer = self
            .layer_mut(id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        layer.opacity = opacity;
        Ok(())
    }

    /// Prevents painting and direct pixel writes to this layer until it is unlocked.
    /// Locking is metadata-only and never changes existing pixels.
    pub fn set_layer_locked(
        &mut self,
        id: crate::raster_layer::LayerId,
        locked: bool,
    ) -> Result<()> {
        let layer = self
            .layer_mut(id)
            .ok_or_else(|| RpxError::InvalidArgument(format!("layer {} not found", id.0)))?;
        layer.locked = locked;
        Ok(())
    }

    pub fn info(&self) -> DocumentInfo {
        let grid = self.canvas.tile_grid();
        DocumentInfo {
            mode: self.mode,
            width: self.canvas.width(),
            height: self.canvas.height(),
            tile_size: TILE_SIZE,
            tiles_x: grid.tiles_x,
            tiles_y: grid.tiles_y,
            tiles_total: grid.total(),
            tiles_allocated: self.tiles_allocated(),
            dense_rgba_bytes: self.canvas.dense_rgba_bytes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> CanvasSize {
        CanvasSize::new(w, h).unwrap()
    }

    #[test]
    fn canvas_8000_square_matches_the_spec_numbers() {
        let c = canvas(8000, 8000);
        assert_eq!(c.dense_rgba_bytes(), 256_000_000);
        let grid = c.tile_grid();
        assert_eq!((grid.tiles_x, grid.tiles_y), (32, 32));
        assert_eq!(grid.total(), 1024);
    }

    #[test]
    fn locked_layer_rejects_direct_pixel_writes_without_changing_existing_pixels() {
        let mut document =
            Document::new("locked-layer-test", DocumentMode::Raster, canvas(32, 32)).unwrap();
        let layer = document.add_layer("Protected").unwrap();

        document.set_pixel(layer.0, 4, 5, 0xFFFF_0000).unwrap();
        let before = document.layer_store(layer).unwrap().pixel(4, 5);
        document.set_layer_locked(layer, true).unwrap();

        assert!(document.layer(layer).unwrap().locked);
        assert!(matches!(
            document.set_pixel(layer.0, 6, 7, 0xFF00_FF00),
            Err(RpxError::InvalidArgument(message)) if message.contains("locked")
        ));
        assert_eq!(document.layer_store(layer).unwrap().pixel(4, 5), before);
        assert_eq!(
            document.layer_store(layer).unwrap().pixel(6, 7),
            [0, 0, 0, 0]
        );

        document.set_layer_locked(layer, false).unwrap();
        document.set_pixel(layer.0, 6, 7, 0xFF00_FF00).unwrap();
        assert!(!document.layer(layer).unwrap().locked);
        assert_eq!(document.layer_store(layer).unwrap().pixel(6, 7)[3], 255);
    }

    #[test]
    fn tile_grid_rounds_up_on_edges() {
        assert_eq!(canvas(1, 1).tile_grid().total(), 1);
        assert_eq!(canvas(256, 256).tile_grid().total(), 1);
        let g = canvas(257, 256).tile_grid();
        assert_eq!((g.tiles_x, g.tiles_y), (2, 1));
        let g = canvas(512, 513).tile_grid();
        assert_eq!((g.tiles_x, g.tiles_y), (2, 3));
    }

    #[test]
    fn limits_are_inclusive_at_the_edge() {
        assert!(CanvasSize::new(MAX_CANVAS_DIMENSION, MAX_CANVAS_DIMENSION).is_ok());
        assert!(CanvasSize::new(MAX_CANVAS_DIMENSION, 1).is_ok());
    }

    #[test]
    fn rejects_zero_and_oversized_canvas() {
        assert!(matches!(
            CanvasSize::new(0, 10),
            Err(RpxError::InvalidArgument(_))
        ));
        assert!(matches!(
            CanvasSize::new(10, 0),
            Err(RpxError::InvalidArgument(_))
        ));
        assert!(matches!(
            CanvasSize::new(MAX_CANVAS_DIMENSION + 1, 1),
            Err(RpxError::CanvasTooLarge { .. })
        ));
        assert!(matches!(
            CanvasSize::new(u32::MAX, u32::MAX),
            Err(RpxError::CanvasTooLarge { .. })
        ));
    }

    #[test]
    fn product_of_two_legal_sides_never_overflows_u64() {
        let c = CanvasSize::new(MAX_CANVAS_DIMENSION, MAX_CANVAS_DIMENSION - 1).unwrap();
        assert_eq!(c.pixel_count(), 32_768 * 32_767);
        assert!(c.pixel_count() < MAX_CANVAS_PIXELS);
        assert!(matches!(
            CanvasSize::new(MAX_CANVAS_DIMENSION, MAX_CANVAS_DIMENSION + 1),
            Err(RpxError::CanvasTooLarge { .. })
        ));
    }

    #[test]
    fn from_signed_rejects_negative_values() {
        assert!(matches!(
            CanvasSize::from_signed(-1, 10),
            Err(RpxError::InvalidArgument(_))
        ));
        assert!(matches!(
            CanvasSize::from_signed(10, i32::MIN),
            Err(RpxError::InvalidArgument(_))
        ));
        assert_eq!(CanvasSize::from_signed(10, 20).unwrap().width(), 10);
    }

    #[test]
    fn mode_wire_roundtrip_and_unknown_value() {
        for mode in [DocumentMode::Raster, DocumentMode::Vector] {
            assert_eq!(DocumentMode::from_wire(mode.to_wire()).unwrap(), mode);
        }
        assert!(matches!(
            DocumentMode::from_wire(2),
            Err(RpxError::InvalidArgument(_))
        ));
        assert!(matches!(
            DocumentMode::from_wire(-1),
            Err(RpxError::InvalidArgument(_))
        ));
    }

    #[test]
    fn name_is_trimmed_and_validated() {
        let doc = Document::new("  Sketch  ", DocumentMode::Raster, canvas(10, 10)).unwrap();
        assert_eq!(doc.name(), "Sketch");
        assert!(Document::new("   ", DocumentMode::Raster, canvas(10, 10)).is_err());
        assert!(Document::new("a\nb", DocumentMode::Raster, canvas(10, 10)).is_err());
        let long = "x".repeat(MAX_NAME_CHARS + 1);
        assert!(Document::new(&long, DocumentMode::Raster, canvas(10, 10)).is_err());
        let exact = "x".repeat(MAX_NAME_CHARS);
        assert!(Document::new(&exact, DocumentMode::Raster, canvas(10, 10)).is_ok());
    }

    #[test]
    fn name_length_counts_characters_not_bytes() {
        let cyrillic = "ж".repeat(MAX_NAME_CHARS);
        assert!(Document::new(&cyrillic, DocumentMode::Raster, canvas(10, 10)).is_ok());
    }

    #[test]
    fn raster_document_rejects_vector_mode_instead_of_creating_empty_raster_stores() {
        assert!(matches!(
            Document::new("vector", DocumentMode::Vector, canvas(64, 64)),
            Err(RpxError::Unsupported(message)) if message.contains("core-vector::VectorDocument")
        ));
    }

    #[test]
    fn wire_layout_is_stable() {
        let doc = Document::new("d", DocumentMode::Raster, canvas(8000, 8000)).unwrap();
        let wire = doc.info().to_wire();
        assert_eq!(wire.len(), DocumentInfo::WIRE_LEN);
        assert_eq!(wire, [1, 0, 8000, 8000, 256, 32, 32, 1024, 0, 256_000_000]);
    }

    #[test]
    fn a_new_document_allocates_no_tiles() {
        let doc = Document::new("d", DocumentMode::Raster, canvas(32_768, 32_768)).unwrap();
        let info = doc.info();
        assert_eq!(info.tiles_allocated, 0);
        assert_eq!(info.tiles_total, 128 * 128);
        assert_eq!(info.dense_rgba_bytes, 4 * (1u64 << 30));
    }

    #[test]
    fn writing_a_pixel_allocates_a_tile_and_premultiplies_alpha() {
        let mut doc = Document::new("d", DocumentMode::Raster, canvas(512, 512)).unwrap();
        let layer = doc.add_layer("Paint").unwrap();
        assert_eq!(doc.set_pixel(layer.0, 10, 20, 0x80_FF0000), Ok(true));
        assert_eq!(doc.tiles_allocated(), 1);
        assert_eq!(
            doc.layer_store(layer).unwrap().pixel(10, 20),
            [128, 0, 0, 128]
        );
        assert_eq!(doc.info().tiles_allocated, 1);
    }

    #[test]
    fn out_of_bounds_pixel_does_not_allocate_and_removed_layer_frees_tiles() {
        let mut doc = Document::new("d", DocumentMode::Raster, canvas(32, 32)).unwrap();
        let layer = doc.add_layer("Paint").unwrap();
        assert_eq!(doc.set_pixel(layer.0, 32, 0, 0xFFFF_FFFF), Ok(false));
        assert_eq!(doc.tiles_allocated(), 0);
        assert_eq!(doc.set_pixel(layer.0, 0, 0, 0xFFFF_FFFF), Ok(true));
        assert_eq!(doc.tiles_allocated(), 1);
        doc.remove_layer(layer).unwrap();
        assert_eq!(doc.tiles_allocated(), 0);
        assert!(doc.layer(layer).is_none());
    }
    #[test]
    fn resident_tile_bytes_sum_sparse_layer_storage() {
        let mut doc = Document::new(
            "memory-accounting",
            DocumentMode::Raster,
            canvas(8000, 8000),
        )
        .unwrap();
        let first = doc.add_layer("First").unwrap();
        let second = doc.add_layer("Second").unwrap();

        doc.set_pixel(first.0, 10, 10, 0xFFFF_0000).unwrap();
        doc.set_pixel(first.0, 300, 10, 0xFF00_FF00).unwrap();
        doc.set_pixel(second.0, 10, 300, 0xFF00_00FF).unwrap();

        assert_eq!(doc.tiles_allocated(), 3);
        assert_eq!(doc.resident_tile_bytes(), 3 * 256 * 1024);
    }

    #[test]
    fn rename_layer_trims_and_rejects_invalid_names_without_losing_the_old_name() {
        let mut doc = Document::new("layers", DocumentMode::Raster, canvas(64, 64)).unwrap();
        let id = doc.add_layer("Original").unwrap();

        doc.rename_layer(id, "  Clean line  ").unwrap();
        assert_eq!(doc.layer(id).unwrap().name, "Clean line");

        assert!(doc.rename_layer(id, "   ").is_err());
        assert!(doc.rename_layer(id, "bad\nname").is_err());
        assert!(
            doc.rename_layer(
                id,
                &"x".repeat(crate::raster_layer::MAX_LAYER_NAME_CHARS + 1)
            )
            .is_err()
        );
        assert_eq!(doc.layer(id).unwrap().name, "Clean line");
        assert!(
            doc.rename_layer(crate::raster_layer::LayerId(u64::MAX), "Missing")
                .is_err()
        );
    }

    #[test]
    fn duplicate_layer_copies_metadata_and_pixels_with_copy_on_write_isolation() {
        let mut doc =
            Document::new("duplicate-layer", DocumentMode::Raster, canvas(64, 64)).unwrap();
        let source = doc.add_layer("Original").unwrap();
        doc.set_pixel(source.0, 12, 18, 0x80_FF0000).unwrap();
        doc.set_layer_visible(source, false).unwrap();
        doc.set_layer_locked(source, true).unwrap();
        doc.set_layer_opacity(source, 0.65).unwrap();

        let duplicate = doc.duplicate_layer(source, "Original copy").unwrap();
        assert_ne!(duplicate, source);
        assert_eq!(doc.layer_ids(), &[source, duplicate]);
        let source_meta = doc.layer(source).unwrap();
        let duplicate_meta = doc.layer(duplicate).unwrap();
        assert_eq!(duplicate_meta.name, "Original copy");
        assert_eq!(duplicate_meta.visible, source_meta.visible);
        assert_eq!(duplicate_meta.locked, source_meta.locked);
        assert_eq!(duplicate_meta.opacity, source_meta.opacity);
        assert_eq!(
            doc.layer_store(duplicate).unwrap().pixel(12, 18),
            doc.layer_store(source).unwrap().pixel(12, 18)
        );

        doc.set_layer_locked(duplicate, false).unwrap();
        doc.set_pixel(duplicate.0, 12, 18, 0xFF_0000FF).unwrap();
        assert_eq!(
            doc.layer_store(source).unwrap().pixel(12, 18),
            [128, 0, 0, 128]
        );
        assert_eq!(
            doc.layer_store(duplicate).unwrap().pixel(12, 18),
            [0, 0, 255, 255]
        );
    }

    #[test]
    fn duplicate_layer_rejects_missing_source_and_invalid_name_without_mutation() {
        let mut doc =
            Document::new("duplicate-errors", DocumentMode::Raster, canvas(16, 16)).unwrap();
        let source = doc.add_layer("Original").unwrap();
        assert!(doc.duplicate_layer(LayerId(u64::MAX), "Copy").is_err());
        assert!(doc.duplicate_layer(source, "  ").is_err());
        assert_eq!(doc.layer_ids(), &[source]);
    }

    #[test]
    fn moving_layers_changes_only_the_bottom_to_top_order() {
        let mut doc = Document::new("layers", DocumentMode::Raster, canvas(64, 64)).unwrap();
        let bottom = doc.add_layer("Bottom").unwrap();
        let middle = doc.add_layer("Middle").unwrap();
        let top = doc.add_layer("Top").unwrap();

        doc.set_pixel(bottom.0, 1, 1, 0xFFFF_0000).unwrap();
        doc.set_pixel(middle.0, 2, 2, 0xFF00_FF00).unwrap();
        doc.set_pixel(top.0, 3, 3, 0xFF00_00FF).unwrap();

        doc.move_layer(bottom, 2).unwrap();
        assert_eq!(doc.layer_ids(), &[middle, top, bottom]);
        assert_eq!(
            doc.layer_store(bottom).unwrap().pixel(1, 1),
            [255, 0, 0, 255]
        );
        assert_eq!(
            doc.layer_store(middle).unwrap().pixel(2, 2),
            [0, 255, 0, 255]
        );
        assert_eq!(doc.layer_store(top).unwrap().pixel(3, 3), [0, 0, 255, 255]);

        doc.move_layer(bottom, 2).unwrap(); // same index is a no-op
        assert_eq!(doc.layer_ids(), &[middle, top, bottom]);
        assert!(doc.move_layer(bottom, 3).is_err());
        assert!(
            doc.move_layer(crate::raster_layer::LayerId(u64::MAX), 0)
                .is_err()
        );
    }

    #[test]
    fn layer_count_is_not_limited_to_an_arbitrary_small_fixed_number() {
        let mut doc = Document::new("many-layers", DocumentMode::Raster, canvas(8, 8)).unwrap();
        let mut last = None;
        for index in 0..300 {
            last = Some(doc.add_layer(&format!("Layer {index}")).unwrap());
        }

        assert_eq!(doc.layer_ids().len(), 300);
        let last = last.unwrap();
        assert_eq!(doc.layer(last).unwrap().name, "Layer 299");
        assert_eq!(doc.layer_store(last).unwrap().len(), 0);
    }
}
