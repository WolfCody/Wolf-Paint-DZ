pub mod brush;
pub mod dab;
pub mod stroke;
pub(crate) mod stroke_buffer;

pub use brush::{Brush, BrushKind};
pub use stroke::StrokeState;

/// The pre-stroke tile value retained for one tile touched by an active stroke.
/// A missing tile is represented by `before: None`.
pub struct StrokeTileSnapshot {
    pub coord: core_raster::TileCoord,
    pub before: Option<std::sync::Arc<core_raster::Tile>>,
}
