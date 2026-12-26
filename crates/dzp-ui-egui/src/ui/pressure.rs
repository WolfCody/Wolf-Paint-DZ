use super::egui::{self, Sense, Stroke, Ui, pos2, vec2};
use core_brush::PressureCurve;

fn adjust(curve: &mut PressureCurve, anchor: usize, level: f32) {
    if !level.is_finite() {
        return;
    }
    match anchor {
        0 => curve.low = level.clamp(0.0, curve.mid),
        1 => curve.mid = level.clamp(curve.low, curve.high),
        2 => curve.high = level.clamp(curve.mid, 1.0),
        _ => {}
    }
}

pub fn show(ui: &mut Ui, curve: &mut PressureCurve) -> bool {
    let before = *curve;
    let width = ui.available_width();
    if width >= 136.0 {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 132.0), Sense::hover());
        let graph = rect.shrink(22.0);
        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);
        let grid = Stroke::new(1.0, ui.visuals().widgets.inactive.bg_fill);
        let accent = ui.visuals().selection.stroke.color;
        let point = |x: f32, y: f32| {
            pos2(
                graph.left() + graph.width() * x,
                graph.bottom() - graph.height() * y,
            )
        };
        for i in 0..=4 {
            let t = i as f32 * 0.25;
            painter.line_segment([point(0.0, t), point(1.0, t)], grid);
            painter.line_segment([point(t, 0.0), point(t, 1.0)], grid);
        }
        for i in 0..3 {
            let x = i as f32 * 0.5;
            let center = point(x, curve.apply(x));
            let hit = egui::Rect::from_center_size(center, vec2(44.0, 44.0));
            let id = ui.scope_id().with(("pressure", i));
            let response = ui.interact(hit, id, Sense::drag());
            if response.dragged()
                && let Some(pos) = response.interact_pointer_pos()
            {
                adjust(curve, i, (graph.bottom() - pos.y) / graph.height());
            }
        }
        let anchors = [
            point(0.0, curve.low),
            point(0.5, curve.mid),
            point(1.0, curve.high),
        ];
        painter.add(egui::Shape::line(
            anchors.to_vec(),
            Stroke::new(2.0, accent),
        ));
        for center in anchors {
            painter.circle_filled(center, 7.0, accent);
            painter.circle_filled(center, 3.0, ui.visuals().text_color());
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (name, mid) in [("Soft", 0.72), ("Linear", 0.5), ("Firm", 0.28)] {
            if ui.button(name).clicked() {
                *curve = PressureCurve {
                    low: 0.0,
                    mid,
                    high: 1.0,
                };
            }
        }
        if ui.button("Constant").clicked() {
            *curve = PressureCurve {
                low: 1.0,
                mid: 1.0,
                high: 1.0,
            };
        }
    });
    before != *curve
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_preserves_anchor_order_and_bounds() {
        let mut curve = PressureCurve::default();
        for i in 0..3 {
            for y in [2.0, -0.5, 0.42, f32::NAN] {
                adjust(&mut curve, i, y);
                assert!(curve.is_valid());
            }
        }
    }
}
