//! Touch selection for the thumbnail and text only. Keep the eye, reorder grip,
//! and menu independent and leave the scroll area's drag sense intact.
use super::egui::{self, Pos2, Rect, Ui};

#[derive(Clone, Copy, Default)]
struct Press {
    origin: Pos2,
    top: f32,
    start: f64,
}

pub(crate) fn target(ui: &mut Ui, layer: u64, width: f32) -> (Rect, bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 52.), egui::Sense::hover());
    let id = ui.make_persistent_id(("layer-pick", layer));
    let response = ui.interact(rect, id, egui::Sense::click());
    let key = id.with("press");
    let mut press = ui.data_mut(|d| d.remove_temp::<Press>(key));
    let mut tapped = false;
    let visible = rect.intersect(ui.clip_rect());
    let eligible = ui.is_enabled() && !egui::Popup::is_any_open(ui.ctx());
    ui.input(|input| {
        if !eligible || !input.focused || input.multi_touch().is_some() {
            press = None;
            return;
        }
        let pointer = &input.pointer;
        if pointer.primary_pressed() {
            press = pointer
                .press_origin()
                .filter(|p| visible.contains(*p) && response.is_pointer_button_down_on())
                .map(|origin| Press {
                    origin,
                    top: rect.top(),
                    start: input.time,
                });
        }
        if let (Some(p), Some(pos)) = (press, pointer.interact_pos()) {
            // A scrolled row can move under a stationary finger. Cancel in that
            // case even if the pointer ends up back over its starting position.
            let delta = pos - p.origin;
            if !visible.contains(pos)
                || delta.x.abs() > 15.
                || delta.y.abs() > 10.
                || (rect.top() - p.top).abs() > 3.
                || input.time - p.start > 0.8
            {
                press = None;
            } else if pointer.primary_released() {
                tapped = true;
            }
        }
        if !pointer.primary_down() {
            press = None;
        }
    });
    if let Some(p) = press {
        ui.data_mut(|d| d.insert_temp(key, p));
    }
    (rect, eligible && (response.clicked() || tapped))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gesture(points: &[(f32, f32)]) -> bool {
        let ctx = egui::Context::default();
        let mut center = Pos2::ZERO;
        let mut chosen = false;
        for frame in 0..points.len() + 2 {
            let mut events = vec![];
            if frame >= 2 {
                let (x, y) = points[frame - 2];
                let pos = center + egui::vec2(x, y);
                events.push(egui::Event::PointerMoved(pos));
                if frame == 2 || frame == points.len() + 1 {
                    events.push(egui::Event::PointerButton {
                        pos,
                        pressed: frame == 2,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    });
                }
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    focused: true,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360., 720.))),
                    ..Default::default()
                },
                |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(180.)
                        .show(ui, |ui| {
                            let (rect, hit) = target(ui, 2, 170.);
                            center = rect.center();
                            chosen |= hit;
                            ui.add_space(400.);
                        });
                },
            );
            output.textures_delta.clear();
        }
        chosen
    }

    #[test]
    fn tap_handles_finger_jitter_but_rejects_swipes() {
        assert!(gesture(&[(0., 0.), (0., 0.)]));
        assert!(gesture(&[(0., 0.), (8., 1.), (9., 2.)]));
        assert!(!gesture(&[(0., 0.), (0., 20.), (0., 22.)]));
        assert!(!gesture(&[(0., 0.), (26., 0.), (0., 0.)]));
        assert!(!gesture(&[(-98., 0.), (-80., 0.)]));
    }
}
