//! Brush and layer editor panels.

use super::*;
use crate::ui::icon::{VectorIcon, icon_button_sized};

impl DzpApp {
    pub(super) fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        const PROFILES: [&str; 6] = ["Soft", "Balanced", "Crisp", "Sketch", "Wash", "Custom"];

        ui.heading("Brush");

        let mut stabilizer = self.stabilizer_level;
        if ui
            .add(egui::Slider::new(&mut stabilizer, 0..=10).text("Stabilizer"))
            .changed()
        {
            self.stabilizer_level = stabilizer;
            self.stroke_filter =
                OneEuroFilter2D::new(OneEuroConfig::from_stabilizer_level(stabilizer));
            self.stroke_filter.reset();
        }
        ui.label(if stabilizer == 0 {
            "Smoothing off"
        } else {
            "Adaptive smoothing · fast strokes retain low latency"
        });

        let mut selected = self.brush_profile.min(PROFILES.len() - 1);
        egui::ComboBox::from_id_salt("dzp-brush-profile")
            .selected_text(PROFILES[selected])
            .show_ui(ui, |ui| {
                for (index, name) in PROFILES.iter().enumerate() {
                    ui.selectable_value(&mut selected, index, *name);
                }
            });
        if selected != self.brush_profile {
            self.brush_profile = selected;
            if selected < 5 {
                if let Err(error) = self.runtime.apply_brush_profile(selected) {
                    self.last_error = Some(error.to_string());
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
            .add(egui::Slider::new(&mut settings.size, 1.0..=1000.0).text("Size"))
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
                let next_color = color.to_array();
                if next_color != settings.color {
                    self.previous_color = settings.color;
                }
                settings.color = next_color;
                changed = true;
            }
        });

        if changed {
            self.brush_profile = 5;
            if let Err(error) = self.runtime.set_brush_settings(settings) {
                self.last_error = Some(error.to_string());
            }
        }
    }

    pub(super) fn show_layer_panel(&mut self, ui: &mut egui::Ui) {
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
        let mut duplicate_layer = None;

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
                        (self.panel_opacity * 255.0).round() as u8,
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
                                if icon_button_sized(ui, VectorIcon::Duplicate, false, true, 44.0)
                                    .on_hover_text("Duplicate layer")
                                    .clicked()
                                {
                                    duplicate_layer =
                                        Some((layer.id, format!("{} copy", layer.name)));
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

        if let Some((layer_id, name)) = &mut self.rename_layer {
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
            self.rename_layer = None;
        }

        if add_layer {
            let name = format!("Layer {}", layers.len() + 1);
            match self.runtime.add_layer(&name) {
                Ok(_) => self.last_error = None,
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
        if let Some((id, name)) = duplicate_layer {
            match self.runtime.duplicate_layer(id, &name) {
                Ok(_) => self.last_error = None,
                Err(error) => self.last_error = Some(error.to_string()),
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
            self.rename_layer = Some((id, name));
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

    fn show_edge_brush_controls(&mut self, ui: &egui::Ui, canvas_rect: egui::Rect) {
        let mut settings = self.runtime.brush_settings();
        let mut changed = false;
        let mut dragging = false;
        let anchor = if self.left_handed {
            egui::Align2::LEFT_CENTER
        } else {
            egui::Align2::RIGHT_CENTER
        };
        let offset = if self.left_handed {
            egui::vec2(8.0, 0.0)
        } else {
            egui::vec2(-8.0, 0.0)
        };

        egui::Area::new(egui::Id::new("dzp-edge-brush-controls"))
            .order(egui::Order::Foreground)
            .anchor(anchor, offset)
            .show(ui.ctx(), |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(25, 30, 37, 232))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(52.0);
                        ui.label("SIZE");
                        let size = ui.add_sized(
                            egui::vec2(40.0, 148.0),
                            egui::Slider::new(&mut settings.size, 1.0..=512.0)
                                .vertical()
                                .show_value(false),
                        );
                        ui.label("ALPHA");
                        let opacity = ui.add_sized(
                            egui::vec2(40.0, 112.0),
                            egui::Slider::new(&mut settings.opacity, 0.0..=1.0)
                                .vertical()
                                .show_value(false),
                        );
                        changed = size.changed() || opacity.changed();
                        dragging = size.dragged() || opacity.dragged();
                    });
            });

        if changed {
            self.brush_profile = 5;
            if let Err(error) = self.runtime.set_brush_settings(settings.clone()) {
                self.last_error = Some(error.to_string());
            }
        }
        if dragging {
            let radius = (settings.size * self.runtime.viewport_zoom() * 0.5).clamp(2.0, 120.0);
            ui.painter().circle_stroke(
                canvas_rect.center(),
                radius,
                egui::Stroke::new(1.5, Color32::WHITE),
            );
            ui.ctx().request_repaint();
        }
    }
}
