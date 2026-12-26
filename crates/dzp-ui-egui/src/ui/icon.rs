use crate::ui::egui::{self, Color32, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorIcon {
    Gallery,
    Folder,
    ImportImage,
    Undo,
    Redo,
    Brush,
    Smudge,
    Eraser,
    Layers,
    Settings,
    Adjustments,
    Finger,
    Duplicate,
    Fullscreen,
    DragHandle,
    MoveUp,
    MoveDown,
    Visible,
    Hidden,
    Locked,
    Unlocked,
    Rename,
    Delete,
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
            ui.visuals().selection.bg_fill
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
        VectorIcon::ImportImage => {
            painter.rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
            painter.circle_filled(
                pos2(rect.left() + width * 0.28, rect.top() + height * 0.28),
                width * 0.10,
                color,
            );
            painter.add(egui::Shape::line(
                vec![
                    pos2(rect.left() + width * 0.12, rect.bottom() - height * 0.18),
                    pos2(center.x, center.y),
                    pos2(rect.right() - width * 0.12, rect.bottom() - height * 0.18),
                ],
                stroke,
            ));
        }
        VectorIcon::Smudge => {
            let points = vec![
                pos2(rect.left() + width * 0.10, rect.bottom() - height * 0.28),
                pos2(rect.left() + width * 0.30, rect.top() + height * 0.28),
                pos2(center.x, rect.bottom() - height * 0.28),
                pos2(rect.right() - width * 0.30, rect.top() + height * 0.28),
                pos2(rect.right() - width * 0.10, rect.bottom() - height * 0.28),
            ];
            painter.add(egui::Shape::line(points, stroke));
            painter.circle_filled(
                pos2(center.x, rect.top() + height * 0.18),
                width * 0.07,
                color,
            );
        }
        VectorIcon::Undo | VectorIcon::Redo => {
            let direction = if icon == VectorIcon::Undo { 1.0 } else { -1.0 };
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
            // Classic cog silhouette for app-wide preferences.
            let root_radius = width.min(height) * 0.28;
            let tip_radius = width.min(height) * 0.42;
            for tooth in 0..8 {
                let angle = std::f32::consts::TAU * tooth as f32 / 8.0;
                let (sin, cos) = angle.sin_cos();
                painter.line_segment(
                    [
                        pos2(center.x + cos * root_radius, center.y + sin * root_radius),
                        pos2(center.x + cos * tip_radius, center.y + sin * tip_radius),
                    ],
                    Stroke::new(3.0, color),
                );
            }
            painter.circle_stroke(center, root_radius, stroke);
            painter.circle_stroke(center, root_radius * 0.34, stroke);
        }
        VectorIcon::Adjustments => {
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
        VectorIcon::DragHandle => {
            let radius = (width * 0.055).clamp(1.5, 2.5);
            for row in 0..3 {
                for column in 0..2 {
                    painter.circle_filled(
                        pos2(
                            center.x + (column as f32 - 0.5) * width * 0.24,
                            rect.top() + height * (0.25 + row as f32 * 0.25),
                        ),
                        radius,
                        color,
                    );
                }
            }
        }
        VectorIcon::MoveUp | VectorIcon::MoveDown => {
            let direction = if icon == VectorIcon::MoveUp {
                -1.0
            } else {
                1.0
            };
            let tip_y = center.y + direction * height * 0.30;
            let base_y = center.y - direction * height * 0.16;
            painter.line_segment([pos2(center.x, base_y), pos2(center.x, tip_y)], stroke);
            painter.line_segment(
                [
                    pos2(center.x, tip_y),
                    pos2(center.x - width * 0.20, tip_y - direction * height * 0.18),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x, tip_y),
                    pos2(center.x + width * 0.20, tip_y - direction * height * 0.18),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(
                        rect.left() + width * 0.16,
                        center.y - direction * height * 0.22,
                    ),
                    pos2(
                        rect.right() - width * 0.16,
                        center.y - direction * height * 0.22,
                    ),
                ],
                Stroke::new(1.5, color),
            );
        }
        VectorIcon::Visible => {
            let left = pos2(rect.left() + width * 0.05, center.y);
            let right = pos2(rect.right() - width * 0.05, center.y);
            painter.add(egui::Shape::line(
                vec![
                    left,
                    pos2(center.x, rect.top() + height * 0.12),
                    right,
                    pos2(center.x, rect.bottom() - height * 0.12),
                    left,
                ],
                stroke,
            ));
            painter.circle_stroke(center, width * 0.15, stroke);
            painter.circle_filled(center, width * 0.06, color);
        }
        VectorIcon::Hidden => {
            let left = pos2(rect.left() + width * 0.05, center.y);
            let right = pos2(rect.right() - width * 0.05, center.y);
            painter.add(egui::Shape::line(
                vec![
                    left,
                    pos2(center.x, rect.top() + height * 0.12),
                    right,
                    pos2(center.x, rect.bottom() - height * 0.12),
                    left,
                ],
                stroke,
            ));
            painter.line_segment(
                [
                    pos2(rect.left() + width * 0.12, rect.top() + height * 0.12),
                    pos2(rect.right() - width * 0.12, rect.bottom() - height * 0.12),
                ],
                Stroke::new(2.4, color),
            );
        }
        VectorIcon::Locked | VectorIcon::Unlocked => {
            let body = Rect::from_min_max(
                pos2(rect.left() + width * 0.18, center.y),
                pos2(rect.right() - width * 0.18, rect.bottom() - height * 0.08),
            );
            painter.rect_stroke(body, 3.0, stroke, egui::StrokeKind::Middle);
            let shackle_top = if icon == VectorIcon::Locked {
                rect.top() + height * 0.12
            } else {
                rect.top() + height * 0.22
            };
            let shackle_left = rect.left() + width * 0.30;
            let shackle_right = rect.right() - width * 0.30;
            painter.line_segment(
                [
                    pos2(shackle_left, center.y),
                    pos2(shackle_left, shackle_top + height * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(shackle_right, center.y),
                    pos2(shackle_right, shackle_top + height * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(shackle_left, shackle_top + height * 0.08),
                    pos2(shackle_right, shackle_top + height * 0.08),
                ],
                stroke,
            );
        }
        VectorIcon::Rename => {
            painter.line_segment(
                [
                    pos2(rect.left() + width * 0.18, rect.bottom() - height * 0.18),
                    pos2(rect.right() - width * 0.16, rect.top() + height * 0.18),
                ],
                Stroke::new(3.0, color),
            );
            painter.line_segment(
                [
                    pos2(rect.left() + width * 0.12, rect.bottom() - height * 0.12),
                    pos2(rect.left() + width * 0.30, rect.bottom() - height * 0.16),
                ],
                stroke,
            );
        }
        VectorIcon::Delete => {
            painter.line_segment(
                [
                    pos2(rect.left() + width * 0.22, rect.top() + height * 0.25),
                    pos2(rect.right() - width * 0.22, rect.top() + height * 0.25),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x - width * 0.15, rect.top() + height * 0.12),
                    pos2(center.x + width * 0.15, rect.top() + height * 0.12),
                ],
                stroke,
            );
            painter.rect_stroke(
                Rect::from_min_max(
                    pos2(rect.left() + width * 0.28, rect.top() + height * 0.30),
                    pos2(rect.right() - width * 0.28, rect.bottom() - height * 0.10),
                ),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
    }
}

/// Draw a star without relying on Android's bundled font glyph coverage.
pub fn paint_favorite_star(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    filled: bool,
    color: Color32,
) {
    let points: Vec<_> = (0..10)
        .map(|index| {
            let angle = index as f32 * std::f32::consts::PI / 5.0 - std::f32::consts::FRAC_PI_2;
            let r = if index % 2 == 0 {
                radius
            } else {
                radius * 0.45
            };
            center + vec2(angle.cos(), angle.sin()) * r
        })
        .collect();
    if filled {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, color);
        for &point in &points {
            mesh.colored_vertex(point, color);
        }
        for index in 0..10u32 {
            mesh.add_triangle(0, index + 1, (index + 1) % 10 + 1);
        }
        painter.add(egui::Shape::mesh(mesh));
    } else {
        painter.add(egui::Shape::closed_line(points, Stroke::new(1.5, color)));
    }
}

