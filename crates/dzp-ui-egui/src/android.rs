#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText, Sense, TextureHandle, TextureOptions};
use eframe::glow::{self, HasContext, PixelUnpackData};
use winit::event_loop::ControlFlow;
use winit::platform::android::EventLoopBuilderExtAndroid as _;
use winit::platform::android::activity::AndroidApp;

use core_model::Handle;
use crate::runtime::{DocumentStore, EditorRuntime, GalleryDocument};

const DEFAULT_PANEL_OPACITY: f32 = 0.82;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    Welcome,
    Gallery,
    Editor,
}

#[derive(Debug, Clone)]
struct NewDocumentDraft {
    name: String,
    width: u32,
    height: u32,
}

impl Default for NewDocumentDraft {
    fn default() -> Self {
        Self { name: "Untitled".to_owned(), width: 2048, height: 2048 }
    }
}

#[derive(Debug, Clone, Copy)]
enum GalleryAction {
    Open(Handle),
    Close(Handle),
}

struct DzpApp {
    documents: DocumentStore,
    runtime: Option<EditorRuntime>,
    screen: AppScreen,
    gallery_documents: Vec<GalleryDocument>,
    gallery_thumbnails: HashMap<u64, TextureHandle>,
    show_new_document: bool,
    new_document_draft: NewDocumentDraft,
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

        let documents = DocumentStore::new(work_dir)?;
        let gallery_documents = documents.list_documents()?;

        Ok(Self {
            documents,
            runtime: None,
            screen: AppScreen::Welcome,
            gallery_documents,
            gallery_thumbnails: HashMap::new(),
            show_new_document: false,
            new_document_draft: NewDocumentDraft::default(),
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
        })
    }


    fn runtime_mut(&mut self) -> &mut EditorRuntime {
        self.runtime
            .as_mut()
            .expect("EditorRuntime is available only on the editor screen")
    }

    fn refresh_gallery(&mut self) {
        match self.documents.list_documents() {
            Ok(rows) => {
                self.gallery_documents = rows;
                self.last_error = None;
            }
            Err(error) => self.last_error = Some(error.to_string()),
        }
    }

    fn open_document(&mut self, handle: Handle) {
        if self.runtime.as_ref().is_some_and(|runtime| runtime.document_handle() == handle) {
            self.screen = AppScreen::Editor;
            return;
        }
        match self.documents.open_runtime(handle) {
            Ok(runtime) => {
                self.runtime = Some(runtime);
                self.screen = AppScreen::Editor;
                self.brush_profile = 1;
                self.rename_layer = None;
                self.show_layers = false;
                self.show_brush = false;
                self.last_error = None;
            }
            Err(error) => self.last_error = Some(error.to_string()),
        }
    }

    fn create_document(&mut self, draft: NewDocumentDraft) {
        let name = if draft.name.trim().is_empty() {
            "Untitled"
        } else {
            draft.name.trim()
        };
        match self.documents.create_document(name, draft.width, draft.height) {
            Ok(handle) => {
                self.refresh_gallery();
                self.open_document(handle);
            }
            Err(error) => self.last_error = Some(error.to_string()),
        }
    }

    fn return_to_gallery(&mut self) {
        if let Some(handle) = self.runtime.as_ref().map(EditorRuntime::document_handle) {
            self.gallery_thumbnails.remove(&handle.raw());
        }
        self.refresh_gallery();
        self.screen = AppScreen::Gallery;
    }

    fn close_gallery_document(&mut self, handle: Handle) {
        if self.runtime.as_ref().is_some_and(|runtime| runtime.document_handle() == handle) {
            self.runtime = None;
            self.texture = None;
            // The native texture is reused for the next active document and receives a
            // full dirty upload because the new runtime starts with an empty frame.
        }
        self.gallery_thumbnails.remove(&handle.raw());
        match self.documents.close_document(handle) {
            Ok(()) => self.refresh_gallery(),
            Err(error) => self.last_error = Some(error.to_string()),
        }
        self.screen = AppScreen::Gallery;
    }

    fn show_welcome_screen(&mut self, ui: &mut egui::Ui) {
        egui::TopBottomPanel::top("dzp-welcome-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong().color(Color32::from_rgb(205, 216, 225)));
                    ui.label(RichText::new("Dzek Wolf Paint").color(Color32::from_rgb(151, 168, 183)));
                    ui.label(RichText::new("OFFLINE").small().color(Color32::from_rgb(132, 157, 176)));
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.16).max(28.0));
                    ui.label(RichText::new("DZP").size(50.0).strong().color(Color32::from_rgb(205, 216, 225)));
                    ui.label(RichText::new("Dzek Wolf Paint").size(22.0).color(Color32::from_rgb(151, 168, 183)));
                    ui.add_space(24.0);
                    ui.label(RichText::new("A focused raster workspace, built in Rust").color(Color32::from_rgb(139, 155, 173)));
                    ui.add_space(24.0);
                    if ui.button("New document").clicked() {
                        self.new_document_draft = NewDocumentDraft::default();
                        self.show_new_document = true;
                    }
                    if ui.button("Open gallery").clicked() {
                        self.refresh_gallery();
                        self.screen = AppScreen::Gallery;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("{} documents in memory", self.gallery_documents.len()))
                            .small()
                            .color(Color32::from_rgb(119, 136, 153)),
                    );
                });
            });
    }

    fn show_gallery_card(
        &mut self,
        ui: &mut egui::Ui,
        document: &GalleryDocument,
        card_width: f32,
    ) -> Option<GalleryAction> {
        const THUMBNAIL_WIDTH: u32 = 192;
        const THUMBNAIL_HEIGHT: u32 = 112;
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(card_width, 188.0),
            Sense::click(),
        );
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(10),
            Color32::from_rgb(31, 39, 49),
        );
        let thumbnail_rect = egui::Rect::from_min_size(
            rect.min + egui::vec2(10.0, 10.0),
            egui::vec2(card_width - 20.0, 112.0),
        );

        // Generate CPU thumbnail pixels only for cards intersecting the visible
        // scroll area. TextureHandles cache visible cells between gallery frames.
        if ui.is_rect_visible(rect) {
            let key = document.handle.raw();
            if !self.gallery_thumbnails.contains_key(&key) {
                match self.documents.render_thumbnail(document.handle, THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT) {
                    Ok(pixels) => {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [THUMBNAIL_WIDTH as usize, THUMBNAIL_HEIGHT as usize],
                            &pixels,
                        );
                        let texture = ui.ctx().load_texture(
                            format!("dzp-gallery-{key}"),
                            image,
                            TextureOptions::LINEAR,
                        );
                        self.gallery_thumbnails.insert(key, texture);
                    }
                    Err(error) => self.last_error = Some(error.to_string()),
                }
            }
        }

        if let Some(texture) = self.gallery_thumbnails.get(&document.handle.raw()) {
            ui.painter().image(
                texture.id(),
                thumbnail_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter().rect_filled(
                thumbnail_rect,
                egui::CornerRadius::same(6),
                Color32::from_rgb(48, 59, 72),
            );
            ui.painter().text(
                thumbnail_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Preview",
                egui::FontId::proportional(13.0),
                Color32::from_rgb(145, 160, 176),
            );
        }

        ui.painter().text(
            rect.left_bottom() + egui::vec2(10.0, -47.0),
            egui::Align2::LEFT_BOTTOM,
            &document.name,
            egui::FontId::proportional(14.0),
            Color32::from_rgb(215, 224, 233),
        );
        ui.painter().text(
            rect.left_bottom() + egui::vec2(10.0, -25.0),
            egui::Align2::LEFT_BOTTOM,
            format!(
                "{} × {}  ·  {} layers  ·  {} tiles",
                document.width,
                document.height,
                document.layer_count,
                document.allocated_tiles,
            ),
            egui::FontId::proportional(11.0),
            Color32::from_rgb(139, 155, 173),
        );

        let close_rect = egui::Rect::from_min_size(
            rect.right_top() + egui::vec2(-32.0, 6.0),
            egui::vec2(26.0, 26.0),
        );
        let close = ui.interact(
            close_rect,
            ui.id().with(("dzp-gallery-close", document.handle.raw())),
            Sense::click(),
        );
        ui.painter().circle_filled(
            close_rect.center(),
            12.0,
            Color32::from_rgba_unmultiplied(14, 18, 24, 210),
        );
        ui.painter().text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            egui::FontId::proportional(17.0),
            Color32::from_rgb(205, 216, 226),
        );

        if close.clicked() {
            Some(GalleryAction::Close(document.handle))
        } else if response.clicked() {
            Some(GalleryAction::Open(document.handle))
        } else {
            None
        }
    }

    fn show_gallery_screen(&mut self, ui: &mut egui::Ui) {
        egui::TopBottomPanel::top("dzp-gallery-top")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("DZP").strong().color(Color32::from_rgb(205, 216, 225)));
                    ui.label(RichText::new("Gallery").color(Color32::from_rgb(151, 168, 183)));
                    if ui.button("Welcome").clicked() {
                        self.screen = AppScreen::Welcome;
                    }
                    if ui.button("New document").clicked() {
                        self.new_document_draft = NewDocumentDraft::default();
                        self.show_new_document = true;
                    }
                    ui.label(
                        RichText::new(format!("{} in memory", self.gallery_documents.len()))
                            .small()
                            .color(Color32::from_rgb(132, 157, 176)),
                    );
                });
            });

        let mut action = None;
        let documents = self.gallery_documents.clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(21, 26, 33)))
            .show_inside(ui, |ui| {
                if documents.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(70.0);
                        ui.heading("No documents yet");
                        ui.label("Create a new canvas to start drawing.");
                        if ui.button("Create document").clicked() {
                            self.new_document_draft = NewDocumentDraft::default();
                            self.show_new_document = true;
                        }
                    });
                    return;
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let available_width = ui.available_width().max(180.0);
                        let columns = ((available_width + 12.0) / 224.0).floor().max(1.0) as usize;
                        let card_width = ((available_width - 12.0 * columns.saturating_sub(1) as f32)
                            / columns as f32)
                            .clamp(168.0, 280.0);

                        egui::Grid::new("dzp-gallery-grid")
                            .num_columns(columns)
                            .spacing(egui::vec2(12.0, 12.0))
                            .show(ui, |ui| {
                                for (index, document) in documents.iter().enumerate() {
                                    if action.is_none() {
                                        action = self.show_gallery_card(ui, document, card_width);
                                    } else {
                                        let _ = ui.allocate_exact_size(
                                            egui::vec2(card_width, 188.0),
                                            Sense::hover(),
                                        );
                                    }
                                    if (index + 1) % columns == 0 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });

        match action {
            Some(GalleryAction::Open(handle)) => self.open_document(handle),
            Some(GalleryAction::Close(handle)) => self.close_gallery_document(handle),
            None => {}
        }
    }

    fn close_gallery_document(&mut self, handle: Handle) {
        if self.runtime.as_ref().is_some_and(|runtime| runtime.document_handle() == handle) {
            self.runtime = None;
            self.texture = None;
            self.gl_texture = None;
            self.gl_texture_id = None;
            self.gl_texture_size = [0, 0];
        }
        self.gallery_thumbnails.remove(&handle.raw());
        match self.documents.close_document(handle) {
            Ok(()) => self.refresh_gallery(),
            Err(error) => self.last_error = Some(error.to_string()),
        }
        self.screen = AppScreen::Gallery;
    }

    fn show_new_document_window(&mut self, context: &egui::Context) {
        if !self.show_new_document {
            return;
        }
        let mut open = self.show_new_document;
        let mut draft = self.new_document_draft.clone();
        let mut create = false;
        egui::Window::new("New document")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label("Document name");
                ui.text_edit_singleline(&mut draft.name);
                ui.add(egui::Slider::new(&mut draft.width, 64..=8192).text("Width"));
                ui.add(egui::Slider::new(&mut draft.height, 64..=8192).text("Height"));
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        open = false;
                    }
                });
            });
        self.show_new_document = open && !create;
        self.new_document_draft = draft.clone();
        if create {
            self.create_document(draft);
        }
    }

    fn update_canvas_texture(
        &mut self,
        ctx: &egui::Context,
        frame: &mut eframe::Frame,
        width: u32,
        height: u32,
    ) {
        if let Err(error) = self.runtime_mut().render_frame(width, height) {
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
        match self.screen {
            AppScreen::Welcome => {
                self.show_welcome_screen(ui);
                self.show_new_document_window(ui.ctx());
                return;
            }
            AppScreen::Gallery => {
                self.show_gallery_screen(ui);
                self.show_new_document_window(ui.ctx());
                return;
            }
            AppScreen::Editor => {}
        }

        let dt = ui.input(|input| input.stable_dt);
        if dt.is_finite() && dt > 0.0 {
            self.fps = 1.0 / dt;
        }

        let mut return_to_gallery = false;
        egui::TopBottomPanel::top("dzp-top-bar")
            .frame(egui::Frame::default().fill(Color32::from_rgb(19, 24, 31)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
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
                        return_to_gallery = true;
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
            self.return_to_gallery();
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
