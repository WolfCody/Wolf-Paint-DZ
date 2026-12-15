//! Route raw finger/stylus starts against actual workspace and overlay geometry.

#[cfg(target_os = "android")]
use eframe::egui;
use egui::{Context, Pos2, Response};

/// Toolbars occupy space outside the CentralPanel. Floating tools and dialogs
/// take higher egui layers; their own geometry is also checked by the Android
/// router. The CentralPanel contains only the canvas and passive decorations.
///
/// Do not look for a rectangle unequal to `canvas.rect` in last-pass widget
/// rectangles: egui records the clipped interaction rectangle, not the layout
/// rectangle. The canvas itself would be mistaken for another control.
pub(crate) fn canvas_accepts_contact(ctx: &Context, canvas: &Response, position: Pos2) -> bool {
    canvas.interact_rect.contains(position)
        && ctx
            .layer_id_at(position)
            .is_none_or(|layer| layer == canvas.layer_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Area, Id, Order, RawInput, Rect, Sense, Vec2, pos2, vec2};

    fn layout(ctx: &Context, with_overlay: bool) -> Response {
        let mut response = None;
        for _ in 0..3 {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360.0, 800.0))),
                    ..RawInput::default()
                },
                |ui| {
                    if with_overlay {
                        Area::new(Id::unique("side-controls"))
                            .order(Order::Foreground)
                            .fixed_pos(pos2(38.0, 140.0))
                            .show(ui.ctx(), |ui| {
                                ui.allocate_response(vec2(70.0, 100.0), Sense::click());
                            });
                    }
                    ui.set_clip_rect(Rect::from_min_max(pos2(14.0, 80.0), pos2(340.0, 600.0)));
                    response = Some(
                        ui.allocate_response(Vec2::new(360.0, 750.0), Sense::click_and_drag()),
                    );
                },
            );
            // Headless harness: there is no renderer to apply the atlas deltas.
            output.textures_delta.clear();
        }
        response.unwrap()
    }

    #[test]
    fn clipped_canvas_does_not_block_itself_as_a_phantom_widget() {
        let ctx = Context::default();
        let canvas = layout(&ctx, false);
        let point = pos2(170.0, 330.0);
        assert_ne!(canvas.rect, canvas.interact_rect);
        assert!(
            ctx.interactive_rects_last_pass()
                .into_iter()
                .any(|rect| { rect != canvas.rect && rect.contains(point) }),
            "the previous rule would misclassify this clipped canvas"
        );
        assert!(canvas_accepts_contact(&ctx, &canvas, point));
        assert!(!canvas_accepts_contact(&ctx, &canvas, pos2(170.0, 55.0)));
        assert!(!canvas_accepts_contact(&ctx, &canvas, pos2(170.0, 630.0)));
    }

    #[test]
    fn floating_controls_keep_ownership_without_blocking_the_rest_of_the_canvas() {
        let ctx = Context::default();
        let canvas = layout(&ctx, true);
        let inside_tool = pos2(60.0, 175.0);
        let outside_tool = pos2(160.0, 175.0);
        assert_ne!(ctx.layer_id_at(inside_tool), Some(canvas.layer_id));
        assert!(!canvas_accepts_contact(&ctx, &canvas, inside_tool));
        assert!(canvas_accepts_contact(&ctx, &canvas, outside_tool));
    }
}
