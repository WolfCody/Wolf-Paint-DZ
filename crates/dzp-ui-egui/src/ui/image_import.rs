//! Image picker event handling and non-destructive transform preview UI.

use super::*;

impl DzpApp {
    fn poll_image_picker_events(&mut self) {
        if let Some(event) = image_picker::take_event() {
            match event {
                ImagePickerEvent::Picked {
                    width,
                    height,
                    rgba,
                    display_name,
                } => match self.runtime.begin_image_import_owned(width, height, rgba) {
                    Ok(()) => {
                        self.ui.import_display_name = display_name.clone();
                        self.ui.import_layer_name = display_name;
                        self.ui.import_preview_active = true;
                        self.ui.import_drag = None;
                        self.ui.last_error = None;
                    }
                    Err(error) => self.ui.last_error = Some(error.to_string()),
                },
                ImagePickerEvent::Failed(message) => self.ui.last_error = Some(message),
                ImagePickerEvent::Cancelled => {}
            }
        }
    }

    fn show_import_preview_panel(&mut self, ctx: &egui::Context) {
        if !self.ui.import_preview_active {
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
                ui.label(&self.ui.import_display_name);
                ui.label("Drag the image to move it. Drag a corner handle to change perspective.");
                ui.label("Two fingers move, scale and rotate the preview.");
                ui.separator();
                ui.label("New raster layer name");
                ui.text_edit_singleline(&mut self.ui.import_layer_name);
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
            self.ui.import_preview_active = false;
            self.ui.import_drag = None;
            self.ui.last_error = None;
        } else if apply {
            match self.runtime.apply_image_import(&self.ui.import_layer_name) {
                Ok(_) => {
                    self.ui.import_preview_active = false;
                    self.ui.import_drag = None;
                    self.ui.show_layers = true;
                    self.ui.last_error = None;
                }
                Err(error) => self.ui.last_error = Some(error.to_string()),
            }
        }
    }

    fn update_import_quad(&mut self, points: [f32; 8]) {
        match self.runtime.update_image_import_quad_from_screen(points) {
            Ok(()) => self.ui.last_error = None,
            Err(error) => self.ui.last_error = Some(error.to_string()),
        }
    }
}
