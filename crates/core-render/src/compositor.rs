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

    for sy in 0..sh {
        for sx in 0..sw {
            let (cx, cy) = vp.screen_to_canvas(sx as f32 + 0.5, sy as f32 + 0.5);
            let px = cx.floor() as i64;
            let py = cy.floor() as i64;
            if px < 0 || py < 0 || px >= cw as i64 || py >= ch as i64 {
                continue;
            }
            let (px, py) = (px as u32, py as u32);
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);

            for &(_, store, visible, opacity) in layers {
                if !visible { continue; }
                let p = store.pixel(px, py);
                let layer_opacity = opacity.clamp(0.0, 1.0);
                let source_alpha = p[3] as f32 / 255.0 * layer_opacity;
                if source_alpha <= 0.0 { continue; }
                let inverse = 1.0 - source_alpha;

                // Stored RGB is already premultiplied, so layer opacity scales it once.
                r = p[0] as f32 / 255.0 * layer_opacity + r * inverse;
                g = p[1] as f32 / 255.0 * layer_opacity + g * inverse;
                b = p[2] as f32 / 255.0 * layer_opacity + b * inverse;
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
}
