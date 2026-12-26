use crate::ui::egui::{self, Pos2, Rect};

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

/// Keeps editor chrome inside Android's visible content area.
///
/// NativeActivity may briefly report an empty content rectangle during startup,
/// and some edge-to-edge configurations report the full window even though the
/// status/navigation bars still overlay it. Use conservative minimum insets
/// even for partially reported bars. Larger native insets are honoured, including
/// non-zero side insets for display cutouts.
pub fn android_safe_content_rect(screen_rect: Rect, native_content_rect: Option<Rect>) -> Rect {
    let screen_width = screen_rect.width();
    let screen_height = screen_rect.height();
    if !screen_rect.min.x.is_finite()
        || !screen_rect.min.y.is_finite()
        || !screen_rect.max.x.is_finite()
        || !screen_rect.max.y.is_finite()
        || !screen_width.is_finite()
        || !screen_height.is_finite()
        || screen_width <= 0.0
        || screen_height <= 0.0
    {
        return screen_rect;
    }

    let candidate = native_content_rect
        .filter(|rect| {
            rect.min.x.is_finite()
                && rect.min.y.is_finite()
                && rect.max.x.is_finite()
                && rect.max.y.is_finite()
        })
        .map(|rect| {
            Rect::from_min_max(
                Pos2::new(
                    rect.min.x.clamp(screen_rect.left(), screen_rect.right()),
                    rect.min.y.clamp(screen_rect.top(), screen_rect.bottom()),
                ),
                Pos2::new(
                    rect.max.x.clamp(screen_rect.left(), screen_rect.right()),
                    rect.max.y.clamp(screen_rect.top(), screen_rect.bottom()),
                ),
            )
        })
        .filter(|rect| rect.width() > 1.0 && rect.height() > 1.0)
        .unwrap_or(screen_rect);

    // Insets are in egui points (dp-like logical units), not physical pixels.
    // The small height-dependent cap keeps geometry valid on short landscape viewports.
    // Some devices report partial insets that are smaller than the visible
    // navigation bar. Treat these conservative values as a floor, not an
    // extra inset to add on top of a valid native content rectangle.
    // Some portrait phones report a full surface even when the status bar
    // covers about 44 points. Keep the smaller floor on short or wide screens.
    let portrait_phone = screen_width < 600.0 && screen_height > screen_width;
    let top_floor = if portrait_phone { 44.0_f32 } else { 32.0_f32 };
    let fallback_top = top_floor.min(screen_height * 0.2);
    let fallback_bottom = 36.0_f32.min(screen_height * 0.2);
    let top = candidate.top().max(screen_rect.top() + fallback_top);
    let bottom = candidate
        .bottom()
        .min(screen_rect.bottom() - fallback_bottom);

    if bottom <= top {
        candidate
    } else {
        Rect::from_min_max(
            Pos2::new(candidate.left(), top),
            Pos2::new(candidate.right(), bottom),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::egui::{Pos2, Rect, vec2};

    use super::{EditorLayout, android_safe_content_rect};

    #[test]
    fn switches_to_tablet_at_six_hundred_logical_points() {
        assert_eq!(EditorLayout::from_width(599.9), EditorLayout::Phone);
        assert_eq!(EditorLayout::from_width(600.0), EditorLayout::Tablet);
    }

    #[test]
    fn empty_or_full_window_native_rect_keeps_chrome_out_of_system_bars() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 800.0));
        let expected = Rect::from_min_max(Pos2::new(0.0, 44.0), Pos2::new(400.0, 764.0));

        assert_eq!(android_safe_content_rect(screen, None), expected);
        assert_eq!(android_safe_content_rect(screen, Some(screen)), expected);
        assert_eq!(
            android_safe_content_rect(screen, Some(Rect::NOTHING)),
            expected
        );
    }

    #[test]
    fn valid_native_cutout_and_navigation_insets_are_preserved() {
        let screen = Rect::from_min_size(Pos2::new(10.0, 20.0), vec2(400.0, 800.0));
        let native = Rect::from_min_max(Pos2::new(26.0, 64.0), Pos2::new(394.0, 780.0));
        assert_eq!(android_safe_content_rect(screen, Some(native)), native);
    }

    #[test]
    fn missing_edge_insets_are_added_without_overriding_reported_insets() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 800.0));
        let native = Rect::from_min_max(Pos2::new(12.0, 0.0), Pos2::new(388.0, 800.0));
        let safe = android_safe_content_rect(screen, Some(native));
        assert_eq!(safe.min, Pos2::new(12.0, 44.0));
        assert_eq!(safe.max, Pos2::new(388.0, 764.0));
    }

    #[test]
    fn partial_navigation_inset_is_not_mistaken_for_full_bar() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(360.0, 800.0));
        let native = Rect::from_min_max(Pos2::new(0.0, 20.0), Pos2::new(360.0, 790.0));
        let safe = android_safe_content_rect(screen, Some(native));
        assert_eq!(safe.top(), 44.0);
        assert_eq!(safe.bottom(), 764.0);
    }

    #[test]
    fn portrait_toolbar_clears_a_sixty_pixel_status_bar_at_low_density() {
        let scale = 1.375;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(691.0, 1536.0) / scale);
        let safe = android_safe_content_rect(screen, Some(screen));
        assert!(safe.top() * scale >= 60.0);
        assert!(safe.bottom() * scale <= 1487.0);

        let mut cutout = screen;
        cutout.min.y = 56.0;
        assert_eq!(android_safe_content_rect(screen, Some(cutout)).top(), 56.0);
    }

    #[test]
    fn landscape_keeps_its_compact_toolbar_inset() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 360.0));
        assert_eq!(android_safe_content_rect(screen, None).top(), 32.0);
    }

    #[test]
    fn fallback_insets_remain_bounded_on_small_viewports() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(360.0, 120.0));
        let safe = android_safe_content_rect(screen, None);
        assert!(safe.height() > 0.0);
        assert!(safe.top() >= 24.0);
        assert!(safe.bottom() <= 96.0);
    }
}
