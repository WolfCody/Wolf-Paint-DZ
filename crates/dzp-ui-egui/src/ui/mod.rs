//! Mobile-first editor UI primitives for the Pure Rust egui frontend.
//!
//! Components are deliberately presentation-only. The Android app/controller
//! translates their returned actions into existing EditorRuntime operations.

pub mod bottom_dock;
pub mod brush_preview;
pub mod compact_hud;
pub mod floating_drawers;
pub mod icon;
pub mod layout;
pub mod side_brush_rail;
pub mod top_bar;
