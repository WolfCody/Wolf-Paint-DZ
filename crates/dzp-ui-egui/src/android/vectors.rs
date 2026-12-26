//! Glue between the existing Android gallery and the separate vector workspace.

use super::*;
use crate::{
    vector_editor::{VectorAction, VectorEditor},
    vector_workspace::VectorWorkspace,
};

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
        editor.blocked = self.file_browser.is_some() || self.reference_hit;
        match editor.show(
            ui,
            &directory,
            self.file_transfer_in_progress,
            self.last_error.as_deref().or(self.last_status.as_deref()),
        ) {
            VectorAction::None => {}
            VectorAction::Close => {
                self.vector_editor = None;
                self.open_vector_gallery(self.vector_browser_return);
                ui.ctx().request_repaint();
            }
            VectorAction::Reference => self.begin_reference(),
            VectorAction::ExportSvg(snapshot) => {
                let destination = self.project_dir.join(".vector-export.svg.tmp");
                let filename = snapshot.filename.clone();
                self.file_transfer_in_progress = true;
                self.last_status = Some(format!("Exporting {filename}…"));
                self.last_error = None;
                if let Err(error) = storage::launch_prepared_export(
                    &self.android_app,
                    destination,
                    filename,
                    "image/svg+xml".into(),
                    "Download/WolfPaint".into(),
                    storage::MAX_RASTER_EXPORT_BYTES,
                    move |path| snapshot.write(path),
                ) {
                    self.file_transfer_in_progress = false;
                    self.last_status = None;
                    self.last_error = Some(error);
                }
                ui.ctx().request_repaint();
            }
            VectorAction::ExportPng(snapshot) => {
                let destination = self.export_png_staging_path();
                let filename = snapshot.filename.clone();
                self.file_transfer_in_progress = true;
                self.last_status = Some(format!("Exporting {filename}…"));
                self.last_error = None;
                if let Err(error) = storage::launch_prepared_export(
                    &self.android_app,
                    destination,
                    filename,
                    "image/png".to_owned(),
                    "Pictures/WolfPaint".to_owned(),
                    storage::MAX_RASTER_EXPORT_BYTES,
                    move |path| snapshot.write_png(path),
                ) {
                    self.file_transfer_in_progress = false;
                    self.last_status = None;
                    self.last_error = Some(error);
                }
                ui.ctx().request_repaint();
            }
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
