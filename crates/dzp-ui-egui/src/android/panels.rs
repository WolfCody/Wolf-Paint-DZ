//! Brush and layer editor panels.

use super::*;
use crate::ui::icon::{VectorIcon, icon_button_sized};

impl DzpApp {
    pub(super) fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        // These are parameter profiles for the current round raster tip. They
        // deliberately do not claim texture, wet-paint mixing or blend-mode
        // behavior that the raster engine does not implement yet.
        const CATEGORIES: [&str; 4] = ["Pen", "Pencil-like", "Airbrush-like", "Paint-like"];
        const PROFILES: [(&str, f32, f32, f32); 12] = [
            ("Dip Pen Hard", 1.00, 1.00, 1.00),
            ("Dip Pen Soft", 0.62, 0.82, 0.92),
            ("G-Pen", 0.94, 0.96, 1.00),
            ("Mechanical Pencil", 0.88, 0.92, 0.94),
            ("Graphite Pencil", 0.38, 0.62, 0.78),
            ("Charcoal", 0.18, 0.74, 0.66),
            ("Airbrush", 0.08, 0.48, 0.52),
            ("Soft Glow", 0.04, 0.76, 0.40),
            ("Fine Spray", 0.16, 0.34, 0.46),
            ("Watercolor", 0.28, 0.44, 0.46),
            ("Flat Brush", 0.86, 0.78, 0.92),
            ("Wash", 0.34, 0.40, 0.54),
        ];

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

        ui.separator();
        ui.label("Preset library");
        let original_category = if self.brush_profile < PROFILES.len() {
            self.brush_profile / 3
        } else {
            0
        };
        let mut category = original_category;
        ui.horizontal_wrapped(|ui| {
            for (index, name) in CATEGORIES.iter().enumerate() {
                ui.selectable_value(&mut category, index, *name);
            }
        });

        let mut selected = if category != original_category {
            category * 3
        } else if self.brush_profile < PROFILES.len() {
            self.brush_profile
        } else {
            usize::MAX
        };
        let mut profile_changed = category != original_category;
        ui.horizontal_wrapped(|ui| {
            for (index, (name, _, _, _)) in PROFILES.iter().enumerate() {
                if index / 3 == category
                    && ui.selectable_value(&mut selected, index, *name).changed()
                {
                    profile_changed = true;
                }
            }
        });

        if profile_changed {
            self.brush_profile = selected;
            let mut preset = self.runtime.brush_settings();
            let (_, hardness, flow, opacity) = PROFILES[selected];
            preset.hardness = hardness;
            preset.flow = flow;
            preset.opacity = opacity;
            preset.eraser = false;
            let result = self.runtime.set_brush_settings(preset);
            self.record_result(result);
        } else if self.brush_profile == 12 {
            ui.label("Custom settings");
        }
        ui.small("Round-tip parameter profiles; texture and wet mixing are not enabled yet.");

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
            self.brush_profile = 12;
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
            self.brush_profile = 12;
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
