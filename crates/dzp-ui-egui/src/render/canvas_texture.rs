//! CPU frame composition cache and Glow texture presentation.

use super::*;
use std::sync::Arc;

use eframe::egui::{self, TextureHandle, TextureOptions};
use eframe::glow::{self, HasContext, PixelUnpackData};

#[derive(Default)]
pub(super) struct RenderState {
    pub(super) gl_texture: Option<glow::Texture>,
    pub(super) gl_texture_id: Option<egui::TextureId>,
    pub(super) gl_context: Option<Arc<glow::Context>>,
    pub(super) gl_texture_size: [u32; 2],
    pub(super) frame_render_ms: f32,
    pub(super) frame_copy_ms: f32,
}

impl DzpApp {
    fn update_canvas_texture(
        &mut self,
        ctx: &egui::Context,
        frame: &mut eframe::Frame,
        width: u32,
        height: u32,
    ) {
        let render_started = Instant::now();
        if let Err(error) = self.runtime.render_frame(width, height) {
            self.ui.last_error = Some(error.to_string());
            return;
        }
        self.render.frame_render_ms = render_started.elapsed().as_secs_f32() * 1000.0;
        let copy_started = Instant::now();

        // Android may destroy/recreate the EGL context while the Activity is
        // backgrounded or its surface is replaced. A glow texture name belongs
        // to one GL context only; never reuse it with a different context.
        let current_gl = frame.gl().cloned();
        let context_changed = match (&self.render.gl_context, &current_gl) {
            (Some(previous), Some(current)) => !Arc::ptr_eq(previous, current),
            (None, Some(_)) | (Some(_), None) => true,
            (None, None) => false,
        };
        if context_changed {
            self.render.gl_texture = None;
            self.render.gl_texture_id = None;
            self.render.gl_texture_size = [0, 0];
        }
        self.render.gl_context = current_gl.clone();

        let dirty = self.runtime.take_dirty_rect();
        let has_dirty = dirty.is_some();
        let pixels = self.runtime.frame_rgba();

        if let Some(gl) = current_gl {
            unsafe {
                if self.render.gl_texture.is_none() {
                    match gl.create_texture() {
                        Ok(texture) => {
                            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_MIN_FILTER,
                                glow::LINEAR as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_MAG_FILTER,
                                glow::LINEAR as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_WRAP_S,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                glow::TEXTURE_WRAP_T,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                            gl.tex_image_2d(
                                glow::TEXTURE_2D,
                                0,
                                glow::RGBA8 as i32,
                                width as i32,
                                height as i32,
                                0,
                                glow::RGBA,
                                glow::UNSIGNED_BYTE,
                                PixelUnpackData::Slice(None),
                            );
                            self.render.gl_texture_id = Some(frame.register_native_glow_texture(texture));
                            self.render.gl_texture = Some(texture);
                            self.render.gl_texture_size = [width, height];
                        }
                        Err(error) => {
                            self.ui.last_error =
                                Some(format!("OpenGL texture creation failed: {error}"));
                            return;
                        }
                    }
                } else if self.render.gl_texture_size != [width, height] {
                    gl.bind_texture(glow::TEXTURE_2D, self.render.gl_texture);
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        width as i32,
                        height as i32,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(None),
                    );
                    self.render.gl_texture_size = [width, height];
                }

                // A newly-created texture has undefined contents. Upload the
                // whole cached CPU frame after a context switch, even when no
                // document pixels changed while Android was paused.
                let upload_rect = if context_changed {
                    Some((0, 0, width, height))
                } else {
                    dirty.map(|rect| (rect.x, rect.y, rect.width, rect.height))
                };
                if let (Some(texture), Some((x, y, rect_width, rect_height))) =
                    (self.render.gl_texture, upload_rect)
                {
                    let x = x.min(width);
                    let y = y.min(height);
                    let rect_width = rect_width.min(width.saturating_sub(x));
                    let rect_height = rect_height.min(height.saturating_sub(y));
                    if rect_width > 0 && rect_height > 0 {
                        let offset = (y as usize * width as usize + x as usize) * 4;
                        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                        // GLES 3 row length lets us upload a sub-rectangle directly
                        // from the full CPU frame without allocating a packed staging buffer.
                        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, width as i32);
                        gl.tex_sub_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            x as i32,
                            y as i32,
                            rect_width as i32,
                            rect_height as i32,
                            glow::RGBA,
                            glow::UNSIGNED_BYTE,
                            PixelUnpackData::Slice(Some(&pixels[offset..])),
                        );
                        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                    }
                }
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.ui.last_error = None;
        } else if context_changed || has_dirty {
            // Host/headless fallback: egui owns the texture if no native GL context exists.
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], pixels);
            if let Some(texture) = self.ui.texture.as_mut() {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.ui.texture =
                    Some(ctx.load_texture("dzp-canvas-fallback", image, TextureOptions::LINEAR));
            }
        }
        self.render.frame_copy_ms = copy_started.elapsed().as_secs_f32() * 1000.0;
    }
}
