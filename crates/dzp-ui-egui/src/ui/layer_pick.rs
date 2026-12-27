//! Touch selection for the thumbnail and text only. Keep the eye, reorder grip,
//! and menu independent and leave the scroll area's drag sense intact.
use super::egui::{self, Rect, Ui};

pub(crate) fn target(ui: &mut Ui, layer: u64, width: f32) -> (Rect, bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 52.), egui::Sense::hover());
    let id = ui.make_persistent_id(("layer-pick", layer));
    let response = ui.interact(rect, id, egui::Sense::click());
    (rect, super::tap::clicked(ui, &response))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;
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
