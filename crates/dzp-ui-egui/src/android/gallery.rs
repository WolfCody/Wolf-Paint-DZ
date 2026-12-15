//! Welcome and in-memory/persistent gallery screen rendering.

use super::*;

impl DzpApp {
    pub(super) fn show_welcome(&mut self, ui: &mut egui::Ui) {
        let mut next_screen = None;
        let mut open_external = false;
        egui::Panel::top("dzp-welcome-top")
            .frame(egui::Frame::default().fill(theme::SURFACE))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong().color(theme::ACCENT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.show_settings = true;
                        }
                        ui.small("OFFLINE");
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new("WOLF PAINT")
                                .size(32.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.label(RichText::new("JACK GRAPHITE").color(theme::ACCENT));
                        ui.label(
                            RichText::new("Your private creative space").color(theme::MUTED),
                        );
                        ui.add_space(20.0);
                        let width = (ui.available_width() - 24.0).clamp(1.0, 420.0);
                        if ui
                            .add_sized(
                                [width, 56.0],
                                egui::Button::new("+ New canvas")
                                    .fill(Color32::from_rgb(111, 44, 52)),
                            )
                            .clicked()
                        {
                            self.new_document_name = "Untitled".to_owned();
                            self.new_canvas_width = "2048".to_owned();
                            self.new_canvas_height = "2048".to_owned();
                            self.show_new_document_dialog = true;
                            next_screen = Some(AppScreen::Gallery);
                        }
                        if ui
                            .add_sized([width, 52.0], egui::Button::new("My gallery"))
                            .clicked()
                        {
                            next_screen = Some(AppScreen::Gallery);
                        }
                        if ui
                            .add_sized([width, 52.0], egui::Button::new("Continue drawing"))
                            .clicked()
                        {
                            next_screen = Some(AppScreen::Editor);
                        }
                        if ui
                            .add_enabled(
                                !self.file_transfer_in_progress,
                                egui::Button::new("Open .rpx project…")
                                    .min_size(egui::vec2(width, 48.0)),
                            )
                            .clicked()
                        {
                            open_external = true;
                        }
                        ui.add_space(16.0);
                        ui.small("Pure Rust · local projects · no account required");
                    });
                });
            });
        if let Some(screen) = next_screen {
            self.screen = screen;
        }
        if open_external {
            self.begin_open_project_from_device();
        }
    }

    #[rustfmt::skip]
    pub(super) fn show_gallery(&mut self, ui: &mut egui::Ui) {
        let safe_rect = ui.max_rect();
        let documents = match self.runtime.documents() {
            Ok(documents) => documents,
            Err(error) => {
                self.last_error = Some(error.to_string());
                Vec::new()
            }
        };
        self.thumbnail_cache
            .retain(|key, _| documents.iter().any(|document| document.handle.raw() == *key));

        let mut go_home = false;
        let mut create_new = false;
        let mut open_document = None;
        let mut close_document = None;
        let mut open_external = false;

        egui::Panel::top("dzp-gallery-top")
            .frame(egui::Frame::default().fill(theme::SURFACE))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("‹ Home").clicked() {
                        go_home = true;
                    }
                    ui.heading(format!("My gallery ({})", documents.len()));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("+ New").clicked() {
                        create_new = true;
                    }
                    if ui.button("Saved").clicked() {
                        self.show_saved_projects = true;
                    }
                    if ui
                        .add_enabled(
                            !self.file_transfer_in_progress,
                            egui::Button::new("Import"),
                        )
                        .clicked()
                    {
                        open_external = true;
                    }
                    if ui.button("Settings").clicked() {
                        self.show_settings = true;
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::BACKGROUND))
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
                        .color(theme::MUTED),
                );
                if let Some(error) = &self.last_error {
                    ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                }
                ui.label(
                    RichText::new("Projects are restored automatically from app storage")
                        .small()
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                let columns = if ui.available_width() >= 600.0 {
                    3
                } else if ui.available_width() >= 300.0 {
                    2
                } else {
                    1
                };
                let row_count = documents.len().div_ceil(columns);
                let column_width = (ui.available_width() - ui.spacing().item_spacing.x * (columns - 1) as f32) / columns as f32;
                let row_height = (column_width - 16.0).clamp(1.0, 176.0) * 0.75 + 148.0;
                let runtime = &mut self.runtime;
                let cache = &mut self.thumbnail_cache;
                let last_error = &mut self.last_error;

                egui::ScrollArea::vertical().show_rows(
                    ui,
                    row_height,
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
                                    card_ui.set_min_height(row_height);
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
                                            let width = ui.available_width().clamp(1.0, 176.0);
                                            let size = egui::vec2(width, width * 132.0 / 176.0);
                                            if ui.add(egui::Image::new((texture.id(), size)).sense(Sense::click())).clicked() {
                                                open_document = Some(document.handle);
                                            }
                                        } else {
                                            let width = ui.available_width().clamp(1.0, 176.0);
                                            ui.allocate_ui(egui::vec2(width, width * 132.0 / 176.0), |ui| {
                                                ui.centered_and_justified(|ui| {
                                                    ui.label("Preview unavailable");
                                                });
                                            });
                                        }
                                        ui.add_space(6.0);
                                        ui.add(egui::Label::new(RichText::new(&document.name).strong()).truncate());
                                        ui.small(format!("{} × {} · {}L", document.width, document.height, document.layer_count));
                                        if document.recovered {
                                            ui.small("Recovered");
                                        } else if document.active {
                                            ui.small("Active");
                                        } else if document.saved {
                                            ui.small("Saved");
                                        } else {
                                            ui.small("Local");
                                        }
                                        ui.horizontal_wrapped(|ui| {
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

        if go_home {
            self.screen = AppScreen::Welcome;
            self.show_saved_projects = false;
            self.show_new_document_dialog = false;
            return;
        }
        self.show_saved_projects_window(ui.ctx());

        if open_external {
            self.begin_open_project_from_device();
        }

        if create_new {
            self.new_document_name = format!("Untitled {}", documents.len() + 1);
            self.new_canvas_width = "2048".to_owned();
            self.new_canvas_height = "2048".to_owned();
            self.show_new_document_dialog = true;
        }

        let mut dialog_open = self.show_new_document_dialog;
        let mut create_request = None;
        let mut create_error = None;
        let mut cancel_dialog = false;
        if dialog_open {
            egui::Window::new("Create canvas")
                .id(egui::Id::unique("dzp-create-canvas-dialog"))
                .constrain_to(safe_rect)
                .collapsible(false)
                .resizable(false)
                .open(&mut dialog_open)
                .show(ui.ctx(), |ui| {
                    ui.label("Document name");
                    ui.text_edit_singleline(&mut self.new_document_name);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Width");
                        ui.add(egui::TextEdit::singleline(&mut self.new_canvas_width).desired_width(76.0));
                        ui.label("Height");
                        ui.add(egui::TextEdit::singleline(&mut self.new_canvas_height).desired_width(76.0));
                    });
                    ui.label("Quick sizes");
                    ui.horizontal_wrapped(|ui| {
                        for (label, width, height) in [("Square", 2048, 2048), ("Portrait", 1080, 1920), ("Landscape", 1920, 1080), ("4K", 3840, 2160)] {
                            if ui.button(label).clicked() {
                                self.new_canvas_width = width.to_string();
                                self.new_canvas_height = height.to_string();
                            }
                        }
                        if ui.button("Swap ↔").clicked() {
                            std::mem::swap(&mut self.new_canvas_width, &mut self.new_canvas_height);
                        }
                    });
                    ui.label("Canvas dimensions are validated by the document engine.");
                    ui.horizontal(|ui| {
                        if ui.button("Create canvas").clicked() {
                            let name = self.new_document_name.trim().to_owned();
                            let width = self.new_canvas_width.trim().parse::<u32>();
                            let height = self.new_canvas_height.trim().parse::<u32>();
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
        self.show_new_document_dialog = dialog_open;
        if let Some(error) = create_error {
            self.last_error = Some(error);
        }
        if let Some((name, width, height)) = create_request {
            match self.runtime.create_document(&name, width, height) {
                Ok(_) => {
                    self.thumbnail_cache.clear();
                    self.last_error = None;
                    self.show_new_document_dialog = false;
                    self.screen = AppScreen::Editor;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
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
