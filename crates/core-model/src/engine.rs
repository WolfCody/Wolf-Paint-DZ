//! Process-wide document registry and shared raster memory budget.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::document::{CanvasSize, Document, DocumentMode};
use crate::error::{Result, RpxError};
use crate::handle::{Handle, Registry};
use core_raster::TileMemoryBudget;

pub const DEFAULT_TILE_MEMORY_BUDGET_BYTES: usize = 512 * 1024 * 1024;

pub struct EngineConfig {
    pub work_dir: PathBuf,
    pub tile_memory_budget_bytes: usize,
}

impl EngineConfig {
    pub fn new(work_dir: impl Into<PathBuf>) -> Self {
        Self {
            work_dir: work_dir.into(),
            tile_memory_budget_bytes: DEFAULT_TILE_MEMORY_BUDGET_BYTES,
        }
    }

    pub fn with_tile_memory_budget_bytes(mut self, bytes: usize) -> Self {
        self.tile_memory_budget_bytes = bytes;
        self
    }
}

pub struct Engine {
    work_dir: PathBuf,
    documents: Registry<Mutex<Document>>,
    tile_memory_budget: Arc<TileMemoryBudget>,
}

impl Engine {
    pub fn new(config: EngineConfig) -> Result<Self> {
        std::fs::create_dir_all(&config.work_dir)
            .map_err(|error| RpxError::Io(error.to_string()))?;
        Ok(Self {
            work_dir: config.work_dir,
            documents: Registry::new(),
            tile_memory_budget: Arc::new(TileMemoryBudget::new(
                config.tile_memory_budget_bytes,
            )),
        })
    }

    pub fn work_dir(&self) -> &Path {
        &self.work_dir
    }

    pub fn tile_memory_used_bytes(&self) -> usize {
        self.tile_memory_budget.used_bytes()
    }

    pub fn tile_memory_budget_bytes(&self) -> usize {
        self.tile_memory_budget.limit_bytes()
    }

    pub fn create_document(
        &self,
        name: &str,
        mode: DocumentMode,
        canvas: CanvasSize,
    ) -> Result<Handle> {
        let document = Document::new_with_tile_memory_budget(
            name,
            mode,
            canvas,
            Arc::clone(&self.tile_memory_budget),
        )?;
        self.documents.insert(Mutex::new(document))
    }

    /// Returns the Arc wrapping Mutex<Document>. Callers lock it themselves.
    pub fn document(&self, handle: Handle) -> Result<Arc<Mutex<Document>>> {
        self.documents.get(handle)
    }

    pub fn add_layer(&self, handle: Handle, name: String) -> Result<u64> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = document.add_layer(&name)?;
        Ok(id.0)
    }

    pub fn rename_layer(&self, handle: Handle, layer_id: u64, name: &str) -> Result<()> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        document.rename_layer(crate::raster_layer::LayerId(layer_id), name)
    }

    /// Target index is zero-based, bottom-to-top.
    pub fn move_layer(&self, handle: Handle, layer_id: u64, target_index: usize) -> Result<()> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        document.move_layer(crate::raster_layer::LayerId(layer_id), target_index)
    }

    /// Writes one pixel (Android 0xAARRGGBB format) into a layer.
    /// Returns false for coordinates outside the canvas; invalid handles,
    /// layers and budget exhaustion are returned as typed errors.
    pub fn set_pixel(
        &self,
        handle: Handle,
        layer_id: u64,
        px: u32,
        py: u32,
        argb: u32,
    ) -> Result<bool> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        document.set_pixel(layer_id, px, py, argb)
    }

    pub fn remove_layer(&self, handle: Handle, layer_id: u64) -> Result<()> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        document.remove_layer(crate::raster_layer::LayerId(layer_id))
    }

    pub fn has_layer(&self, handle: Handle, layer_id: u64) -> Result<bool> {
        let document = self.documents.get(handle)?;
        let document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(document.layer(crate::raster_layer::LayerId(layer_id)).is_some())
    }

    pub fn set_layer_visible(&self, handle: Handle, layer_id: u64, visible: bool) -> Result<()> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        document.set_layer_visible(crate::raster_layer::LayerId(layer_id), visible)
    }

    pub fn set_layer_opacity(&self, handle: Handle, layer_id: u64, opacity: f32) -> Result<()> {
        let document = self.documents.get(handle)?;
        let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        document.set_layer_opacity(crate::raster_layer::LayerId(layer_id), opacity)
    }

    pub fn close_document(&self, handle: Handle) -> Result<()> {
        self.documents.remove(handle)?;
        Ok(())
    }

    pub fn open_documents(&self) -> Vec<Handle> {
        self.documents.handles()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn engine_with_budget(bytes: usize) -> (Engine, PathBuf) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir()
            .join(format!("wolf-paint-engine-budget-{}-{unique}", std::process::id()));
        let engine = Engine::new(EngineConfig::new(path.clone()).with_tile_memory_budget_bytes(bytes))
            .unwrap();
        (engine, path)
    }

    #[test]
    fn one_engine_budget_is_shared_across_documents_and_releases_on_close() {
        let (engine, path) = engine_with_budget(core_raster::TILE_BYTES);
        let canvas = CanvasSize::new(512, 512).unwrap();
        let first = engine.create_document("First", DocumentMode::Raster, canvas).unwrap();
        let second = engine.create_document("Second", DocumentMode::Raster, canvas).unwrap();
        let first_layer = engine.add_layer(first, "Layer".into()).unwrap();
        let second_layer = engine.add_layer(second, "Layer".into()).unwrap();

        engine.set_pixel(first, first_layer, 1, 1, 0xFFFF_0000).unwrap();
        assert_eq!(engine.tile_memory_used_bytes(), core_raster::TILE_BYTES);

        let error = engine.set_pixel(second, second_layer, 1, 1, 0xFF00_FF00).unwrap_err();
        assert!(matches!(error, RpxError::ResourceLimit { .. }));
        assert_eq!(engine.tile_memory_used_bytes(), core_raster::TILE_BYTES);

        engine.close_document(first).unwrap();
        assert_eq!(engine.tile_memory_used_bytes(), 0);
        engine.set_pixel(second, second_layer, 1, 1, 0xFF00_FF00).unwrap();
        assert_eq!(engine.tile_memory_used_bytes(), core_raster::TILE_BYTES);

        engine.close_document(second).unwrap();
        assert_eq!(engine.tile_memory_used_bytes(), 0);
        drop(engine);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn configured_budget_is_reported_without_dense_canvas_reservation() {
        let (engine, path) = engine_with_budget(4 * 1024 * 1024);
        assert_eq!(engine.tile_memory_budget_bytes(), 4 * 1024 * 1024);
        assert_eq!(engine.tile_memory_used_bytes(), 0);
        drop(engine);
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn layer_rename_and_move_are_serialized_by_the_document_lock() {
        let (engine, path) = engine_with_budget(4 * 1024 * 1024);
        let canvas = CanvasSize::new(128, 128).unwrap();
        let handle = engine.create_document("Layer operations", DocumentMode::Raster, canvas).unwrap();
        let first = engine.add_layer(handle, "Sketch".into()).unwrap();
        let second = engine.add_layer(handle, "Ink".into()).unwrap();

        engine.rename_layer(handle, first, "Rough sketch").unwrap();
        engine.move_layer(handle, first, 1).unwrap();
        {
            let document = engine.document(handle).unwrap();
            let document = document.lock().unwrap_or_else(|p| p.into_inner());
            assert_eq!(
                document.layer(crate::raster_layer::LayerId(first)).unwrap().name,
                "Rough sketch",
            );
            assert_eq!(document.layer_ids(), &[
                crate::raster_layer::LayerId(second),
                crate::raster_layer::LayerId(first),
            ]);
        }

        assert!(engine.rename_layer(handle, first, " ").is_err());
        assert!(engine.move_layer(handle, first, 2).is_err());
        engine.close_document(handle).unwrap();
        drop(engine);
        std::fs::remove_dir_all(path).unwrap();
    }

}
