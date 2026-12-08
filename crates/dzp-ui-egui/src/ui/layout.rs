use eframe::egui::{self, Rect};

use super::floating_drawers::PHONE_MAX_WIDTH;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorLayout {
    Phone,
    Tablet,
}

impl EditorLayout {
    pub fn from_width(width_points: f32) -> Self {
        if width_points < PHONE_MAX_WIDTH {
            Self::Phone
        } else {
            Self::Tablet
        }
    }

    pub fn from_context(ctx: &egui::Context) -> Self {
        Self::from_width(ctx.content_rect().width())
    }

    pub fn is_phone(self) -> bool {
        self == Self::Phone
    }

    pub fn canvas_rect(self, available: Rect) -> Rect {
        available
    }
}

#[cfg(test)]
mod tests {
    use super::EditorLayout;

    #[test]
    fn switches_to_tablet_at_six_hundred_logical_points() {
    fn switches_to_tablet_at_six_hundred_dp() {
        assert_eq!(EditorLayout::from_width(599.9), EditorLayout::Phone);
        assert_eq!(EditorLayout::from_width(600.0), EditorLayout::Tablet);
    }
}
