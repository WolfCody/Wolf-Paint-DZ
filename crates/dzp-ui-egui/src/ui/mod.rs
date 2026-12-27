//! Mobile-first editor UI primitives for the Pure Rust egui frontend.
//!
//! Components are deliberately presentation-only. The Android app/controller
//! translates their returned actions into existing EditorRuntime operations.

pub mod bottom_dock;
pub mod brush_preview;
pub mod color_picker;
#[cfg(target_os = "android")]
pub mod compact_hud;
pub mod floating_drawers;
pub mod icon;
pub(crate) mod layer_pick;
pub mod layout;
pub mod pressure;
#[cfg(target_os = "android")]
pub mod side_brush_rail;
pub(crate) mod tap;
pub mod top_bar;

#[cfg(target_os = "android")]
pub(crate) use eframe::egui;
#[cfg(all(test, not(target_os = "android")))]
pub(crate) use egui;
