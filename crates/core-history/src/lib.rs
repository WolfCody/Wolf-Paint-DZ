use std::sync::Arc;

use core_model::raster_layer::LayerId;
use core_model::{Document, Tile, TileCoord};

pub const DEFAULT_BUDGET: usize = 256 * 1024 * 1024;
const TILE_BYTES: usize = core_model::TILE_SIZE as usize * core_model::TILE_SIZE as usize * 4;

pub struct TileSnapshot {
    pub layer: LayerId,
    pub coord: TileCoord,
    pub before: Option<Arc<Tile>>,
}

pub struct StrokeEntry {
    pub tiles: Vec<TileSnapshot>,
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
    past: Vec<StrokeEntry>,
    future: Vec<StrokeEntry>,
    budget: usize,
    used: usize,
}

impl History {
    pub fn new(budget: usize) -> Self {
        Self { past: Vec::new(), future: Vec::new(), budget, used: 0 }
    }

    pub fn default_budget() -> Self {
        Self::new(DEFAULT_BUDGET)
    }

    /// Conservative bytes attributed to retained before/after tile snapshots.
    /// Shared Arc tile allocations may be counted more than once.
    pub fn resident_bytes(&self) -> usize {
        self.used
    }

    /// Configured history budget in bytes.
    pub fn budget_bytes(&self) -> usize {
        self.budget
    }

    pub fn push(&mut self, entry: StrokeEntry) -> bool {
        if entry.tiles.is_empty() {
            return false;
        }
        self.future.clear();
        self.recalculate_used();

        let cost = entry.cost_bytes();
        if cost > self.budget {
            self.past.clear();
            self.used = 0;
            return false;
        }
        while self.used.saturating_add(cost) > self.budget && !self.past.is_empty() {
            let removed = self.past.remove(0);
            self.used = self.used.saturating_sub(removed.cost_bytes());
        }
        self.used = self.used.saturating_add(cost);
        self.past.push(entry);
        true
    }

    pub fn can_undo(&self) -> bool { !self.past.is_empty() }
    pub fn can_redo(&self) -> bool { !self.future.is_empty() }

    pub fn remove_layer(&mut self, layer: LayerId) {
        for entry in &mut self.past { entry.remove_layer(layer); }
        for entry in &mut self.future { entry.remove_layer(layer); }
        self.past.retain(|entry| !entry.tiles.is_empty());
        self.future.retain(|entry| !entry.tiles.is_empty());
        self.recalculate_used();
    }

    pub fn undo(&mut self, document: &mut Document) -> bool {
        let Some(entry) = self.past.pop() else { return false; };
        let inverse = swap_tiles(entry, document);
        if !inverse.tiles.is_empty() { self.future.push(inverse); }
        self.recalculate_used();
        true
    }

    pub fn redo(&mut self, document: &mut Document) -> bool {
        let Some(entry) = self.future.pop() else { return false; };
        let inverse = swap_tiles(entry, document);
        if !inverse.tiles.is_empty() { self.past.push(inverse); }
        self.recalculate_used();
        true
    }

    fn recalculate_used(&mut self) {
        self.used = self.past.iter().chain(self.future.iter())
            .fold(0usize, |total, entry| total.saturating_add(entry.cost_bytes()));
    }
}

fn swap_tiles(entry: StrokeEntry, document: &mut Document) -> StrokeEntry {
    let mut inverse = Vec::with_capacity(entry.tiles.len());
    for snapshot in entry.tiles {
        let Some(store) = document.layer_store_mut(snapshot.layer) else { continue; };
        let current = store.shared_tile(snapshot.coord).cloned();
        match &snapshot.before {
            Some(tile) => { store.insert(snapshot.coord, Arc::clone(tile)); }
            None => { store.remove(snapshot.coord); }
        }
        inverse.push(TileSnapshot { layer: snapshot.layer, coord: snapshot.coord, before: current });
    }
    StrokeEntry { tiles: inverse }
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
    fn undo_and_redo_restore_document_owned_tiles() {
        let (mut document, layer) = document();
        let before = document.layer_store(layer).unwrap().snapshot();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        let coord = TileCoord::new(0, 0);
        let entry = StrokeEntry {
            tiles: vec![TileSnapshot { layer, coord, before: before.shared_tile(coord).cloned() }],
        };
        let mut history = History::new(DEFAULT_BUDGET);
        assert!(history.push(entry));
        assert!(history.undo(&mut document));
        assert_eq!(document.layer_store(layer).unwrap().pixel(10, 10), [0, 0, 0, 0]);
        assert!(history.can_redo());
        assert!(history.redo(&mut document));
        assert_eq!(document.layer_store(layer).unwrap().pixel(10, 10), [255, 0, 0, 255]);
    }

    #[test]
    fn removing_a_layer_removes_its_undo_entries() {
        let (mut document, layer) = document();
        let entry = StrokeEntry {
            tiles: vec![TileSnapshot { layer, coord: TileCoord::new(0, 0), before: None }],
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
                layer, coord: TileCoord::new(0, 0), before: before.shared_tile(TileCoord::new(0, 0)).cloned(),
            }],
        };
        let mut history = History::new(0);
        assert!(!history.push(entry));
        assert!(!history.can_undo());
    }
    #[test]
    fn resident_bytes_follow_snapshots_through_undo_and_redo() {
        let (mut document, layer) = document();
        let mut history = History::new(DEFAULT_BUDGET);
        let before = document.layer_store(layer).unwrap().snapshot();
        document.set_pixel(layer.0, 10, 10, 0xFFFF_0000).unwrap();
        let coord = TileCoord::new(0, 0);

        assert!(history.push(StrokeEntry {
            tiles: vec![TileSnapshot { layer, coord, before: before.shared_tile(coord).cloned() }],
        }));
        assert_eq!(history.resident_bytes(), TILE_BYTES);
        assert_eq!(history.budget_bytes(), DEFAULT_BUDGET);

        assert!(history.undo(&mut document));
        assert_eq!(history.resident_bytes(), TILE_BYTES, "redo retains the inverse snapshot");
        assert!(history.redo(&mut document));
        assert_eq!(history.resident_bytes(), TILE_BYTES);
    }

}
