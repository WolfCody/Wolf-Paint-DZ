//! Save and saved-project dialogs.

use eframe::egui;

use super::super::{list_saved_projects, safe_project_stem, AppScreen, DzpApp};

impl DzpApp {
    pub(in crate::android) fn render_save_dialog(&mut self, context: &egui::Context) {
        if !self.ui.show_save_dialog {
            return;
        }

        let mut window_open = self.ui.show_save_dialog;
        let mut save_requested = false;
        let mut cancel_requested = false;
        egui::Window::new("Save project")
            .id(egui::Id::unique("dzp-save-project-dialog"))
            .collapsible(false)
            .resizable(false)
            .open(&mut window_open)
            .show(context, |ui| {
                ui.label("Project filename (saved as .rpx)");
                ui.text_edit_singleline(&mut self.ui.save_file_name);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_requested = true;
                    }
                });
            });
        self.ui.show_save_dialog = window_open && !cancel_requested;

        if !save_requested {
            return;
        }

        let stem = safe_project_stem(&self.ui.save_file_name);
        let destination = self.project_dir.join(format!("{stem}.rpx"));
        let handle = self.runtime.active_document_handle().raw();
        let is_current_file = self
            .project_paths
            .get(&handle)
            .is_some_and(|current| current == &destination);
        if destination.exists() && !is_current_file {
            self.ui.last_error =
                Some("A saved project already uses that filename. Choose another name.".to_owned());
            self.ui.show_save_dialog = true;
            return;
        }

        match self.runtime.save_active_document_rpx(&destination) {
            Ok(()) => {
                self.project_paths.insert(handle, destination);
                self.ui.thumbnail_cache.clear();
                self.ui.last_error = None;
                self.ui.show_save_dialog = false;
            }
            Err(error) => {
                self.ui.last_error = Some(error.to_string());
                self.ui.show_save_dialog = true;
            }
        }
    }

    pub(in crate::android) fn show_saved_projects_window(&mut self, context: &egui::Context) {
        if !self.ui.show_saved_projects {
            return;
        }

        let projects = match list_saved_projects(&self.project_dir, &self.legacy_project_dir) {
            Ok(projects) => projects,
            Err(error) => {
                self.ui.last_error = Some(format!("Unable to list saved projects: {error}"));
                Vec::new()
            }
        };
        let mut window_open = self.ui.show_saved_projects;
        let mut selected_project = None;
        let mut open_from_device = false;

        egui::Window::new("Saved .rpx projects")
            .id(egui::Id::unique("dzp-saved-projects-window"))
            .collapsible(false)
            .resizable(true)
            .default_width(360.0)
            .open(&mut window_open)
            .show(context, |ui| {
                if ui
                    .add_enabled(
                        !self.ui.file_transfer_in_progress,
                        egui::Button::new("Open .rpx from device…"),
                    )
                    .clicked()
                {
                    open_from_device = true;
                }
                ui.separator();
                if projects.is_empty() {
                    ui.label("No saved projects yet. Save a canvas from the editor.");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for project in &projects {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.strong(&project.name);
                                        ui.label(format!(
                                            "{} KiB",
                                            project.size_bytes.div_ceil(1024)
                                        ));
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button("Open").clicked() {
                                                selected_project = Some(project.path.clone());
                                            }
                                        },
                                    );
                                });
                                ui.separator();
                            }
                        });
                }
            });
        self.ui.show_saved_projects = window_open;
        if open_from_device {
            self.ui.show_saved_projects = false;
            self.begin_open_project_from_device();
        }

        if let Some(path) = selected_project {
            match self.runtime.open_document_rpx(&path) {
                Ok(handle) => {
                    self.project_paths.insert(handle.raw(), path);
                    self.ui.thumbnail_cache.clear();
                    self.ui.last_error = None;
                    self.ui.show_saved_projects = false;
                    self.ui.screen = AppScreen::Editor;
                }
                Err(error) => {
                    self.ui.last_error = Some(format!("Unable to open RPX project: {error}"));
                }
            }
        }
    }
}
