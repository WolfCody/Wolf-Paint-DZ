//! Platform-independent drawing session shared by Android UI and host tests.
//!
//! This crate owns transient editor state and coordinates the raster engine.
//! It deliberately has no JNI, Android SDK, windowing or UI dependencies.

pub mod drawing_session;

pub use drawing_session::{DrawingSession, MemoryUsage};
