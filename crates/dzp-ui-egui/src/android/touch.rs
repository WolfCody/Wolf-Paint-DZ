//! Touch-first primitives for the Android egui editor.
use eframe::egui::{self, Context, FontId, LayerId, Pos2, TextStyle};

/// Applies logical-pixel targets. egui points are dp-like; never multiply by
/// pixels_per_point here (that conversion is only for native pixel coordinates).
pub(super) fn apply_style(ctx: &Context, width_points: f32) {
    let phone = width_points < 600.0;
    let target = if phone { 48.0 } else { 44.0 };
    let body = if phone { 16.0 } else { 15.0 };
    ctx.global_style_mut(|style| {
        style.spacing.interact_size = egui::Vec2::splat(target);
        style.spacing.button_padding = if phone {
            egui::vec2(12.0, 8.0)
        } else {
            egui::vec2(10.0, 6.0)
        };
        style.spacing.item_spacing = if phone {
            egui::vec2(10.0, 9.0)
        } else {
            egui::vec2(8.0, 7.0)
        };
        style.spacing.slider_width = if phone { 150.0 } else { 130.0 };
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(body));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(body));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(body - 2.0));
    });
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum PointerOwner {
    #[default]
    Idle,
    Canvas,
    Ui,
}

/// Latches the origin of a contact until Up/Cancel. A drag that starts on a
/// widget can therefore never become a canvas stroke after crossing its edge.
#[derive(Debug, Default)]
pub(super) struct CanvasInputGate {
    owner: PointerOwner,
}

impl CanvasInputGate {
    pub(super) fn begin(&mut self, canvas_owned: bool) -> bool {
        self.owner = if canvas_owned {
            PointerOwner::Canvas
        } else {
            PointerOwner::Ui
        };
        canvas_owned
    }

    pub(super) fn owns_canvas(&self) -> bool {
        self.owner == PointerOwner::Canvas
    }

    pub(super) fn owns_ui(&self) -> bool {
        self.owner == PointerOwner::Ui
    }

    pub(super) fn finish(&mut self) {
        self.owner = PointerOwner::Idle;
    }
}

pub(super) fn started_over_widget(
    ctx: &Context,
    pos: Pos2,
    canvas_layer: LayerId,
    canvas_rect: egui::Rect,
) -> bool {
    let top_layer_is_widget = ctx
        .layer_id_at(pos)
        .is_some_and(|layer| layer != canvas_layer);
    // Buttons in egui panels can share the background layer with the canvas.
    // Exclude the canvas's own drag response and test the remaining interactive
    // widget rectangles from the previous completed pass.
    let widget_hit = ctx
        .interactive_rects_last_pass()
        .into_iter()
        .any(|rect| rect != canvas_rect && rect.contains(pos));
    top_layer_is_widget
        || widget_hit
        || ((ctx.egui_wants_pointer_input() || ctx.is_pointer_over_egui()) && widget_hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_origin_is_latched_until_finish() {
        let mut gate = CanvasInputGate::default();
        assert!(!gate.begin(false));
        assert!(!gate.owns_canvas());
        assert!(gate.owns_ui());
        gate.finish();
        assert!(!gate.owns_ui());
        assert!(gate.begin(true));
        assert!(gate.owns_canvas());
        gate.finish();
        assert!(!gate.owns_canvas());
    }
}
