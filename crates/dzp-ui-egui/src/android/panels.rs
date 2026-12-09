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
        let search_query = search.trim().to_lowercase();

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
        let original_category = if self.brush_profile < BUILTIN_BRUSH_PRESETS.len() {
            CATEGORIES
                .iter()
                .position(|name| *name == BUILTIN_BRUSH_PRESETS[self.brush_profile].category)
                .unwrap_or(0)
        } else {
            0
        };
        let mut category = original_category;
        egui::ScrollArea::horizontal()
            .id_salt("dzp-brush-categories")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, name) in CATEGORIES.iter().enumerate() {
                        let width = (name.len() as f32 * 8.0 + 28.0).max(58.0);
                        if ui
                            .add_sized(
                                [width, 44.0],
                                egui::Button::selectable(category == index, *name),
                            )
                            .clicked()
                        {
                            category = index;
                        }
                    }
                });
            });

        let first_in_category = BUILTIN_BRUSH_PRESETS
            .iter()
            .position(|preset| {
                (category == 0 || preset.category == CATEGORIES[category])
                    && preset.name.to_lowercase().contains(&search_query)
            })
            .unwrap_or(usize::MAX);
        let mut selected = if category != original_category && category != 0 {
            first_in_category
        } else if self.brush_profile < BUILTIN_BRUSH_PRESETS.len() {
            self.brush_profile
        } else {
            usize::MAX
        };
        // Opening the All view is a filter change, not a brush-selection action.
        let mut profile_changed = category != original_category && category != 0;
        egui::ScrollArea::vertical()
            .id_salt("dzp-brush-presets")
            .max_height(220.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut visible_count = 0usize;
                ui.columns(2, |columns| {
                    for (index, preset) in BUILTIN_BRUSH_PRESETS.iter().enumerate() {
                        if (category != 0 && preset.category != CATEGORIES[category])
                            || !preset.name.to_lowercase().contains(&search_query)
                        {
                            continue;
                        }
                        visible_count += 1;
                        let column = index % 2;
                        let width = columns[column].available_width();
                        let response = columns[column].add_sized(
                            [width, 68.0],
                            egui::Button::selectable(selected == index, preset.name),
                        );
                        let sample_rect = egui::Rect::from_min_max(
                            response.rect.left_bottom() - egui::vec2(0.0, 25.0),
                            response.rect.right_bottom() - egui::vec2(0.0, 3.0),
                        );
                        // The ScrollArea still lays out every preset so scrolling
                        // remains stable, but preview geometry is only generated for
                        // cards intersecting the visible clip rectangle.
                        if columns[column].is_rect_visible(sample_rect) {
                            paint_brush_stroke_sample(
                                columns[column].painter(),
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
                        if response.clicked() {
                            selected = index;
                            profile_changed = true;
                        }
                    }
                });
                if visible_count == 0 {
                    ui.label("No brushes found in this category");
                }
            });

        if profile_changed && selected < BUILTIN_BRUSH_PRESETS.len() {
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
        changed |= ui.checkbox(
            &mut settings.tilt_dynamics.enabled,
            "Use pen tilt to shape the brush footprint",
        ).changed();
        if settings.tilt_dynamics.enabled {
            changed |= ui.add(
                egui::Slider::new(
                    &mut settings.tilt_dynamics.minimum_minor_axis_ratio,
                    core_brush::MIN_TILT_MINOR_AXIS_RATIO..=1.0,
                )
                .text("Minimum footprint width"),
            ).changed();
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

        ui.separator();
        ui.label("Stylus tilt shaping");
        changed |= ui
            .checkbox(&mut settings.tilt_dynamics.enabled, "Enable tilt-sensitive footprint")
            .changed();
        if settings.tilt_dynamics.enabled {
            changed |= ui
                .add(
                    egui::Slider::new(
                        &mut settings.tilt_dynamics.minimum_minor_axis_ratio,
                        core_brush::MIN_TILT_MINOR_AXIS_RATIO..=1.0,
                    )
                    .text("Minimum width ratio"),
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
                    ui.horizontal_wrapped(|ui| {
                        // Only the explicit grip starts a reorder drag. Buttons and
                        // layer-name selection retain ordinary click semantics.
                        ui.dnd_drag_source(
                            egui::Id::new(("dzp-layer-drag-handle", layer.id)),
                            layer.id,
                            |ui| {
                                icon_button_sized(ui, VectorIcon::DragHandle, false, true, 44.0)
                                    .on_hover_text("Drag this handle to reorder the layer");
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

                        if ui.selectable_label(layer.active, &layer.name).clicked() {
                            activate_layer = Some(layer.id);
                        }

                        if icon_button_sized(
                            ui,
                            if layer.locked {
                                VectorIcon::Locked
                            } else {
                                VectorIcon::Unlocked
                            },
                            layer.locked,
                            true,
                            44.0,
                        )
                        .on_hover_text(if layer.locked {
                            "Unlock layer"
                        } else {
                            "Lock layer"
                        })
                        .clicked()
                        {
                            lock_change = Some((layer.id, !layer.locked));
                        }

                        if icon_button_sized(ui, VectorIcon::MoveUp, false, display_index > 0, 44.0)
                            .on_hover_text("Move layer up")
                            .clicked()
                        {
                            reorder =
                                adjacent_layer_document_index(layers.len(), display_index, -1)
                                    .map(|index| (layer.id, index));
                        }

                        if icon_button_sized(
                            ui,
                            VectorIcon::MoveDown,
                            false,
                            display_index + 1 < layers.len(),
                            44.0,
                        )
                        .on_hover_text("Move layer down")
                        .clicked()
                        {
                            reorder = adjacent_layer_document_index(layers.len(), display_index, 1)
                                .map(|index| (layer.id, index));
                        }

                        if icon_button_sized(ui, VectorIcon::Duplicate, false, true, 44.0)
                            .on_hover_text("Duplicate layer")
                            .clicked()
                        {
                            duplicate_layer = Some((layer.id, format!("{} copy", layer.name)));
                        }

                        if icon_button_sized(ui, VectorIcon::Rename, false, true, 44.0)
                            .on_hover_text("Rename layer")
                            .clicked()
                        {
                            rename_start = Some((layer.id, layer.name.clone()));
                        }

                        if icon_button_sized(ui, VectorIcon::Delete, false, layers.len() > 1, 44.0)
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
