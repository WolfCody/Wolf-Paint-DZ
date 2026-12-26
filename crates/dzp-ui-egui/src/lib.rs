//! Android entry point and UI shell for the Pure Rust DZP application.
//!
//! Android-only dependencies are target-gated so the existing host-side
//! raster-engine test suite remains lightweight while Android CI checks this
//! crate for the pinned Android targets.

#[cfg(any(target_os = "android", test))]
pub(crate) mod android_image_io;

#[cfg(target_os = "android")]
pub(crate) mod bounded_stream;

#[cfg(all(test, not(target_os = "android")))]
#[path = "bounded_stream.rs"]
mod bounded_stream;

#[cfg(any(target_os = "android", test))]
mod brush_library;
#[cfg(any(target_os = "android", test))]
mod canvas_hit;
#[cfg(any(target_os = "android", test))]
mod custom_brushes;
pub mod floating_windows;
#[cfg(any(target_os = "android", test))]
mod project_search;
pub mod runtime;
#[cfg(any(target_os = "android", test))]
pub(crate) mod window_layout;

#[cfg(target_os = "android")]
pub(crate) mod touch;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod android_input;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) mod image_export;
pub(crate) mod png_export;
pub(crate) mod project_paths;
#[cfg(any(target_os = "android", test))]
#[cfg_attr(all(test, not(target_os = "android")), allow(dead_code))]
pub mod ui;

#[cfg(any(target_os = "android", test))]
#[cfg_attr(all(test, not(target_os = "android")), allow(dead_code))]
mod vector_workspace;

#[cfg(any(target_os = "android", test))]
#[cfg_attr(all(test, not(target_os = "android")), allow(dead_code))]
mod vector_editor;

#[cfg(any(target_os = "android", test))]
mod vector_view;

#[cfg(any(target_os = "android", test))]
mod vector_export;

#[cfg(any(target_os = "android", test))]
mod svg;
