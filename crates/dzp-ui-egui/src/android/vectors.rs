//! Glue between the existing Android gallery and the separate vector workspace.

use super::*;
use crate::{vector_editor::VectorEditor, vector_workspace::VectorWorkspace};

impl DzpApp {
    fn vector_directory(&self) -> PathBuf {
        self.project_dir.join("vectors")
    }

    pub(super) fn create_vector_canvas(&mut self, size: core_model::CanvasSize) {
        match VectorWorkspace::new(self.new_document_name.trim(), size) {
            Ok(workspace) => {
                self.vector_browser_return = self.screen;
                self.vector_editor = Some(VectorEditor::new(workspace));
                self.show_new_document_dialog = false;
                self.show_saved_projects = false;
                self.last_error = None;
                self.screen = AppScreen::Vector;
            }
            Err(error) => self.last_error = Some(error),
        }
    }

    pub(super) fn open_vector_gallery(&mut self, return_to: AppScreen) {
        self.vector_browser_return = return_to;
        self.screen = AppScreen::VectorProjects;
        self.last_error = None;
        self.vector_files.clear();
        match std::fs::read_dir(self.vector_directory()) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) if entry.file_type().is_ok_and(|kind| kind.is_file()) => {
                            let path = entry.path();
                            let is_vector = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("dzv"));
                            if is_vector {
                                self.vector_files.push(path);
                            }
                        }
                        Err(error) => self.last_error = Some(error.to_string()),
                        _ => (),
                    }
                }
                self.vector_files.sort_unstable();
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => self.last_error = Some(error.to_string()),
        }
    }

    pub(super) fn show_vector_editor(&mut self, ui: &mut egui::Ui) {
        let directory = self.vector_directory();
        let Some(editor) = &mut self.vector_editor else {
            self.open_vector_gallery(self.vector_browser_return);
            return;
        };
        if editor.show(ui, &directory) {
            self.vector_editor = None;
            self.open_vector_gallery(self.vector_browser_return);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn show_vector_projects(&mut self, ui: &mut egui::Ui) {
        let mut back = false;
        let mut selected = None;
        egui::Panel::top("dzp-vector-gallery-toolbar")
            .frame(egui::Frame::default().fill(theme::SURFACE))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    back = ui
                        .add_sized([64.0, 48.0], egui::Button::new("Back"))
                        .clicked();
                    ui.heading("Vector projects");
                })
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                if let Some(error) = &self.last_error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                if self.vector_files.is_empty() {
                    ui.label("No saved vectors yet. From New canvas, choose Vector.");
                }
                egui::ScrollArea::vertical()
                    .id_salt("dzp-vector-project-directory")
                    .show_rows(ui, 48.0, self.vector_files.len(), |ui, rows| {
                        for index in rows {
                            let path = &self.vector_files[index];
                            let name = path
                                .file_stem()
                                .map(|stem| stem.to_string_lossy())
                                .unwrap_or_default();
                            if ui
                                .add_sized(
                                    [ui.available_width(), 48.0],
                                    egui::Button::new(name.as_ref()).truncate(),
                                )
                                .on_hover_text(name.as_ref())
                                .clicked()
                            {
                                selected = Some(path.clone());
                            }
                        }
                    });
            });
        if back {
            self.last_error = None;
            self.screen = self.vector_browser_return;
        } else if let Some(path) = selected {
            match VectorWorkspace::open(&path) {
                Ok(workspace) => {
                    self.vector_editor = Some(VectorEditor::new(workspace));
                    self.last_error = None;
                    self.screen = AppScreen::Vector;
                }
                Err(error) => self.last_error = Some(format!("Could not open vector: {error}")),
            }
        }
    }
}
