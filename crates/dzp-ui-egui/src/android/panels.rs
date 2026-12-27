//! Brush and layer editor panels.

use super::*;
use crate::brush_library::{CATEGORIES, Scope};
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
    /// Selecting a brush returns to the canvas. Stars and settings stay in the studio.
    pub(super) fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        let mut settings = self.runtime.brush_settings();
        let active_name = BUILTIN_BRUSH_PRESETS
            .get(self.brush_profile)
            .map_or("Custom brush", |preset| preset.name);
        let view_id = egui::Id::new("dzp-brush-studio-view");
        let mut view = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(view_id))
            .unwrap_or(0)
            .min(2);
        let body_height = ui.available_height().min(ui.clip_rect().height());
        let compact = body_height < 330.0;
        let target_height = 40.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().interact_size.y = target_height;
        ui.spacing_mut().button_padding.y = 4.0;
        let tab_width = ((ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0).max(1.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 3.0;
            for (index, label) in ["Brushes", "My Brushes", "Adjust"].iter().enumerate() {
                if ui
                    .add_sized(
                        [tab_width, target_height],
                        egui::Button::selectable(view == index, *label),
                    )
                    .clicked()
                {
                    view = index;
                }
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(view_id, view));
        if body_height >= 400.0 && view == 0 {
            ui.add(egui::Label::new(format!("Selected: {active_name}")).truncate());
            let (rect, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 6.0, Color32::from_gray(20));
            paint_brush_stroke_sample(
                ui.painter(),
                rect.shrink(3.0),
                settings.tip,
                settings.size,
                settings.hardness,
                settings.opacity,
                settings.flow,
                settings.angle_degrees,
                Color32::from_gray(235),
            );
        }

        if view == 1 {
            self.show_custom_brushes(ui);
            return;
        }

        if view == 0 {
            let search_id = egui::Id::new("dzp-brush-library-search");
            let mut search = ui
                .ctx()
                .data(|data| data.get_temp::<String>(search_id))
                .unwrap_or_default();
            let mut filter_changed = false;
            ui.horizontal(|ui| {
                let search_width =
                    (ui.available_width() - 48.0 - ui.spacing().item_spacing.x).max(1.0);
                filter_changed |= ui
                    .add_sized(
                        [search_width, target_height],
                        egui::TextEdit::singleline(&mut search).hint_text("Search brushes"),
                    )
                    .changed();
                if ui
                    .add_enabled(
                        !search.is_empty(),
                        egui::Button::new("×").min_size(egui::vec2(48.0, target_height)),
                    )
                    .on_hover_text("Clear search")
                    .clicked()
                {
                    search.clear();
                    filter_changed = true;
                }
            });

            let scope_id = egui::Id::new("dzp-brush-library-scope-v2");
            let mut scope = ui
                .ctx()
                .data(|data| data.get_temp::<Scope>(scope_id))
                .unwrap_or_default();
            let category_id = egui::Id::new("dzp-brush-library-category");
            let mut category = ui
                .ctx()
                .data(|data| data.get_temp::<usize>(category_id))
                .unwrap_or(0)
                .min(CATEGORIES.len() - 1);
            ui.horizontal(|ui| {
                let previous_scope = scope;
                let previous_category = category;
                let width =
                    ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0 - 8.0).max(20.0);
                egui::ComboBox::from_id_salt("dzp-brush-scope-menu")
                    .selected_text(match scope {
                        Scope::All => "All brushes",
                        Scope::Recent => "Recent",
                        Scope::Favorites => "Favorites",
                    })
                    .width(width)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut scope, Scope::All, "All");
                        ui.selectable_value(&mut scope, Scope::Recent, "Recent");
                        ui.selectable_value(&mut scope, Scope::Favorites, "Favorites");
                    });
                ui.add_enabled_ui(scope == Scope::All, |ui| {
                    egui::ComboBox::from_id_salt("dzp-brush-category-menu")
                        .selected_text(if category == 0 {
                            "All types"
                        } else {
                            CATEGORIES[category]
                        })
                        .width(width)
                        .show_ui(ui, |ui| {
                            for (index, name) in CATEGORIES.iter().enumerate() {
                                ui.selectable_value(&mut category, index, *name);
                            }
                        });
                });
                filter_changed |= previous_scope != scope || previous_category != category;
            });
            ui.ctx().data_mut(|data| {
                data.insert_temp(search_id, search.clone());
                data.insert_temp(scope_id, scope);
                data.insert_temp(category_id, category);
            });

            let visible = self.brush_library.visible(scope, category, &search);
            if visible.is_empty() {
                ui.label(match scope {
                    Scope::Favorites if search.trim().is_empty() => {
                        "Tap the star on a brush to save it here."
                    }
                    Scope::Recent if search.trim().is_empty() => "Selected brushes appear here.",
                    _ => "No matches. Try another category or search.",
                });
            }

            let remaining = ui.available_height().min(ui.clip_rect().height());
            let show_footer = !compact && remaining >= 165.0;
            let list_height = if show_footer {
                remaining - 100.0
            } else {
                remaining
            };
            let mut selected = None;
            let mut favorites_changed = false;
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("dzp-brush-presets-v2")
                .max_height(list_height.max(1.0))
                .auto_shrink([false, false]);
            if filter_changed {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            const ROW_HEIGHT: f32 = 58.0;
            scroll.show_rows(ui, ROW_HEIGHT, visible.len(), |ui, rows| {
                for row in rows {
                    let index = visible[row];
                    let preset = &BUILTIN_BRUSH_PRESETS[index];
                    let active = self.brush_profile == index;
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), ROW_HEIGHT),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        rect,
                        8.0,
                        if active {
                            ui.visuals().selection.bg_fill
                        } else {
                            Color32::from_rgb(38, 38, 41)
                        },
                    );
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let star_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - 48.0, rect.top()),
                        egui::vec2(48.0, ROW_HEIGHT),
                    );
                    let name_rect = egui::Rect::from_min_max(
                        rect.min,
                        egui::pos2(star_rect.left() - 4.0, rect.top() + 30.0),
                    );
                    let row_id = ui.scope_id().with(("brush", index));
                    let preset_response = ui.interact(
                        egui::Rect::from_min_max(
                            rect.min,
                            egui::pos2(star_rect.left() - 4.0, rect.bottom()),
                        ),
                        row_id.with("preset"),
                        egui::Sense::click(),
                    );
                    let star = ui.interact(star_rect, row_id.with("star"), egui::Sense::click());
                    let starred = self.brush_library.is_favorite(index);
                    let sample_rect = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 4.0, rect.top() + 31.0),
                        egui::pos2(star_rect.left() - 4.0, rect.bottom() - 4.0),
                    );
                    if crate::ui::tap::clicked(ui, &preset_response) {
                        selected = Some(index);
                    }
                    if star
                        .on_hover_text(if starred {
                            "Remove favorite"
                        } else {
                            "Add favorite"
                        })
                        .clicked()
                    {
                        self.brush_library.toggle_favorite(index);
                        favorites_changed = true;
                    }
                    ui.painter().with_clip_rect(name_rect).text(
                        name_rect.left_center() + egui::vec2(10.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        preset.name,
                        egui::FontId::proportional(16.0),
                        ui.visuals().text_color(),
                    );
                    crate::ui::icon::paint_favorite_star(
                        ui.painter(),
                        star_rect.center(),
                        11.0,
                        starred,
                        if starred {
                            Color32::from_rgb(255, 205, 100)
                        } else {
                            ui.visuals().text_color()
                        },
                    );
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
            if favorites_changed {
                self.save_brush_library();
            }
            if let Some(index) = selected
                && self.apply_builtin_brush_preset(index)
            {
                self.show_brush = false;
                ui.ctx().request_repaint();
            }
            if show_footer {
                ui.separator();
                let mut current = self.runtime.brush_settings();
                if crate::ui::bottom_dock::show_inline_brush_controls(ui, &mut current) {
                    let result = self.runtime.set_brush_settings(current);
                    self.record_result(result);
                    ui.ctx().request_repaint();
                }
            }
        } else {
            egui::ScrollArea::vertical()
                .id_salt("dzp-brush-adjust-scroll")
                .max_height(ui.available_height().max(1.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let preview_color = Color32::from_rgba_unmultiplied(
                        settings.color[0],
                        settings.color[1],
                        settings.color[2],
                        settings.color[3],
                    );
                    let (preview_rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 72.0),
                        egui::Sense::hover(),
                    );
                    paint_brush_stroke_sample(
                        ui.painter(),
                        preview_rect,
                        settings.tip,
                        settings.size,
                        settings.hardness,
                        settings.opacity,
                        settings.flow,
                        settings.angle_degrees,
                        preview_color,
                    );
                    ui.label("Brush behavior");
                    let full_width = ui.available_width();
                    let mut changed = false;
                    changed |= ui
                        .add_sized(
                            [full_width, 44.0],
                            egui::Slider::new(&mut settings.size, 1.0..=1000.0)
                                .logarithmic(true)
                                .text("Size px"),
                        )
                        .changed();
                    changed |= ui
                        .add_sized(
                            [full_width, 44.0],
                            egui::Slider::new(&mut settings.opacity, 0.0..=1.0).text("Opacity"),
                        )
                        .changed();

                    ui.horizontal(|ui| {
                        ui.label("Hardness");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small(format!("{:.0}%", settings.hardness * 100.0));
                        });
                    });
                    changed |= ui
                        .add_sized(
                            [full_width, 44.0],
                            egui::Slider::new(&mut settings.hardness, 0.0..=1.0).show_value(false),
                        )
                        .changed();

                    ui.horizontal(|ui| {
                        ui.label("Flow");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small(format!("{:.0}%", settings.flow * 100.0));
                        });
                    });
                    changed |= ui
                        .add_sized(
                            [full_width, 44.0],
                            egui::Slider::new(&mut settings.flow, 0.0..=1.0).show_value(false),
                        )
                        .changed();

                    let mut stabilizer = self.stabilizer_level;
                    ui.horizontal(|ui| {
                        ui.label("Stabilization");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small(if stabilizer == 0 {
                                "Off".to_owned()
                            } else {
                                format!("{stabilizer}/10")
                            });
                        });
                    });
                    if ui
                        .add_sized(
                            [full_width, 44.0],
                            egui::Slider::new(&mut stabilizer, 0..=10).show_value(false),
                        )
                        .changed()
                    {
                        self.stabilizer_level = stabilizer;
                        self.stroke_filter =
                            OneEuroFilter2D::new(OneEuroConfig::from_stabilizer_level(stabilizer));
                        self.stroke_filter.reset();
                    }
                    ui.small(if stabilizer == 0 {
                        "Smoothing off"
                    } else {
                        "Adaptive smoothing · fast strokes retain low latency"
                    });

                    ui.separator();
                    ui.collapsing("Pressure response", |ui| {
                        let mut pressure_curve = settings.pressure_curve;
                        let mut pressure_changed =
                            crate::ui::pressure::show(ui, &mut pressure_curve);

                        ui.horizontal(|ui| {
                            ui.label("Light");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.small(format!("{:.0}%", pressure_curve.low * 100.0));
                                },
                            );
                        });
                        pressure_changed |= ui
                            .add_sized(
                                [ui.available_width(), 42.0],
                                egui::Slider::new(
                                    &mut pressure_curve.low,
                                    0.0..=pressure_curve.mid,
                                )
                                .show_value(false),
                            )
                            .changed();

                        ui.horizontal(|ui| {
                            ui.label("Medium");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.small(format!("{:.0}%", pressure_curve.mid * 100.0));
                                },
                            );
                        });
                        pressure_changed |= ui
                            .add_sized(
                                [ui.available_width(), 42.0],
                                egui::Slider::new(
                                    &mut pressure_curve.mid,
                                    pressure_curve.low..=pressure_curve.high,
                                )
                                .show_value(false),
                            )
                            .changed();

                        ui.horizontal(|ui| {
                            ui.label("Firm");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.small(format!("{:.0}%", pressure_curve.high * 100.0));
                                },
                            );
                        });
                        pressure_changed |= ui
                            .add_sized(
                                [ui.available_width(), 42.0],
                                egui::Slider::new(
                                    &mut pressure_curve.high,
                                    pressure_curve.mid..=1.0,
                                )
                                .show_value(false),
                            )
                            .changed();

                        if pressure_changed {
                            settings.pressure_curve = pressure_curve;
                            changed = true;
                        }
                    });

                    ui.collapsing("Stylus tilt", |ui| {
                        changed |= ui
                            .checkbox(
                                &mut settings.tilt_dynamics.enabled,
                                "Use tilt-shaped brush footprint",
                            )
                            .changed();
                        if settings.tilt_dynamics.enabled {
                            ui.horizontal(|ui| {
                                ui.label("Minimum width");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.small(format!(
                                            "{:.0}%",
                                            settings.tilt_dynamics.minimum_minor_axis_ratio * 100.0
                                        ));
                                    },
                                );
                            });
                            changed |= ui
                                .add_sized(
                                    [ui.available_width(), 42.0],
                                    egui::Slider::new(
                                        &mut settings.tilt_dynamics.minimum_minor_axis_ratio,
                                        core_brush::MIN_TILT_MINOR_AXIS_RATIO..=1.0,
                                    )
                                    .show_value(false),
                                )
                                .changed();
                        }
                    });

                    if settings.tip == core_brush::BrushTip::Chisel {
                        ui.horizontal(|ui| {
                            ui.label("Tip angle");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.small(format!("{:.0}°", settings.angle_degrees));
                                },
                            );
                        });
                        changed |= ui
                            .add_sized(
                                [full_width, 44.0],
                                egui::Slider::new(&mut settings.angle_degrees, -180.0..=180.0)
                                    .show_value(false),
                            )
                            .changed();
                    }

                    if changed {
                        self.show_brush = false;
                        self.brush_profile = BUILTIN_BRUSH_PRESETS.len();
                        let result = self.runtime.set_brush_settings(settings);
                        self.record_result(result);
                    }
                    ui.separator();
                    ui.small(match settings.tip {
                        core_brush::BrushTip::Round => {
                            "Round · pressure-responsive circular coverage"
                        }
                        core_brush::BrushTip::Chisel => {
                            "Chisel · rotated flat elliptical footprint"
                        }
                        core_brush::BrushTip::Pencil => "Pencil · deterministic grain pattern",
                        core_brush::BrushTip::Airbrush => "Airbrush · soft radial falloff",
                        core_brush::BrushTip::Watercolor => {
                            "Watercolor · soft edge and paper-like grain"
                        }
                        core_brush::BrushTip::Smudge => {
                            "Smudge · samples and redistributes canvas colour"
                        }
                        core_brush::BrushTip::Spray => "Spray · deterministic sparse particles",
                        core_brush::BrushTip::DryBrush => {
                            "Dry brush · broken, canvas-anchored grain"
                        }
                        core_brush::BrushTip::Marker => "Marker · broad, even felt-tip coverage",
                    });
                });
        }
    }

    fn show_custom_brushes(&mut self, ui: &mut egui::Ui) {
        use crate::custom_brushes::{self, CustomBrush, MAX_BRUSHES};

        let mut selected = None;
        let mut delete = None;
        let mut save_requested = false;
        let mut status = None;
        let status_id = egui::Id::new("dzp-custom-brush-status");
        let delete_id = egui::Id::new("dzp-delete-custom-brush");
        egui::ScrollArea::vertical()
            .id_salt("dzp-custom-brushes")
            .max_height(ui.available_height().max(1.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label("Save the current brush as a reusable recipe.");
                if let Some(status) = ui.ctx().data(|data| data.get_temp::<String>(status_id)) {
                    ui.small(status);
                }
                let width = ui.available_width();
                ui.add(
                    egui::TextEdit::singleline(&mut self.custom_brush_name)
                        .hint_text("Brush name")
                        .char_limit(40)
                        .desired_width(width),
                );
                let name = self.custom_brush_name.trim();
                let duplicate = self.custom_brushes.iter().any(|brush| brush.name == name);
                if duplicate {
                    ui.small("Name already exists. Choose a different name.");
                }
                save_requested = ui
                    .add_enabled(
                        !name.is_empty() && !duplicate && self.custom_brushes.len() < MAX_BRUSHES,
                        egui::Button::new("Save current brush")
                            .min_size(egui::vec2(ui.available_width(), 44.0)),
                    )
                    .clicked();
                ui.separator();
                ui.small(format!(
                    "{} / {MAX_BRUSHES} brushes",
                    self.custom_brushes.len()
                ));

                for (index, brush) in self.custom_brushes.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        if ui
                            .add_sized(
                                [ui.available_width(), 44.0],
                                egui::Button::new(brush.name.as_str()),
                            )
                            .clicked()
                        {
                            selected = Some(index);
                        }
                        let s = brush.settings;
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 48.0),
                            egui::Sense::click(),
                        );
                        paint_brush_stroke_sample(
                            ui.painter(),
                            rect,
                            s.tip,
                            s.size,
                            s.hardness,
                            s.opacity,
                            s.flow,
                            s.angle_degrees,
                            Color32::from_rgb(225, 230, 240),
                        );
                        if response.clicked() {
                            selected = Some(index);
                        }
                        let pending = ui
                            .ctx()
                            .data(|data| data.get_temp::<String>(delete_id))
                            .is_some_and(|name| name == brush.name);
                        if pending {
                            ui.label("Delete this saved brush?");
                            ui.horizontal(|ui| {
                                if ui.button("Cancel").clicked() {
                                    ui.ctx().data_mut(|data| data.remove::<String>(delete_id));
                                }
                                if ui.button("Delete").clicked() {
                                    delete = Some(index);
                                    ui.ctx().data_mut(|data| data.remove::<String>(delete_id));
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.small(format!("{:.1} px · {:.0}%", s.size, s.opacity * 100.0));
                                if ui.button("Delete…").clicked() {
                                    ui.ctx().data_mut(|data| {
                                        data.insert_temp(delete_id, brush.name.clone());
                                    });
                                }
                            });
                        }
                    });
                    ui.separator();
                }
            });

        if save_requested {
            if let Some(brush) = CustomBrush::new(
                &self.custom_brush_name,
                self.runtime.brush_settings(),
                self.stabilizer_level,
            ) {
                let mut candidate = self.custom_brushes.clone();
                candidate.push(brush);
                match custom_brushes::save(&self.custom_brush_path, &candidate) {
                    Ok(()) => {
                        self.custom_brushes = candidate;
                        self.custom_brush_name.clear();
                        status = Some("Custom brush saved".to_owned());
                    }
                    Err(error) => status = Some(format!("Could not save brush: {error}")),
                }
            } else {
                status = Some("Invalid brush name or settings".to_owned());
            }
        } else if let Some(index) = delete {
            let mut candidate = self.custom_brushes.clone();
            candidate.remove(index);
            match custom_brushes::save(&self.custom_brush_path, &candidate) {
                Ok(()) => {
                    self.custom_brushes = candidate;
                    status = Some("Custom brush deleted".to_owned());
                }
                Err(error) => status = Some(format!("Could not delete brush: {error}")),
            }
        } else if let Some(index) = selected {
            let brush = &self.custom_brushes[index];
            let mut settings = brush.settings;
            settings.color = self.runtime.brush_settings().color;
            let stabilization = brush.stabilization;
            match self.runtime.set_brush_settings(settings) {
                Ok(()) => {
                    self.runtime
                        .select_raster_tool(crate::runtime::RasterTool::Freehand);
                    self.show_brush = false;
                    self.brush_profile = BUILTIN_BRUSH_PRESETS.len();
                    self.stabilizer_level = stabilization;
                    self.stroke_filter =
                        OneEuroFilter2D::new(OneEuroConfig::from_stabilizer_level(stabilization));
                    ui.ctx().request_repaint();
                }
                Err(error) => status = Some(error.to_string()),
            }
        }
        if let Some(status) = status {
            ui.ctx()
                .data_mut(|data| data.insert_temp(status_id, status));
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn show_layer_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
        let layers = self.runtime.layers();
        let key = self.runtime.layer_preview_key();
        if self.layer_thumbnail_key != Some(key) {
            self.layer_thumbnail_cache.clear();
            self.layer_thumbnail_key = Some(key);
        }
        let mut thumbnail_budget = 4;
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

        ui.horizontal_wrapped(|ui| {
            if ui
                .add_sized([68.0, 44.0], egui::Button::new("+ Layer"))
                .on_hover_text("Add layer")
                .clicked()
            {
                add_layer = true;
            }
            if let Some(layer) = layers.iter().find(|layer| layer.active) {
                if ui
                    .add_sized([68., 44.], egui::Button::new("Copy"))
                    .on_hover_text("Duplicate active layer")
                    .clicked()
                {
                    duplicate_layer = Some((layer.id, format!("{} copy", layer.name)));
                }
            }
            if let Some(index) = layers.iter().position(|l| l.active) {
                ui.menu_button(
                    format!("Select {}/{}", layers.len() - index, layers.len()),
                    |ui| {
                        ui.spacing_mut().interact_size.y = 44.;
                        egui::ScrollArea::vertical()
                            .max_height(240.)
                            .show(ui, |ui| {
                                for (i, l) in layers.iter().enumerate() {
                                    let name: String = l.name.chars().take(22).collect();
                                    if ui
                                        .selectable_label(
                                            l.active,
                                            format!("{}  {name}", layers.len() - i),
                                        )
                                        .clicked()
                                    {
                                        activate_layer = Some(l.id);
                                        ui.close();
                                    }
                                }
                            });
                    },
                );
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 42.;
            if ui.button("Add photo").clicked() {
                self.begin_import_image();
            }
            if ui.button("Reference").clicked() {
                self.begin_reference();
            }
        });
        ui.separator();

        let visible_height = ui.available_height().min(ui.clip_rect().height());
        // Leave room beneath the scrolling list for opacity and, when
        // present, the rename controls rather than scrolling them off-screen.
        let footer_height = if self.rename_layer.is_some() {
            184.0
        } else {
            119.0
        };
        let list_height = (visible_height - footer_height).max(48.0);
        let list_scroll = egui::ScrollArea::vertical().max_height(list_height);
        list_scroll.show_rows(ui, 60.0, layers.len(), |ui, rows| {
            for display_index in rows {
                let layer = &layers[display_index];
                let Some(target_index) = layer_document_index(layers.len(), display_index) else {
                    continue;
                };
                let frame = egui::Frame::default()
                    .fill(if layer.active {
                        ui.visuals().selection.bg_fill
                    } else {
                        Color32::from_rgba_unmultiplied(
                            42,
                            42,
                            46,
                            (self.panel_opacity * 255.0).round() as u8,
                        )
                    })
                    .inner_margin(egui::Margin::same(4));
                let (_, dropped) = ui.dnd_drop_zone::<u64, _>(frame, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size = egui::vec2(44.0, 44.0);
                        ui.spacing_mut().button_padding.x = 4.0;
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

                        let width = (ui.available_width() - 96.0).max(32.0);
                        let (rect, selected) = crate::ui::layer_pick::target(ui, layer.id, width);
                        if selected {
                            activate_layer = Some(layer.id);
                        }
                        if ui.is_rect_visible(rect) {
                            let mut text_rect = rect.shrink(3.0);
                            if width >= 78.0 {
                                let thumb = egui::Rect::from_min_size(
                                    rect.left_top() + egui::vec2(2.0, 4.0),
                                    egui::Vec2::splat(44.0),
                                );
                                let painter = ui.painter();
                                painter.rect_filled(thumb, 3.0, Color32::from_gray(110));
                                for row in 0..6 {
                                    for col in 0..6 {
                                        if (row + col) % 2 == 0 {
                                            let square = egui::Rect::from_min_size(
                                                thumb.min
                                                    + egui::vec2(col as f32, row as f32)
                                                        * (44.0 / 6.0),
                                                egui::Vec2::splat(44.0 / 6.0),
                                            );
                                            painter.rect_filled(
                                                square,
                                                0.0,
                                                Color32::from_gray(160),
                                            );
                                        }
                                    }
                                }
                                if !self.layer_thumbnail_cache.contains_key(&layer.id) {
                                    if thumbnail_budget > 0 {
                                        thumbnail_budget -= 1;
                                        if let Some(rgba) =
                                            self.runtime.layer_thumbnail_rgba(layer.id)
                                        {
                                            const EDGE: usize = crate::runtime::LAYER_PREVIEW_EDGE;
                                            let texture = ui.ctx().load_texture(
                                                format!("layer-preview-{}", layer.id),
                                                egui::ColorImage::from_rgba_premultiplied(
                                                    [EDGE, EDGE],
                                                    &rgba,
                                                ),
                                                egui::TextureOptions::LINEAR,
                                            );
                                            if self.layer_thumbnail_cache.len() >= 64
                                                && let Some(old) = self
                                                    .layer_thumbnail_cache
                                                    .keys()
                                                    .copied()
                                                    .find(|id| *id != layer.id)
                                            {
                                                self.layer_thumbnail_cache.remove(&old);
                                            }
                                            self.layer_thumbnail_cache.insert(layer.id, texture);
                                        }
                                    } else {
                                        ui.ctx().request_repaint();
                                    }
                                }
                                if let Some(texture) = self.layer_thumbnail_cache.get(&layer.id) {
                                    ui.painter().image(
                                        texture.id(),
                                        thumb,
                                        egui::Rect::from_min_max(
                                            egui::Pos2::ZERO,
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        Color32::WHITE,
                                    );
                                }
                                text_rect.min.x = thumb.right() + 5.0;
                            }
                            let painter = ui.painter().with_clip_rect(text_rect);
                            painter.text(
                                text_rect.left_top() + egui::vec2(0.0, 8.0),
                                egui::Align2::LEFT_CENTER,
                                &layer.name,
                                egui::FontId::proportional(14.0),
                                ui.visuals().text_color(),
                            );
                            painter.text(
                                text_rect.left_bottom() - egui::vec2(0.0, 10.0),
                                egui::Align2::LEFT_CENTER,
                                format!(
                                    "{:.0}%{}",
                                    layer.opacity * 100.0,
                                    if layer.locked { " · Locked" } else { "" }
                                ),
                                egui::FontId::proportional(12.0),
                                ui.visuals().text_color(),
                            );
                        }

                        // Reordering has its own gesture owner, separate from selection and visibility.
                        ui.dnd_drag_source(
                            egui::Id::unique(("dzp-layer-drag-handle", layer.id)),
                            layer.id,
                            |ui| {
                                icon_button_sized(ui, VectorIcon::DragHandle, false, true, 44.0)
                                    .on_hover_text("Drag to reorder this layer");
                            },
                        );
                        ui.menu_button("...", |ui| {
                            if ui.button("Select layer").clicked() {
                                activate_layer = Some(layer.id);
                                ui.close();
                            }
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
                });
                if let Some(dragged_id) = dropped {
                    reorder = Some((*dragged_id, target_index));
                }
            }
        });

        if let Some(layer) = layers.iter().find(|layer| layer.active) {
            let mut opacity = layer.opacity;
            ui.separator();
            ui.label(format!("Layer opacity: {:.0}%", opacity * 100.0));
            ui.spacing_mut().slider_width = ui.available_width().max(24.0);
            if ui
                .add(egui::Slider::new(&mut opacity, 0.0..=1.0).show_value(false))
                .changed()
            {
                opacity_change = Some((layer.id, opacity));
            }
        }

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
            // Both the dock and the row list were painted from the old snapshot.
            ui.ctx().request_repaint();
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
        preferences_changed |= ui
            .checkbox(&mut self.left_handed, "Left-handed interface")
            .changed();
        preferences_changed |= ui
            .checkbox(&mut self.finger_drawing, "Draw with finger")
            .changed();
        preferences_changed |= ui
            .checkbox(
                &mut self.show_brush_shelf,
                "Keep size / opacity controls visible on phones",
            )
            .changed();
        preferences_changed |= ui
            .checkbox(
                &mut self.show_brush_rail,
                "Keep size / opacity rail visible on tablets",
            )
            .changed();
        if ui.button("Reset Size/Opacity control position").clicked() {
            crate::ui::side_brush_rail::reset_rail_position(ui.ctx());
        }
        preferences_changed |= ui
            .checkbox(&mut self.debug_hud, "Show performance diagnostics")
            .changed();

        let mut fullscreen = self.fullscreen;
        if ui.checkbox(&mut fullscreen, "Fullscreen canvas").changed() {
            self.fullscreen = fullscreen;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
        }
        preferences_changed |= ui
            .add(
                egui::Slider::new(&mut self.panel_opacity, 0.35..=1.0)
                    .text("Floating panel opacity"),
            )
            .changed();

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

        ui.separator();
        ui.heading("Drawing");
        let mut stabilizer = self.stabilizer_level;
        if ui
            .add(egui::Slider::new(&mut stabilizer, 0..=10).text("Stroke stabilizer"))
            .changed()
        {
            self.stabilizer_level = stabilizer;
            preferences_changed = true;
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
        if ui.button("Reset interface preferences").clicked() {
            let defaults = preferences::EditorPreferences::default();
            self.left_handed = defaults.left_handed;
            self.finger_drawing = defaults.finger_drawing;
            self.show_brush_rail = defaults.show_brush_rail;
            self.show_brush_shelf = defaults.show_brush_shelf;
            self.debug_hud = defaults.debug_hud;
            self.panel_opacity = f32::from(defaults.panel_opacity_percent) / 100.0;
            preferences_changed = true;
        }
        ui.small("Resets interface controls only; drawings and brushes are kept.");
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
            "Open, save, import and PNG/JPEG/WebP export are available from Menu in the bottom dock or Import in the top bar.",
        );

        if preferences_changed {
            self.persist_editor_preferences();
        }
        reset_panel_layout
    }

    pub(super) fn persist_editor_preferences(&mut self) {
        let snapshot = preferences::EditorPreferences {
            quick_eyedropper_enabled: self.quick_eyedropper_enabled,
            quick_eyedropper_delay_ms: self.quick_eyedropper_delay_ms,
            left_handed: self.left_handed,
            finger_drawing: self.finger_drawing,
            show_brush_rail: self.show_brush_rail,
            show_brush_shelf: self.show_brush_shelf,
            debug_hud: self.debug_hud,
            panel_opacity_percent: (self.panel_opacity * 100.0).round() as u8,
            stabilizer_level: self.stabilizer_level,
        };
        if let Err(error) = preferences::save(&self.editor_preferences_path, snapshot) {
            self.last_error = Some(format!("Unable to save editor preferences: {error}"));
        }
    }
}
