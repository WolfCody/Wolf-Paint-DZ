//! Android platform adapters: SAF document intents and NativeActivity callbacks.
//!
//! These modules are Android-only and deliberately keep Android/JNI details out
//! of the editor's input and rendering logic.

pub(crate) mod image_picker;
pub(crate) mod project_file_picker;
