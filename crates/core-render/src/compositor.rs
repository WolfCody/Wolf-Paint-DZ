use core_model::raster_layer::LayerId;
use core_raster::TileStore;
use crate::viewport::Viewport;

/// Composites premultiplied sRGB layer pixels into a straight-alpha RGBA8 screen buffer.
pub fn composite(
    layers: &[(LayerId, &TileStore, bool, f32)],
    cw: u32,
    ch: u32,
    vp: &Viewport,
    out: &mut [u8],
) {
    let (sw, sh) = (vp.screen_w as usize, vp.screen_h as usize);
    assert_eq!(out.len(), sw * sh * 4);
    out.fill(0);

    // Rotation is constant for the entire frame. Computing sin/cos inside
    // Viewport::screen_to_canvas for every output pixel made this a hot-loop cost.
    let zoom = if vp.zoom.is_finite() && vp.zoom > 0.0 { vp.zoom } else { 1.0 };
    let (sin, cos) = (-vp.rotation_deg).to_radians().sin_cos();

    // Invisible and fully transparent layers do not need a pixel lookup at all.
    let visible_layers: Vec<(&TileStore, f32)> = layers
        .iter()
        .filter_map(|&(_, store, visible, opacity)| {
            let opacity = opacity.clamp(0.0, 1.0);
            (visible && opacity > 0.0).then_some((store, opacity))
        })
        .collect();

    if visible_layers.is_empty() {
        return;
    }

    for sy in 0..sh {
        let screen_y = sy as f32 + 0.5;
        let dy = (screen_y - vp.screen_h as f32 * 0.5 - vp.pan_y) / zoom;

        for sx in 0..sw {
            let screen_x = sx as f32 + 0.5;
            let dx = (screen_x - vp.screen_w as f32 * 0.5 - vp.pan_x) / zoom;
            let cx = dx * cos - dy * sin;
            let cy = dx * sin + dy * cos;
            let px = cx.floor() as i64;
            let py = cy.floor() as i64;
            if px < 0 || py < 0 || px >= cw as i64 || py >= ch as i64 {
                continue;
            }

            let (px, py) = (px as u32, py as u32);
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);

            for (store, layer_opacity) in &visible_layers {
                let p = store.pixel(px, py);
                let source_alpha = p[3] as f32 / 255.0 * *layer_opacity;
                if source_alpha <= 0.0 {
                    continue;
                }
                let inverse = 1.0 - source_alpha;

                // Stored RGB is already premultiplied, so layer opacity scales it once.
                r = p[0] as f32 / 255.0 * *layer_opacity + r * inverse;
                g = p[1] as f32 / 255.0 * *layer_opacity + g * inverse;
                b = p[2] as f32 / 255.0 * *layer_opacity + b * inverse;
                a = source_alpha + a * inverse;
            }

            let index = (sy * sw + sx) * 4;
            if a > 1e-6 {
                out[index] = (r / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[index + 1] = (g / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[index + 2] = (b / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[index + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_raster::TileStore;

    #[test]
    fn one_semitransparent_premultiplied_pixel_is_unpremultiplied_once() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];
        composite(&[(LayerId(1), &store, true, 1.0)], 1, 1, &viewport, &mut out);
        assert_eq!(out, [255, 0, 0, 128]);
    }

    #[test]
    fn layer_opacity_scales_premultiplied_rgb_and_alpha_together() {
        let mut store = TileStore::new();
        store.set_pixel(0, 0, [128, 0, 0, 128]);
        let viewport = Viewport::new(1, 1);
        let mut out = [0u8; 4];
        composite(&[(LayerId(1), &store, true, 0.5)], 1, 1, &viewport, &mut out);
        assert_eq!(out, [255, 0, 0, 64]);
    }

    #[test]
    fn optimized_transform_matches_the_viewport_reference_for_pan_zoom_and_rotation() {
        let mut bottom = TileStore::new();
        let mut top = TileStore::new();
        let mut hidden = TileStore::new();
        for y in (0..160).step_by(3) {
            for x in (0..192).step_by(4) {
                bottom.set_pixel(x, y, [90, 12, 4, 255]);
                if (x + y) % 5 == 0 {
                    top.set_pixel(x, y, [0, 0, 128, 128]);
                }
                hidden.set_pixel(x, y, [0, 255, 0, 255]);
            }
        }

        let layers = [
            (LayerId(1), &bottom, true, 1.0),
            (LayerId(2), &top, true, 0.65),
            (LayerId(3), &hidden, false, 1.0),
        ];

        for (zoom, rotation, pan_x, pan_y) in [
            (0.73, 31.0, 11.25, -8.5),
            (1.4, 0.0, -21.0, 15.0),
            (2.0, 271.0, 5.0, 9.0),
        ] {
            let mut viewport = Viewport::new(64, 48);
            viewport.zoom = zoom;
            viewport.rotation_deg = rotation;
            viewport.pan_x = pan_x;
            viewport.pan_y = pan_y;

            let mut actual = vec![0u8; 64 * 48 * 4];
            let mut expected = vec![0u8; 64 * 48 * 4];
            composite(&layers, 192, 160, &viewport, &mut actual);

            // Reference path deliberately calls the public transform for every pixel.
            for sy in 0..48usize {
                for sx in 0..64usize {
                    let (cx, cy) = viewport.screen_to_canvas(sx as f32 + 0.5, sy as f32 + 0.5);
                    let px = cx.floor() as i64;
                    let py = cy.floor() as i64;
                    if px < 0 || py < 0 || px >= 192 || py >= 160 {
                        continue;
                    }
                    let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    for &(_, store, visible, opacity) in &layers {
                        if !visible { continue; }
                        let p = store.pixel(px as u32, py as u32);
                        let layer_opacity = opacity.clamp(0.0, 1.0);
                        let source_alpha = p[3] as f32 / 255.0 * layer_opacity;
                        if source_alpha <= 0.0 { continue; }
                        let inverse = 1.0 - source_alpha;
                        r = p[0] as f32 / 255.0 * layer_opacity + r * inverse;
                        g = p[1] as f32 / 255.0 * layer_opacity + g * inverse;
                        b = p[2] as f32 / 255.0 * layer_opacity + b * inverse;
                        a = source_alpha + a * inverse;
                    }
                    let index = (sy * 64 + sx) * 4;
                    if a > 1e-6 {
                        expected[index] = (r / a * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 1] = (g / a * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 2] = (b / a * 255.0).round().clamp(0.0, 255.0) as u8;
                        expected[index + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            assert_eq!(actual, expected, "render mismatch for zoom={zoom}, rotation={rotation}");
        }
    }
}
