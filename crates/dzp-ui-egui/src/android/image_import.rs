//! Image picker event handling and non-destructive transform preview UI.

use super::*;

impl DzpApp {
    pub(super) fn begin_reference(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        self.begin_import_image();
        self.as_reference = true;
    }
    pub(super) fn show_reference(&mut self, ctx: &egui::Context) {
        let Some(tex) = &self.reference else {
            return;
        };
        let mut open = true;
        let area = ctx.content_rect();
        let mut replace = false;
        let response = egui::Window::new("Reference")
            .open(&mut open)
            .resizable(false)
            .default_pos(area.min + egui::vec2(8., 85.))
            .constrain_to(area)
            .show(ctx, |ui| {
                let size = tex.resolution_vec2();
                let max_width = (area.width() - 40.).clamp(100., 540.);
                self.reference_width = self.reference_width.clamp(90., max_width);
                let scale = (self.reference_width / size.x).min((area.height() * 0.6) / size.y);
                ui.image((tex.id(), size * scale));
                ui.spacing_mut().slider_width = self.reference_width.clamp(100., 230.);
                ui.add(
                    egui::Slider::new(&mut self.reference_width, 90.0..=max_width)
                        .show_value(false),
                );
                replace = ui.button("Change photo").clicked();
            });
        if let Some(r) = response {
            self.reference_hit = ctx.input(|i| {
                i.pointer
                    .press_origin()
                    .or(i.pointer.interact_pos())
                    .is_some_and(|p| r.response.rect.contains(p))
            }) || r.response.dragged();
        }
        if !open {
            self.reference = None;
            self.reference_hit = true;
        }
        if replace {
            self.begin_reference();
        }
    }
    pub(super) fn poll_image_picker_events(&mut self, ctx: &egui::Context) {
        if let Some(event) = image_picker::take_event() {
            self.file_transfer_in_progress = false;
            self.last_status = None;
            match event {
                ImagePickerEvent::Picked {
                    width,
                    height,
                    rgba,
                    ..
                } if self.as_reference => {
                    let limit = ctx.input(|i| i.max_texture_side).clamp(1, 2048);
                    let (w, h) = (width as usize, height as usize);
                    let step = w.max(h).div_ceil(limit);
                    let mut pixels = Vec::with_capacity(w.div_ceil(step) * h.div_ceil(step));
                    for row in rgba.chunks_exact(w * 4).step_by(step) {
                        pixels.extend(
                            row.as_chunks::<4>()
                                .0
                                .iter()
                                .step_by(step)
                                .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3])),
                        );
                    }
                    let image = egui::ColorImage::new([w.div_ceil(step), h.div_ceil(step)], pixels);
                    self.reference =
                        Some(ctx.load_texture("reference", image, TextureOptions::LINEAR));
                    self.last_error = None;
                }
                ImagePickerEvent::Picked {
                    width,
                    height,
                    rgba,
                    display_name,
                } => match self.runtime.begin_image_import_owned(width, height, rgba) {
                    Ok(()) => {
                        self.import_display_name = display_name.clone();
                        self.import_layer_name = display_name;
                        self.import_preview_active = true;
                        self.import_drag = None;
                        self.last_error = None;
                    }
                    Err(error) => self.last_error = Some(error.to_string()),
                },
                ImagePickerEvent::Failed(message) => self.last_error = Some(message),
            }
        }
    }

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

    pub(super) fn update_import_quad(&mut self, points: [f32; 8]) {
        match self.runtime.update_image_import_quad_from_screen(points) {
            Ok(()) => self.last_error = None,
            Err(error) => self.last_error = Some(error.to_string()),
        }
    }
}
