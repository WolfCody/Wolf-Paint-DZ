//! Touch UI and transient state for the Rust vector workspace.

use std::path::Path;

use core_vector::{
    Color, Point, SelectionTarget, rasterize::rasterize_region,
    transform_session::MAX_AUTHORED_STROKE_POINTS,
};
#[cfg(target_os = "android")]
use eframe::egui;

use crate::{
    vector_view::{PinchGate, PreviewRegion, VectorView},
    vector_workspace::{Tool, VectorWorkspace},
};

pub(crate) struct VectorEditor {
    workspace: VectorWorkspace,
    tool: Tool,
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
            tool: Tool::Pen,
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
        }
    }

    /// Returns true when it is safe to go back to the project list. A failed
    /// write never replaces or dismisses the active editor.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, directory: &Path) -> bool {
        let popup_before = egui::Popup::is_any_open(ui.ctx());
        let button = |label| egui::Button::new(label).min_size(egui::vec2(48.0, 48.0));
        let mut go_back = false;
        let mut save = false;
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
        let idle = self.gesture.is_none() && !self.pinch.blocks_editing();
        egui::Panel::top("dzp-vector-toolbar")
            .frame(egui::Frame::default().fill(egui::Color32::from_gray(30)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.horizontal(|ui| {
                    go_back = ui.add(button("Back")).clicked();
                    save = ui.add_enabled(idle, button("Save")).clicked();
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
                    let name = self.workspace.doc().name();
                    let label = if self.workspace.dirty() {
                        format!("{name} *")
                    } else {
                        name.to_owned()
                    };
                    ui.add(egui::Label::new(label).truncate());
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
                let message = self.error.as_deref().unwrap_or(match self.tool {
                    Tool::Select => "Tap to select a shape, or drag to move it.",
                    Tool::Pen | Tool::Line => "Drag on the canvas to draw an editable path.",
                    Tool::Rectangle | Tool::Ellipse => {
                        "Drag corner to corner to add a filled shape."
                    }
                });
                ui.add(egui::Label::new(message).truncate())
                    .on_hover_text(message);
            });

        if delete {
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
        }
        if (save || go_back) && self.workspace.dirty() {
            match self.workspace.save(directory) {
                Ok(_) => self.error = None,
                Err(error) => {
                    self.error = Some(format!("Could not save vector: {error}"));
                    go_back = false;
                }
            }
        }
        if go_back {
            return true;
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
                let popup = popup_before || egui::Popup::is_any_open(ui.ctx());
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
        false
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

    fn frame(
        ctx: &egui::Context,
        editor: &mut VectorEditor,
        events: Vec<egui::Event>,
        focused: bool,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360.0, 740.0),
                )),
                events,
                focused,
                ..Default::default()
            },
            |ui| {
                assert!(!editor.show(ui, Path::new(".")));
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
        let ctx = egui::Context::default();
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
        frame(&ctx, &mut editor, pointer(end, false), true);
        assert_eq!(editor.workspace.doc().node_count(), 1);
    }
}
