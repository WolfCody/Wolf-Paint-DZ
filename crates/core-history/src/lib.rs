use std::collections::VecDeque;
use std::sync::Arc;

use core_model::raster_layer::LayerId;
use core_model::{Document, TileAllocation, TileCoord};

pub const DEFAULT_BUDGET: usize = 256 * 1024 * 1024;
const TILE_BYTES: usize = core_model::TILE_SIZE as usize * core_model::TILE_SIZE as usize * 4;

pub struct TileSnapshot {
    pub layer: LayerId,
    pub coord: TileCoord,
    pub before: Option<Arc<TileAllocation>>,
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
    past: VecDeque<StrokeEntry>,
    future: Vec<StrokeEntry>,
    budget: usize,
    past_used: usize,
    future_used: usize,
}

impl History {
    pub fn new(budget: usize) -> Self {
        Self {
            past: VecDeque::new(),
            future: Vec::new(),
            budget,
            past_used: 0,
            future_used: 0,
        }
    }

    pub fn default_budget() -> Self {
        Self::new(DEFAULT_BUDGET)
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

    pub fn push(&mut self, entry: StrokeEntry) -> bool {
        if entry.tiles.is_empty() {
            return false;
        }

        // A new edit invalidates the redo branch. Its snapshots can be released
        // without walking the remaining undo history.
        self.future.clear();
        self.future_used = 0;

        let cost = entry.cost_bytes();
        if cost > self.budget {
            self.past.clear();
            self.past_used = 0;
            return false;
        }

        // VecDeque::pop_front keeps budget eviction O(1); no remaining entries
        // need to be shifted when the oldest undo state is discarded.
        while self.past_used.saturating_add(cost) > self.budget {
            let Some(removed) = self.past.pop_front() else {
                break;
            };
            self.past_used = self.past_used.saturating_sub(removed.cost_bytes());
        }

        self.past_used = self.past_used.saturating_add(cost);
        self.past.push_back(entry);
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
        let Some(entry) = self.past.pop_back() else { return false; };
        self.past_used = self.past_used.saturating_sub(entry.cost_bytes());

        let inverse = swap_tiles(entry, document);
        if !inverse.tiles.is_empty() {
            self.future_used = self.future_used.saturating_add(inverse.cost_bytes());
            self.future.push(inverse);
        }
        true
    }

    pub fn redo(&mut self, document: &mut Document) -> bool {
        let Some(entry) = self.future.pop() else { return false; };
        self.future_used = self.future_used.saturating_sub(entry.cost_bytes());

        let inverse = swap_tiles(entry, document);
        if !inverse.tiles.is_empty() {
            self.past_used = self.past_used.saturating_add(inverse.cost_bytes());
            self.past.push_back(inverse);
        }
        true
    }

    fn recalculate_used(&mut self) {
        self.past_used = self.past.iter()
            .fold(0usize, |total, entry| total.saturating_add(entry.cost_bytes()));
        self.future_used = self.future.iter()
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
        assert_eq!(history.past.front().unwrap().tiles[0].coord, TileCoord::new(1, 0));
        assert_eq!(history.past.back().unwrap().tiles[0].coord, TileCoord::new(2, 0));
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
