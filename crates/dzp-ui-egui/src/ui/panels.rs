//! Brush and layer panel presentation.

use eframe::egui::{self, Color32};

use super::super::DzpApp;

impl DzpApp {
    pub(in crate::android) fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        const PROFILES: [&str; 6] = ["Soft", "Balanced", "Crisp", "Sketch", "Wash", "Custom"];

        ui.heading("Brush");
        let mut selected = self.ui.brush_profile.min(PROFILES.len() - 1);
        egui::ComboBox::from_id_salt("dzp-brush-profile")
            .selected_text(PROFILES[selected])
            .show_ui(ui, |ui| {
                for (index, name) in PROFILES.iter().enumerate() {
                    ui.selectable_value(&mut selected, index, *name);
                }
            });
        if selected != self.ui.brush_profile {
            self.ui.brush_profile = selected;
            if selected < 5 {
                if let Err(error) = self.runtime.apply_brush_profile(selected) {
                    self.ui.last_error = Some(error.to_string());
                }
            }
        }

        let mut settings = self.runtime.brush_settings();
        ui.label(if settings.eraser {
            "Eraser mode"
        } else {
            "Brush mode"
        });
        let mut changed = false;
        changed |= ui
            .add(egui::Slider::new(&mut settings.size, 1.0..=512.0).text("Size"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut settings.hardness, 0.0..=1.0).text("Hardness"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut settings.opacity, 0.0..=1.0).text("Opacity"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut settings.flow, 0.0..=1.0).text("Flow"))
            .changed();

        let mut color = Color32::from_rgba_unmultiplied(
            settings.color[0],
            settings.color[1],
            settings.color[2],
            settings.color[3],
        );
        ui.horizontal(|ui| {
            ui.label("Color");
            if ui.color_edit_button_srgba(&mut color).changed() {
                settings.color = color.to_array();
                changed = true;
            }
        });

        if changed {
            self.ui.brush_profile = 5;
            if let Err(error) = self.runtime.set_brush_settings(settings) {
                self.ui.last_error = Some(error.to_string());
            }
        }
    }

    pub(in crate::android) fn show_layer_panel(&mut self, ui: &mut egui::Ui) {
        let layers = self.runtime.layers();
        let mut add_layer = false;
        let mut remove_layer = None;
        let mut activate_layer = None;
        let mut visibility_change = None;
        let mut lock_change = None;
        let mut opacity_change = None;
        let mut rename_start = None;
        let mut rename_commit = None;
        let mut finish_rename = false;
        let mut reorder = None;

        ui.horizontal(|ui| {
            ui.heading("Layers");
            if ui.button("+").on_hover_text("Add layer").clicked() {
                add_layer = true;
            }
        });
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (display_index, layer) in layers.iter().enumerate() {
                let target_index = layers.len().saturating_sub(display_index + 1);
                let frame = egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(
                        42,
                        51,
                        63,
                        (self.ui.panel_opacity * 255.0).round() as u8,
                    ))
                    .inner_margin(egui::Margin::same(4));
                let (_, dropped) = ui.dnd_drop_zone::<u64, _>(frame, |ui| {
                    ui.dnd_drag_source(
                        egui::Id::unique(("dzp-layer-row", layer.id)),
                        layer.id,
                        |ui| {
                            ui.horizontal(|ui| {
                                let mut visible = layer.visible;
                                if ui.checkbox(&mut visible, "").changed() {
                                    visibility_change = Some((layer.id, visible));
                                }
                                if ui.selectable_label(layer.active, &layer.name).clicked() {
                                    activate_layer = Some(layer.id);
                                }
                                if ui
                                    .button(if layer.locked { "🔒" } else { "🔓" })
                                    .on_hover_text("Toggle layer lock")
                                    .clicked()
                                {
                                    lock_change = Some((layer.id, !layer.locked));
                                }
                                if ui.button("✎").on_hover_text("Rename").clicked() {
                                    rename_start = Some((layer.id, layer.name.clone()));
                                }
                                if ui
                                    .add_enabled(layers.len() > 1, egui::Button::new("×"))
                                    .on_hover_text("Remove layer")
                                    .clicked()
                                {
                                    remove_layer = Some(layer.id);
                                }
                            });
                            let mut opacity = layer.opacity;
                            if ui
                                .add(
                                    egui::Slider::new(&mut opacity, 0.0..=1.0)
                                        .show_value(false)
                                        .text("Opacity"),
                                )
                                .changed()
                            {
                                opacity_change = Some((layer.id, opacity));
                            }
                        },
                    );
                });
                if let Some(dragged_id) = dropped {
                    reorder = Some((*dragged_id, target_index));
                }
            }
        });

        if let Some((layer_id, name)) = &mut self.ui.rename_layer {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Rename");
                ui.text_edit_singleline(name);
                if ui.button("Save").clicked() {
                    rename_commit = Some((*layer_id, name.clone()));
                    finish_rename = true;
                }
                if ui.button("Cancel").clicked() {
                    finish_rename = true;
                }
            });
        }
        if finish_rename {
            self.ui.rename_layer = None;
        }

        if add_layer {
            let name = format!("Layer {}", layers.len() + 1);
            match self.runtime.add_layer(&name) {
                Ok(_) => self.ui.last_error = None,
                Err(error) => self.ui.last_error = Some(error.to_string()),
            }
        }
        if let Some(id) = activate_layer {
            let result = self.runtime.set_active_layer(id);
            self.record_result(result);
        }
        if let Some((id, visible)) = visibility_change {
            let result = self.runtime.set_layer_visible(id, visible);
            self.record_result(result);
        }
        if let Some((id, locked)) = lock_change {
            let result = self.runtime.set_layer_locked(id, locked);
            self.record_result(result);
        }
        if let Some((id, opacity)) = opacity_change {
            let result = self.runtime.set_layer_opacity(id, opacity);
            self.record_result(result);
        }
        if let Some((id, name)) = rename_commit {
            let result = self.runtime.rename_layer(id, &name);
            self.record_result(result);
        }
        if let Some((id, name)) = rename_start {
            self.ui.rename_layer = Some((id, name));
        }
        if let Some(id) = remove_layer {
            let result = self.runtime.remove_layer(id);
            self.record_result(result);
        }
        if let Some((id, target_index)) = reorder {
            let result = self.runtime.move_layer(id, target_index);
            self.record_result(result);
        }
    }
}
