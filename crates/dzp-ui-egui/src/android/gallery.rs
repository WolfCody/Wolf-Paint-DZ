//! Welcome and in-memory/persistent gallery screen rendering.

use super::*;

impl DzpApp {
    fn open_new_canvas(&mut self, document_count: usize) {
        self.new_document_name = format!("Untitled {}", document_count + 1);
        self.new_canvas_width = "2048".to_owned();
        self.new_canvas_height = "2048".to_owned();
        self.last_error = None;
        self.show_new_document_dialog = true;
    }

    fn show_new_canvas(&mut self, ui: &mut egui::Ui) {
        const PRESETS: [(&str, u32, u32); 4] = [
            ("Square", 2048, 2048),
            ("Portrait", 1080, 1920),
            ("Landscape", 1920, 1080),
            ("A4 size", 2480, 3508),
        ];
        let mut back = false;
        let mut create = false;
        egui::Panel::top("dzp-new-canvas-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    back = ui
                        .add_sized([64.0, 44.0], egui::Button::new("Back"))
                        .clicked();
                    ui.heading("New canvas");
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.add_space(6.0);
                    ui.heading("Canvas type");
                    ui.horizontal_wrapped(|ui| {
                        ui.add_sized([108.0, 44.0], egui::Button::new("Raster").selected(true));
                        ui.add_enabled(false, egui::Button::new("Vector · not available"));
                    });

                    ui.separator();
                    ui.heading("Canvas size");
                    ui.horizontal_wrapped(|ui| {
                        for (label, width, height) in PRESETS {
                            let selected = self.new_canvas_width.trim().parse::<u32>() == Ok(width)
                                && self.new_canvas_height.trim().parse::<u32>() == Ok(height);
                            let button = egui::Button::new(format!("{label}\n{width} × {height}"))
                                .selected(selected);
                            if ui.add_sized([116.0, 48.0], button).clicked() {
                                self.new_canvas_width = width.to_string();
                                self.new_canvas_height = height.to_string();
                                self.last_error = None;
                            }
                        }
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Width (px)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_canvas_width)
                                .desired_width(62.0),
                        );
                        ui.label("Height (px)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_canvas_height)
                                .desired_width(62.0),
                        );
                        if ui.button("Swap").clicked() {
                            std::mem::swap(&mut self.new_canvas_width, &mut self.new_canvas_height);
                            self.last_error = None;
                        }
                    });

                    let dimensions = self.new_canvas_size();
                    match &dimensions {
                        Ok(size) => {
                            let preview = egui::vec2(size.width() as f32, size.height() as f32);
                            let scale = 80.0 / preview.x.max(preview.y);
                            let (response, painter) =
                                ui.allocate_painter(egui::vec2(96.0, 88.0), egui::Sense::hover());
                            let sheet = egui::Rect::from_center_size(
                                response.rect.center(),
                                (preview * scale).max(egui::vec2(1.0, 1.0)),
                            );
                            painter.rect_filled(sheet, 2.0, Color32::from_rgb(205, 216, 225));
                        }
                        Err(error) => {
                            ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                        }
                    }

                    ui.label("Project name");
                    ui.text_edit_singleline(&mut self.new_document_name);
                    if let Some(error) = &self.last_error {
                        ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                    }
                    ui.add_enabled_ui(
                        dimensions.is_ok() && !self.new_document_name.trim().is_empty(),
                        |ui| {
                            create = ui
                                .add_sized(
                                    [148.0, 46.0],
                                    egui::Button::new(RichText::new("Create canvas").strong()),
                                )
                                .clicked();
                        },
                    );
                });
            });

        if back {
            self.show_new_document_dialog = false;
            self.last_error = None;
            ui.ctx().request_repaint();
        } else if create {
            match self.new_canvas_size() {
                Ok(size) => match self.runtime.create_document(
                    self.new_document_name.trim(),
                    size.width(),
                    size.height(),
                ) {
                    Ok(_) => {
                        self.thumbnail_cache.clear();
                        self.last_error = None;
                        self.show_new_document_dialog = false;
                        self.screen = AppScreen::Editor;
                        ui.ctx().request_repaint();
                    }
                    Err(error) => self.last_error = Some(error.to_string()),
                },
                Err(error) => self.last_error = Some(error),
            }
        }
    }

    fn new_canvas_size(&self) -> Result<core_model::CanvasSize, String> {
        let width = self.new_canvas_width.trim().parse::<u32>();
        let height = self.new_canvas_height.trim().parse::<u32>();
        match (width, height) {
            (Ok(width), Ok(height)) => {
                core_model::CanvasSize::new(width, height).map_err(|error| error.to_string())
            }
            _ => Err("Enter a whole number for width and height.".to_owned()),
        }
    }

    pub(super) fn show_welcome(&mut self, ui: &mut egui::Ui) {
        if self.show_new_document_dialog {
            self.show_new_canvas(ui);
            return;
        }

        let mut next_screen = None;
        let mut create_new = false;
        let mut open_external = false;
        egui::Panel::top("dzp-welcome-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong());
                    ui.label("Dzek Wolf Paint");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("OFFLINE")
                                .small()
                                .color(Color32::from_rgb(132, 157, 176)),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.16).max(32.0));
                    ui.label(
                        RichText::new("DZP")
                            .size(54.0)
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.label(
                        RichText::new("Dzek Wolf Paint")
                            .size(22.0)
                            .color(Color32::from_rgb(151, 168, 183)),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("A quiet, offline raster studio.")
                            .color(Color32::from_rgb(132, 146, 160)),
                    );
                    ui.add_space(28.0);
                    if ui.button("Start drawing").clicked() {
                        create_new = true;
                    }
                    if ui.button("Open gallery").clicked() {
                        next_screen = Some(AppScreen::Gallery);
                    }
                    if ui
                        .add_enabled(
                            !self.file_transfer_in_progress,
                            egui::Button::new("Open .rpx project…"),
                        )
                        .clicked()
                    {
                        open_external = true;
                    }
                });
            });
        if create_new {
            let count = self
                .runtime
                .documents()
                .map_or(0, |documents| documents.len());
            self.open_new_canvas(count);
            ui.ctx().request_repaint();
        }
        if let Some(screen) = next_screen {
            self.screen = screen;
        }
        if open_external {
            self.begin_open_project_from_device();
        }
    }

    #[rustfmt::skip]
    pub(super) fn show_gallery(&mut self, ui: &mut egui::Ui) {
        if self.show_new_document_dialog {
            self.show_new_canvas(ui);
            return;
        }

        let documents = match self.runtime.documents() {
            Ok(documents) => documents,
            Err(error) => {
                self.last_error = Some(error.to_string());
                Vec::new()
            }
        };
        self.thumbnail_cache
            .retain(|key, _| documents.iter().any(|document| document.handle.raw() == *key));

        let mut create_new = false;
        let mut open_document = None;
        let mut close_document = None;
        let mut open_external = false;

        egui::Panel::top("dzp-gallery-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show(ui, |ui| {
                // Keep gallery actions reachable on narrow portrait displays.
                ui.horizontal_wrapped(|ui| {
                    ui.heading(
                        RichText::new("Your documents")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("+ New document").clicked() {
                            create_new = true;
                        }
                        if ui.button("Saved projects").clicked() {
                            self.show_saved_projects = true;
                        }
                        if ui
                            .add_enabled(
                                !self.file_transfer_in_progress,
                                egui::Button::new("Open from device"),
                            )
                            .clicked()
                        {
                            open_external = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show(ui, |ui| {
                if documents.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.heading("No documents yet");
                        if ui.button("Create your first canvas").clicked() {
                            create_new = true;
                        }
                    });
                    return;
                }

                ui.label(
                    RichText::new("Open documents in this session")
                        .small()
                        .color(Color32::from_rgb(132, 146, 160)),
                );
                if let Some(error) = &self.last_error {
                    ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                }
                ui.label(
                    RichText::new("Projects are restored automatically from app storage")
                        .small()
                        .color(Color32::from_rgb(132, 146, 160)),
                );
                ui.add_space(8.0);
                let columns = if ui.available_width() >= 900.0 {
                    3
                } else if ui.available_width() >= 560.0 {
                    2
                } else {
                    1
                };
                let row_count = documents.len().div_ceil(columns);
                let runtime = &mut self.runtime;
                let cache = &mut self.thumbnail_cache;
                let last_error = &mut self.last_error;

                egui::ScrollArea::vertical().show_rows(
                    ui,
                    236.0,
                    row_count,
                    |ui, visible_rows| {
                        for row in visible_rows {
                            ui.columns(columns, |column_uis| {
                                for column in 0..columns {
                                    let index = row * columns + column;
                                    let Some(document) = documents.get(index) else {
                                        continue;
                                    };
                                    let card_ui = &mut column_uis[column];
                                    card_ui.group(|ui| {
                                        let key = document.handle.raw();
                                        let texture = if let Some(texture) = cache.get(&key) {
                                            Some(texture.clone())
                                        } else {
                                            match runtime.thumbnail_rgba(
                                                document.handle,
                                                176,
                                                132,
                                            ) {
                                                Ok(pixels) => {
                                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                                        [176, 132],
                                                        &pixels,
                                                    );
                                                    let texture = ui.ctx().load_texture(
                                                        format!("dzp-document-{key}"),
                                                        image,
                                                        TextureOptions::LINEAR,
                                                    );
                                                    cache.insert(key, texture.clone());
                                                    // Keep gallery GPU memory bounded even after browsing many documents.
                                                    if cache.len() > 32 {
                                                        if let Some(evict) = cache.keys().copied().find(|candidate| *candidate != key) {
                                                            cache.remove(&evict);
                                                        }
                                                    }
                                                    Some(texture)
                                                }
                                                Err(error) => {
                                                    *last_error = Some(error.to_string());
                                                    None
                                                }
                                            }
                                        };

                                        if let Some(texture) = texture {
                                            ui.image((texture.id(), egui::vec2(176.0, 132.0)));
                                        } else {
                                            ui.allocate_ui(egui::vec2(176.0, 132.0), |ui| {
                                                ui.centered_and_justified(|ui| {
                                                    ui.label("Preview unavailable");
                                                });
                                            });
                                        }
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.strong(&document.name);
                                            if document.active {
                                                ui.label(
                                                    RichText::new("ACTIVE")
                                                        .small()
                                                        .color(Color32::from_rgb(132, 177, 153)),
                                                );
                                            }
                                            if document.recovered {
                                                ui.label(
                                                    RichText::new("RECOVERED")
                                                        .small()
                                                        .color(Color32::from_rgb(234, 185, 104)),
                                                );
                                            } else if document.saved {
                                                ui.label(
                                                    RichText::new("SAVED")
                                                        .small()
                                                        .color(Color32::from_rgb(132, 177, 153)),
                                                );
                                            }
                                        });
                                        ui.label(format!(
                                            "{} × {}  ·  {} layers",
                                            document.width, document.height, document.layer_count
                                        ));
                                        ui.horizontal(|ui| {
                                            if ui.button("Open").clicked() {
                                                open_document = Some(document.handle);
                                            }
                                            if ui.button("Close").clicked() {
                                                close_document = Some(document.handle);
                                            }
                                        });
                                    });
                                }
                            });
                        }
                    },
                );
            });

        self.show_saved_projects_window(ui.ctx());

        if open_external {
            self.begin_open_project_from_device();
        }

        if create_new {
            self.open_new_canvas(documents.len());
            ui.ctx().request_repaint();
        }

        if let Some(handle) = open_document {
            match self.runtime.select_document(handle) {
                Ok(()) => {
                    self.thumbnail_cache.clear();
                    self.last_error = None;
                    self.screen = AppScreen::Editor;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
        if let Some(handle) = close_document {
            match self.runtime.close_document(handle) {
                Ok(()) => {
                    self.thumbnail_cache.remove(&handle.raw());
                    self.project_paths.remove(&handle.raw());
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
    }
}
