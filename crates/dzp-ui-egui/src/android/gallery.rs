//! Welcome and in-memory/persistent gallery screen rendering.

use super::*;
use crate::project_search::ProjectSearch;

pub(super) fn search_field(ui: &mut egui::Ui, query: &mut String) -> bool {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 64.0 - ui.spacing().item_spacing.x).max(1.0);
        let mut changed = ui
            .add_sized(
                [width, 38.0],
                egui::TextEdit::singleline(query).hint_text("Search by name"),
            )
            .changed();
        if ui
            .add_enabled(
                !query.is_empty(),
                egui::Button::new("Clear").min_size(egui::vec2(64.0, 38.0)),
            )
            .clicked()
        {
            query.clear();
            changed = true;
        }
        changed
    })
    .inner
}

impl DzpApp {
    fn open_new_canvas(&mut self, document_count: usize) {
        self.new_document_name = format!("Untitled {}", document_count + 1);
        self.new_canvas_vector = false;
        self.new_canvas_width = "2048".to_owned();
        self.new_canvas_height = "2048".to_owned();
        self.last_error = None;
        self.show_new_document_dialog = true;
    }

    fn show_new_canvas(&mut self, ui: &mut egui::Ui) {
        const PRESETS: [(&str, u32, u32); 6] = [
            ("Sticker", 512, 512),
            ("Square", 2048, 2048),
            ("Portrait", 1080, 1920),
            ("Landscape", 1920, 1080),
            ("A4 size", 2480, 3508),
            ("4K", 3840, 2160),
        ];
        let mut back = false;
        let mut create = false;
        egui::Panel::top("dzp-new-canvas-top")
            .frame(egui::Frame::default().fill(theme::SURFACE))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    back = ui
                        .add_sized([64.0, 44.0], egui::Button::new("Back"))
                        .clicked();
                    ui.heading("New canvas");
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.add_space(6.0);
                    ui.heading("Canvas type");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_sized(
                                [108.0, 48.0],
                                egui::Button::new("Raster").selected(!self.new_canvas_vector),
                            )
                            .clicked()
                        {
                            self.new_canvas_vector = false;
                            self.last_error = None;
                        }
                        if ui
                            .add_sized(
                                [108.0, 48.0],
                                egui::Button::new("Vector").selected(self.new_canvas_vector),
                            )
                            .clicked()
                        {
                            self.new_canvas_vector = true;
                            self.last_error = None;
                        }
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
                Ok(size) if self.new_canvas_vector => {
                    self.create_vector_canvas(size);
                    ui.ctx().request_repaint();
                }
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
        let mut open_vectors = false;
        let mut create_new = false;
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
                        ui.label(RichText::new("Your private creative space").color(theme::MUTED));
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
                            create_new = true;
                        }
                        if ui
                            .add_sized([width, 52.0], egui::Button::new("My gallery"))
                            .clicked()
                        {
                            next_screen = Some(AppScreen::Gallery);
                        }
                        if ui
                            .add_sized([width, 52.0], egui::Button::new("Vector projects (.dzv)"))
                            .clicked()
                        {
                            open_vectors = true;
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
        if create_new {
            let count = self
                .runtime
                .documents()
                .map_or(0, |documents| documents.len());
            self.open_new_canvas(count);
            ui.ctx().request_repaint();
        }
        if open_vectors {
            self.open_vector_gallery(AppScreen::Welcome);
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
        if documents.is_empty() {
            self.gallery_search.clear();
        }
        self.thumbnail_cache
            .retain(|key, _| documents.iter().any(|document| document.handle.raw() == *key));

        let mut go_home = false;
        let mut create_new = false;
        let mut open_document = None;
        let mut close_document = None;
        let mut open_vectors = false;
        let mut search_changed = false;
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
                    if ui.button("Vectors").clicked() {
                        open_vectors = true;
                    }
                    if ui.button("Saved").clicked() {
                        if !self.show_saved_projects {
                            self.saved_project_search.clone_from(&self.gallery_search);
                        }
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
                if !documents.is_empty() {
                    search_changed = search_field(ui, &mut self.gallery_search);
                }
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

                if let Some(error) = &self.last_error {
                    ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                }
                let search = ProjectSearch::new(&self.gallery_search);
                let visible_documents: Vec<_> = documents.iter()
                    .filter(|document| search.matches(&document.name))
                    .collect();
                if !search.is_empty() {
                    ui.small(format!("{} of {} projects", visible_documents.len(), documents.len()));
                }
                if visible_documents.is_empty() {
                    ui.label("No projects match your search.");
                    return;
                }
                ui.label(
                    RichText::new("Open documents in this session")
                        .small()
                        .color(theme::MUTED),
                );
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
                let row_count = visible_documents.len().div_ceil(columns);
                let column_width = (ui.available_width() - ui.spacing().item_spacing.x * (columns - 1) as f32) / columns as f32;
                let row_height = (column_width - 16.0).clamp(1.0, 176.0) * 0.75 + 148.0;
                let runtime = &mut self.runtime;
                let cache = &mut self.thumbnail_cache;
                let last_error = &mut self.last_error;

                let mut scroll = egui::ScrollArea::vertical();
                if search_changed {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show_rows(
                    ui,
                    row_height,
                    row_count,
                    |ui, visible_rows| {
                        for row in visible_rows {
                            ui.columns(columns, |column_uis| {
                                for column in 0..columns {
                                    let index = row * columns + column;
                                    let Some(document) = visible_documents.get(index) else {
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
        if open_vectors {
            self.show_saved_projects = false;
            self.open_vector_gallery(AppScreen::Gallery);
            return;
        }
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
