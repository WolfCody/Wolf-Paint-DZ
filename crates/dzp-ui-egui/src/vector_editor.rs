//! Touch UI and transient state for the Rust vector workspace.

use std::path::Path;

use core_vector::{Color, Point, transform_session::MAX_AUTHORED_STROKE_POINTS};
#[cfg(target_os = "android")]
use eframe::egui;

use crate::vector_workspace::{Tool, VectorWorkspace};

pub(crate) struct VectorEditor {
    workspace: VectorWorkspace,
    tool: Tool,
    color: egui::Color32,
    width: f64,
    gesture: Option<Gesture>,
    suppress_pointer: bool,
    last_canvas: Option<egui::Rect>,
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
            gesture: None,
            suppress_pointer: false,
            last_canvas: None,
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
        let idle = self.gesture.is_none();
        egui::Panel::top("dzp-vector-toolbar")
            .frame(egui::Frame::default().fill(egui::Color32::from_gray(30)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.horizontal(|ui| {
                    go_back = ui.button("Back").clicked();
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
                                    (Tool::Select, "Move"),
                                    (Tool::Pen, "Pen"),
                                    (Tool::Line, "Line"),
                                    (Tool::Rectangle, "Rect"),
                                    (Tool::Ellipse, "Oval"),
                                ] {
                                    if ui.add(button(label).selected(self.tool == tool)).clicked() {
                                        self.tool = tool;
                                    }
                                }
                                ui.spacing_mut().interact_size = egui::vec2(48.0, 48.0);
                                ui.color_edit_button_srgba(&mut self.color)
                                    .on_hover_text("Vector color");
                            });
                        });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().slider_width = ui.available_width().min(135.0);
                        ui.add_enabled(
                            matches!(self.tool, Tool::Pen | Tool::Line),
                            egui::Slider::new(&mut self.width, 0.5..=128.0)
                                .logarithmic(true)
                                .text("px"),
                        );
                    });
                });
                let message = self.error.as_deref().unwrap_or(match self.tool {
                    Tool::Select => "Tap to select. Drag a shape to move it.",
                    Tool::Pen | Tool::Line => "Drag on the canvas to draw an editable path.",
                    Tool::Rectangle | Tool::Ellipse => {
                        "Drag corner to corner to add a filled shape."
                    }
                });
                ui.add(egui::Label::new(message).truncate())
                    .on_hover_text(message);
            });

        if let Some(redo) = history {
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
                let aspect = egui::vec2(size.width() as f32, size.height() as f32);
                let available = (area.size() - egui::Vec2::splat(16.0)).max(egui::Vec2::splat(1.0));
                let scale = (available.x / aspect.x).min(available.y / aspect.y);
                let canvas = egui::Rect::from_center_size(area.center(), aspect * scale);
                let response = ui.interact(
                    canvas,
                    ui.make_persistent_id("dzp-vector-input"),
                    egui::Sense::click_and_drag(),
                );
                let popup = popup_before || egui::Popup::is_any_open(ui.ctx());
                self.input(ui, canvas, scale, &response, popup);
                self.paint(ui, canvas, scale);
            });
        false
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
        let (focused, multi_touch, down, origin) = ui.input(|input| {
            (
                input.focused,
                input.multi_touch().is_some(),
                input.pointer.primary_down(),
                input.pointer.press_origin(),
            )
        });
        if multi_touch || !focused || popup || (changed_rect && self.gesture.is_some()) {
            self.cancel_gesture();
            self.suppress_pointer = true;
            return;
        }
        if self.suppress_pointer {
            if !down {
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

    fn paint(&mut self, ui: &egui::Ui, canvas: egui::Rect, scale: f32) {
        if self.redraw {
            self.redraw = false;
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
        let painter = ui.painter().with_clip_rect(canvas);
        painter.rect_filled(canvas, 0.0, egui::Color32::WHITE);
        if let Some(texture) = &self.texture {
            painter.image(
                texture.id(),
                canvas,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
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
    ) {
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
