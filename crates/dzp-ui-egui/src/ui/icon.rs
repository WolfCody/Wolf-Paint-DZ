use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorIcon {
    Gallery,
    Folder,
    Undo,
    Redo,
    Brush,
    Eraser,
    Layers,
    Settings,
    Finger,
    Duplicate,
    Fullscreen,
}

/// A high-contrast icon control with a 48×48 dp touch target.
pub fn icon_button(ui: &mut Ui, icon: VectorIcon, active: bool, enabled: bool) -> Response {
    icon_button_sized(ui, icon, active, enabled, 48.0)
}

/// Icon controls enforce the 44 dp minimum touch target required by the mobile UI.
pub fn icon_button_sized(
    ui: &mut Ui,
    icon: VectorIcon,
    active: bool,
    enabled: bool,
    size: f32,
) -> Response {
    let size = if size.is_finite() {
        size.max(44.0)
    } else {
        48.0
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(size, size),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let background = if active {
            Color32::from_rgb(56, 114, 224)
        } else if response.hovered() || response.is_pointer_button_down_on() {
            Color32::from_white_alpha(24)
        } else {
            Color32::TRANSPARENT
        };
        let foreground = if !enabled {
            Color32::from_gray(90)
        } else if active {
            Color32::WHITE
        } else {
            visuals.text_color()
        };
        ui.painter().rect_filled(rect, 10.0, background);
        let inset = (size * 0.27).clamp(9.0, 13.0);
        paint_icon(ui.painter(), rect.shrink(inset), icon, foreground);
    }
    response
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: VectorIcon, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    let center = rect.center();
    let width = rect.width();
    let height = rect.height();

    match icon {
        VectorIcon::Gallery => {
            let cell = width * 0.40;
            let gap = width * 0.16;
            for row in 0..2 {
                for column in 0..2 {
                    let min = pos2(
                        rect.left() + column as f32 * (cell + gap),
                        rect.top() + row as f32 * (cell + gap),
                    );
                    painter.rect_stroke(
                        Rect::from_min_size(min, vec2(cell, cell)),
                        2.0,
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
        VectorIcon::Folder => {
            let points = [
                pos2(rect.left(), rect.top() + height * 0.20),
                pos2(rect.left() + width * 0.38, rect.top() + height * 0.20),
                pos2(rect.left() + width * 0.52, rect.top() + height * 0.34),
                pos2(rect.right(), rect.top() + height * 0.34),
                pos2(rect.right(), rect.bottom() - height * 0.12),
                pos2(rect.left(), rect.bottom() - height * 0.12),
            ];
            painter.add(egui::Shape::closed_line(points.to_vec(), stroke));
        }
        VectorIcon::Undo | VectorIcon::Redo => {
            let direction = if icon == VectorIcon::Undo { -1.0 } else { 1.0 };
            let start = pos2(
                center.x - direction * width * 0.28,
                center.y - height * 0.18,
            );
            let end = pos2(
                center.x + direction * width * 0.25,
                center.y + height * 0.18,
            );
            painter.line_segment([start, pos2(end.x, start.y)], stroke);
            painter.line_segment([pos2(end.x, start.y), end], stroke);
            painter.line_segment(
                [
                    start,
                    pos2(start.x + direction * width * 0.22, start.y - height * 0.20),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    start,
                    pos2(start.x + direction * width * 0.22, start.y + height * 0.20),
                ],
                stroke,
            );
        }
        VectorIcon::Brush => {
            painter.line_segment(
                [
                    pos2(rect.right() - width * 0.16, rect.top() + height * 0.12),
                    pos2(center.x - width * 0.08, center.y + height * 0.08),
                ],
                Stroke::new(3.0, color),
            );
            painter.circle_filled(
                pos2(rect.left() + width * 0.25, rect.bottom() - height * 0.25),
                width * 0.15,
                color,
            );
        }
        VectorIcon::Eraser => {
            let points = [
                pos2(center.x, rect.top() + height * 0.10),
                pos2(rect.right() - width * 0.10, center.y),
                pos2(center.x, rect.bottom() - height * 0.10),
                pos2(rect.left() + width * 0.10, center.y),
            ];
            painter.add(egui::Shape::closed_line(points.to_vec(), stroke));
            painter.line_segment(
                [
                    pos2(center.x - width * 0.20, center.y - height * 0.18),
                    pos2(center.x + width * 0.20, center.y + height * 0.18),
                ],
                stroke,
            );
        }
        VectorIcon::Layers => {
            for index in 0..3 {
                let offset = (index as f32 - 1.0) * height * 0.22;
                let top = pos2(center.x, center.y - height * 0.15 + offset);
                let right = pos2(rect.right() - width * 0.08, center.y + offset);
                let bottom = pos2(center.x, center.y + height * 0.15 + offset);
                let left = pos2(rect.left() + width * 0.08, center.y + offset);
                if index == 0 {
                    painter.add(egui::Shape::closed_line(
                        vec![top, right, bottom, left],
                        stroke,
                    ));
                } else {
                    painter.line_segment([left, bottom], stroke);
                    painter.line_segment([bottom, right], stroke);
                }
            }
        }
        VectorIcon::Settings => {
            for row in 0..3 {
                let y = rect.top() + height * (0.22 + row as f32 * 0.28);
                painter.line_segment(
                    [
                        pos2(rect.left() + width * 0.08, y),
                        pos2(rect.right() - width * 0.08, y),
                    ],
                    stroke,
                );
                let knob_x = match row {
                    0 => rect.left() + width * 0.34,
                    1 => rect.right() - width * 0.32,
                    _ => center.x,
                };
                painter.circle_filled(pos2(knob_x, y), 2.8, color);
            }
        }
        VectorIcon::Finger => {
            painter.circle_stroke(
                pos2(center.x, rect.top() + height * 0.24),
                width * 0.18,
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x, rect.top() + height * 0.24),
                    pos2(center.x, rect.bottom() - height * 0.10),
                ],
                Stroke::new(3.0, color),
            );
        }
        VectorIcon::Duplicate => {
            let offset = width * 0.18;
            let size = vec2(width * 0.58, height * 0.58);
            let back = Rect::from_min_size(pos2(rect.left() + offset, rect.top() + offset), size);
            let front = Rect::from_min_size(
                pos2(rect.left() + width * 0.08, rect.top() + height * 0.28),
                size,
            );
            painter.rect_stroke(back, 2.0, stroke, egui::StrokeKind::Middle);
            painter.rect_stroke(front, 2.0, stroke, egui::StrokeKind::Middle);
        }
        VectorIcon::Fullscreen => {
            let inset = width * 0.12;
            let length = width * 0.25;
            let left = rect.left() + inset;
            let right = rect.right() - inset;
            let top = rect.top() + inset;
            let bottom = rect.bottom() - inset;
            for (corner_x, corner_y, direction_x, direction_y) in [
                (left, top, 1.0, 1.0),
                (right, top, -1.0, 1.0),
                (left, bottom, 1.0, -1.0),
                (right, bottom, -1.0, -1.0),
            ] {
                painter.line_segment(
                    [
                        pos2(corner_x, corner_y + direction_y * length),
                        pos2(corner_x, corner_y),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(corner_x, corner_y),
                        pos2(corner_x + direction_x * length, corner_y),
                    ],
                    stroke,
                );
            }
        }
    }
}
