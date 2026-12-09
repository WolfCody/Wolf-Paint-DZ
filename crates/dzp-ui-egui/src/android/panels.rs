//! Brush and layer editor panels.

use super::*;
use crate::ui::brush_preview::paint_brush_stroke_sample;
use crate::ui::icon::{VectorIcon, icon_button_sized};
use core_brush::BUILTIN_BRUSH_PRESETS;

fn layer_document_index(layer_count: usize, display_index: usize) -> Option<usize> {
    (display_index < layer_count).then(|| layer_count - display_index - 1)
}

fn adjacent_layer_document_index(
    layer_count: usize,
    display_index: usize,
    display_delta: isize,
) -> Option<usize> {
    if display_index >= layer_count {
        return None;
    }
    let target_display_index = display_index.checked_add_signed(display_delta)?;
    layer_document_index(layer_count, target_display_index)
}

impl DzpApp {
    pub(super) fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        const CATEGORIES: [&str; 9] = [
            "All",
            "Pen",
            "Pencil",
            "Airbrush",
            "Paint & Mix",
            "Marker",
            "Ink",
            "Texture",
            "Special",
        ];

        ui.heading("Brush library");
        ui.label("64 built-in brushes · tap a brush to preview and select");

        let preview_settings = self.runtime.brush_settings();
        let preview_color = Color32::from_rgba_unmultiplied(
            preview_settings.color[0],
            preview_settings.color[1],
            preview_settings.color[2],
            preview_settings.color[3],
        );
        let (preview_rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 66.0), egui::Sense::hover());
        paint_brush_stroke_sample(
            ui.painter(),
            preview_rect,
            preview_settings.tip,
            preview_settings.size,
            preview_settings.hardness,
            preview_settings.opacity,
            preview_settings.flow,
            preview_settings.angle_degrees,
            preview_color,
        );
        ui.add_space(4.0);

        // Keep the search query in egui's temporary UI memory so it survives
        // immediate-mode redraws without adding application-global state.
        let search_id = egui::Id::new("dzp-brush-library-search");
        let mut search = ui
            .ctx()
            .data(|data| data.get_temp::<String>(search_id))
            .unwrap_or_default();
        ui.horizontal(|ui| {
            let search_width = (ui.available_width() - 58.0).max(80.0);
            ui.add_sized(
                [search_width, 44.0],
                egui::TextEdit::singleline(&mut search).hint_text("Search all brushes"),
            );
            if !search.is_empty()
                && ui
                    .add_sized([54.0, 44.0], egui::Button::new("Clear"))
                    .clicked()
            {
                search.clear();
            }
        });
        ui.ctx()
            .data_mut(|data| data.insert_temp(search_id, search.clone()));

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

        // Lightweight library filters live in egui memory; no document state is changed.
        let category_id = egui::Id::new("dzp-brush-library-category");
        let mut category = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(category_id))
            .unwrap_or(0)
            .min(CATEGORIES.len() - 1);
        let scope_id = egui::Id::new("dzp-brush-library-scope");
        let mut scope = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(scope_id))
            .unwrap_or(0)
            .min(2);
        let favorites_id = egui::Id::new("dzp-brush-library-favorites");
        let mut favorites = ui
            .ctx()
            .data(|data| data.get_temp::<Vec<usize>>(favorites_id))
            .unwrap_or_default();
        favorites.retain(|index| *index < BUILTIN_BRUSH_PRESETS.len());
        let recent_id = egui::Id::new("dzp-brush-library-recent");
        let mut recent = ui
            .ctx()
            .data(|data| data.get_temp::<Vec<usize>>(recent_id))
            .unwrap_or_default();
        recent.retain(|index| *index < BUILTIN_BRUSH_PRESETS.len());
        if recent.is_empty() && self.brush_profile < BUILTIN_BRUSH_PRESETS.len() {
            recent.push(self.brush_profile);
        }

        ui.horizontal(|ui| {
            for (index, label) in ["All", "Recent", "Starred"].iter().enumerate() {
                if ui
                    .add_sized(
                        [ui.available_width().min(104.0), 44.0],
                        egui::Button::selectable(scope == index, *label),
                    )
                    .clicked()
                {
                    scope = index;
                }
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(scope_id, scope));

        if scope == 0 {
            egui::ScrollArea::horizontal()
                .id_salt("dzp-brush-categories")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (index, name) in CATEGORIES.iter().enumerate() {
                            let count = if index == 0 {
                                BUILTIN_BRUSH_PRESETS.len()
                            } else {
                                BUILTIN_BRUSH_PRESETS
                                    .iter()
                                    .filter(|preset| preset.category == *name)
                                    .count()
                            };
                            let label = format!("{name} · {count}");
                            let width = (name.len() as f32 * 7.0 + 52.0).max(68.0);
                            if ui
                                .add_sized(
                                    [width, 44.0],
                                    egui::Button::selectable(category == index, label),
                                )
                                .clicked()
                            {
                                category = index;
                            }
                        }
                    });
                });
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(category_id, category));

        let search_query = search.trim().to_lowercase();
        let visible_indices: Vec<usize> = match scope {
            1 => recent
                .iter()
                .copied()
                .filter(|index| {
                    let preset = &BUILTIN_BRUSH_PRESETS[*index];
                    preset.name.to_lowercase().contains(&search_query)
                        || preset.category.to_lowercase().contains(&search_query)
                })
                .collect(),
            2 => favorites
                .iter()
                .copied()
                .filter(|index| {
                    let preset = &BUILTIN_BRUSH_PRESETS[*index];
                    preset.name.to_lowercase().contains(&search_query)
                        || preset.category.to_lowercase().contains(&search_query)
                })
                .collect(),
            _ => BUILTIN_BRUSH_PRESETS
                .iter()
                .enumerate()
                .filter(|(_, preset)| {
                    (category == 0 || preset.category == CATEGORIES[category])
                        && (search_query.is_empty()
                            || preset.name.to_lowercase().contains(&search_query)
                            || preset.category.to_lowercase().contains(&search_query))
                })
                .map(|(index, _)| index)
                .collect(),
        };

        let mut selected = usize::MAX;
        let mut profile_changed = false;
        egui::ScrollArea::vertical()
            .id_salt("dzp-brush-presets")
            .max_height(280.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if visible_indices.is_empty() {
                    ui.label(if scope == 2 {
                        "No starred brushes yet · tap ☆ on any brush"
                    } else if scope == 1 {
                        "Your recent brushes will appear here"
                    } else {
                        "No brushes found in this category"
                    });
                }
                for index in visible_indices.iter().copied() {
                    let preset = &BUILTIN_BRUSH_PRESETS[index];
                    let is_selected = self.brush_profile == index;
                    let card = egui::Frame::default()
                        .fill(if is_selected {
                            Color32::from_rgb(52, 76, 101)
                        } else {
                            Color32::from_rgb(32, 40, 50)
                        })
                        .stroke(egui::Stroke::new(
                            if is_selected { 1.5 } else { 0.5 },
                            if is_selected {
                                Color32::from_rgb(75, 137, 236)
                            } else {
                                Color32::from_white_alpha(24)
                            },
                        ))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(6));
                    card.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                if ui.selectable_label(is_selected, preset.name).clicked() {
                                    selected = index;
                                    profile_changed = true;
                                }
                                ui.small(format!("{} · {:?}", preset.category, preset.tip));
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let starred = favorites.contains(&index);
                                    if ui
                                        .add_sized(
                                            [44.0, 44.0],
                                            egui::Button::new(if starred { "★" } else { "☆" }),
                                        )
                                        .on_hover_text(if starred {
                                            "Remove from starred"
                                        } else {
                                            "Add to starred"
                                        })
                                        .clicked()
                                    {
                                        if starred {
                                            favorites.retain(|item| *item != index);
                                        } else {
                                            favorites.push(index);
                                        }
                                    }
                                },
                            );
                        });
                        let (sample_rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 26.0),
                            egui::Sense::hover(),
                        );
                        if ui.is_rect_visible(sample_rect) {
                            paint_brush_stroke_sample(
                                ui.painter(),
                                sample_rect,
                                preset.tip,
                                32.0,
                                preset.hardness,
                                preset.opacity,
                                preset.flow,
                                preset.angle_degrees,
                                Color32::from_rgb(225, 230, 240),
                            );
                        }
                    });
                    ui.add_space(4.0);
                }
            });

        ui.ctx().data_mut(|data| {
            data.insert_temp(favorites_id, favorites.clone());
            data.insert_temp(recent_id, recent.clone());
        });
        if profile_changed && selected < BUILTIN_BRUSH_PRESETS.len() {
            recent.retain(|index| *index != selected);
            recent.insert(0, selected);
            recent.truncate(12);
            ui.ctx()
                .data_mut(|data| data.insert_temp(recent_id, recent.clone()));
            self.brush_profile = selected;
            let preset = BUILTIN_BRUSH_PRESETS[selected];
            let mut settings = self.runtime.brush_settings();
            settings.tip = preset.tip;
            settings.hardness = preset.hardness;
            settings.flow = preset.flow;
            settings.opacity = preset.opacity;
            settings.angle_degrees = preset.angle_degrees;
            settings.eraser = false;
            let result = self.runtime.set_brush_settings(settings);
            self.record_result(result);
        } else if self.brush_profile == BUILTIN_BRUSH_PRESETS.len() {
            ui.label("Custom settings");
        }

        let mut settings = self.runtime.brush_settings();
        ui.separator();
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
        ui.label("Stylus pressure response");
        let mut pressure_curve = settings.pressure_curve;
        let mut pressure_curve_changed = false;
        pressure_curve_changed |= ui
            .add(
                egui::Slider::new(&mut pressure_curve.low, 0.0..=pressure_curve.mid)
                    .text("Light pressure"),
            )
            .changed();
        pressure_curve_changed |= ui
            .add(
                egui::Slider::new(
                    &mut pressure_curve.mid,
                    pressure_curve.low..=pressure_curve.high,
                )
                .text("Medium pressure"),
            )
            .changed();
        pressure_curve_changed |= ui
            .add(
                egui::Slider::new(&mut pressure_curve.high, pressure_curve.mid..=1.0)
                    .text("Firm pressure"),
            )
            .changed();
        if pressure_curve_changed {
            settings.pressure_curve = pressure_curve;
            changed = true;
        }

        ui.separator();
        ui.label("Stylus tilt geometry");
        changed |= ui
            .checkbox(
                &mut settings.tilt_dynamics.enabled,
                "Use pen tilt to shape the brush footprint",
            )
            .changed();
        if settings.tilt_dynamics.enabled {
            changed |= ui
                .add(
                    egui::Slider::new(
                        &mut settings.tilt_dynamics.minimum_minor_axis_ratio,
                        core_brush::MIN_TILT_MINOR_AXIS_RATIO..=1.0,
                    )
                    .text("Minimum footprint width"),
                )
                .changed();
            ui.small("The long axis follows the pen direction; a flatter pen creates a narrower footprint.");
        }

        if settings.tip == core_brush::BrushTip::Chisel {
            changed |= ui
                .add(
                    egui::Slider::new(&mut settings.angle_degrees, -180.0..=180.0)
                        .text("Tip angle"),
                )
                .changed();
        }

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
            self.brush_profile = BUILTIN_BRUSH_PRESETS.len();
            if let Err(error) = self.runtime.set_brush_settings(settings) {
                self.last_error = Some(error.to_string());
            }
        }

        ui.separator();
        ui.small(match settings.tip {
            core_brush::BrushTip::Round => "Round tip · pressure-responsive circular coverage",
            core_brush::BrushTip::Chisel => "Chisel tip · rotated flat elliptical footprint",
            core_brush::BrushTip::Pencil => "Graphite tip · deterministic grain pattern",
            core_brush::BrushTip::Airbrush => "Airbrush tip · soft radial falloff",
            core_brush::BrushTip::Watercolor => "Wash tip · soft edge with subtle paper-like grain",
            core_brush::BrushTip::Spray => "Spray tip · deterministic sparse particles",
            core_brush::BrushTip::DryBrush => "Dry brush tip · broken, canvas-anchored grain",
            core_brush::BrushTip::Marker => "Marker tip · broad, even felt-tip coverage",
            core_brush::BrushTip::Smudge => {
                "Smudge tip · round-coverage fallback; colour mixing is not implemented"
            }
        });
        ui.small("Wet pigment mixing and additive glow are not simulated.");
    }

    pub(super) fn show_layer_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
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
        let mut merge_down = None;

        ui.horizontal(|ui| {
            ui.heading("Layers");
            ui.label(format!("{} layers", layers.len()));
            if ui.button("+").on_hover_text("Add layer").clicked() {
                add_layer = true;
            }
        });
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (display_index, layer) in layers.iter().enumerate() {
                let Some(target_index) = layer_document_index(layers.len(), display_index) else {
                    continue;
                };
                let frame = egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(
                        42,
                        51,
                        63,
                        (self.panel_opacity * 255.0).round() as u8,
                    ))
                    .inner_margin(egui::Margin::same(4));
                let (_, dropped) = ui.dnd_drop_zone::<u64, _>(frame, |ui| {
                    ui.horizontal(|ui| {
                        // Keep reorder ownership on its own grip; tapping the layer
                        // name or its quick controls must never start a canvas drag.
                        ui.dnd_drag_source(
                            egui::Id::new(("dzp-layer-drag-handle", layer.id)),
                            layer.id,
                            |ui| {
                                icon_button_sized(ui, VectorIcon::DragHandle, false, true, 44.0)
                                    .on_hover_text("Drag to reorder this layer");
                            },
                        );

                        if icon_button_sized(
                            ui,
                            if layer.visible {
                                VectorIcon::Visible
                            } else {
                                VectorIcon::Hidden
                            },
                            layer.visible,
                            true,
                            44.0,
                        )
                        .on_hover_text(if layer.visible {
                            "Hide layer"
                        } else {
                            "Show layer"
                        })
                        .clicked()
                        {
                            visibility_change = Some((layer.id, !layer.visible));
                        }

                        let name_width = (ui.available_width() - 52.0).max(48.0);
                        if ui
                            .add_sized(
                                egui::vec2(name_width, 44.0),
                                egui::Button::selectable(layer.active, &layer.name),
                            )
                            .clicked()
                        {
                            activate_layer = Some(layer.id);
                        }

                        ui.menu_button("⋯", |ui| {
                            if ui
                                .button(if layer.locked {
                                    "Unlock layer"
                                } else {
                                    "Lock layer"
                                })
                                .clicked()
                            {
                                lock_change = Some((layer.id, !layer.locked));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(display_index > 0, egui::Button::new("Move up"))
                                .clicked()
                            {
                                reorder =
                                    adjacent_layer_document_index(layers.len(), display_index, -1)
                                        .map(|index| (layer.id, index));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    display_index + 1 < layers.len(),
                                    egui::Button::new("Move down"),
                                )
                                .clicked()
                            {
                                reorder =
                                    adjacent_layer_document_index(layers.len(), display_index, 1)
                                        .map(|index| (layer.id, index));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Duplicate layer").clicked() {
                                duplicate_layer = Some((layer.id, format!("{} copy", layer.name)));
                                ui.close();
                            }
                            let can_merge_down = layer.active
                                && display_index + 1 < layers.len()
                                && !layer.locked
                                && !layers[display_index + 1].locked;
                            if ui
                                .add_enabled(can_merge_down, egui::Button::new("Merge down"))
                                .on_hover_text("Merge this layer into the layer below")
                                .clicked()
                            {
                                merge_down = Some(layer.id);
                                ui.close();
                            }
                            if ui.button("Rename layer").clicked() {
                                rename_start = Some((layer.id, layer.name.clone()));
                                ui.close();
                            }
                            if ui
                                .add_enabled(layers.len() > 1, egui::Button::new("Remove layer"))
                                .clicked()
                            {
                                remove_layer = Some(layer.id);
                                ui.close();
                            }
                        });
                    });

                    // Opacity is a contextual property of the selected layer.
                    // Showing one slider avoids repeating controls on every row.
                    if layer.active {
                        let mut opacity = layer.opacity;
                        if ui
                            .add(egui::Slider::new(&mut opacity, 0.0..=1.0).text("Opacity"))
                            .changed()
                        {
                            opacity_change = Some((layer.id, opacity));
                        }
                    }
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
        if let Some(id) = merge_down {
            match self.runtime.merge_layer_down(id) {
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
            // Match the custom-settings sentinel used by the brush library.
            self.brush_profile = BUILTIN_BRUSH_PRESETS.len();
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

#[cfg(test)]
mod layer_reorder_tests {
    use super::{adjacent_layer_document_index, layer_document_index};

    #[test]
    fn displayed_top_and_bottom_map_to_document_order() {
        assert_eq!(layer_document_index(3, 0), Some(2));
        assert_eq!(layer_document_index(3, 1), Some(1));
        assert_eq!(layer_document_index(3, 2), Some(0));
    }

    #[test]
    fn moving_a_layer_up_or_down_uses_bottom_to_top_indices() {
        assert_eq!(adjacent_layer_document_index(3, 1, -1), Some(2));
        assert_eq!(adjacent_layer_document_index(3, 1, 1), Some(0));
        assert_eq!(adjacent_layer_document_index(3, 0, -1), None);
        assert_eq!(adjacent_layer_document_index(3, 2, 1), None);
    }

    #[test]
    fn invalid_display_indices_are_rejected() {
        assert_eq!(layer_document_index(0, 0), None);
        assert_eq!(adjacent_layer_document_index(2, 2, 0), None);
    }
}

impl DzpApp {
    /// App-wide preferences, separate from the current brush's parameters.
    /// Returns true when the user requests a reset of floating panel geometry.
    pub(super) fn show_editor_settings_panel(&mut self, ui: &mut egui::Ui) -> bool {
        let mut reset_panel_layout = false;
        let mut preferences_changed = false;

        ui.heading("Interface");
        ui.checkbox(&mut self.left_handed, "Left-handed interface");
        ui.checkbox(&mut self.finger_drawing, "Draw with finger");
        ui.checkbox(
            &mut self.show_brush_rail,
            "Show brush size and opacity controls",
        );
        if ui.button("Reset Size/Opacity control position").clicked() {
            crate::ui::side_brush_rail::reset_rail_position(ui.ctx());
        }
        ui.checkbox(&mut self.debug_hud, "Show performance diagnostics");

        let mut fullscreen = self.fullscreen;
        if ui.checkbox(&mut fullscreen, "Fullscreen canvas").changed() {
            self.fullscreen = fullscreen;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
        }
        ui.add(
            egui::Slider::new(&mut self.panel_opacity, 0.35..=1.0).text("Floating panel opacity"),
        );

        ui.separator();
        ui.heading("Gestures");
        let mut quick_eyedropper = self.quick_eyedropper_enabled;
        if ui
            .checkbox(&mut quick_eyedropper, "Quick eyedropper")
            .changed()
        {
            self.quick_eyedropper_enabled = quick_eyedropper;
            preferences_changed = true;
        }

        let mut delay_ms = self.quick_eyedropper_delay_ms;
        if ui
            .add_enabled(
                self.quick_eyedropper_enabled,
                egui::Slider::new(
                    &mut delay_ms,
                    preferences::MIN_EYEDROPPER_DELAY_MS..=preferences::MAX_EYEDROPPER_DELAY_MS,
                )
                .text("Activation delay"),
            )
            .changed()
        {
            self.quick_eyedropper_delay_ms = delay_ms;
            preferences_changed = true;
        }
        ui.small(format!(
            "Hold on the canvas for {:.2} s, then release to sample the color. A second finger cancels the gesture.",
            f32::from(self.quick_eyedropper_delay_ms) / 1_000.0
        ));

        if preferences_changed {
            let snapshot = preferences::EditorPreferences {
                quick_eyedropper_enabled: self.quick_eyedropper_enabled,
                quick_eyedropper_delay_ms: self.quick_eyedropper_delay_ms,
            };
            if let Err(error) = preferences::save(&self.editor_preferences_path, snapshot) {
                self.last_error = Some(format!("Unable to save editor preferences: {error}"));
            }
        }

        ui.separator();
        ui.heading("Drawing");
        let mut stabilizer = self.stabilizer_level;
        if ui
            .add(egui::Slider::new(&mut stabilizer, 0..=10).text("Stroke stabilizer"))
            .changed()
        {
            self.stabilizer_level = stabilizer;
            self.stroke_filter =
                OneEuroFilter2D::new(OneEuroConfig::from_stabilizer_level(stabilizer));
            self.stroke_filter.reset();
        }
        ui.small(if stabilizer == 0 {
            "No additional smoothing."
        } else {
            "Adaptive smoothing: slow movement is steadier while fast strokes stay responsive."
        });

        ui.separator();
        ui.heading("Workspace");
        if ui
            .button("Reset brush, color and layer panel positions")
            .clicked()
        {
            reset_panel_layout = true;
        }
        ui.small("Move a tool panel with its handle. Its panel menu contains rotation and collapse options.");

        ui.separator();
        ui.heading("Files and export");
        ui.small(
            "Open, save, import and PNG/JPEG/WebP export are available from File in the top bar.",
        );

        reset_panel_layout
    }
}
