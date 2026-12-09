//! Touch-friendly HSV picker with a hue strip and a square saturation/value field.

use eframe::egui::{
    self, Color32, Id, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

const HUE_SEGMENTS: usize = 180;
const SV_STEPS: usize = 64;

const QUICK_SWATCHES: [(&str, [u8; 3]); 16] = [
    ("Black", [0, 0, 0]),
    ("Charcoal", [48, 52, 58]),
    ("Gray", [128, 128, 128]),
    ("Silver", [192, 192, 192]),
    ("White", [255, 255, 255]),
    ("Red", [229, 57, 53]),
    ("Orange", [251, 140, 0]),
    ("Yellow", [253, 216, 53]),
    ("Lime", [124, 179, 66]),
    ("Green", [67, 160, 71]),
    ("Cyan", [0, 172, 193]),
    ("Blue", [30, 136, 229]),
    ("Indigo", [57, 73, 171]),
    ("Purple", [142, 36, 170]),
    ("Magenta", [216, 27, 96]),
    ("Brown", [109, 76, 65]),
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

#[derive(Clone, Copy, Debug)]
struct PickerState {
    hsv: Hsv,
    rgb: [u8; 3],
}

#[derive(Clone)]
struct SvTextureCache {
    hue_bits: u32,
    texture: TextureHandle,
}

fn build_sv_image(hue: f32) -> Option<egui::ColorImage> {
    let side = SV_STEPS.checked_add(1)?;
    let pixel_count = side.checked_mul(side)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(pixel_count).ok()?;

    for y in 0..=SV_STEPS {
        let value = 1.0 - y as f32 / SV_STEPS as f32;
        for x in 0..=SV_STEPS {
            let saturation = x as f32 / SV_STEPS as f32;
            let [r, g, b] = hsv_to_rgb(Hsv {
                h: hue,
                s: saturation,
                v: value,
            });
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }

    Some(egui::ColorImage::new([side, side], pixels))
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

fn apply_quick_swatch(rgba: &mut [u8; 4], rgb: [u8; 3]) {
    rgba[..3].copy_from_slice(&rgb);
}

fn hue_color(h: f32) -> Color32 {
    let [r, g, b] = hsv_to_rgb(Hsv { h, s: 1.0, v: 1.0 });
    Color32::from_rgb(r, g, b)
}

fn hue_from_pointer(rect: Rect, pointer: Pos2) -> f32 {
    ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) * 360.0
}

fn sv_from_pointer(rect: Rect, pointer: Pos2) -> (f32, f32) {
    let s = ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let v = (1.0 - (pointer.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    (s, v)
}

fn restore_picker_hsv(stored: Option<PickerState>, rgb: [u8; 3]) -> Hsv {
    stored
        .filter(|state| state.rgb == rgb)
        .map(|state| state.hsv)
        .unwrap_or_else(|| rgb_to_hsv(rgb))
}

fn hue_handle_position(rect: Rect, hue: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * (hue.clamp(0.0, 360.0) / 360.0),
        rect.center().y,
    )
}

fn sv_handle_position(rect: Rect, s: f32, v: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * s.clamp(0.0, 1.0),
        rect.bottom() - rect.height() * v.clamp(0.0, 1.0),
    )
}

fn picker_side(available_width: f32) -> f32 {
    let available = if available_width.is_finite() {
        available_width.max(1.0)
    } else {
        340.0
    };
    (available - 12.0).clamp(96.0, 340.0).min(available)
}

fn draw_hue_strip(ui: &Ui, rect: Rect) {
    let mut mesh = egui::Mesh::default();
    for segment in 0..=HUE_SEGMENTS {
        let t = segment as f32 / HUE_SEGMENTS as f32;
        let x = rect.left() + rect.width() * t;
        let color = hue_color(t * 360.0);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, rect.top()),
            uv: egui::epaint::WHITE_UV,
            color,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, rect.bottom()),
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    for segment in 0..HUE_SEGMENTS {
        let a = (segment * 2) as u32;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        mesh.indices.extend([a, c, b, b, c, d]);
    }
    ui.painter().add(Shape::mesh(mesh));
    ui.painter().line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, Color32::from_black_alpha(180)),
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, Color32::from_black_alpha(180)),
    );
}

fn draw_sv_square_mesh(ui: &Ui, rect: Rect, hue: f32) -> bool {
    let stride = SV_STEPS + 1;
    let Some(vertex_count) = stride.checked_mul(stride) else {
        return false;
    };
    let Some(index_count) = SV_STEPS
        .checked_mul(SV_STEPS)
        .and_then(|count| count.checked_mul(6))
    else {
        return false;
    };

    let mut mesh = egui::Mesh::default();
    if mesh.vertices.try_reserve_exact(vertex_count).is_err()
        || mesh.indices.try_reserve_exact(index_count).is_err()
    {
        return false;
    }

    for y in 0..=SV_STEPS {
        let value = 1.0 - y as f32 / SV_STEPS as f32;
        let py = rect.top() + rect.height() * (y as f32 / SV_STEPS as f32);
        for x in 0..=SV_STEPS {
            let saturation = x as f32 / SV_STEPS as f32;
            let px = rect.left() + rect.width() * saturation;
            let [r, g, b] = hsv_to_rgb(Hsv {
                h: hue,
                s: saturation,
                v: value,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(px, py),
                uv: egui::epaint::WHITE_UV,
                color: Color32::from_rgb(r, g, b),
            });
        }
    }
    for y in 0..SV_STEPS {
        for x in 0..SV_STEPS {
            let a = (y * stride + x) as u32;
            let b = a + 1;
            let c = a + stride as u32;
            let d = c + 1;
            mesh.indices.extend([a, b, c, b, d, c]);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    true
}

fn draw_sv_square(ui: &Ui, rect: Rect, hue: f32, cache_id: Id) {
    let context = ui.ctx();
    let hue_bits = hue.rem_euclid(360.0).to_bits();
    let mut cache = context.data(|data| data.get_temp::<SvTextureCache>(cache_id));
    let mut store_cache = false;

    let texture_id = if let Some(existing) = cache.as_mut() {
        if existing.hue_bits == hue_bits {
            Some(existing.texture.id())
        } else if let Some(image) = build_sv_image(hue) {
            existing.texture.set(image, TextureOptions::LINEAR);
            existing.hue_bits = hue_bits;
            store_cache = true;
            Some(existing.texture.id())
        } else {
            None
        }
    } else if let Some(image) = build_sv_image(hue) {
        let texture = context.load_texture("dzp-hsv-sv-field", image, TextureOptions::LINEAR);
        let texture_id = texture.id();
        cache = Some(SvTextureCache { hue_bits, texture });
        store_cache = true;
        Some(texture_id)
    } else {
        None
    };

    if store_cache && let Some(cache) = cache {
        context.data_mut(|data| data.insert_temp(cache_id, cache));
    }

    if let Some(texture_id) = texture_id {
        ui.painter().image(
            texture_id,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        // Allocation failure is contained: preserve the current field using
        // the original immediate-mode mesh path for this frame.
        draw_sv_square_mesh(ui, rect, hue);
    }

    ui.painter().line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, Color32::from_black_alpha(190)),
    );
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, Color32::from_black_alpha(190)),
    );
    ui.painter().line_segment(
        [rect.right_bottom(), rect.left_bottom()],
        Stroke::new(1.0, Color32::from_black_alpha(190)),
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.left_top()],
        Stroke::new(1.0, Color32::from_black_alpha(190)),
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

/// Draws a hue strip and a square HSV saturation/value field; returns whether RGBA changed.
pub fn show(ui: &mut Ui, rgba: &mut [u8; 4], previous: [u8; 4]) -> bool {
    let original = *rgba;
    let rgb = [rgba[0], rgba[1], rgba[2]];
    let state_id = ui.id().with("hsv-square-picker-state");
    let stored = ui.ctx().data(|data| data.get_temp::<PickerState>(state_id));
    let mut hsv = restore_picker_hsv(stored, rgb);
    let mut selected_swatch = None;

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

    ui.add_space(8.0);
    ui.label("Quick colors");
    ui.horizontal_wrapped(|ui| {
        for (name, swatch) in QUICK_SWATCHES {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
            let center = rect.center();
            let selected = [rgba[0], rgba[1], rgba[2]] == swatch;
            ui.painter().circle_filled(center, 16.0, Color32::BLACK);
            ui.painter().circle_filled(
                center,
                13.0,
                Color32::from_rgb(swatch[0], swatch[1], swatch[2]),
            );
            ui.painter()
                .circle_stroke(center, 13.0, Stroke::new(1.0, Color32::WHITE));
            if selected {
                ui.painter().circle_stroke(
                    center,
                    19.0,
                    Stroke::new(2.0, Color32::from_rgb(92, 161, 255)),
                );
            }
            if response.on_hover_text(name).clicked() {
                selected_swatch = Some(swatch);
            }
        }
    });
    if let Some(swatch) = selected_swatch {
        apply_quick_swatch(rgba, swatch);
        hsv = rgb_to_hsv(swatch);
    }

    ui.add_space(8.0);
    let side = picker_side(ui.available_width());
    let hue_height = 36.0;
    let gap = 10.0;
    let total_height = hue_height + gap + side;
    let (picker_rect, response) =
        ui.allocate_exact_size(Vec2::new(side, total_height), Sense::click_and_drag());
    let hue_rect = Rect::from_min_size(picker_rect.min, Vec2::new(side, hue_height));
    let square_rect = Rect::from_min_max(
        Pos2::new(picker_rect.left(), picker_rect.top() + hue_height + gap),
        picker_rect.right_bottom(),
    );

    draw_hue_strip(ui, hue_rect);
    let sv_texture_id = ui.id().with("hsv-square-picker-texture");
    draw_sv_square(ui, square_rect, hsv.h, sv_texture_id);

    let drag_region_id = ui.id().with("hsv-square-picker-drag-region");
    let active_region = ui.ctx().data(|data| data.get_temp::<u8>(drag_region_id));

    let region_for_pointer = |pointer: Pos2| {
        if hue_rect.expand(4.0).contains(pointer) {
            Some(1_u8)
        } else if square_rect.expand(4.0).contains(pointer) {
            Some(2_u8)
        } else {
            None
        }
    };
    let apply_pointer = |pointer: Pos2, region: u8, hsv: &mut Hsv| {
        if region == 1 {
            hsv.h = hue_from_pointer(hue_rect, pointer);
        } else {
            (hsv.s, hsv.v) = sv_from_pointer(square_rect, pointer);
        }
    };

    if response.drag_started() {
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            if let Some(region) = region_for_pointer(pointer) {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(drag_region_id, region));
                apply_pointer(pointer, region, &mut hsv);
            }
        }
    } else if response.clicked() {
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            if let Some(region) = region_for_pointer(pointer) {
                apply_pointer(pointer, region, &mut hsv);
            }
        }
    }

    if response.dragged() {
        if let (Some(pointer), Some(region)) = (
            ui.input(|input| input.pointer.interact_pos()),
            active_region,
        ) {
            apply_pointer(pointer, region, &mut hsv);
        }
    }
    if response.drag_stopped() || !ui.input(|input| input.pointer.primary_down()) {
        ui.ctx().data_mut(|data| data.remove::<u8>(drag_region_id));
    }

    draw_handle(
        ui,
        hue_handle_position(hue_rect, hsv.h),
        9.0,
        active_region == Some(1) && response.dragged(),
    );
    draw_handle(
        ui,
        sv_handle_position(square_rect, hsv.s, hsv.v),
        10.0,
        active_region == Some(2) && response.dragged(),
    );

    ui.add_space(8.0);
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
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            state_id,
            PickerState {
                hsv,
                rgb: [r, g, b],
            },
        );
    });
    *rgba != original
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_field_never_exceeds_a_narrow_phone_drawer() {
        for available in [96.0, 120.0, 148.0, 180.0, 228.0, 360.0, 720.0] {
            let side = picker_side(available);
            assert!(side.is_finite());
            assert!(side > 0.0);
            assert!(side <= available);
        }
    }

    #[test]
    fn quick_palette_contains_unique_named_colors() {
        assert_eq!(QUICK_SWATCHES.len(), 16);
        for (index, (name, rgb)) in QUICK_SWATCHES.iter().enumerate() {
            assert!(!name.is_empty());
            assert!(
                !QUICK_SWATCHES[..index]
                    .iter()
                    .any(|(_, previous)| previous == rgb),
                "duplicate quick color: {name}"
            );
        }
    }

    #[test]
    fn applying_quick_swatch_preserves_alpha() {
        let mut rgba = [12, 34, 56, 97];
        apply_quick_swatch(&mut rgba, [0, 0, 0]);
        assert_eq!(rgba, [0, 0, 0, 97]);
    }

    #[test]
    fn sv_texture_image_matches_hsv_square_corners() {
        let image = build_sv_image(120.0).unwrap();
        assert_eq!(image.size, [SV_STEPS + 1, SV_STEPS + 1]);
        assert_eq!(image.pixels[0], Color32::WHITE);
        assert_eq!(
            image.pixels[SV_STEPS],
            Color32::from_rgb(0, 255, 0),
            "saturation/value square top-right must be the selected hue"
        );
        assert_eq!(image.pixels[SV_STEPS * (SV_STEPS + 1)], Color32::BLACK);
        assert_eq!(image.pixels[image.pixels.len() - 1], Color32::BLACK);
    }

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
    fn square_corners_map_to_expected_hsv_values() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(210.0, 220.0));
        assert_eq!(sv_from_pointer(rect, rect.left_top()), (0.0, 1.0));
        assert_eq!(sv_from_pointer(rect, rect.right_top()), (1.0, 1.0));
        assert_eq!(sv_from_pointer(rect, rect.left_bottom()), (0.0, 0.0));
        assert_eq!(sv_from_pointer(rect, rect.right_bottom()), (1.0, 0.0));
    }

    #[test]
    fn square_pointer_coordinates_are_clamped_when_dragged_outside() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(210.0, 220.0));
        assert_eq!(sv_from_pointer(rect, Pos2::new(-100.0, 400.0)), (0.0, 0.0));
        assert_eq!(sv_from_pointer(rect, Pos2::new(400.0, -100.0)), (1.0, 1.0));
    }

    #[test]
    fn hue_strip_maps_both_ends_and_clamps() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(210.0, 44.0));
        assert_eq!(
            hue_from_pointer(rect, Pos2::new(rect.left(), rect.center().y)),
            0.0
        );
        assert_eq!(
            hue_from_pointer(rect, Pos2::new(rect.right(), rect.center().y)),
            360.0
        );
        assert_eq!(hue_from_pointer(rect, Pos2::new(-100.0, 20.0)), 0.0);
        assert_eq!(hue_from_pointer(rect, Pos2::new(400.0, 20.0)), 360.0);
    }

    #[test]
    fn hsv_selection_survives_black_and_gray_values() {
        let black = Hsv {
            h: 217.0,
            s: 0.85,
            v: 0.0,
        };
        let black_rgb = hsv_to_rgb(black);
        assert_eq!(
            restore_picker_hsv(
                Some(PickerState {
                    hsv: black,
                    rgb: black_rgb
                }),
                black_rgb
            ),
            black
        );

        let gray = Hsv {
            h: 217.0,
            s: 0.0,
            v: 0.5,
        };
        let gray_rgb = hsv_to_rgb(gray);
        assert_eq!(
            restore_picker_hsv(
                Some(PickerState {
                    hsv: gray,
                    rgb: gray_rgb
                }),
                gray_rgb
            ),
            gray
        );

        // An external color change invalidates the cached HSV state.
        assert_eq!(
            restore_picker_hsv(None, [0, 255, 0]),
            rgb_to_hsv([0, 255, 0])
        );
    }

    #[test]
    fn hue_handle_stays_at_both_strip_endpoints() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(210.0, 44.0));
        assert_eq!(hue_handle_position(rect, 0.0).x, rect.left());
        assert_eq!(hue_handle_position(rect, 360.0).x, rect.right());
    }
}
