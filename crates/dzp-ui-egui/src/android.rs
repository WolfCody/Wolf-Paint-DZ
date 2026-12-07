#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::path::PathBuf;

use core_model::Handle;

use eframe::egui::{self, Color32, RichText, Sense, TextureHandle, TextureOptions};
use eframe::glow::{self, HasContext, PixelUnpackData};
use winit::event_loop::ControlFlow;
use winit::platform::android::EventLoopBuilderExtAndroid as _;
use winit::platform::android::activity::AndroidApp;

use crate::runtime::{DocumentSummary, EditorRuntime};

const DEFAULT_PANEL_OPACITY: f32 = 0.82;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    Welcome,
    Gallery,
    Editor,
}

struct DzpApp {
    runtime: EditorRuntime,
    screen: AppScreen,
    thumbnail_cache: HashMap<u64, TextureHandle>,
    texture: Option<TextureHandle>,
    gl_texture: Option<glow::Texture>,
    gl_texture_id: Option<egui::TextureId>,
    gl_texture_size: [u32; 2],
    panel_opacity: f32,
    finger_drawing: bool,
    fps: f32,
    last_error: Option<String>,
    show_layers: bool,
    rename_layer: Option<(u64, String)>,
    show_brush: bool,
    brush_profile: usize,
    show_gallery: bool,
    show_new_document: bool,
    new_document_name: String,
    new_canvas_width: String,
    new_canvas_height: String,
    thumbnail_cache: HashMap<Handle, TextureHandle>,
}

impl DzpApp {
    fn new(
        context: &eframe::CreationContext<'_>,
        work_dir: PathBuf,
    ) -> Result<Self, core_model::RpxError> {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(25, 30, 37);
        visuals.window_fill = Color32::from_rgb(36, 43, 52);
        visuals.extreme_bg_color = Color32::from_rgb(16, 20, 25);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(31, 38, 47);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 54, 66);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(56, 70, 85);
        visuals.selection.bg_fill = Color32::from_rgb(74, 94, 111);
        context.egui_ctx.set_visuals(visuals);

        let mut style = (*context.egui_ctx.style()).clone();
        style.spacing.interact_size = egui::Vec2::splat(48.0);
        style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        context.egui_ctx.set_style(style);

        Ok(Self {
            runtime: EditorRuntime::new(work_dir)?,
            screen: AppScreen::Welcome,
            thumbnail_cache: HashMap::new(),
            texture: None,
            gl_texture: None,
            gl_texture_id: None,
            gl_texture_size: [0, 0],
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: true,
            fps: 0.0,
            last_error: None,
            show_layers: false,
            rename_layer: None,
            show_brush: false,
            brush_profile: 1,
            show_gallery: true,
            show_new_document: false,
            new_document_name: "Untitled".to_owned(),
            new_canvas_width: "2048".to_owned(),
            new_canvas_height: "2048".to_owned(),
            thumbnail_cache: HashMap::new(),
        })
    }

    fn update_canvas_texture(
        &mut self,
        ctx: &egui::Context,
        frame: &mut eframe::Frame,
        width: u32,
        height: u32,
    ) {
        if let Err(error) = self.runtime.render_frame(width, height) {
            self.last_error = Some(error.to_string());
            return;
        }
        let dirty = self.runtime.take_dirty_rect();
        let pixels = self.runtime.frame_rgba();

        if let Some(gl) = frame.gl().cloned() {
            unsafe {
                if self.gl_texture.is_none() {
                    match gl.create_texture() {
                        Ok(texture) => {
                            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_MIN_FILTER,
                                glow::LINEAR as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_MAG_FILTER,
                                glow::LINEAR as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_WRAP_S,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_WRAP_T,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                            gl.tex_image_2d(
                                glow::TEXTURE_2D,
                                0,
                                glow::RGBA8 as i32,
                                width as i32,
                                height as i32,
                                0,
                                glow::RGBA,
                                glow::UNSIGNED_BYTE,
                                PixelUnpackData::Slice(None),
                            );
                            self.gl_texture_id = Some(frame.register_native_glow_texture(texture));
                            self.gl_texture = Some(texture);
                            self.gl_texture_size = [width, height];
                        }
                        Err(error) => {
                            self.last_error =
                                Some(format!("OpenGL texture creation failed: {error}"));
                            return;
                        }
                    }
                } else if self.gl_texture_size != [width, height] {
                    gl.bind_texture(glow::TEXTURE_2D, self.gl_texture);
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        width as i32,
                        height as i32,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(None),
                    );
                    self.gl_texture_size = [width, height];
                }

                if let (Some(texture), Some(rect)) = (self.gl_texture, dirty) {
                    let x = rect.x.min(width);
                    let y = rect.y.min(height);
                    let rect_width = rect.width.min(width.saturating_sub(x));
                    let rect_height = rect.height.min(height.saturating_sub(y));
                    if rect_width > 0 && rect_height > 0 {
                        let offset = (y as usize * width as usize + x as usize) * 4;
                        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                        // GLES 3 row length lets us upload a sub-rectangle directly
                        // from the full CPU frame without allocating a packed staging buffer.
                        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, width as i32);
                        gl.tex_sub_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            x as i32,
                            y as i32,
                            rect_width as i32,
                            rect_height as i32,
                            glow::RGBA,
                            glow::UNSIGNED_BYTE,
                            PixelUnpackData::Slice(Some(&pixels[offset..])),
                        );
                        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                    }
                }
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.last_error = None;
        } else if dirty.is_some() {
            // Host/headless fallback: egui owns the texture if no native GL context exists.
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], pixels);
            if let Some(texture) = self.texture.as_mut() {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("dzp-canvas-fallback", image, TextureOptions::LINEAR));
            }
        }
    }

    fn show_welcome(&mut self, ui: &mut egui::Ui) {
        let mut next_screen = None;
        egui::TopBottomPanel::top("dzp-welcome-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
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
            .show_inside(ui, |ui| {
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
                });
            });
        if let Some(screen) = next_screen {
            self.screen = screen;
        }
    }

    fn show_gallery(&mut self, ui: &mut egui::Ui) {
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

        egui::TopBottomPanel::top("dzp-gallery-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        RichText::new("Your documents")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("+ New document").clicked() {
                            create_new = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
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
                    RichText::new("Stored in memory for this session")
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

        if create_new {
            let name = format!("Untitled {}", documents.len() + 1);
            match self.runtime.create_document(&name, 2048, 2048) {
                Ok(_) => {
                    self.thumbnail_cache.clear();
                    self.last_error = None;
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
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
    }

    fn record_result(&mut self, result: core_model::Result<()>) {
        if let Err(error) = result {
            self.last_error = Some(error.to_string());
        } else {
            self.last_error = None;
        }
    }

    fn show_brush_panel(&mut self, ui: &mut egui::Ui) {
        const PROFILES: [&str; 6] = ["Soft", "Balanced", "Crisp", "Sketch", "Wash", "Custom"];

        ui.heading("Brush");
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
        ui.label(if settings.eraser { "Eraser mode" } else { "Brush mode" });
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
            self.brush_profile = 5;
            if let Err(error) = self.runtime.set_brush_settings(settings) {
                self.last_error = Some(error.to_string());
            }
        }
    }

    fn show_layer_panel(&mut self, ui: &mut egui::Ui) {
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
                        (self.panel_opacity * 255.0).round() as u8,
                    ))
                    .inner_margin(egui::Margin::same(4));
                let (_, dropped) = ui.dnd_drop_zone::<u64, _>(frame, |ui| {
                    ui.dnd_drag_source(
                        egui::Id::new(("dzp-layer-row", layer.id)),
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

    fn show_document_card(
        &mut self,
        ui: &mut egui::Ui,
        document: &DocumentSummary,
    ) -> (bool, bool) {
        const THUMBNAIL_WIDTH: u32 = 160;
        const THUMBNAIL_HEIGHT: u32 = 120;
        let handle = document.handle;

        // Only visible rows reach this method. Cache each rendered thumbnail
        // until the editor returns to the gallery after a document edit.
        if !self.thumbnail_cache.contains_key(&handle) {
            match self
                .runtime
                .thumbnail_rgba(handle, THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT)
            {
                Ok(pixels) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [THUMBNAIL_WIDTH as usize, THUMBNAIL_HEIGHT as usize],
                        &pixels,
                    );
                    let texture = ui.ctx().load_texture(
                        format!("dzp-gallery-{}", handle.raw()),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.thumbnail_cache.insert(handle, texture);
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }

        let mut open = false;
        let mut close = false;
        egui::Frame::default()
            .fill(Color32::from_rgba_unmultiplied(
                38,
                47,
                59,
                (self.panel_opacity * 255.0).round() as u8,
            ))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (thumbnail_rect, _) =
                        ui.allocate_exact_size(egui::vec2(128.0, 96.0), Sense::hover());
                    if let Some(texture) = self.thumbnail_cache.get(&handle) {
                        ui.painter().image(
                            texture.id(),
                            thumbnail_rect,
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter().rect_filled(
                            thumbnail_rect,
                            2.0,
                            Color32::from_rgb(19, 24, 31),
                        );
                        ui.painter().text(
                            thumbnail_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "No preview",
                            egui::FontId::proportional(12.0),
                            Color32::from_rgb(132, 146, 160),
                        );
                    }

                    ui.vertical(|ui| {
                        ui.label(RichText::new(&document.name).strong());
                        ui.label(format!("{} × {}", document.width, document.height));
                        ui.label(format!("{} layers", document.layer_count));
                        if document.active {
                            ui.label(
                                RichText::new("ACTIVE")
                                    .small()
                                    .color(Color32::from_rgb(140, 184, 214)),
                            );
                        }
                        if ui
                            .button(if document.active { "Continue" } else { "Open" })
                            .clicked()
                        {
                            open = true;
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });
        (open, close)
    }

    fn show_gallery_screen(&mut self, ui: &mut egui::Ui) {
        let documents = match self.runtime.documents() {
            Ok(documents) => documents,
            Err(error) => {
                self.last_error = Some(error.to_string());
                Vec::new()
            }
        };
        self.thumbnail_cache.retain(|handle, _| {
            documents.iter().any(|document| document.handle == *handle)
        });

        let mut open_document = None;
        let mut close_document = None;
        let mut create_document = None;

        egui::TopBottomPanel::top("dzp-gallery-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        RichText::new("DZP")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.label(
                        RichText::new("Dzek Wolf Paint")
                            .color(Color32::from_rgb(151, 168, 183)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("OFFLINE")
                                .small()
                                .color(Color32::from_rgb(132, 157, 176)),
                        );
                        if ui.button("＋ New canvas").clicked() {
                            self.show_new_document = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
                ui.vertical(|ui| {
                    ui.add_space(12.0);
                    ui.heading("Your documents");
                    ui.label(
                        RichText::new("In-memory canvases · thumbnails generated only when visible")
                            .color(Color32::from_rgb(139, 157, 176)),
                    );
                    ui.add_space(12.0);

                    if documents.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(48.0);
                            ui.heading("Welcome to DZP");
                            ui.label("Create a canvas to begin drawing.");
                            if ui.button("Create canvas").clicked() {
                                self.show_new_document = true;
                            }
                        });
                    } else {
                        let columns = if ui.available_width() >= 560.0 { 2 } else { 1 };
                        let row_count = (documents.len() + columns - 1) / columns;
                        let cell_width = ((ui.available_width() - 12.0) / columns as f32).max(180.0);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show_rows(ui, 168.0, row_count, |ui, rows| {
                                for row in rows {
                                    ui.horizontal(|ui| {
                                        for column in 0..columns {
                                            let index = row * columns + column;
                                            if let Some(document) = documents.get(index) {
                                                let (open, close) = ui
                                                    .allocate_ui(
                                                        egui::vec2(cell_width, 156.0),
                                                        |ui| self.show_document_card(ui, document),
                                                    )
                                                    .inner;
                                                if open {
                                                    open_document = Some(document.handle);
                                                }
                                                if close {
                                                    close_document = Some(document.handle);
                                                }
                                            } else {
                                                ui.allocate_space(egui::vec2(cell_width, 156.0));
                                            }
                                        }
                                    });
                                }
                            });
                    }

                    if let Some(error) = &self.last_error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(error).color(Color32::from_rgb(255, 130, 130)));
                    }
                });
            });

        if self.show_new_document {
            let mut dialog_open = self.show_new_document;
            egui::Window::new("New canvas")
                .open(&mut dialog_open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label("Document name");
                    ui.text_edit_singleline(&mut self.new_document_name);
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.text_edit_singleline(&mut self.new_canvas_width);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Height");
                        ui.text_edit_singleline(&mut self.new_canvas_height);
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Create").clicked() {
                            let width = self.new_canvas_width.trim().parse::<u32>();
                            let height = self.new_canvas_height.trim().parse::<u32>();
                            match (width, height) {
                                (Ok(width), Ok(height)) => {
                                    create_document = Some((
                                        self.new_document_name.trim().to_owned(),
                                        width,
                                        height,
                                    ));
                                    dialog_open = false;
                                }
                                _ => {
                                    self.last_error =
                                        Some("Width and height must be positive integers.".into());
                                }
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            dialog_open = false;
                        }
                    });
                });
            self.show_new_document = dialog_open;
        }

        if let Some(handle) = open_document {
            match self.runtime.select_document(handle) {
                Ok(()) => {
                    self.thumbnail_cache.clear();
                    self.show_gallery = false;
                    self.show_brush = false;
                    self.show_layers = false;
                    self.rename_layer = None;
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }

        if let Some(handle) = close_document {
            match self.runtime.close_document(handle) {
                Ok(()) => {
                    self.thumbnail_cache.remove(&handle);
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }

        if let Some((name, width, height)) = create_document {
            let name = if name.is_empty() { "Untitled" } else { &name };
            match self.runtime.create_document(name, width, height) {
                Ok(_) => {
                    self.thumbnail_cache.clear();
                    self.show_gallery = false;
                    self.show_new_document = false;
                    self.show_brush = false;
                    self.show_layers = false;
                    self.rename_layer = None;
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.to_string()),
            }
        }
    }

    fn route_canvas_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let pixels_per_point = ui.ctx().pixels_per_point().max(1.0);
        let gesture = ui.input(|input| input.multi_touch());
        if let Some(gesture) = gesture {
            if response.rect.contains(gesture.center_pos) {
                let pivot_x = (gesture.center_pos.x - response.rect.min.x) * pixels_per_point;
                let pivot_y = (gesture.center_pos.y - response.rect.min.y) * pixels_per_point;
                self.runtime.apply_viewport_gesture(
                    gesture.translation_delta.x * pixels_per_point,
                    gesture.translation_delta.y * pixels_per_point,
                    gesture.zoom_delta,
                    gesture.rotation_delta,
                    pivot_x,
                    pivot_y,
                );
                ui.ctx().request_repaint();
            } else if self.runtime.has_active_stroke() {
                // A second contact outside the canvas still cancels the live
                // stroke, but does not route the panel's gesture into the camera.
                self.runtime.stroke_cancel();
                ui.ctx().request_repaint();
            }
            return;
        }

        let active_stroke = self.runtime.has_active_stroke();
        if (!self.finger_drawing && !active_stroke)
            || !(response.hovered() || response.dragged() || active_stroke)
        {
            return;
        }

        let (position, pressed, down, released, pressure) = ui.input(|input| {
            let pressure = input
                .events
                .iter()
                .rev()
                .find_map(|event| match event {
                    egui::Event::Touch {
                        force: Some(force), ..
                    } => Some(*force),
                    _ => None,
                })
                .unwrap_or(1.0)
                .clamp(0.05, 1.0);
            (
                input.pointer.interact_pos(),
                input.pointer.button_pressed(egui::PointerButton::Primary),
                input.pointer.button_down(egui::PointerButton::Primary),
                input.pointer.button_released(egui::PointerButton::Primary),
                pressure,
            )
        });

        let Some(position) = position else {
            if released && active_stroke {
                if let Err(error) = self.runtime.stroke_end() {
                    self.last_error = Some(error.to_string());
                }
                ui.ctx().request_repaint();
            }
            return;
        };
        let x = (position.x - response.rect.min.x) * pixels_per_point;
        let y = (position.y - response.rect.min.y) * pixels_per_point;
        let result = if pressed {
            self.runtime.stroke_begin(x, y, pressure)
        } else if down {
            self.runtime.stroke_move(x, y, pressure)
        } else if released {
            self.runtime.stroke_end()
        } else {
            return;
        };

        if let Err(error) = result {
            self.last_error = Some(error.to_string());
        } else {
            ui.ctx().request_repaint();
        }
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let dt = ui.input(|input| input.stable_dt);
        if dt.is_finite() && dt > 0.0 {
            self.fps = 1.0 / dt;
        }

        match self.screen {
            AppScreen::Welcome => {
                self.show_welcome(ui);
                return;
            }
            AppScreen::Gallery => {
                self.show_gallery(ui);
                return;
            }
            AppScreen::Editor => {}
        }

        let mut return_to_gallery = false;
        egui::TopBottomPanel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Gallery").clicked() {
                        return_to_gallery = true;
                    }
                    ui.heading(
                        RichText::new("DZP")
                            .strong()
                            .color(Color32::from_rgb(205, 216, 225)),
                    );
                    ui.label(
                        RichText::new(self.runtime.document_name())
                            .color(Color32::from_rgb(151, 168, 183)),
                    );
                    if ui.button("Gallery").clicked() {
                        self.thumbnail_cache.clear();
                        self.show_gallery = true;
                    }
                    if ui.button("Undo").clicked() {
                        self.runtime.undo();
                        ui.ctx().request_repaint();
                    }
                    if ui.button("Redo").clicked() {
                        self.runtime.redo();
                        ui.ctx().request_repaint();
                    }
                    ui.checkbox(&mut self.finger_drawing, "Draw with finger");
                    if ui.button("Brush").clicked() {
                        self.runtime.set_eraser_enabled(false);
                        self.show_brush = true;
                    }
                    if ui.button("Eraser").clicked() {
                        self.runtime.set_eraser_enabled(true);
                        self.show_brush = true;
                    }
                    if ui.button("Brush settings").clicked() {
                        self.show_brush = !self.show_brush;
                    }
                    if ui.button("Layers").clicked() {
                        self.show_layers = !self.show_layers;
                    }
                    ui.add(egui::Slider::new(&mut self.panel_opacity, 0.55..=1.0).text("Panel"));
                });
            });

        if return_to_gallery {
            self.screen = AppScreen::Gallery;
            self.thumbnail_cache.clear();
            return;
        }

        if self.show_brush && ui.available_width() >= 560.0 {
            egui::SidePanel::left("dzp-brush-settings")
                .default_width(230.0)
                .min_width(190.0)
                .resizable(true)
                .frame(egui::Frame::default().fill(Color32::from_rgba_unmultiplied(
                    25,
                    30,
                    37,
                    (self.panel_opacity * 255.0).round() as u8,
                )))
                .show_inside(ui, |ui| self.show_brush_panel(ui));
        } else if self.show_brush {
            let mut open = self.show_brush;
            egui::Window::new("Brush")
                .open(&mut open)
                .default_width(250.0)
                .resizable(true)
                .show(ui.ctx(), |ui| self.show_brush_panel(ui));
            self.show_brush = open;
        }

        if self.show_layers && ui.available_width() >= 560.0 {
            egui::SidePanel::right("dzp-layers")
                .default_width(240.0)
                .min_width(190.0)
                .resizable(true)
                .frame(egui::Frame::default().fill(Color32::from_rgba_unmultiplied(
                    25,
                    30,
                    37,
                    (self.panel_opacity * 255.0).round() as u8,
                )))
                .show_inside(ui, |ui| self.show_layer_panel(ui));
        } else if self.show_layers {
            let mut open = self.show_layers;
            egui::Window::new("Layers")
                .open(&mut open)
                .default_width(250.0)
                .resizable(true)
                .show(ui.ctx(), |ui| self.show_layer_panel(ui));
            self.show_layers = open;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
                let available = ui.available_size().max(egui::Vec2::splat(1.0));
                let response = ui.allocate_response(available, Sense::drag());
                let pixels_per_point = ui.ctx().pixels_per_point().max(1.0);
                let width = (response.rect.width() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;
                let height = (response.rect.height() * pixels_per_point)
                    .round()
                    .clamp(1.0, 8192.0) as u32;

                self.route_canvas_pointer(ui, &response);
                self.update_canvas_texture(ui.ctx(), frame, width, height);
                let canvas_texture_id = self.gl_texture_id.or_else(|| self.texture.as_ref().map(TextureHandle::id));
                if let Some(texture_id) = canvas_texture_id {
                    ui.painter().image(
                        texture_id,
                        response.rect,
                        egui::Rect::from_min_max(
                            egui::Pos2::ZERO,
                            egui::pos2(1.0, 1.0),
                        ),
                        Color32::WHITE,
                    );
                }

                let memory = self.runtime.memory_usage();
                let hud = format!(
                    "FPS {:.0}  |  Tiles {} / 512 MiB  |  Stroke {} / 128 MiB  |  History {} / 256 MiB",
                    self.fps,
                    memory.engine_tile_payload_bytes / (1024 * 1024),
                    memory.engine_active_stroke_bytes / (1024 * 1024),
                    memory.history_snapshot_bytes / (1024 * 1024),
                );
                let hud_rect = egui::Rect::from_min_size(
                    response.rect.left_bottom() - egui::vec2(0.0, 30.0),
                    egui::vec2(response.rect.width(), 30.0),
                );
                ui.painter().rect_filled(
                    hud_rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(
                        20,
                        25,
                        32,
                        (self.panel_opacity * 255.0).round() as u8,
                    ),
                );
                ui.painter().text(
                    hud_rect.left_center() + egui::vec2(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    hud,
                    egui::FontId::monospace(11.0),
                    Color32::from_rgb(175, 190, 204),
                );

                if let Some(error) = &self.last_error {
                    ui.painter().text(
                        response.rect.center(),
                        egui::Align2::CENTER_CENTER,
                        error,
                        egui::FontId::proportional(14.0),
                        Color32::from_rgb(255, 130, 130),
                    );
                }
            });
    }
}

/// GameActivity enters Rust through android-activity. Winit is explicitly put
/// into Wait mode so the UI thread sleeps while the canvas is idle.
#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(if cfg!(debug_assertions) {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Info
            })
            .with_tag("DZP"),
    );

    let work_dir = app
        .internal_data_path()
        .unwrap_or_else(|| std::env::temp_dir().join("dzp-data"));

    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .with_android_app(app.clone())
        .build()
        .expect("failed to create Android GameActivity event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let mut runner = eframe::create_native(
        "DZP — Dzek Wolf Paint",
        options,
        Box::new(move |context| {
            Ok(Box::new(
                DzpApp::new(context, work_dir.clone())
                    .expect("failed to initialize DZP raster runtime"),
            ))
        }),
        &event_loop,
    );
    event_loop
        .run_app(&mut runner)
        .expect("DZP egui event loop failed");
}
