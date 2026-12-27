use crate::ui::egui::{self, Color32, Pos2, Stroke};

/// Paints a translucent brush preview at the centre of the active canvas.
pub fn paint_brush_preview(
    painter: &egui::Painter,
    center: Pos2,
    brush_size: f32,
    zoom: f32,
    opacity: f32,
    color: Color32,
) {
    let radius = (brush_size * zoom * 0.5).clamp(3.0, 220.0);
    let fill = Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (opacity.clamp(0.0, 1.0) * 150.0).round() as u8,
    );
    painter.circle_filled(center, radius, fill);
    painter.circle_stroke(center, radius, Stroke::new(2.0, Color32::WHITE));
    painter.circle_stroke(
        center,
        radius + 1.5,
        Stroke::new(1.0, Color32::from_black_alpha(180)),
    );
}

/// Draws a compact, deterministic sample stroke for the brush library.
/// This is a lightweight UI preview; the canvas renderer remains authoritative.
#[allow(clippy::too_many_arguments)]
pub fn paint_brush_stroke_sample(
    painter: &egui::Painter,
    rect: egui::Rect,
    tip: core_brush::BrushTip,
    brush_size: f32,
    hardness: f32,
    opacity: f32,
    flow: f32,
    angle_degrees: f32,
    color: Color32,
) {
    let rect = rect.shrink(2.0);
    let luminance =
        (u16::from(color.r()) * 3 + u16::from(color.g()) * 6 + u16::from(color.b())) / 10;
    let background = if luminance < 96 {
        Color32::from_rgb(232, 235, 240)
    } else {
        Color32::from_rgb(17, 22, 30)
    };
    painter.rect_filled(rect, 8.0, background);
    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0, Color32::from_white_alpha(28)),
        egui::StrokeKind::Inside,
    );

    let clip = rect.shrink(5.0);
    if clip.width() <= 6.0 || clip.height() <= 2.0 {
        return;
    }
    let painter = painter.with_clip_rect(clip);
    let base_alpha = (opacity.clamp(0.0, 1.0) * flow.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    if base_alpha <= 0.0 || !brush_size.is_finite() {
        return;
    }

    let width = clip.width().max(1.0);
    let height = clip.height().max(1.0);
    let size_factor = (brush_size.clamp(1.0, 1000.0) / 42.0)
        .sqrt()
        .clamp(0.45, 1.6);
    let max_radius = (height * 0.24).max(1.2);
    let angle = angle_degrees.to_radians();
    let axis = egui::vec2(angle.cos(), angle.sin());
    let samples = ((width / 3.0).ceil() as usize).clamp(24, 128);
    if matches!(
        tip,
        core_brush::BrushTip::Round
            | core_brush::BrushTip::Chisel
            | core_brush::BrushTip::Marker
            | core_brush::BrushTip::Airbrush
            | core_brush::BrushTip::Smudge
    ) {
        paint_continuous_sample(
            &painter,
            clip,
            tip,
            size_factor,
            hardness,
            base_alpha,
            angle,
            color,
        );
        return;
    }

    for index in 0..samples {
        let t = index as f32 / (samples - 1) as f32;
        let pressure = 0.34 + 0.66 * (core::f32::consts::PI * t).sin().max(0.0);
        let radius = (2.0 + 4.5 * pressure * size_factor).clamp(1.2, max_radius);
        let x = clip.left() + 5.0 + (width - 10.0).max(1.0) * t;
        let y = clip.center().y + (t * core::f32::consts::TAU).sin() * height * 0.16;
        let center = egui::pos2(x, y);
        let alpha = (base_alpha * pressure).clamp(0.0, 1.0);
        let fill = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (alpha * 220.0).round() as u8,
        );

        match tip {
            core_brush::BrushTip::Round => {
                painter.circle_filled(center, radius, fill);
            }
            core_brush::BrushTip::Chisel => {
                painter.line_segment(
                    [center - axis * radius, center + axis * radius],
                    Stroke::new((radius * 0.58).max(1.0), fill),
                );
            }
            core_brush::BrushTip::Pencil => {
                painter.circle_filled(
                    center,
                    radius,
                    Color32::from_rgba_unmultiplied(
                        color.r(),
                        color.g(),
                        color.b(),
                        (alpha * (0.38 + hardness.clamp(0.0, 1.0) * 0.3) * 220.0).round() as u8,
                    ),
                );
                for grain_index in 0..3u32 {
                    let hash = (index as u32)
                        .wrapping_mul(0x9E37_79B9)
                        .wrapping_add(grain_index.wrapping_mul(0x85EB_CA6B));
                    let offset_x = ((hash & 0xff) as f32 / 255.0 - 0.5) * radius * 1.4;
                    let offset_y = (((hash >> 8) & 0xff) as f32 / 255.0 - 0.5) * radius * 1.4;
                    painter.circle_filled(center + egui::vec2(offset_x, offset_y), 0.65, fill);
                }
            }
            core_brush::BrushTip::Airbrush => {
                for ring in (1..=4).rev() {
                    let ring_alpha = alpha * (0.025 + ring as f32 * 0.035);
                    painter.circle_filled(
                        center,
                        radius * ring as f32 / 2.0,
                        Color32::from_rgba_unmultiplied(
                            color.r(),
                            color.g(),
                            color.b(),
                            (ring_alpha * 255.0).round() as u8,
                        ),
                    );
                }
            }
            core_brush::BrushTip::Watercolor => {
                painter.circle_filled(
                    center,
                    radius,
                    Color32::from_rgba_unmultiplied(
                        color.r(),
                        color.g(),
                        color.b(),
                        (alpha * 0.48 * 220.0).round() as u8,
                    ),
                );
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(
                        0.8,
                        Color32::from_rgba_unmultiplied(
                            color.r(),
                            color.g(),
                            color.b(),
                            (alpha * 0.34 * 255.0).round() as u8,
                        ),
                    ),
                );
            }
            core_brush::BrushTip::Smudge => {
                painter.line_segment(
                    [
                        center - egui::vec2(radius, 0.0),
                        center + egui::vec2(radius, 0.0),
                    ],
                    Stroke::new(
                        (radius * 1.35).max(1.0),
                        Color32::from_rgba_unmultiplied(
                            color.r(),
                            color.g(),
                            color.b(),
                            (alpha * 0.52 * 255.0).round() as u8,
                        ),
                    ),
                );
            }
            core_brush::BrushTip::Spray => {
                for particle in 0..5u32 {
                    let hash = (index as u32)
                        .wrapping_mul(0x9E37_79B9)
                        .wrapping_add(particle.wrapping_mul(0x85EB_CA6B));
                    let offset_x = ((hash & 0xff) as f32 / 255.0 - 0.5) * radius * 2.2;
                    let offset_y = (((hash >> 8) & 0xff) as f32 / 255.0 - 0.5) * radius * 2.2;
                    painter.circle_filled(
                        center + egui::vec2(offset_x, offset_y),
                        0.55 + (hash & 0x3) as f32 * 0.18,
                        Color32::from_rgba_unmultiplied(
                            color.r(),
                            color.g(),
                            color.b(),
                            (alpha * 0.75 * 255.0).round() as u8,
                        ),
                    );
                }
            }
            core_brush::BrushTip::DryBrush => {
                for grain_index in 0..4u32 {
                    let hash = (index as u32)
                        .wrapping_mul(0x9E37_79B9)
                        .wrapping_add(grain_index.wrapping_mul(0x85EB_CA6B));
                    if hash & 3 == 0 {
                        continue;
                    }
                    let offset = (grain_index as f32 - 1.5) * radius * 0.34;
                    painter.circle_filled(
                        center + axis * offset,
                        (radius * 0.34).max(0.7),
                        Color32::from_rgba_unmultiplied(
                            color.r(),
                            color.g(),
                            color.b(),
                            (alpha * 0.7 * 255.0).round() as u8,
                        ),
                    );
                }
            }
            core_brush::BrushTip::Marker => {
                painter.circle_filled(
                    center,
                    radius,
                    Color32::from_rgba_unmultiplied(
                        color.r(),
                        color.g(),
                        color.b(),
                        (alpha * 0.92 * 255.0).round() as u8,
                    ),
                );
            }
        }
    }
}

/// A pressure-shaped ribbon with feathered edges. Unlike spaced dab icons,
/// adjacent mesh columns share vertices and cannot leave gaps at wide sizes.
#[allow(clippy::too_many_arguments)]
fn paint_continuous_sample(
    painter: &egui::Painter,
    clip: egui::Rect,
    tip: core_brush::BrushTip,
    size_factor: f32,
    hardness: f32,
    alpha: f32,
    angle: f32,
    color: Color32,
) {
    painter.add(egui::Shape::mesh(continuous_sample_mesh(
        clip,
        tip,
        size_factor,
        hardness,
        alpha,
        angle,
        color,
    )));
}

fn continuous_sample_mesh(
    clip: egui::Rect,
    tip: core_brush::BrushTip,
    size_factor: f32,
    hardness: f32,
    alpha: f32,
    angle: f32,
    color: Color32,
) -> egui::Mesh {
    const STEPS: u32 = 64;
    let mut mesh = egui::Mesh::default();
    let feather = match tip {
        core_brush::BrushTip::Airbrush => 0.25,
        core_brush::BrushTip::Smudge => 0.40,
        _ => 0.42 + hardness.clamp(0.0, 1.0) * 0.52,
    };
    let aspect = if tip == core_brush::BrushTip::Chisel {
        0.32 + 0.68 * angle.sin().abs()
    } else {
        1.0
    };
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let phase = t * std::f32::consts::TAU;
        let pressure = (std::f32::consts::PI * t).sin().max(0.0).sqrt();
        let x = clip.left() + 3.0 + (clip.width() - 6.0).max(0.0) * t;
        let y = clip.center().y + phase.sin() * clip.height() * 0.14;
        let radius = (0.25 + pressure * clip.height() * 0.23 * size_factor * aspect)
            .min(clip.height() * 0.32);
        let solid = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (alpha * 255.0).round() as u8,
        );
        for (offset, shade) in [
            (-1.0, Color32::TRANSPARENT),
            (-feather, solid),
            (feather, solid),
            (1.0, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(egui::pos2(x, y + radius * offset), shade);
        }
        if i > 0 {
            let prev = (i - 1) * 4;
            let next = i * 4;
            for j in 0..3 {
                mesh.add_triangle(prev + j, next + j, next + j + 1);
                mesh.add_triangle(prev + j, next + j + 1, prev + j + 1);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_preview_accepts_all_builtin_tips() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for preset in core_brush::BUILTIN_BRUSH_PRESETS.iter() {
                paint_brush_stroke_sample(
                    ui.painter(),
                    egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(96., 17.)),
                    preset.tip,
                    32.,
                    preset.hardness,
                    preset.opacity,
                    preset.flow,
                    preset.angle_degrees,
                    Color32::WHITE,
                );
            }
        });
        output.textures_delta.clear();
    }
    #[test]
    fn pressure_ribbon_spans_wide_preview_without_disconnected_segments() {
        let clip = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(480.0, 32.0));
        let mesh = continuous_sample_mesh(
            clip,
            core_brush::BrushTip::Round,
            1.0,
            0.9,
            1.0,
            0.0,
            Color32::WHITE,
        );
        assert_eq!(mesh.vertices.len(), 65 * 4);
        assert_eq!(mesh.indices.len(), 64 * 3 * 6);
        assert!(mesh.vertices.iter().all(|vertex| clip.contains(vertex.pos)));
        assert!(
            mesh.indices
                .iter()
                .all(|&index| (index as usize) < mesh.vertices.len())
        );
        assert!(mesh.vertices[32 * 4].pos.y < mesh.vertices[32 * 4 + 3].pos.y);
    }
}
