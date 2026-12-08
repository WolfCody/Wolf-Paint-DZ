//! Android entry point and UI shell for the Pure Rust DZP application.
//!
//! Android-only dependencies are target-gated so the existing host-side
//! raster-engine test suite remains lightweight while Android CI checks this
//! crate for the pinned Android targets.

pub mod runtime;
pub mod ui;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[path = "input/touch.rs"]
pub(crate) mod touch;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub(crate) mod input;
#[cfg(target_os = "android")]
pub(crate) mod platform;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) mod image_export;
pub(crate) mod png_export;
pub(crate) mod project_paths;
