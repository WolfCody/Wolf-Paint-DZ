//! Touch UI and transient state for the Rust vector workspace.

use std::{path::Path, sync::mpsc, time::Duration};

use core_vector::{
    Color, Point, SelectionTarget, VectorLayerId,
    rasterize::rasterize_region,
    transform_session::{LayerSettings, MAX_AUTHORED_STROKE_POINTS},
};
#[cfg(target_os = "android")]
use eframe::egui;

use crate::{
    vector_export::VectorPngExport,
    vector_view::{PinchGate, PreviewRegion, VectorView},
    vector_workspace::{SavedRevision, Tool, VectorWorkspace},
};

const AUTOSAVE_DELAY: f64 = 3.0;
const AUTOSAVE_RETRY: f64 = 12.0;

pub(crate) enum VectorAction {
    None,
    Close,
    ExportPng(VectorPngExport),
    ExportSvg(crate::svg::Svg),
    Reference,
}

pub(crate) struct VectorEditor {
    workspace: VectorWorkspace,
    pub(crate) blocked: bool,
    tool: Tool,
    layers_open: bool,
    layer_edit: Option<(VectorLayerId, LayerSettings)>,
    layer_name: String,
    layer_opacity: u8,
    delete_layer_pending: Option<VectorLayerId>,
    color: egui::Color32,
    width: f64,
    selected_paint: Option<(SelectionTarget, Color)>,
    repaint_color: [u8; 4],
    gesture: Option<Gesture>,
    suppress_pointer: bool,
    last_canvas: Option<egui::Rect>,
    view: VectorView,
    pinch: PinchGate,
    zoom_preview: Option<egui::TextureHandle>,
    zoom_attempt: Option<PreviewRegion>,
    texture: Option<egui::TextureHandle>,
    redraw: bool,
    error: Option<String>,
    autosave_error: Option<String>,
    autosave_due: Option<f64>,
    saving: Option<mpsc::Receiver<Result<SavedRevision, String>>>,
    close_after_save: bool,
    was_focused: bool,
}

enum LayerAction {
    Select(VectorLayerId),
    Add,
    Delete(VectorLayerId),
    Move(VectorLayerId, usize),
    Settings(VectorLayerId, LayerSettings),
    Undo,
    Redo,
}

enum Gesture {
    Move {
        from: Point,
        last: Point,
    },
    Shape {
        from: Point,
        last: Point,
        points: Vec<Point>,
    },
}

impl VectorEditor {
    pub(crate) fn new(workspace: VectorWorkspace) -> Self {
        Self {
            workspace,
            blocked: false,
            tool: Tool::Pen,
            layers_open: false,
            layer_edit: None,
            layer_name: String::new(),
            layer_opacity: 255,
            delete_layer_pending: None,
            color: egui::Color32::BLACK,
            width: 8.0,
            selected_paint: None,
            repaint_color: [0, 0, 0, 255],
            gesture: None,
            suppress_pointer: false,
            last_canvas: None,
            view: VectorView::default(),
            pinch: PinchGate::default(),
            zoom_preview: None,
            zoom_attempt: None,
            texture: None,
            redraw: true,
            error: None,
            autosave_error: None,
            autosave_due: None,
            saving: None,
            close_after_save: false,
            was_focused: true,
        }
    }

    /// A failed write never replaces or dismisses the active editor.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        directory: &Path,
        transfer_busy: bool,
        transfer_error: Option<&str>,
    ) -> VectorAction {
        let popup_before = self.blocked || self.layers_open || egui::Popup::is_any_open(ui.ctx());
        let button = |label| egui::Button::new(label).min_size(egui::vec2(48.0, 48.0));
        let now = ui.input(|input| input.time);
        self.poll_autosave(now);
        let mut go_back = self.close_after_save && self.saving.is_none();
        let mut save = false;
        let mut export_png = false;
        let mut export_svg = false;
        let mut reference = false;
        let mut transform = None;
        let mut history = None;
        let mut recolor = None;
        let mut delete = false;
        let selected_paint = self
            .workspace
            .session
            .selected()
            .zip(self.workspace.session.selected_paint());
        if self.selected_paint != selected_paint {
            self.selected_paint = selected_paint;
            if let Some((_, color)) = selected_paint {
                self.repaint_color = [color.red, color.green, color.blue, color.alpha];
            }
        }
        let idle = !self.blocked
            && self.gesture.is_none()
            && !self.pinch.blocks_editing()
            && !self.close_after_save;
        egui::Panel::top("dzp-vector-toolbar")
            .frame(egui::Frame::default().fill(egui::Color32::from_gray(30)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let button = |label| egui::Button::new(label).min_size(egui::vec2(44.0, 48.0));
                ui.horizontal_wrapped(|ui| {
                    go_back |= ui
                        .add_enabled(!self.close_after_save, button("Back"))
                        .clicked();
                    save = ui
                        .add_enabled(idle && self.saving.is_none(), button("Save"))
                        .clicked();
                    if ui
                        .add_enabled(idle && self.workspace.session.can_undo(), button("Undo"))
                        .clicked()
                    {
                        history = Some(false);
                    }
                    if ui
                        .add_enabled(idle && self.workspace.session.can_redo(), button("Redo"))
                        .clicked()
                    {
                        history = Some(true);
                    }
                    if ui
                        .add_enabled(idle && !self.view.is_fit(), button("Fit"))
                        .on_hover_text("Fit canvas to screen")
                        .clicked()
                    {
                        self.view = VectorView::default();
                        self.zoom_preview = None;
                        self.zoom_attempt = None;
                    }
                    export_png = ui
                        .add_enabled(idle && !transfer_busy && !popup_before, button("PNG"))
                        .on_hover_text("Export transparent PNG at original size")
                        .clicked();
                });
                let name = self.workspace.doc().name();
                let label = if self.workspace.dirty() {
                    format!("{name} *")
                } else {
                    name.to_owned()
                };
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(idle && !self.blocked, button("Layers"))
                        .clicked()
                    {
                        self.layers_open = !self.layers_open;
                        self.delete_layer_pending = None;
                        self.layer_edit = None;
                        self.cancel_gesture();
                        self.suppress_pointer = true;
                    }
                    export_svg = ui
                        .add_enabled(idle && !transfer_busy && !popup_before, button("SVG"))
                        .on_hover_text("Save editable paths to Downloads/WolfPaint")
                        .clicked();
                    reference = ui
                        .add_enabled(idle && !transfer_busy && !popup_before, button("Reference"))
                        .clicked();
                    let layer = self
                        .workspace
                        .doc()
                        .layers()
                        .iter()
                        .find(|layer| layer.id() == self.workspace.session.active_layer());
                    if let Some(layer) = layer {
                        ui.add(
                            egui::Label::new(format!("{} / {}", label, layer.name())).truncate(),
                        );
                    } else {
                        ui.add(egui::Label::new(label).truncate());
                    }
                });
            });

        egui::Panel::bottom("dzp-vector-tools")
            .frame(egui::Frame::default().fill(egui::Color32::from_gray(30)))
            .show(ui, |ui| {
                ui.set_min_height(90.0);
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                ui.add_enabled_ui(idle, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("dzp-vector-tool-strip")
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (tool, label) in [
                                    (Tool::Select, "Select"),
                                    (Tool::Pen, "Pen"),
                                    (Tool::Line, "Line"),
                                    (Tool::Rectangle, "Rect"),
                                    (Tool::Ellipse, "Oval"),
                                ] {
                                    if ui.add(button(label).selected(self.tool == tool)).clicked() {
                                        self.tool = tool;
                                    }
                                }
                            });
                        });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size = egui::vec2(48.0, 48.0);
                        if self.tool == Tool::Select {
                            let can_recolor = selected_paint.is_some();
                            ui.add_enabled_ui(can_recolor, |ui| {
                                ui.push_id("selected-vector-color", |ui| {
                                    let mut candidate = self.repaint_color;
                                    if ui
                                        .color_edit_button_srgba_unmultiplied(&mut candidate)
                                        .on_hover_text("New color for selected shape")
                                        .changed()
                                    {
                                        self.repaint_color = candidate;
                                    }
                                });
                            });
                            let [r, g, b, a] = self.repaint_color;
                            let color = Color::rgba(r, g, b, a);
                            if ui
                                .add_enabled(
                                    selected_paint.is_some_and(|(_, old)| old != color)
                                        && !popup_before,
                                    button("Apply color"),
                                )
                                .clicked()
                            {
                                recolor = Some(color);
                            }
                            delete = ui
                                .add_enabled(
                                    self.workspace.session.can_delete_selected() && !popup_before,
                                    button("Delete"),
                                )
                                .clicked();
                        } else {
                            ui.push_id("new-vector-color", |ui| {
                                ui.color_edit_button_srgba(&mut self.color)
                                    .on_hover_text("Color for new shapes");
                            });
                            if matches!(self.tool, Tool::Pen | Tool::Line) {
                                ui.spacing_mut().slider_width =
                                    (ui.available_width() * 0.45).min(135.0);
                                ui.add(
                                    egui::Slider::new(&mut self.width, 0.5..=128.0)
                                        .logarithmic(true)
                                        .text("px"),
                                );
                            }
                        }
                    });
                });
                if self.tool == Tool::Select && selected_paint.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        for (label, factor, degrees) in [
                            ("-10%", 0.9, 0.0_f64),
                            ("+10%", 1.1, 0.),
                            ("-15°", 1., -15.),
                            ("+15°", 1., 15.),
                        ] {
                            if ui
                                .add_enabled(
                                    idle && !popup_before,
                                    egui::Button::new(label).min_size(egui::vec2(54., 44.)),
                                )
                                .clicked()
                            {
                                transform = Some((factor, degrees.to_radians()));
                            }
                        }
                    });
                }
                let message = self
                    .error
                    .as_deref()
                    .or(transfer_error)
                    .or(self.autosave_error.as_deref())
                    .or(transfer_busy.then_some("Working…"))
                    .or(self.saving.is_some().then_some("Saving vector…"))
                    .unwrap_or(match self.tool {
                        Tool::Select => "Tap to select a shape, or drag to move it.",
                        Tool::Pen => "Tap for a dot or drag to draw.",
                        Tool::Line => "Drag on the canvas to draw an editable path.",
                        Tool::Rectangle | Tool::Ellipse => {
                            "Drag corner to corner to add a filled shape."
                        }
                    });
                ui.add(egui::Label::new(message).truncate())
                    .on_hover_text(message);
            });

        if let Some((scale, angle)) = transform {
            let result = self.workspace.transform_selection(scale, angle);
            self.handle_edit(result);
        } else if delete {
            let result = self.workspace.delete();
            self.handle_edit(result);
        } else if let Some(color) = recolor {
            let result = self.workspace.recolor(color);
            self.handle_edit(result);
        } else if let Some(redo) = history {
            let result = if redo {
                self.workspace.redo()
            } else {
                self.workspace.undo()
            };
            self.handle_edit(result);
        }

        if go_back {
            self.cancel_gesture();
            if self.saving.is_some() {
                self.close_after_save = true;
                go_back = false;
            } else {
                self.close_after_save = false;
            }
        }
        if (save || go_back) && self.workspace.dirty() {
            match self.workspace.save(directory) {
                Ok(_) => {
                    self.error = None;
                    self.autosave_error = None;
                }
                Err(error) => {
                    self.error = Some(format!("Could not save vector: {error}"));
                    go_back = false;
                }
            }
        }
        if go_back {
            return VectorAction::Close;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(egui::Color32::from_gray(20)))
            .show(ui, |ui| {
                let (area, _) = ui.allocate_exact_size(
                    ui.available_size().max(egui::Vec2::splat(1.0)),
                    egui::Sense::hover(),
                );
                let size = self.workspace.doc().canvas();
                let document = egui::vec2(size.width() as f32, size.height() as f32);
                let popup = self.close_after_save
                    || self.layers_open
                    || export_png
                    || export_svg
                    || reference
                    || popup_before
                    || egui::Popup::is_any_open(ui.ctx());
                self.navigate(ui, area, document, popup);
                let (canvas, scale) = self.view.canvas(area, document);
                let response = ui.interact(
                    canvas.intersect(area),
                    ui.make_persistent_id("dzp-vector-input"),
                    egui::Sense::click_and_drag(),
                );
                self.input(ui, canvas, scale, &response, popup);
                self.paint(ui, area, canvas, document, scale);
            });
        if self.layers_open {
            self.show_layers(ui.ctx());
        }
        let focused = ui.input(|input| input.focused);
        let losing_focus = self.was_focused && !focused;
        self.was_focused = focused;
        if losing_focus && self.workspace.needs_autosave() {
            self.autosave_due = Some(now);
        }
        self.schedule_autosave(ui.ctx(), directory, now);
        if reference {
            return VectorAction::Reference;
        }
        if export_svg {
            match crate::svg::Svg::capture(&self.workspace.session) {
                Ok(snapshot) => {
                    self.error = None;
                    return VectorAction::ExportSvg(snapshot);
                }
                Err(e) => self.error = Some(e),
            }
        }
        if export_png {
            match VectorPngExport::capture(&self.workspace.session) {
                Ok(snapshot) => {
                    self.error = None;
                    return VectorAction::ExportPng(snapshot);
                }
                Err(error) => {
                    self.error = Some(format!("Could not export PNG: {error}"));
                    ui.ctx().request_repaint();
                }
            }
        }
        VectorAction::None
    }

    fn show_layers(&mut self, ctx: &egui::Context) {
        let active = self.workspace.session.active_layer();
        let layers = self.workspace.doc().layers();
        let Some(index) = layers.iter().position(|layer| layer.id() == active) else {
            return;
        };
        let settings = LayerSettings::from(&layers[index]);
        if self.layer_edit.as_ref() != Some(&(active, settings.clone())) {
            self.layer_name = settings.name.clone();
            self.layer_opacity = settings.opacity;
            self.layer_edit = Some((active, settings.clone()));
            self.delete_layer_pending = None;
        }
        let mut action = None;
        let mut close = false;
        let size = ctx.content_rect().size();
        egui::Modal::new(egui::Id::unique("dzp-vector-layers")).show(ctx, |ui| {
            ui.set_width((size.x - 32.).clamp(170., 420.));
            egui::ScrollArea::vertical()
                .id_salt("vector-layer-sheet")
                .max_height((size.y - 36.).max(60.))
                .show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 36.;
                    ui.horizontal(|ui| {
                        ui.heading("Vector layers");
                        close = ui.button("Close").clicked();
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("+ Layer").clicked() {
                            action = Some(LayerAction::Add);
                        }
                        if ui
                            .add_enabled(
                                self.workspace.session.can_undo(),
                                egui::Button::new("Undo"),
                            )
                            .clicked()
                        {
                            action = Some(LayerAction::Undo);
                        }
                        if ui
                            .add_enabled(
                                self.workspace.session.can_redo(),
                                egui::Button::new("Redo"),
                            )
                            .clicked()
                        {
                            action = Some(LayerAction::Redo);
                        }
                    });
                    // Topmost layer first, matching the visual stack.
                    egui::ScrollArea::vertical()
                        .id_salt("vector-layer-list")
                        .max_height((size.y * 0.34).clamp(85., 270.))
                        .show(ui, |ui| {
                            for layer in layers.iter().rev() {
                                let id = layer.id();
                                ui.push_id(id.get(), |ui| {
                                    ui.horizontal(|ui| {
                                        let label = if layer.visible() { "Eye" } else { "Off" };
                                        if ui
                                            .button(label)
                                            .on_hover_text("Toggle visibility")
                                            .clicked()
                                        {
                                            let mut next = LayerSettings::from(layer);
                                            next.visible = !next.visible;
                                            action = Some(LayerAction::Settings(id, next));
                                        }
                                        let label = if layer.locked() { "Lock" } else { "Edit" };
                                        if ui
                                            .button(label)
                                            .on_hover_text("Lock or unlock layer")
                                            .clicked()
                                        {
                                            let mut next = LayerSettings::from(layer);
                                            next.locked = !next.locked;
                                            action = Some(LayerAction::Settings(id, next));
                                        }
                                        let text =
                                            format!("{}  ·  {}", layer.name(), layer.nodes().len());
                                        if ui
                                            .add(
                                                egui::Button::new(text)
                                                    .selected(id == active)
                                                    .truncate(),
                                            )
                                            .clicked()
                                        {
                                            action = Some(LayerAction::Select(id));
                                        }
                                    });
                                });
                            }
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(index + 1 < layers.len(), egui::Button::new("↑"))
                            .on_hover_text("Move layer up")
                            .clicked()
                        {
                            action = Some(LayerAction::Move(active, index + 1));
                        }
                        if ui
                            .add_enabled(index > 0, egui::Button::new("↓"))
                            .on_hover_text("Move layer down")
                            .clicked()
                        {
                            action = Some(LayerAction::Move(active, index - 1));
                        }
                        let confirm = self.delete_layer_pending == Some(active);
                        if ui
                            .add_enabled(
                                layers.len() > 1 && !settings.locked,
                                egui::Button::new(if confirm {
                                    "Confirm delete"
                                } else {
                                    "Delete layer"
                                }),
                            )
                            .clicked()
                        {
                            if confirm {
                                action = Some(LayerAction::Delete(active));
                            } else {
                                self.delete_layer_pending = Some(active);
                            }
                        }
                    });
                    ui.label("Name");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.layer_name)
                            .char_limit(128)
                            .desired_width(ui.available_width()),
                    );
                    ui.add(egui::Slider::new(&mut self.layer_opacity, 0..=255).text("Opacity"));
                    if ui
                        .add_enabled(
                            self.layer_name.trim() != settings.name
                                || self.layer_opacity != settings.opacity,
                            egui::Button::new("Apply name / opacity"),
                        )
                        .clicked()
                    {
                        let next = LayerSettings {
                            name: self.layer_name.clone(),
                            opacity: self.layer_opacity,
                            ..settings.clone()
                        };
                        action = Some(LayerAction::Settings(active, next));
                    }
                    if let Some(error) = self.error.as_deref() {
                        ui.label(error);
                    }
                });
        });
        if close {
            self.layers_open = false;
            self.delete_layer_pending = None;
            self.layer_edit = None;
            self.suppress_pointer = true;
        }
        if let Some(action) = action {
            self.delete_layer_pending = None;
            let result = match action {
                LayerAction::Select(id) => self.workspace.select_layer(id),
                LayerAction::Add => self.workspace.add_layer(),
                LayerAction::Delete(id) => self.workspace.remove_layer(id),
                LayerAction::Move(id, index) => self.workspace.move_layer(id, index),
                LayerAction::Settings(id, settings) => {
                    self.workspace.set_layer_settings(id, settings)
                }
                LayerAction::Undo => self.workspace.undo(),
                LayerAction::Redo => self.workspace.redo(),
            };
            self.handle_edit(result);
            ctx.request_repaint();
        }
    }

    fn poll_autosave(&mut self, now: f64) {
        let Some(receiver) = self.saving.as_ref() else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Vector save worker stopped".into()),
        };
        self.saving = None;
        match result {
            Ok(saved) => {
                self.workspace.accept_save(saved);
                self.autosave_error = None;
            }
            Err(error) => self.autosave_failed(now, error),
        }
    }

    fn autosave_failed(&mut self, now: f64, error: String) {
        self.autosave_error = Some(format!("Autosave failed: {error}"));
        self.autosave_due = Some(now + AUTOSAVE_RETRY);
    }

    fn schedule_autosave(&mut self, ctx: &egui::Context, directory: &Path, now: f64) {
        if !self.workspace.needs_autosave() {
            self.autosave_due = None;
            return;
        }
        if self.saving.is_some() || self.close_after_save {
            return;
        }
        let due = *self.autosave_due.get_or_insert(now + AUTOSAVE_DELAY);
        if now < due {
            ctx.request_repaint_after(Duration::from_secs_f64(due - now));
            return;
        }
        if self.gesture.is_some() || self.pinch.blocks_editing() || self.texture.is_none() {
            // Resume on the next input/preview update, not on a busy repaint loop.
            return;
        }
        self.autosave_due = None;
        let pending = match self.workspace.prepare_save(directory) {
            Ok(pending) => pending,
            Err(error) => {
                self.autosave_failed(now, error);
                ctx.request_repaint_after(Duration::from_secs_f64(AUTOSAVE_RETRY));
                return;
            }
        };
        let (send, receive) = mpsc::sync_channel(1);
        let repaint = ctx.clone();
        match std::thread::Builder::new()
            .name("dzp-vector-save".into())
            .spawn(move || {
                let _ = send.send(pending.write());
                repaint.request_repaint();
            }) {
            Ok(_) => self.saving = Some(receive),
            Err(error) => {
                self.autosave_failed(now, error.to_string());
                ctx.request_repaint_after(Duration::from_secs_f64(AUTOSAVE_RETRY));
            }
        }
    }

    fn navigate(&mut self, ui: &egui::Ui, area: egui::Rect, document: egui::Vec2, popup: bool) {
        let (focused, any_touch, multi) =
            ui.input(|input| (input.focused, input.any_touches(), input.multi_touch()));
        let pinch = multi.map(|touch| {
            let inside = area.contains(touch.start_pos)
                && area.contains(touch.center_pos - touch.translation_delta);
            (
                if focused && !popup {
                    touch.num_touches
                } else {
                    0
                },
                inside,
            )
        });
        let move_view = self.pinch.update(any_touch, pinch);
        if self.pinch.blocks_editing() {
            self.cancel_gesture();
            self.suppress_pointer = true;
        }
        if move_view && let Some(touch) = multi {
            self.view.navigate(
                area,
                document,
                touch.center_pos - touch.translation_delta,
                touch.center_pos,
                touch.zoom_delta,
            );
        }
    }

    fn input(
        &mut self,
        ui: &egui::Ui,
        canvas: egui::Rect,
        scale: f32,
        response: &egui::Response,
        popup: bool,
    ) {
        let changed_rect = self
            .last_canvas
            .replace(canvas)
            .is_some_and(|last| last != canvas);
        let (focused, any_touch, down, origin) = ui.input(|input| {
            (
                input.focused,
                input.any_touches(),
                input.pointer.primary_down(),
                input.pointer.press_origin(),
            )
        });
        if self.pinch.blocks_editing()
            || !focused
            || popup
            || (changed_rect && self.gesture.is_some())
        {
            self.cancel_gesture();
            self.suppress_pointer = true;
            return;
        }
        if self.suppress_pointer {
            if !down && !any_touch {
                self.suppress_pointer = false;
            }
            return;
        }

        let to_point = |position: egui::Pos2| {
            let position = canvas.clamp(position);
            Point::new(
                f64::from((position.x - canvas.left()) / scale),
                f64::from((position.y - canvas.top()) / scale),
            )
        };
        let hit_slop = f64::from(5.0 / scale);
        if response.clicked()
            && self.tool == Tool::Select
            && let Some(position) = response.interact_pointer_pos()
            && let Err(error) = self.workspace.pick(to_point(position), hit_slop)
        {
            self.error = Some(error);
        }
        if response.clicked()
            && self.tool == Tool::Pen
            && self.gesture.is_none()
            && let Some(position) = response.interact_pointer_pos()
        {
            let point = to_point(position);
            let [r, g, b, a] = self.color.to_srgba_unmultiplied();
            let result = self.workspace.add(
                Tool::Pen,
                point,
                point,
                vec![point],
                Color::rgba(r, g, b, a),
                self.width,
            );
            self.handle_edit(result);
        }
        if response.drag_started()
            && let Some(origin) = origin.filter(|point| canvas.contains(*point))
        {
            let from = to_point(origin);
            if self.tool == Tool::Select {
                match self.workspace.pick(from, hit_slop) {
                    Ok(true) => match self.workspace.begin_move() {
                        Ok(()) => self.gesture = Some(Gesture::Move { from, last: from }),
                        Err(error) => self.error = Some(error),
                    },
                    Ok(false) => (),
                    Err(error) => self.error = Some(error),
                }
            } else {
                self.gesture = Some(Gesture::Shape {
                    from,
                    last: from,
                    points: vec![from],
                });
            }
        }
        if let Some(gesture) = &mut self.gesture
            && let Some(position) = response.interact_pointer_pos()
        {
            let next = to_point(position);
            match gesture {
                Gesture::Move { from, last } if *last != next => {
                    match self
                        .workspace
                        .preview_move(Point::new(next.x - from.x, next.y - from.y))
                    {
                        Ok(()) => {
                            *last = next;
                            self.redraw = true;
                        }
                        Err(error) => {
                            self.error = Some(error);
                            self.cancel_gesture();
                        }
                    }
                }
                Gesture::Shape { last, points, .. } if *last != next => {
                    *last = next;
                    if self.tool == Tool::Pen {
                        if points.len() < MAX_AUTHORED_STROKE_POINTS {
                            points.push(next);
                        } else if let Some(tail) = points.last_mut() {
                            *tail = next;
                        }
                    }
                }
                _ => (),
            }
        }
        if response.drag_stopped() {
            let result = match self.gesture.take() {
                Some(Gesture::Move { .. }) => self.workspace.finish_move(),
                Some(Gesture::Shape { from, last, points }) => {
                    let [r, g, b, a] = self.color.to_srgba_unmultiplied();
                    self.workspace.add(
                        self.tool,
                        from,
                        last,
                        points,
                        Color::rgba(r, g, b, a),
                        self.width,
                    )
                }
                None => Ok(false),
            };
            self.handle_edit(result);
        } else if !down && self.gesture.is_some() {
            self.cancel_gesture();
        }
    }

    fn handle_edit(&mut self, result: Result<bool, String>) {
        match result {
            Ok(true) => {
                self.redraw = true;
                self.error = None;
            }
            Ok(false) => (),
            Err(error) => self.error = Some(error),
        }
    }

    fn cancel_gesture(&mut self) {
        if matches!(self.gesture.take(), Some(Gesture::Move { .. })) {
            self.workspace.cancel_move();
            self.redraw = true;
        }
    }

    fn paint(
        &mut self,
        ui: &egui::Ui,
        area: egui::Rect,
        canvas: egui::Rect,
        document: egui::Vec2,
        scale: f32,
    ) {
        if self.redraw {
            self.redraw = false;
            self.zoom_attempt = None;
            self.zoom_preview = None;
            match self.workspace.preview(768) {
                Ok(preview) => {
                    let image = egui::ColorImage::from_rgba_premultiplied(
                        [preview.width as usize, preview.height as usize],
                        &preview.pixels,
                    );
                    if let Some(texture) = &mut self.texture {
                        texture.set(image, egui::TextureOptions::LINEAR);
                    } else {
                        self.texture = Some(ui.ctx().load_texture(
                            "dzp-vector-preview",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
                Err(error) => {
                    self.texture = None;
                    self.error = Some(format!("Vector preview unavailable: {error}"));
                    ui.ctx().request_repaint();
                }
            }
        }
        let painter = ui.painter().with_clip_rect(canvas.intersect(area));
        painter.rect_filled(canvas, 0.0, egui::Color32::WHITE);
        let full_uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        let detail = (!self.view.is_fit()
            && !self.pinch.blocks_editing()
            && self.gesture.is_none())
        .then(|| PreviewRegion::visible(canvas, area, document, ui.ctx().pixels_per_point()))
        .flatten();
        if let Some(region) = detail
            && self.zoom_attempt != Some(region)
        {
            self.zoom_attempt = Some(region);
            self.zoom_preview = rasterize_region(
                self.workspace.doc(),
                region.bounds,
                region.raster_size[0],
                region.raster_size[1],
            )
            .ok()
            .map(|rendered| {
                let image = egui::ColorImage::from_rgba_premultiplied(
                    [rendered.width as usize, rendered.height as usize],
                    &rendered.pixels,
                );
                ui.ctx().load_texture(
                    "dzp-vector-zoom-detail",
                    image,
                    egui::TextureOptions::LINEAR,
                )
            });
        }
        if let Some((region, texture)) = detail.zip(self.zoom_preview.as_ref()) {
            // Render only the detailed crop, not a second transparent texture
            // over the full preview (which would compound the alpha).
            painter.image(
                texture.id(),
                region.on_screen(canvas, document),
                full_uv,
                egui::Color32::WHITE,
            );
        } else if let Some(texture) = &self.texture {
            painter.image(texture.id(), canvas, full_uv, egui::Color32::WHITE);
        }
        let screen_point =
            |point: Point| canvas.min + egui::vec2(point.x as f32, point.y as f32) * scale;
        if self.tool == Tool::Select
            && let Some(target) = self.workspace.session.selected()
            && let Ok(Some(bounds)) = self
                .workspace
                .doc()
                .node_bounds(target.layer_id(), target.node_id())
        {
            let rect =
                egui::Rect::from_two_pos(screen_point(bounds.min()), screen_point(bounds.max()))
                    .expand(3.0);
            if rect.is_finite() {
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(238, 68, 83)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        // Provisional outline only; committed pixels always come from core-vector.
        if let Some(Gesture::Shape { from, last, points }) = &self.gesture {
            let rect = egui::Rect::from_two_pos(screen_point(*from), screen_point(*last));
            let stroke =
                egui::Stroke::new((self.width as f32 * scale).clamp(1.5, 40.0), self.color);
            match self.tool {
                Tool::Pen => {
                    painter.add(egui::Shape::line(
                        points.iter().copied().map(screen_point).collect(),
                        stroke,
                    ));
                }
                Tool::Line => {
                    painter.line_segment([screen_point(*from), screen_point(*last)], stroke);
                }
                Tool::Rectangle => {
                    painter.rect_stroke(
                        rect,
                        0.0,
                        egui::Stroke::new(2.0, self.color),
                        egui::StrokeKind::Inside,
                    );
                }
                Tool::Ellipse => {
                    painter.add(egui::epaint::EllipseShape::stroke(
                        rect.center(),
                        rect.size() * 0.5,
                        egui::Stroke::new(2.0, self.color),
                    ));
                }
                Tool::Select => (),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("dzp-vector-{label}-{}", std::process::id()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn drain_save(editor: &mut VectorEditor, now: f64) {
        let wait = Instant::now();
        while editor.saving.is_some() && wait.elapsed() < Duration::from_secs(5) {
            editor.poll_autosave(now);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(editor.saving.is_none());
    }

    fn frame(
        ctx: &egui::Context,
        editor: &mut VectorEditor,
        events: Vec<egui::Event>,
        focused: bool,
    ) -> egui::FullOutput {
        frame_at(ctx, editor, events, focused, Path::new("."), None)
    }

    fn frame_at(
        ctx: &egui::Context,
        editor: &mut VectorEditor,
        events: Vec<egui::Event>,
        focused: bool,
        directory: &Path,
        time: Option<f64>,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360.0, 740.0),
                )),
                events,
                focused,
                time,
                ..Default::default()
            },
            |ui| {
                assert!(matches!(
                    editor.show(ui, directory, false, None),
                    VectorAction::None
                ));
            },
        );
        output.textures_delta.clear();
        output
    }

    fn pointer(position: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(position),
            egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn focus_loss_checkpoints_only_committed_objects_and_new_blank_canvas_stays_out_of_gallery() {
        let dir = Scratch::new("focus-save");
        let ctx = egui::Context::default();
        let workspace =
            VectorWorkspace::new("Checkpoint", core_model::CanvasSize::new(400, 400).unwrap())
                .unwrap();
        let mut editor = VectorEditor::new(workspace);
        frame_at(&ctx, &mut editor, vec![], true, &dir.0, Some(0.0));
        frame_at(&ctx, &mut editor, vec![], true, &dir.0, Some(4.0));
        assert!(!editor.workspace.needs_autosave());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
        editor
            .workspace
            .add(
                Tool::Rectangle,
                Point::new(50.0, 50.0),
                Point::new(100.0, 100.0),
                vec![],
                Color::BLACK,
                4.0,
            )
            .unwrap();
        editor.redraw = true;
        let start = editor.last_canvas.unwrap().center();
        let end = start + egui::vec2(50.0, 10.0);
        frame_at(
            &ctx,
            &mut editor,
            pointer(start, true),
            true,
            &dir.0,
            Some(4.1),
        );
        frame_at(
            &ctx,
            &mut editor,
            vec![egui::Event::PointerMoved(end)],
            true,
            &dir.0,
            Some(4.2),
        );
        assert!(editor.gesture.is_some());
        assert!(editor.saving.is_none());
        frame_at(&ctx, &mut editor, vec![], false, &dir.0, Some(4.3));
        assert!(editor.gesture.is_none());
        drain_save(&mut editor, 4.3);
        assert!(
            editor.autosave_error.is_none(),
            "{:?}",
            editor.autosave_error
        );
        assert!(!editor.workspace.dirty());
        let saved = std::fs::read_dir(&dir.0)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut reopened = VectorWorkspace::open(&saved).unwrap();
        assert_eq!(reopened.doc().node_count(), 1);
        assert!(reopened.pick(Point::new(75.0, 75.0), 2.0).unwrap());
        assert!(reopened.recolor(Color::rgba(0, 50, 80, 255)).unwrap());
    }

    #[test]
    fn failed_timed_checkpoint_retains_the_edit_and_retries_after_backoff() {
        let dir = Scratch::new("retry");
        let blocked = dir.0.join("vectors");
        std::fs::write(&blocked, b"not a directory").unwrap();
        let ctx = egui::Context::default();
        let mut workspace =
            VectorWorkspace::new("Retry", core_model::CanvasSize::new(400, 400).unwrap()).unwrap();
        workspace
            .add(
                Tool::Rectangle,
                Point::new(5.0, 5.0),
                Point::new(20.0, 20.0),
                vec![],
                Color::BLACK,
                4.0,
            )
            .unwrap();
        let mut editor = VectorEditor::new(workspace);
        frame_at(&ctx, &mut editor, vec![], true, &blocked, Some(0.0));
        frame_at(
            &ctx,
            &mut editor,
            vec![],
            true,
            &blocked,
            Some(AUTOSAVE_DELAY),
        );
        assert!(editor.autosave_error.is_some());
        assert!(editor.workspace.needs_autosave());
        assert_eq!(std::fs::read(&blocked).unwrap(), b"not a directory");
        std::fs::remove_file(&blocked).unwrap();
        frame_at(
            &ctx,
            &mut editor,
            vec![],
            true,
            &blocked,
            Some(AUTOSAVE_DELAY + 1.0),
        );
        assert!(editor.saving.is_none());
        assert!(!blocked.exists());
        let retry = AUTOSAVE_DELAY + AUTOSAVE_RETRY;
        frame_at(&ctx, &mut editor, vec![], true, &blocked, Some(retry));
        drain_save(&mut editor, retry);
        assert!(editor.autosave_error.is_none());
        assert!(!editor.workspace.dirty());
        assert_eq!(std::fs::read_dir(&blocked).unwrap().count(), 1);
    }

    #[test]
    fn phone_layer_panel_adds_selects_and_undoes_real_layers() {
        let ctx = egui::Context::default();
        let workspace = VectorWorkspace::new(
            "Layer touch",
            core_model::CanvasSize::new(200, 200).unwrap(),
        )
        .unwrap();
        let mut editor = VectorEditor::new(workspace);
        let tap_label = |editor: &mut VectorEditor, label: &str| {
            // Two frames allow the centered modal to settle its layout.
            frame(&ctx, editor, vec![], true);
            let output = frame(&ctx, editor, vec![], true);
            let pos = output
                .shapes
                .iter()
                .rev()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing visible control: {label}"));
            frame(&ctx, editor, pointer(pos, true), true);
            frame(&ctx, editor, pointer(pos, false), true);
        };
        tap_label(&mut editor, "Layers");
        assert!(editor.layers_open);
        tap_label(&mut editor, "+ Layer");
        assert_eq!(editor.workspace.doc().layers().len(), 2);
        let active = editor.workspace.session.active_layer();
        assert_eq!(active, editor.workspace.doc().layers()[1].id());
        tap_label(&mut editor, "Close");
        assert!(!editor.layers_open);
        frame(&ctx, &mut editor, vec![], true);
        let center = editor.last_canvas.unwrap().center();
        frame(&ctx, &mut editor, pointer(center, true), true);
        frame(&ctx, &mut editor, pointer(center, false), true);
        assert!(editor.workspace.doc().layers()[0].nodes().is_empty());
        assert_eq!(editor.workspace.doc().layers()[1].nodes().len(), 1);
        tap_label(&mut editor, "Layers");
        tap_label(&mut editor, "Delete layer");
        assert_eq!(editor.workspace.doc().layers().len(), 2);
        tap_label(&mut editor, "Confirm delete");
        assert_eq!(editor.workspace.doc().layers().len(), 1);
        tap_label(&mut editor, "Undo");
        assert_eq!(editor.workspace.doc().layers()[1].id(), active);
        assert_eq!(editor.workspace.doc().layers()[1].nodes().len(), 1);
    }

    #[test]
    fn narrow_phone_selects_recolors_and_deletes_through_visible_buttons() {
        fn label(output: egui::FullOutput, value: &str) -> egui::Pos2 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == value => {
                        Some(text.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing visible control: {value}"))
        }
        fn tap(ctx: &egui::Context, editor: &mut VectorEditor, pos: egui::Pos2) {
            frame(ctx, editor, pointer(pos, true), true);
            frame(ctx, editor, pointer(pos, false), true);
        }
        let ctx = egui::Context::default();
        let mut workspace = VectorWorkspace::new(
            "Select touch",
            core_model::CanvasSize::new(400, 400).unwrap(),
        )
        .unwrap();
        workspace
            .add(
                Tool::Rectangle,
                Point::new(100.0, 100.0),
                Point::new(300.0, 300.0),
                vec![],
                Color::BLACK,
                8.0,
            )
            .unwrap();
        let target = workspace.session.selected().unwrap();
        let mut editor = VectorEditor::new(workspace);
        let select = label(frame(&ctx, &mut editor, vec![], true), "Select");
        tap(&ctx, &mut editor, select);
        assert_eq!(editor.tool, Tool::Select);
        let outside = editor.last_canvas.unwrap().center() - egui::vec2(140.0, 0.0);
        tap(&ctx, &mut editor, outside);
        assert_eq!(editor.workspace.session.selected(), None);
        let center = editor.last_canvas.unwrap().center();
        tap(&ctx, &mut editor, center);
        frame(&ctx, &mut editor, vec![], true);
        assert_eq!(editor.workspace.session.selected(), Some(target));
        editor.repaint_color = [237, 40, 80, 255];
        let apply = label(frame(&ctx, &mut editor, vec![], true), "Apply color");
        tap(&ctx, &mut editor, apply);
        assert_eq!(
            editor.workspace.session.selected_paint(),
            Some(Color::rgba(237, 40, 80, 255))
        );
        let delete = label(frame(&ctx, &mut editor, vec![], true), "Delete");
        tap(&ctx, &mut editor, delete);
        assert_eq!(editor.workspace.doc().node_count(), 0);
        let undo = label(frame(&ctx, &mut editor, vec![], true), "Undo");
        tap(&ctx, &mut editor, undo);
        assert_eq!(editor.workspace.session.selected(), Some(target));
        assert_eq!(
            editor.workspace.session.selected_paint(),
            Some(Color::rgba(237, 40, 80, 255))
        );
        tap(&ctx, &mut editor, undo);
        assert_eq!(
            editor.workspace.session.selected_paint(),
            Some(Color::BLACK)
        );
    }

    #[test]
    fn narrow_phone_png_button_exports_only_once_and_pen_tap_draws_a_dot() {
        let dir = Scratch::new("png-touch");
        let ctx = egui::Context::default();
        let workspace =
            VectorWorkspace::new("Sticker", core_model::CanvasSize::new(512, 512).unwrap())
                .unwrap();
        let mut editor = VectorEditor::new(workspace);
        let run = |editor: &mut VectorEditor, events, busy| {
            let mut action = VectorAction::None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(320.0, 740.0),
                    )),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ui| {
                    action = editor.show(ui, &dir.0, busy, None);
                },
            );
            output.textures_delta.clear();
            (output, action)
        };
        run(&mut editor, vec![], false);
        let center = editor.last_canvas.unwrap().center();
        run(&mut editor, pointer(center, true), false);
        run(&mut editor, pointer(center, false), false);
        assert_eq!(editor.workspace.doc().node_count(), 1);
        assert!(editor.workspace.session.can_undo());

        let (output, _) = run(&mut editor, vec![], false);
        let png = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "PNG" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("PNG button is visible on a narrow phone");
        assert!((0.0..320.0).contains(&png.x));
        run(&mut editor, pointer(png, true), false);
        let (_, action) = run(&mut editor, pointer(png, false), false);
        assert!(matches!(action, VectorAction::ExportPng(_)));
        for label in ["SVG", "Reference"] {
            let pos = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            assert!((0.0..320.0).contains(&pos.x));
            run(&mut editor, pointer(pos, true), false);
            let (_, action) = run(&mut editor, pointer(pos, false), false);
            match action {
                VectorAction::ExportSvg(snap) => {
                    assert_eq!(label, "SVG");
                    assert!(snap.filename.ends_with(".svg"));
                }
                VectorAction::Reference => assert_eq!(label, "Reference"),
                _ => panic!("missing {label} action"),
            }
        }
        run(&mut editor, pointer(png, true), true);
        let (_, action) = run(&mut editor, pointer(png, false), true);
        assert!(matches!(action, VectorAction::None));
        assert_eq!(editor.workspace.doc().node_count(), 1);
        assert!(editor.workspace.dirty());
    }

    #[test]
    fn touch_pinch_cancels_pending_marks_and_refines_the_zoom_after_release() {
        use egui::TouchPhase::{End, Move, Start};

        fn touch(id: u64, phase: egui::TouchPhase, pos: egui::Pos2) -> egui::Event {
            egui::Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(id),
                phase,
                pos,
                force: None,
            }
        }
        let ctx = egui::Context::default();
        let workspace =
            VectorWorkspace::new("Pinch", core_model::CanvasSize::new(320, 400).unwrap()).unwrap();
        let mut editor = VectorEditor::new(workspace);
        frame(&ctx, &mut editor, vec![], true);
        let canvas = editor.last_canvas.unwrap();
        let left = canvas.center() - egui::vec2(35.0, 0.0);
        let right = canvas.center() + egui::vec2(35.0, 0.0);
        let mut first = pointer(left, true);
        first.push(touch(1, Start, left));
        frame(&ctx, &mut editor, first, true);
        let left = left - egui::vec2(16.0, 0.0);
        frame(
            &ctx,
            &mut editor,
            vec![egui::Event::PointerMoved(left), touch(1, Move, left)],
            true,
        );
        assert!(
            editor.gesture.is_some(),
            "first finger had a provisional pen stroke"
        );
        frame(&ctx, &mut editor, vec![touch(2, Start, right)], true);
        assert!(editor.gesture.is_none());
        let wide_left = left - egui::vec2(45.0, 10.0);
        let wide_right = right + egui::vec2(45.0, -10.0);
        frame(
            &ctx,
            &mut editor,
            vec![
                egui::Event::PointerMoved(wide_left),
                touch(1, Move, wide_left),
                touch(2, Move, wide_right),
            ],
            true,
        );
        assert!(editor.last_canvas.unwrap().width() > canvas.width() * 1.4);
        assert!(
            editor.zoom_preview.is_none(),
            "do not rerasterize every pinch sample"
        );
        let mut end_first = pointer(wide_left, false);
        end_first.push(touch(1, End, wide_left));
        frame(&ctx, &mut editor, end_first, true);
        assert!(editor.pinch.blocks_editing());
        frame(
            &ctx,
            &mut editor,
            vec![touch(2, Move, wide_right + egui::vec2(0.0, 45.0))],
            true,
        );
        frame(
            &ctx,
            &mut editor,
            vec![touch(2, End, wide_right + egui::vec2(0.0, 45.0))],
            true,
        );
        assert!(!editor.pinch.blocks_editing());
        assert!(
            editor.zoom_preview.is_some(),
            "restore crisp geometry after navigation"
        );
        assert_eq!(editor.workspace.doc().node_count(), 0);
        assert!(!editor.workspace.session.can_undo());
    }

    #[test]
    fn real_canvas_drag_commits_one_vector_and_focus_loss_cancels_the_next() {
        let dir = Scratch::new("focus-cancel");
        let ctx = egui::Context::default();
        let frame = |ctx: &egui::Context, editor: &mut VectorEditor, events, focused| {
            frame_at(ctx, editor, events, focused, &dir.0, None)
        };
        let workspace =
            VectorWorkspace::new("UI test", core_model::CanvasSize::new(320, 400).unwrap())
                .unwrap();
        let mut editor = VectorEditor::new(workspace);
        editor.tool = Tool::Rectangle;
        frame(&ctx, &mut editor, vec![], true);
        let canvas = editor.last_canvas.unwrap();
        let start = canvas.center() - egui::vec2(50.0, 40.0);
        let end = canvas.center() + egui::vec2(50.0, 40.0);
        frame(&ctx, &mut editor, pointer(start, true), true);
        frame(
            &ctx,
            &mut editor,
            vec![egui::Event::PointerMoved(end)],
            true,
        );
        assert_eq!(editor.workspace.doc().node_count(), 0);
        assert!(matches!(editor.gesture, Some(Gesture::Shape { .. })));
        frame(&ctx, &mut editor, pointer(end, false), true);
        assert_eq!(editor.workspace.doc().node_count(), 1);
        assert!(editor.workspace.session.can_undo());
        assert!(editor.texture.is_some());
        frame(&ctx, &mut editor, pointer(start, true), true);
        frame(
            &ctx,
            &mut editor,
            vec![egui::Event::PointerMoved(end)],
            true,
        );
        assert!(editor.gesture.is_some());
        frame(&ctx, &mut editor, vec![], false);
        assert!(editor.gesture.is_none());
        drain_save(&mut editor, 0.0);
        frame(&ctx, &mut editor, pointer(end, false), true);
        assert_eq!(editor.workspace.doc().node_count(), 1);
    }
}
