use std::collections::HashSet;
use std::sync::Arc;

use core_model::raster_layer::LayerId;
use core_model::{Document, TileCoord, TileStore};
use core_brush::{Brush, StrokeState};
use core_history::{History, StrokeEntry, TileSnapshot};
use core_render::Viewport;

struct ActiveStroke {
    layer: LayerId,
    state: StrokeState,
    before: TileStore,
}

/// Transient editor state for a document. Raster pixels are owned only by Document.
pub struct DrawingSession {
    pub active_layer: Option<LayerId>,
    pub history: History,
    pub viewport: Viewport,
    pub brush: Brush,
    stroke: Option<ActiveStroke>,
}

impl DrawingSession {
    pub fn new(canvas_w: u32, canvas_h: u32) -> Self {
        Self {
            active_layer: None,
            history: History::default_budget(),
            viewport: Viewport::new(canvas_w, canvas_h),
            brush: Brush::default(),
            stroke: None,
        }
    }

    pub fn add_layer(&mut self, id: LayerId) {
        if self.active_layer.is_none() { self.active_layer = Some(id); }
    }

    pub fn set_active_layer(&mut self, id: LayerId) {
        self.active_layer = Some(id);
    }

    pub fn remove_layer(&mut self, id: LayerId) {
        self.history.remove_layer(id);
        if self.active_layer == Some(id) { self.active_layer = None; }
        if self.stroke.as_ref().is_some_and(|stroke| stroke.layer == id) {
            self.stroke = None;
        }
    }

    pub fn stroke_begin(&mut self, document: &mut Document, x: f32, y: f32, pressure: f32) {
        let Some(layer) = self.active_layer else { return; };
        let Some(before) = document.layer_store(layer).map(TileStore::snapshot) else { return; };
        let canvas = document.canvas();
        let Some(store) = document.layer_store_mut(layer) else { return; };
        let state = StrokeState::begin(x, y, pressure, store, canvas.width(), canvas.height(), &self.brush);
        self.stroke = Some(ActiveStroke { layer, state, before });
    }

    pub fn stroke_move(&mut self, document: &mut Document, x: f32, y: f32, pressure: f32) {
        let Some(stroke) = self.stroke.as_mut() else { return; };
        let canvas = document.canvas();
        let Some(store) = document.layer_store_mut(stroke.layer) else { return; };
        stroke.state.move_to(x, y, pressure, store, canvas.width(), canvas.height(), &self.brush);
    }

    pub fn stroke_end(&mut self, document: &mut Document) {
        let Some(stroke) = self.stroke.take() else { return; };
        let Some(store) = document.layer_store_mut(stroke.layer) else { return; };
        stroke.state.end(store);
        store.prune_all_transparent();

        let mut coords: HashSet<TileCoord> = stroke.before.sorted_coords().into_iter().collect();
        coords.extend(store.sorted_coords());
        let mut coords: Vec<_> = coords.into_iter().collect();
        coords.sort_by_key(|coord| (coord.y, coord.x));

        let mut changed = Vec::new();
        for coord in coords {
            let before = stroke.before.shared_tile(coord).cloned();
            let after = store.shared_tile(coord);
            let unchanged = match (before.as_ref(), after) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if !unchanged {
                changed.push(TileSnapshot { layer: stroke.layer, coord, before });
            }
        }
        self.history.push(StrokeEntry { tiles: changed });
    }

    pub fn stroke_cancel(&mut self, document: &mut Document) {
        let Some(stroke) = self.stroke.take() else { return; };
        if let Some(store) = document.layer_store_mut(stroke.layer) {
            *store = stroke.before;
        }
    }

    pub fn undo(&mut self, document: &mut Document) -> bool { self.history.undo(document) }
    pub fn redo(&mut self, document: &mut Document) -> bool { self.history.redo(document) }

    pub fn render_to_buffer(&self, document: &Document, out: &mut [u8]) {
        let layers: Vec<_> = document.layer_ids().iter().filter_map(|id| {
            let meta = document.layer(*id)?;
            let store = document.layer_store(*id)?;
            Some((*id, store, meta.visible, meta.opacity))
        }).collect();
        let canvas = document.canvas();
        core_render::composite(&layers, canvas.width(), canvas.height(), &self.viewport, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{CanvasSize, DocumentMode};

    fn setup() -> (Document, DrawingSession, LayerId) {
        let canvas = CanvasSize::new(256, 256).unwrap();
        let mut document = Document::new("drawing-session-test", DocumentMode::Raster, canvas).unwrap();
        let layer = document.add_layer("Layer 1").unwrap();
        let mut session = DrawingSession::new(256, 256);
        session.add_layer(layer);
        (document, session, layer)
    }

    #[test]
    fn a_stroke_writes_into_the_documents_store() {
        let (mut document, mut session, layer) = setup();
        session.stroke_begin(&mut document, 100.0, 100.0, 1.0);
        session.stroke_end(&mut document);
        assert!(document.tiles_allocated() > 0);
        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 255);
    }

    #[test]
    fn undo_and_redo_apply_to_the_same_document_store() {
        let (mut document, mut session, layer) = setup();
        session.stroke_begin(&mut document, 100.0, 100.0, 1.0);
        session.stroke_end(&mut document);
        assert!(session.undo(&mut document));
        assert_eq!(document.tiles_allocated(), 0);
        assert!(session.redo(&mut document));
        assert!(document.tiles_allocated() > 0);
        assert_eq!(document.layer_store(layer).unwrap().pixel(100, 100)[3], 255);
    }

    #[test]
    fn cancel_restores_tiles_to_the_pre_stroke_snapshot() {
        let (mut document, mut session, layer) = setup();
        document.set_pixel(layer.0, 100, 100, 0xFFFF_0000).unwrap();
        let before = document.layer_store(layer).unwrap().snapshot();
        session.stroke_begin(&mut document, 100.0, 100.0, 1.0);
        session.stroke_move(&mut document, 130.0, 100.0, 1.0);
        session.stroke_cancel(&mut document);
        let store = document.layer_store(layer).unwrap();
        assert_eq!(store.pixel(100, 100), before.pixel(100, 100));
        assert_eq!(store.pixel(130, 100), before.pixel(130, 100));
    }

    #[test]
    fn empty_stroke_does_not_create_history() {
        let (mut document, mut session, _) = setup();
        session.stroke_end(&mut document);
        assert!(!session.undo(&mut document));
    }
}
