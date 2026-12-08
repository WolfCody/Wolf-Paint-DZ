//! Touch-friendly HSV hue ring with a circular saturation selector.

use eframe::egui::{self, Color32, Pos2, Sense, Shape, Stroke, Ui, Vec2};

const RING_SEGMENTS: usize = 240;
const DISK_RINGS: usize = 32;

#[derive(Clone, Copy, Debug)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

fn rgb_to_hsv(rgb: [u8; 3]) -> Hsv {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    Hsv {
        h: h.rem_euclid(360.0),
        s: if max <= f32::EPSILON {
            0.0
        } else {
            delta / max
        },
        v: max,
    }
}

fn hsv_to_rgb(hsv: Hsv) -> [u8; 3] {
    let h = hsv.h.rem_euclid(360.0);
    let s = hsv.s.clamp(0.0, 1.0);
    let v = hsv.v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
    ]
}

fn hue_color(h: f32) -> Color32 {
    let [r, g, b] = hsv_to_rgb(Hsv { h, s: 1.0, v: 1.0 });
    Color32::from_rgb(r, g, b)
}

fn draw_hue_ring(ui: &Ui, center: Pos2, outer: f32, inner: f32) {
    let mut mesh = egui::Mesh::default();
    for i in 0..RING_SEGMENTS {
        let a0 =
            std::f32::consts::TAU * i as f32 / RING_SEGMENTS as f32 - std::f32::consts::FRAC_PI_2;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / RING_SEGMENTS as f32
            - std::f32::consts::FRAC_PI_2;
        let p0 = center + Vec2::angled(a0) * outer;
        let p1 = center + Vec2::angled(a1) * outer;
        let q0 = center + Vec2::angled(a0) * inner;
        let q1 = center + Vec2::angled(a1) * inner;
        let c0 = hue_color(i as f32 * 360.0 / RING_SEGMENTS as f32);
        let c1 = hue_color((i + 1) as f32 * 360.0 / RING_SEGMENTS as f32);
        let base = mesh.vertices.len() as u32;
        mesh.vertices.extend([
            egui::epaint::Vertex {
                pos: p0,
                uv: egui::epaint::WHITE_UV,
                color: c0,
            },
            egui::epaint::Vertex {
                pos: p1,
                uv: egui::epaint::WHITE_UV,
                color: c1,
            },
            egui::epaint::Vertex {
                pos: q1,
                uv: egui::epaint::WHITE_UV,
                color: c1,
            },
            egui::epaint::Vertex {
                pos: q0,
                uv: egui::epaint::WHITE_UV,
                color: c0,
            },
        ]);
        mesh.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    ui.painter().add(Shape::mesh(mesh));
    ui.painter().circle_stroke(
        center,
        outer,
        Stroke::new(1.0, Color32::from_black_alpha(110)),
    );
    ui.painter().circle_stroke(
        center,
        inner,
        Stroke::new(1.0, Color32::from_black_alpha(110)),
    );
}

/// Circular HSV disk: angle selects saturation and radius selects value.
fn draw_saturation_disk(ui: &Ui, center: Pos2, radius: f32, hue: f32) {
    let mut mesh = egui::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: Color32::BLACK,
    });
    for ring in 1..=DISK_RINGS {
        let value = ring as f32 / DISK_RINGS as f32;
        for segment in 0..RING_SEGMENTS {
            let saturation = segment as f32 / RING_SEGMENTS as f32;
            let angle = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * saturation;
            let [r, g, b] = hsv_to_rgb(Hsv {
                h: hue,
                s: saturation,
                v: value,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: center + Vec2::angled(angle) * (radius * value),
                uv: egui::epaint::WHITE_UV,
                color: Color32::from_rgb(r, g, b),
            });
        }
    }
    for segment in 0..RING_SEGMENTS {
        let next = (segment + 1) % RING_SEGMENTS;
        mesh.indices
            .extend([0, (1 + segment) as u32, (1 + next) as u32]);
    }
    for ring in 1..DISK_RINGS {
        let inner_start = 1 + (ring - 1) * RING_SEGMENTS;
        let outer_start = 1 + ring * RING_SEGMENTS;
        for segment in 0..RING_SEGMENTS {
            let next = (segment + 1) % RING_SEGMENTS;
            let a = (inner_start + segment) as u32;
            let b = (inner_start + next) as u32;
            let c = (outer_start + segment) as u32;
            let d = (outer_start + next) as u32;
            mesh.indices.extend([a, c, b, b, c, d]);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    ui.painter().circle_stroke(
        center,
        radius,
        Stroke::new(1.0, Color32::from_white_alpha(150)),
    );
}

fn draw_handle(ui: &Ui, position: Pos2, radius: f32, active: bool) {
    let painter = ui.painter();
    painter.circle_filled(position, radius + 2.0, Color32::BLACK);
    painter.circle_stroke(position, radius + 2.0, Stroke::new(2.0, Color32::WHITE));
    painter.circle_filled(
        position,
        radius - 2.0,
        if active {
            Color32::from_rgb(28, 34, 42)
        } else {
            Color32::WHITE
        },
    );
    painter.circle_stroke(position, radius - 2.0, Stroke::new(1.5, Color32::BLACK));
}

/// Draws the HSV hue ring and circular saturation disk; returns whether RGBA changed.
pub fn show(ui: &mut Ui, rgba: &mut [u8; 4], previous: [u8; 4]) -> bool {
    let original = *rgba;
    let mut hsv = rgb_to_hsv([rgba[0], rgba[1], rgba[2]]);

    ui.horizontal(|ui| {
        ui.label("Current");
        let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 28.0), Sense::hover());
        ui.painter().rect_filled(
            rect,
            5.0,
            Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]),
        );
        ui.label("Previous");
        let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 28.0), Sense::hover());
        ui.painter().rect_filled(
            rect,
            5.0,
            Color32::from_rgba_unmultiplied(previous[0], previous[1], previous[2], previous[3]),
        );
    });

    let available = ui.available_width().max(180.0);
    let side = (available - 12.0).clamp(180.0, 340.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::drag());
    let center = rect.center();
    let outer = side * 0.47;
    let ring_inner = outer * 0.82;
    let ring_mid = (outer + ring_inner) * 0.5;
    let disk_radius = ring_inner * 0.82;

    draw_hue_ring(ui, center, outer, ring_inner);
    draw_saturation_disk(ui, center, disk_radius, hsv.h);

    let drag_region_id = ui.id().with("hsv-picker-drag-region");
    let active_region = ui.ctx().data(|data| data.get_temp::<u8>(drag_region_id));
    let apply_pointer = |pointer: Pos2, region: u8, hsv: &mut Hsv| {
        let delta = pointer - center;
        if region == 1 {
            hsv.h = (delta.angle() + std::f32::consts::FRAC_PI_2)
                .to_degrees()
                .rem_euclid(360.0);
        } else {
            hsv.v = (delta.length() / disk_radius.max(1.0)).clamp(0.0, 1.0);
            let saturation_angle =
                (delta.angle() + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
            hsv.s = (1.0 - saturation_angle.cos()) * 0.5;
        }
    };

    if response.drag_started() || response.clicked() {
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            let distance = pointer.distance(center);
            let ring_hit = distance >= ring_inner - 14.0 && distance <= outer + 14.0;
            let disk_hit = distance <= disk_radius + 16.0;
            let region = if ring_hit {
                Some(1_u8)
            } else if disk_hit {
                Some(2_u8)
            } else {
                None
            };
            if let Some(region) = region {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(drag_region_id, region));
                apply_pointer(pointer, region, &mut hsv);
            }
        }
    } else if response.dragged() {
        if let (Some(pointer), Some(region)) = (
            ui.input(|input| input.pointer.interact_pos()),
            active_region,
        ) {
            apply_pointer(pointer, region, &mut hsv);
        }
    }
    if response.drag_stopped() {
        ui.ctx().data_mut(|data| data.remove::<u8>(drag_region_id));
    }

    let hue_handle = center + Vec2::angled((hsv.h - 90.0).to_radians()) * ring_mid;
    let saturation_handle = center
        + Vec2::angled(-std::f32::consts::FRAC_PI_2 + (1.0 - 2.0 * hsv.s).acos())
            * (hsv.v * disk_radius);
    draw_handle(
        ui,
        hue_handle,
        10.0,
        active_region == Some(1) && response.dragged(),
    );
    draw_handle(
        ui,
        saturation_handle,
        10.0,
        active_region == Some(2) && response.dragged(),
    );

    ui.add_space(4.0);
    let mut alpha = rgba[3] as f32 / 255.0;
    ui.add(
        egui::Slider::new(&mut alpha, 0.0..=1.0)
            .text("Alpha")
            .show_value(true),
    );
    rgba[3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;

    let [r, g, b] = hsv_to_rgb(hsv);
    rgba[0] = r;
    rgba[1] = g;
    rgba[2] = b;
    ui.label(format!("#{r:02X}{g:02X}{b:02X}{:02X}", rgba[3]));
    *rgba != original
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trip_primary_colors() {
        for rgb in [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [0, 0, 0],
            [255, 255, 255],
            [18, 64, 210],
        ] {
            let actual = hsv_to_rgb(rgb_to_hsv(rgb));
            for channel in 0..3 {
                assert!(
                    actual[channel].abs_diff(rgb[channel]) <= 1,
                    "{rgb:?} -> {actual:?}"
                );
            }
        }
    }

    #[test]
    fn circular_disk_maps_angle_to_saturation_and_radius_to_value() {
        let radius = 100.0_f32;
        let point = Vec2::angled(0.0) * 50.0;
        let value = (point.length() / radius).clamp(0.0, 1.0);
        let saturation_angle =
            (point.angle() + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
        let saturation = (1.0 - saturation_angle.cos()) * 0.5;
        assert!((value - 0.5).abs() < 1.0e-5);
        assert!((saturation - 0.5).abs() < 1.0e-5);
        assert_eq!(
            (Vec2::new(180.0, 0.0).length() / radius).clamp(0.0, 1.0),
            1.0
        );
    }

    #[test]
    fn hue_ring_handle_and_picker_use_same_angle() {
        for hue in [0.0, 90.0, 180.0, 270.0, 359.0] {
            let angle = (hue - 90.0).to_radians();
            let pointer_hue = (angle + std::f32::consts::FRAC_PI_2)
                .to_degrees()
                .rem_euclid(360.0);
            assert!((pointer_hue - hue).abs() < 1.0e-4);
        }
    }
}
