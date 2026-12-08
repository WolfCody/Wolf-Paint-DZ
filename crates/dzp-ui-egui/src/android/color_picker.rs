//! Touch-friendly HSV hue ring and barycentric saturation/value triangle.

use eframe::egui::{self, Color32, Pos2, Sense, Shape, Stroke, Ui, Vec2};

const RING_SEGMENTS: usize = 180;
const TRIANGLE_STEPS: usize = 40;

#[derive(Clone, Copy)]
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
        60.0 * (((g - b) / delta).rem_euclid(6.0))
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

fn triangle_vertices(center: Pos2, radius: f32, hue: f32) -> [Pos2; 3] {
    let angle = hue.to_radians();
    let hue_angle = angle - std::f32::consts::FRAC_PI_2;
    let white_angle = hue_angle - std::f32::consts::TAU / 3.0;
    let black_angle = hue_angle + std::f32::consts::TAU / 3.0;
    [
        center + Vec2::angled(white_angle) * radius,
        center + Vec2::angled(hue_angle) * radius,
        center + Vec2::angled(black_angle) * radius,
    ]
}

fn barycentric_raw(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> [f32; 3] {
    let v0 = b - a;
    let v1 = c - a;
    let v2 = p - a;
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() <= f32::EPSILON {
        return [1.0, 0.0, 0.0];
    }
    let wb = (d11 * d20 - d01 * d21) / denom;
    let wc = (d00 * d21 - d01 * d20) / denom;
    [1.0 - wb - wc, wb, wc]
}

fn barycentric_raw(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> [f32; 3] {
    let v0 = b - a;
    let v1 = c - a;
    let v2 = p - a;
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() <= f32::EPSILON {
        return [1.0, 0.0, 0.0];
    }
    let wb = (d11 * d20 - d01 * d21) / denom;
    let wc = (d00 * d21 - d01 * d20) / denom;
    [1.0 - wb - wc, wb, wc]
}

fn barycentric(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> [f32; 3] {
    let mut weights = barycentric_raw(p, a, b, c);
    for weight in &mut weights {
        *weight = weight.max(0.0);
    }
    let sum = weights.iter().sum::<f32>();
    if sum <= f32::EPSILON {
        [1.0, 0.0, 0.0]
    } else {
        weights.map(|weight| weight / sum)
    }
}

fn closest_triangle_point(p: Pos2, vertices: [Pos2; 3]) -> Pos2 {
    let [a, b, c] = vertices;
    let weights = barycentric_raw(p, a, b, c);
    if weights.iter().all(|w| *w >= -1.0e-5) {
        return p;
    }
    let project = |p: Pos2, a: Pos2, b: Pos2| {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.dot(ab).max(f32::EPSILON)).clamp(0.0, 1.0);
        a + ab * t
    };
    let candidates = [project(p, a, b), project(p, b, c), project(p, c, a)];
    *candidates
        .iter()
        .min_by(|x, y| x.distance_sq(p).total_cmp(&y.distance_sq(p)))
        .unwrap_or(&a)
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
        let c0 = hue_color((i as f32 / RING_SEGMENTS as f32) * 360.0);
        let c1 = hue_color(((i + 1) as f32 / RING_SEGMENTS as f32) * 360.0);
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
        Stroke::new(1.0, Color32::from_black_alpha(100)),
    );
    ui.painter().circle_stroke(
        center,
        inner,
        Stroke::new(1.0, Color32::from_black_alpha(100)),
    );
}

fn draw_sv_triangle(ui: &Ui, vertices: [Pos2; 3], hue: f32) {
    let [white, pure, black] = vertices;
    let mut mesh = egui::Mesh::default();
    let n = TRIANGLE_STEPS;
    let mut indices = vec![vec![0u32; n + 1]; n + 1];
    for i in 0..=n {
        for j in 0..=(n - i) {
            let w = 1.0 - (i + j) as f32 / n as f32;
            let h = i as f32 / n as f32;
            let k = j as f32 / n as f32;
            let pos = white + (pure - white) * h + (black - white) * k;
            let value = w + h;
            let saturation = if value <= f32::EPSILON {
                0.0
            } else {
                h / value
            };
            let [r, g, b] = hsv_to_rgb(Hsv {
                h: hue,
                s: saturation,
                v: value,
            });
            let index = mesh.vertices.len() as u32;
            indices[i][j] = index;
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: Color32::from_rgb(r, g, b),
            });
        }
    }
    for i in 0..n {
        for j in 0..(n - i) {
            let a = indices[i][j];
            let b = indices[i + 1][j];
            let c = indices[i][j + 1];
            mesh.indices.extend([a, b, c]);
            if j < n - i - 1 {
                let d = indices[i + 1][j + 1];
                mesh.indices.extend([b, d, c]);
            }
        }
    }
    ui.painter().add(Shape::mesh(mesh));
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

/// Draws the HSV ring + SV triangle and returns whether RGBA changed.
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
    let triangle_radius = ring_inner * 0.82;
    draw_hue_ring(ui, center, outer, ring_inner);

    let hue_angle = (hsv.h - 90.0).to_radians();
    let hue_handle = center + Vec2::angled(hue_angle) * ring_mid;
    let vertices = triangle_vertices(center, triangle_radius, hsv.h);
    draw_sv_triangle(ui, vertices, hsv.h);

    let drag_region_id = ui.id().with("hsv-picker-drag-region");
    if response.drag_started() {
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            let region = if pointer.distance(center) >= ring_inner - 8.0 {
                1_u8
            } else {
                2_u8
            };
            ui.ctx()
                .data_mut(|data| data.insert_temp(drag_region_id, region));
        }
    }
    if response.dragged() {
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            let region = ui
                .ctx()
                .data(|data| data.get_temp::<u8>(drag_region_id))
                .unwrap_or(2);
            if region == 1 {
                // Keep the hue handle on the ring even when the finger leaves its bounds.
                hsv.h = ((pointer - center).angle() + std::f32::consts::FRAC_PI_2)
                    .to_degrees()
                    .rem_euclid(360.0);
            } else {
                // Project out-of-triangle pointer positions to the nearest edge or vertex.
                let point = closest_triangle_point(pointer, vertices);
                let weights = barycentric(point, vertices[0], vertices[1], vertices[2]);
                let white = weights[0].max(0.0);
                let pure = weights[1].max(0.0);
                hsv.v = (white + pure).clamp(0.0, 1.0);
                hsv.s = if hsv.v <= f32::EPSILON {
                    0.0
                } else {
                    (pure / hsv.v).clamp(0.0, 1.0)
                };
            }
        }
    }

    let vertices = triangle_vertices(center, triangle_radius, hsv.h);
    let tri_point = center
        + (vertices[0] - center) * (1.0 - hsv.s * hsv.v)
        + (vertices[1] - center) * (hsv.s * hsv.v)
        + (vertices[2] - center) * (1.0 - hsv.v);
    draw_handle(
        ui,
        center + Vec2::angled((hsv.h - 90.0).to_radians()) * ring_mid,
        10.0,
        response.dragged(),
    );
    draw_handle(ui, tri_point, 10.0, response.dragged());

    ui.add_space(4.0);
    let alpha = &mut rgba[3];
    let mut alpha_f = *alpha as f32 / 255.0;
    ui.add(
        egui::Slider::new(&mut alpha_f, 0.0..=1.0)
            .text("Alpha")
            .show_value(true),
    );
    *alpha = (alpha_f.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b] = hsv_to_rgb(hsv);
    rgba[0] = r;
    rgba[1] = g;
    rgba[2] = b;
    ui.label(format!("#{:02X}{:02X}{:02X}{:02X}", r, g, b, rgba[3]));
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
            let hsv = rgb_to_hsv(rgb);
            let actual = hsv_to_rgb(hsv);
            for channel in 0..3 {
                assert!(
                    actual[channel].abs_diff(rgb[channel]) <= 1,
                    "{rgb:?} -> {hsv:?} -> {actual:?}"
                );
            }
        }
    }

    #[test]
    fn triangle_clamps_outside_points_to_the_nearest_edge() {
        let center = Pos2::ZERO;
        let vertices = triangle_vertices(center, 100.0, 0.0);
        let outside = Pos2::new(0.0, -180.0);
        let projected = closest_triangle_point(outside, vertices);
        let weights = barycentric_raw(projected, vertices[0], vertices[1], vertices[2]);
        assert!(weights.iter().all(|weight| *weight >= -1.0e-5));
        assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1.0e-4);
        assert!(projected.distance(outside) > 0.0);
    }

    #[test]
    fn triangle_vertices_remain_equilateral_as_hue_rotates() {
        let center = Pos2::ZERO;
        for hue in [0.0, 45.0, 90.0, 180.0, 270.0, 359.0] {
            let [white, pure, black] = triangle_vertices(center, 100.0, hue);
            let angles = [
                (white - center).angle(),
                (pure - center).angle(),
                (black - center).angle(),
            ];
            for index in 0..3 {
                let gap = (angles[(index + 1) % 3] - angles[index])
                    .rem_euclid(std::f32::consts::TAU);
                assert!((gap - std::f32::consts::TAU / 3.0).abs() < 1.0e-5);
            }
        }
    }

    #[test]
    fn triangle_pure_hue_vertex_tracks_hue_ring_handle() {
        let center = Pos2::ZERO;
        for hue in [0.0, 90.0, 180.0, 270.0] {
            let vertices = triangle_vertices(center, 100.0, hue);
            let ring_direction = Vec2::angled((hue - 90.0).to_radians());
            let triangle_direction = (vertices[1] - center).normalized();
            assert!((ring_direction - triangle_direction).length() < 1.0e-5);
        }
    }

    #[test]
    fn triangle_clamps_outside_points_to_the_nearest_edge() {
        let center = Pos2::ZERO;
        let vertices = triangle_vertices(center, 100.0, 0.0);
        let outside = Pos2::new(0.0, -180.0);
        let projected = closest_triangle_point(outside, vertices);
        let weights = barycentric_raw(projected, vertices[0], vertices[1], vertices[2]);
        assert!(weights.iter().all(|weight| *weight >= -1.0e-5));
        assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1.0e-4);
        assert!(projected.distance(outside) > 0.0);
    }

    #[test]
    fn triangle_pure_hue_vertex_tracks_hue_ring_handle() {
        let center = Pos2::ZERO;
        for hue in [0.0, 90.0, 180.0, 270.0] {
            let vertices = triangle_vertices(center, 100.0, hue);
            let ring_direction = Vec2::angled((hue - 90.0).to_radians());
            let triangle_direction = (vertices[1] - center).normalized();
            assert!((ring_direction - triangle_direction).length() < 1.0e-5);
        }
    }

    #[test]
    fn triangle_barycentric_vertices_and_center() {
        let center = Pos2::ZERO;
        let vertices = triangle_vertices(center, 100.0, 0.0);
        let w = barycentric(vertices[0], vertices[0], vertices[1], vertices[2]);
        let h = barycentric(vertices[1], vertices[0], vertices[1], vertices[2]);
        let k = barycentric(vertices[2], vertices[0], vertices[1], vertices[2]);
        assert!((w[0] - 1.0).abs() < 1e-4);
        assert!((h[1] - 1.0).abs() < 1e-4);
        assert!((k[2] - 1.0).abs() < 1e-4);
    }
}
