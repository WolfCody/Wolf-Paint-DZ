//! Non-destructive image-import preview controls.

use eframe::egui;

use super::super::DzpApp;

impl DzpApp {
    pub(super) fn show_import_preview_panel(&mut self, ctx: &egui::Context) {
        if !self.import_preview_active {
            return;
        }
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("Import image")
            .id(egui::Id::unique("dzp-image-import-panel"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::LEFT_TOP, [12.0, 72.0])
            .show(ctx, |ui| {
                ui.label(&self.import_display_name);
                ui.label("Drag the image to move it. Drag a corner handle to change perspective.");
                ui.label("Two fingers move, scale and rotate the preview.");
                ui.separator();
                ui.label("New raster layer name");
                ui.text_edit_singleline(&mut self.import_layer_name);
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.runtime.cancel_image_import();
            self.import_preview_active = false;
            self.import_drag = None;
            self.last_error = None;
        } else if apply {
            match self.runtime.apply_image_import(&self.import_layer_name) {
                Ok(_) => {
                    self.import_preview_active = false;
                    self.import_drag = None;
                    self.show_layers = true;
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
    }
}
