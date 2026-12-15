//! Touch-first editor primitives shared by the Android egui shell.
use eframe::egui::{self, Context, FontId, LayerId, Pos2, TextStyle};

/// Adaptive egui style measured in logical points (dp-like on Android).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TouchStyle {
    pub(crate) phone: bool,
}

impl TouchStyle {
    pub(crate) fn for_width(screen_width: f32) -> Self {
        Self {
            phone: screen_width < 600.0,
        }
    }

    pub(crate) fn apply(self, ctx: &Context) {
        let target = if self.phone { 48.0 } else { 44.0 };
        let body_size = if self.phone { 16.0 } else { 15.0 };
        ctx.global_style_mut(|style| {
            style.spacing.interact_size = egui::Vec2::splat(target);
            style.spacing.button_padding = if self.phone {
                egui::vec2(12.0, 8.0)
            } else {
                egui::vec2(10.0, 6.0)
            };
            style.spacing.item_spacing = if self.phone {
                egui::vec2(10.0, 9.0)
            } else {
                egui::vec2(8.0, 7.0)
            };
            style.spacing.slider_width = if self.phone { 150.0 } else { 130.0 };
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(body_size));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::proportional(body_size));
            style
                .text_styles
                .insert(TextStyle::Small, FontId::proportional(body_size - 2.0));
        });
    }
}

pub(crate) fn apply_touch_style(ctx: &Context, screen_width: f32) {
    TouchStyle::for_width(screen_width).apply(ctx);
}

/// Tracks which surface owned the initial pointer-down. Ownership is retained
/// until Up/Cancel, so dragging off a button can never become a canvas stroke.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PointerOwner {
    #[default]
    Idle,
    Canvas,
    Ui,
}

#[derive(Debug, Default)]
pub(crate) struct CanvasInputGate {
    owner: PointerOwner,
}

impl CanvasInputGate {
    pub(crate) fn begin(&mut self, started_on_canvas: bool) -> bool {
        self.owner = if started_on_canvas {
            PointerOwner::Canvas
        } else {
            PointerOwner::Ui
        };
        started_on_canvas
    }

    pub(crate) fn owns_canvas(&self) -> bool {
        self.owner == PointerOwner::Canvas
    }

    pub(crate) fn owns_ui(&self) -> bool {
        self.owner == PointerOwner::Ui
    }

    pub(crate) fn finish(&mut self) {
        self.owner = PointerOwner::Idle;
    }
}

/// Detects a higher egui layer at the original contact position. The two
/// Context flags are included as a conservative fallback for popup/widget
/// interaction; the canvas's own layer is explicitly exempted.
pub(crate) fn started_over_widget(
    ctx: &Context,
    position: Pos2,
    canvas_layer: LayerId,
    canvas_rect: egui::Rect,
) -> bool {
    let widget_hit = ctx
        .interactive_rects_last_pass()
        .into_iter()
        .any(|rect| rect != canvas_rect && rect.contains(position));

    // egui 0.38 exposes these as egui_wants_pointer_input/is_pointer_over_egui;
    // they are the current equivalents of wants_pointer_input/is_pointer_over_area.
    let egui_claims_pointer = ctx.egui_wants_pointer_input() || ctx.is_pointer_over_egui();

    match ctx.layer_id_at(position) {
        Some(layer) if layer != canvas_layer => true,
        // Controls can share the CentralPanel layer with the canvas, so their
        // hit rectangles must be checked even when layer_id_at returns canvas_layer.
        Some(_) => widget_hit,
        None => widget_hit || egui_claims_pointer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_tablet_breakpoint_is_exactly_600_logical_points() {
        assert!(TouchStyle::for_width(599.9).phone);
        assert!(!TouchStyle::for_width(600.0).phone);
        assert!(!TouchStyle::for_width(1024.0).phone);
    }

    #[test]
    fn touch_style_sets_phone_and_tablet_targets() {
        let ctx = Context::default();

        TouchStyle::for_width(599.0).apply(&ctx);
        assert_eq!(
            ctx.global_style().spacing.interact_size,
            egui::Vec2::splat(48.0)
        );

        TouchStyle::for_width(600.0).apply(&ctx);
        assert_eq!(
            ctx.global_style().spacing.interact_size,
            egui::Vec2::splat(44.0)
        );
    }

    #[test]
    fn pointer_owner_is_latched_until_release() {
        let mut gate = CanvasInputGate::default();
        assert!(!gate.begin(false));
        assert!(!gate.owns_canvas());
        assert!(gate.owns_ui());
        gate.finish();
        assert!(!gate.owns_ui());

        assert!(gate.begin(true));
        assert!(!gate.owns_ui());
        assert!(gate.owns_canvas());
        gate.finish();
        assert!(!gate.owns_canvas());
    }
}
