//! Color workspace with a palette, RGB and HSV controls, and a graphical hue ring.

use crate::ui::egui::{
    self, Color32, Id, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

const HUE_SEGMENTS: usize = 96;
const MAX_MIXES: usize = 24;
const PALETTE_HEADER: &str = "DZP_PALETTE_V1";

fn decode_palette(text: &str) -> Vec<[u8; 4]> {
    let mut lines = text.lines();
    if lines.next() != Some(PALETTE_HEADER) {
        return Vec::new();
    }
    let mut palette = Vec::new();
    for line in lines.take(MAX_MIXES) {
        if line.len() != 8 || !line.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Vec::new();
        }
        let Ok(value) = u32::from_str_radix(line, 16) else {
            return Vec::new();
        };
        let color = value.to_be_bytes();
        if !palette.contains(&color) {
            palette.push(color);
        }
    }
    palette
}

fn encode_palette(palette: &[[u8; 4]]) -> String {
    let mut text = format!("{PALETTE_HEADER}\n");
    for color in palette.iter().take(MAX_MIXES) {
        use std::fmt::Write as _;
        let _ = writeln!(text, "{:08X}", u32::from_be_bytes(*color));
    }
    text
}

pub fn load_palette(path: &std::path::Path) -> Vec<[u8; 4]> {
    if !std::fs::metadata(path).is_ok_and(|metadata| metadata.len() <= 512) {
        return Vec::new();
    }
    std::fs::read_to_string(path).map_or_else(|_| Vec::new(), |text| decode_palette(&text))
}

pub fn save_palette(path: &std::path::Path, palette: &[[u8; 4]]) -> std::io::Result<()> {
    use std::io::Write as _;
    let temporary = path.with_extension("tmp");
    let result = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(encode_palette(palette).as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}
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
    let delta = pointer - rect.center();
    (delta.y.atan2(delta.x).to_degrees() + 90.0).rem_euclid(360.0)
}

fn ring_position(rect: Rect, hue: f32, radius: f32) -> Pos2 {
    let angle = (hue - 90.0).to_radians();
    rect.center() + Vec2::new(angle.cos(), angle.sin()) * radius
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

fn draw_hue_ring(ui: &Ui, rect: Rect, inner: f32, outer: f32) {
    let mut mesh = egui::Mesh::default();
    for segment in 0..=HUE_SEGMENTS {
        let hue = segment as f32 / HUE_SEGMENTS as f32 * 360.0;
        let color = hue_color(hue);
        for radius in [inner, outer] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: ring_position(rect, hue, radius),
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
    }
    for segment in 0..HUE_SEGMENTS {
        let a = (segment * 2) as u32;
        mesh.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
    }
    ui.painter().add(Shape::mesh(mesh));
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ColorView {
    Palette,
    Rgb,
    #[default]
    Hsv,
}

fn swatch_button(ui: &mut Ui, color: [u8; 4], selected: bool, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let cell = rect.shrink(3.0);
    let half = cell.size() * 0.5;
    ui.painter().rect_filled(cell, 4.0, Color32::from_gray(190));
    for (x, y) in [(0.0, 0.0), (1.0, 1.0)] {
        ui.painter().rect_filled(
            Rect::from_min_size(cell.min + Vec2::new(x * half.x, y * half.y), half),
            0.0,
            Color32::from_gray(100),
        );
    }
    ui.painter().rect_filled(
        cell,
        4.0,
        Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]),
    );
    ui.painter().rect_stroke(
        cell,
        4.0,
        Stroke::new(
            if selected { 2.0 } else { 1.0 },
            if selected {
                ui.visuals().selection.stroke.color
            } else {
                Color32::from_white_alpha(70)
            },
        ),
        egui::StrokeKind::Inside,
    );
    response
}

fn show_wheel(ui: &mut Ui, hsv: &mut Hsv) {
    let side = picker_side(ui.available_width()).min(254.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
    let outer = side * 0.48;
    let inner = outer * 0.73;
    let square = Rect::from_center_size(rect.center(), Vec2::splat(inner * 1.32));
    let region_at = |point: Pos2| {
        if square.contains(point) {
            Some(2u8)
        } else {
            let radius = point.distance(rect.center());
            (radius >= inner && radius <= outer + 4.0).then_some(1u8)
        }
    };
    let drag_id = ui.scope_id().with("wheel-drag");
    let mut region = ui.ctx().data(|data| data.get_temp::<u8>(drag_id));
    if response.drag_started() {
        region = ui
            .input(|input| input.pointer.press_origin())
            .and_then(region_at);
        if let Some(region) = region {
            ui.ctx().data_mut(|data| data.insert_temp(drag_id, region));
        }
    }
    let pointer = response.interact_pointer_pos();
    if let Some(point) = pointer {
        let region = if response.clicked() {
            region_at(point)
        } else if response.dragged() || response.drag_started() {
            region
        } else {
            None
        };
        match region {
            Some(1) => hsv.h = hue_from_pointer(rect, point),
            Some(2) => (hsv.s, hsv.v) = sv_from_pointer(square, point),
            _ => {}
        }
    }
    if response.drag_stopped() || !ui.input(|input| input.pointer.primary_down()) {
        ui.ctx().data_mut(|data| data.remove::<u8>(drag_id));
    }
    draw_hue_ring(ui, rect, inner, outer);
    draw_sv_square(ui, square, hsv.h, ui.scope_id().with("wheel-sv-texture"));
    draw_handle(
        ui,
        ring_position(rect, hsv.h, (inner + outer) * 0.5),
        7.0,
        region == Some(1) && response.dragged(),
    );
    draw_handle(
        ui,
        sv_handle_position(square, hsv.s, hsv.v),
        7.0,
        region == Some(2) && response.dragged(),
    );
}

/// Three views share one color and one alpha value. The personal palette remains
/// is supplied by the editor and saved independently of the document.
pub fn show(
    ui: &mut Ui,
    rgba: &mut [u8; 4],
    previous: [u8; 4],
    palette: &mut Vec<[u8; 4]>,
) -> bool {
    let original = *rgba;
    let rgb = [rgba[0], rgba[1], rgba[2]];
    let state_id = ui.scope_id().with("hsv-picker-state-v2");
    let view_id = ui.scope_id().with("color-view");
    let stored = ui.ctx().data(|data| data.get_temp::<PickerState>(state_id));
    let mut hsv = restore_picker_hsv(stored, rgb);
    let mut view = ui
        .ctx()
        .data(|data| data.get_temp::<ColorView>(view_id))
        .unwrap_or_default();
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
    ui.spacing_mut().interact_size.y = 40.0;
    ui.spacing_mut().button_padding.x = 4.0;

    ui.horizontal(|ui| {
        swatch_button(ui, *rgba, true, 40.0).on_hover_text("Current color");
        if swatch_button(ui, previous, false, 40.0)
            .on_hover_text("Restore previous color")
            .clicked()
        {
            *rgba = previous;
            hsv = rgb_to_hsv([rgba[0], rgba[1], rgba[2]]);
        }
        ui.add(
            egui::Label::new(format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])).truncate(),
        );
    });
    ui.horizontal(|ui| {
        let width = ((ui.available_width() - 8.0) / 3.0).max(1.0);
        for (mode, label) in [
            (ColorView::Palette, "Palette"),
            (ColorView::Rgb, "RGB"),
            (ColorView::Hsv, "HSB"),
        ] {
            if ui
                .add_sized([width, 40.0], egui::Button::selectable(view == mode, label))
                .clicked()
            {
                view = mode;
            }
        }
    });
    ui.ctx().data_mut(|data| data.insert_temp(view_id, view));

    if view == ColorView::Palette {
        ui.horizontal_wrapped(|ui| {
            for (name, swatch) in QUICK_SWATCHES {
                if swatch_button(
                    ui,
                    [swatch[0], swatch[1], swatch[2], 255],
                    rgba[..3] == swatch,
                    40.0,
                )
                .on_hover_text(name)
                .clicked()
                {
                    apply_quick_swatch(rgba, swatch);
                    hsv = rgb_to_hsv(swatch);
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Mixes");
            if ui
                .add_enabled(
                    !palette.contains(rgba) && palette.len() < MAX_MIXES,
                    egui::Button::new("+"),
                )
                .on_hover_text("Save current color to your palette")
                .clicked()
            {
                palette.push(*rgba);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for &swatch in palette.iter() {
                if swatch_button(ui, swatch, *rgba == swatch, 40.0).clicked() {
                    *rgba = swatch;
                    hsv = rgb_to_hsv([rgba[0], rgba[1], rgba[2]]);
                }
            }
        });
        if ui
            .add_enabled(
                palette.contains(rgba),
                egui::Button::new("Remove selected mix"),
            )
            .clicked()
        {
            palette.retain(|swatch| swatch != rgba);
        }
    } else {
        let before = hsv;
        ui.vertical_centered(|ui| show_wheel(ui, &mut hsv));
        if hsv != before {
            rgba[..3].copy_from_slice(&hsv_to_rgb(hsv));
        }
        if view == ColorView::Rgb {
            let mut values = [rgba[0], rgba[1], rgba[2]];
            let mut edited = false;
            for (value, channel) in values.iter_mut().zip(["R", "G", "B"]) {
                ui.horizontal(|ui| {
                    ui.label(channel);
                    ui.spacing_mut().slider_width = (ui.available_width() - 47.0).max(20.0);
                    edited |= ui.add(egui::Slider::new(value, 0..=255)).changed();
                });
            }
            if edited {
                hsv = rgb_to_hsv(values);
                rgba[..3].copy_from_slice(&values);
            }
        } else {
            let before = hsv;
            for (value, label, max) in [
                (&mut hsv.h, "H", 360.0),
                (&mut hsv.s, "S", 1.0),
                (&mut hsv.v, "B", 1.0),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.spacing_mut().slider_width = (ui.available_width() - 55.0).max(20.0);
                    if max == 1.0 {
                        ui.add(
                            egui::Slider::new(value, 0.0..=max)
                                .custom_formatter(|value, _| format!("{:.0}%", value * 100.0))
                                .custom_parser(|text| {
                                    text.trim_end_matches('%')
                                        .trim()
                                        .parse::<f64>()
                                        .ok()
                                        .map(|n| n / 100.0)
                                }),
                        );
                    } else {
                        ui.add(egui::Slider::new(value, 0.0..=max).suffix("°"));
                    }
                });
            }
            if hsv != before {
                rgba[..3].copy_from_slice(&hsv_to_rgb(hsv));
            }
        }
    }

    let mut alpha = rgba[3] as f32 / 255.0;
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Alpha");
        ui.spacing_mut().slider_width = (ui.available_width() - 55.0).max(20.0);
        ui.add(
            egui::Slider::new(&mut alpha, 0.0..=1.0)
                .custom_formatter(|value, _| format!("{:.0}%", value * 100.0))
                .custom_parser(|text| {
                    text.trim_end_matches('%')
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|n| n / 100.0)
                }),
        );
    });
    rgba[3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b, _] = *rgba;
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            state_id,
            PickerState {
                hsv,
                rgb: [r, g, b],
            },
        )
    });
    *rgba != original
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_round_trip_keeps_alpha_and_bounds() {
        let colors = vec![[5, 7, 8, 255], [0, 255, 17, 63]];
        assert_eq!(decode_palette(&encode_palette(&colors)), colors);
        assert!(decode_palette("DZP_PALETTE_V1\ninvalid").is_empty());
        let huge: Vec<_> = (0..80).map(|n| [n, 0, 0, 255]).collect();
        assert_eq!(decode_palette(&encode_palette(&huge)), huge[..MAX_MIXES]);
    }

    #[test]
    fn color_panel_idle_does_not_change_exact_rgba() {
        let ctx = egui::Context::default();
        let mut rgba = [17, 25, 129, 117];
        let mut palette = Vec::new();
        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(270.0, 600.0))),
                    ..Default::default()
                },
                |ui| {
                    assert!(!show(ui, &mut rgba, [0; 4], &mut palette));
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(rgba, [17, 25, 129, 117]);
    }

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
        assert_eq!(image.resolution(), [SV_STEPS + 1, SV_STEPS + 1]);
        assert_eq!(image.pixels()[0], Color32::WHITE);
        assert_eq!(
            image.pixels()[SV_STEPS],
            Color32::from_rgb(0, 255, 0),
            "saturation/value square top-right must be the selected hue"
        );
        assert_eq!(image.pixels()[SV_STEPS * (SV_STEPS + 1)], Color32::BLACK);
        assert_eq!(image.pixels()[image.pixels().len() - 1], Color32::BLACK);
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
    fn hue_ring_maps_cardinals_and_round_trips() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0));
        for hue in [0.0, 90.0, 180.0, 270.0, 359.0] {
            let point = ring_position(rect, hue, 45.0);
            assert!((hue_from_pointer(rect, point) - hue).abs() < 0.01);
        }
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
    fn hue_handle_stays_on_ring() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(180.0));
        for hue in [0.0, 120.0, 240.0, 360.0] {
            assert!((ring_position(rect, hue, 80.0).distance(rect.center()) - 80.0).abs() < 0.01);
        }
    }
}
