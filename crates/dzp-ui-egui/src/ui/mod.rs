//! Egui presentation modules. The application state remains in the parent
//! controller until the dedicated UiState extraction stage.

mod state;
pub(super) use state::UiState;

mod dialogs;
mod gallery;
mod import_preview;
mod panels;
