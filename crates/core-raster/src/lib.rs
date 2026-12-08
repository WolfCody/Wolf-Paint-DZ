//! Raster tiles for Wolf Paint DZ: the pixel storage that layers will be built on.
//!
//! Stage 2.1a scope (nothing here is wired into the documents or the UI yet):
//! * [`Tile`]: 256 x 256 pixels, RGBA8, premultiplied alpha, stored on the heap;
//! * [`TileStore`]: sparse map of tiles with optional shared Engine-wide accounting for unique payload allocations. A tile exists only after something visible was drawn into it,
//!   tiles are shared with snapshots through `Arc` and copied on the first write (copy-on-write), which is
//!   what the undo history will rely on;
//! * geometry helpers: which tile holds a pixel, clipping of rectangles to the canvas, tiles covering a rectangle.
//!
//! Snapshots share one `Arc`-managed allocation lease; copy-on-write reserves a second tile before mutation.
//! The payload budget excludes map/allocator overhead, high-precision stroke coverage, render workspaces and Android presentation buffers.
//! The crate is free of `unsafe` and of third-party dependencies, so `cargo test` runs on any host.
//! The pixel format is a decision of `docs/STAGE2_PLAN.md` (ADR 1): RGBA8, premultiplied alpha, sRGB-encoded values.

pub mod geometry;
pub mod tile;
pub mod tile_store;

pub use geometry::{ClippedRect, PixelRect, TileCoord, TileRange, clip_to_canvas};
pub use tile::{
    BYTES_PER_PIXEL, Rgba, TILE_BYTES, TILE_PIXELS, TILE_SIZE, TRANSPARENT, Tile, premultiply,
};
pub use tile_store::{
    TileAllocation, TileBudgetExceeded, TileMemoryBudget, TileStore, TileStoreInsertError,
    TileStoreMutationError,
};
