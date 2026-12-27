//! Allow slight touch jitter without taking the drag gesture away from scrolling.
use super::egui::{self, Pos2, Ui};
#[derive(Clone, Copy, Default)]
struct Press {
    origin: Pos2,
    top: f32,
    start: f64,
}

pub(crate) fn clicked(ui: &Ui, response: &egui::Response) -> bool {
    let id = response.id;
    let rect = response.rect;
    let key = id.with("press");
    let mut press = ui.data_mut(|d| d.remove_temp::<Press>(key));
    let mut tapped = false;
    let visible = rect.intersect(ui.clip_rect());
    let eligible = response.enabled() && ui.is_enabled() && !egui::Popup::is_any_open(ui.ctx());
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
    eligible && (response.clicked() || tapped)
}
