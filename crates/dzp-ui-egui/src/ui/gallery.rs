//! Welcome and project-gallery screens.

use eframe::egui::{self, Color32, RichText, TextureOptions};

use super::super::{AppScreen, DzpApp};

impl DzpApp {
    pub(in crate::android) fn show_welcome(&mut self, ui: &mut egui::Ui) {
        let mut next_screen = None;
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
                        next_screen = Some(AppScreen::Editor);
                    }
                    if ui.button("Open gallery").clicked() {
                        next_screen = Some(AppScreen::Gallery);
                    }
                    if ui
                        .add_enabled(
                            !self.ui.file_transfer_in_progress,
                            egui::Button::new("Open .rpx project…"),
                        )
                        .clicked()
                    {
                        open_external = true;
                    }
                });
            });
        if let Some(screen) = next_screen {
            self.ui.screen = screen;
        }
        if open_external {
            self.begin_open_project_from_device();
        }
    }

    #[rustfmt::skip]

    pub(in crate::android) fn show_gallery(&mut self, ui: &mut egui::Ui) {
        let documents = match self.runtime.documents() {
            Ok(documents) => documents,
            Err(error) => {
                self.ui.last_error = Some(error.to_string());
                Vec::new()
            }
        };
        self.ui.thumbnail_cache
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
                            self.ui.show_saved_projects = true;
                        }
                        if ui
                            .add_enabled(
                                !self.ui.file_transfer_in_progress,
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
                if let Some(error) = &self.ui.last_error {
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
                let cache = &mut self.ui.thumbnail_cache;
                let last_error = &mut self.ui.last_error;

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
            self.ui.new_document_name = format!("Untitled {}", documents.len() + 1);
            self.ui.new_canvas_width = "2048".to_owned();
            self.ui.new_canvas_height = "2048".to_owned();
            self.ui.show_new_document_dialog = true;
        }

        let mut dialog_open = self.ui.show_new_document_dialog;
        let mut create_request = None;
        let mut create_error = None;
        let mut cancel_dialog = false;
        if dialog_open {
            egui::Window::new("Create canvas")
                .id(egui::Id::unique("dzp-create-canvas-dialog"))
                .collapsible(false)
                .resizable(false)
                .open(&mut dialog_open)
                .show(ui.ctx(), |ui| {
                    ui.label("Document name");
                    ui.text_edit_singleline(&mut self.ui.new_document_name);
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.add(egui::TextEdit::singleline(&mut self.ui.new_canvas_width).desired_width(88.0));
                        ui.label("Height");
                        ui.add(egui::TextEdit::singleline(&mut self.ui.new_canvas_height).desired_width(88.0));
                    });
                    ui.label("Canvas dimensions are validated by the document engine.");
                    ui.horizontal(|ui| {
                        if ui.button("Create canvas").clicked() {
                            let name = self.ui.new_document_name.trim().to_owned();
                            let width = self.ui.new_canvas_width.trim().parse::<u32>();
                            let height = self.ui.new_canvas_height.trim().parse::<u32>();
                            if name.is_empty() {
                                create_error = Some("Document name must not be empty".to_owned());
                            } else {
                                match (width, height) {
                                    (Ok(width), Ok(height)) => create_request = Some((name, width, height)),
                                    _ => create_error = Some("Canvas width and height must be positive integers".to_owned()),
                                }
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_dialog = true;
                        }
                    });
                });
        }
        if cancel_dialog {
            dialog_open = false;
        }
        self.ui.show_new_document_dialog = dialog_open;
        if let Some(error) = create_error {
            self.ui.last_error = Some(error);
        }
        if let Some((name, width, height)) = create_request {
            match self.runtime.create_document(&name, width, height) {
                Ok(_) => {
                    self.ui.thumbnail_cache.clear();
                    self.ui.last_error = None;
                    self.ui.show_new_document_dialog = false;
                    self.ui.screen = AppScreen::Editor;
                }
                Err(error) => self.ui.last_error = Some(error.to_string()),
            }
        }
        if let Some(handle) = open_document {
            match self.runtime.select_document(handle) {
                Ok(()) => {
                    self.ui.thumbnail_cache.clear();
                    self.ui.last_error = None;
                    self.ui.screen = AppScreen::Editor;
                }
                Err(error) => self.ui.last_error = Some(error.to_string()),
            }
        }
        if let Some(handle) = close_document {
            match self.runtime.close_document(handle) {
                Ok(()) => {
                    self.ui.thumbnail_cache.remove(&handle.raw());
                    self.project_paths.remove(&handle.raw());
                    self.ui.last_error = None;
                }
                Err(error) => self.ui.last_error = Some(error.to_string()),
            }
        }
    }
}
