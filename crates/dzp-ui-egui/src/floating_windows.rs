//! Platform-independent geometry and interaction state for editor floating windows.
//!
//! egui remains responsible for drawing and pointer capture. This model owns the
//! constraints used by the Android shell and provides deterministic geometry
//! semantics that can be tested without an Android runtime.

use std::collections::BTreeMap;

const COLLAPSED_HEIGHT: f32 = 48.0;
const EDGE_GAP: f32 = 8.0;
const TOP_GAP: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FloatingWindowKind {
    BrushSettings,
    Layers,
    Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl WindowRect {
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Clamps size and position to a viewport, including after orientation changes.
    pub fn clamp_to(self, viewport: Self, min_size: [f32; 2], max_size: [f32; 2]) -> Self {
        let viewport_x = finite_or(viewport.x, 0.0);
        let viewport_y = finite_or(viewport.y, 0.0);
        let viewport_width = finite_non_negative(viewport.width);
        let viewport_height = finite_non_negative(viewport.height);
        let max_width = finite_positive(max_size[0]).min(viewport_width);
        let max_height = finite_positive(max_size[1]).min(viewport_height);
        let min_width = finite_positive(min_size[0]).min(max_width);
        let min_height = finite_positive(min_size[1]).min(max_height);
        let width = finite_positive(self.width).clamp(min_width, max_width);
        let height = finite_positive(self.height).clamp(min_height, max_height);
        let left = finite_or(self.x, viewport_x);
        let top = finite_or(self.y, viewport_y);

        Self {
            x: left.clamp(viewport_x, viewport_x + viewport_width - width),
            y: top.clamp(viewport_y, viewport_y + viewport_height - height),
            width,
            height,
        }
    }

    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// Returns phone drawer dimensions from the current safe viewport.
///
/// The returned values are independent of the previously rendered drawer
/// rectangle. The maximum height must never be derived from the window's own
/// measured height, or a small first frame can repeatedly shrink its scroll area.
pub fn phone_drawer_dimensions(viewport: WindowRect) -> (f32, f32, f32) {
    let available_width = finite_non_negative(viewport.width);
    let available_height = finite_non_negative(viewport.height);
    let safe_width = (available_width - 16.0).max(160.0);

    let width = (available_width * 0.88).clamp(220.0, 400.0).min(safe_width);
    let rotated_width = (available_height * 0.68)
        .clamp(220.0, 480.0)
        .min(safe_width);
    let height = (available_height - 152.0).clamp(180.0, 560.0);

    (width, rotated_width, height)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatingWindowState {
    pub rect: WindowRect,
    pub visible: bool,
    pub collapsed: bool,
    pub z_order: u64,
    /// True when the panel is using its wide (90-degree) layout orientation.
    pub rotated: bool,
    expanded_height: f32,
    min_size: [f32; 2],
    max_size: [f32; 2],
}

#[derive(Debug, Clone)]
pub struct FloatingWindowManager {
    viewport: WindowRect,
    windows: BTreeMap<FloatingWindowKind, FloatingWindowState>,
    next_z_order: u64,
}

impl FloatingWindowManager {
    pub fn new(viewport: WindowRect) -> Self {
        let width = (finite_non_negative(viewport.width) * 0.44).clamp(180.0, 320.0);
        let height = finite_non_negative(viewport.height);
        let brush = WindowRect {
            x: viewport.x + EDGE_GAP,
            y: viewport.y + TOP_GAP,
            width,
            height: 320.0_f32.min(height),
        };
        let layers = WindowRect {
            x: viewport.x + viewport.width - width - EDGE_GAP,
            y: viewport.y + TOP_GAP,
            width,
            height: 380.0_f32.min(height),
        };
        let color = WindowRect {
            x: viewport.x + viewport.width - width - EDGE_GAP,
            y: viewport.y + viewport.height - 260.0 - EDGE_GAP,
            width,
            height: 260.0_f32.min(height),
        };
        let mut windows = BTreeMap::new();
        for (kind, rect, min_size, max_size) in [
            (
                FloatingWindowKind::BrushSettings,
                brush,
                [180.0, 120.0],
                [420.0, 640.0],
            ),
            (
                FloatingWindowKind::Layers,
                layers,
                [180.0, 160.0],
                [360.0, 720.0],
            ),
            (
                FloatingWindowKind::Color,
                color,
                [180.0, 140.0],
                [360.0, 520.0],
            ),
        ] {
            let rect = rect.clamp_to(viewport, min_size, max_size);
            windows.insert(
                kind,
                FloatingWindowState {
                    rect,
                    visible: false,
                    collapsed: false,
                    z_order: 0,
                    rotated: false,
                    expanded_height: rect.height,
                    min_size,
                    max_size,
                },
            );
        }
        Self {
            viewport,
            windows,
            next_z_order: 1,
        }
    }

    pub fn viewport(&self) -> WindowRect {
        self.viewport
    }

    pub fn window(&self, kind: FloatingWindowKind) -> Option<&FloatingWindowState> {
        self.windows.get(&kind)
    }

    pub fn set_visible(&mut self, kind: FloatingWindowKind, visible: bool) {
        let was_visible = self.windows.get(&kind).is_some_and(|window| window.visible);
        if let Some(window) = self.windows.get_mut(&kind) {
            window.visible = visible;
        }
        if visible && !was_visible {
            self.bring_to_front(kind);
        }
    }

    pub fn toggle(&mut self, kind: FloatingWindowKind) {
        let visible = self.windows.get(&kind).is_some_and(|window| window.visible);
        self.set_visible(kind, !visible);
    }

    /// Sets the stored orientation without changing the saved rectangle.
    /// Used when restoring a layout snapshot that already contains rotated geometry.
    pub fn set_rotated(&mut self, kind: FloatingWindowKind, rotated: bool) {
        if let Some(window) = self.windows.get_mut(&kind)
            && window.rotated != rotated
        {
            window.min_size.swap(0, 1);
            window.max_size.swap(0, 1);
            window.rotated = rotated;
        }
    }

    /// Rotates a phone drawer between portrait and landscape layouts.
    /// Controls remain upright and readable; only the panel proportions rotate.
    /// Collapsed drawers are intentionally left unchanged.
    pub fn rotate(&mut self, kind: FloatingWindowKind) {
        let Some(window) = self.windows.get(&kind) else {
            return;
        };
        if window.collapsed {
            return;
        }

        let next_rotation = !window.rotated;
        self.set_rotated(kind, next_rotation);
        let viewport = self.viewport;
        if let Some(window) = self.windows.get_mut(&kind) {
            std::mem::swap(&mut window.rect.width, &mut window.rect.height);
            window.rect = window
                .rect
                .clamp_to(viewport, window.min_size, window.max_size);
            window.expanded_height = window.rect.height;
        }
    }

    pub fn bring_to_front(&mut self, kind: FloatingWindowKind) {
        if self.next_z_order == u64::MAX {
            let mut order: Vec<_> = self
                .windows
                .iter()
                .map(|(kind, state)| (*kind, state.z_order))
                .collect();
            order.sort_by_key(|(_, z)| *z);
            for (index, (kind, _)) in order.into_iter().enumerate() {
                if let Some(state) = self.windows.get_mut(&kind) {
                    state.z_order = index as u64 + 1;
                }
            }
            self.next_z_order = self.windows.len() as u64 + 1;
        }
        if let Some(window) = self.windows.get_mut(&kind) {
            window.z_order = self.next_z_order;
            self.next_z_order += 1;
        }
    }

    pub fn set_viewport(&mut self, viewport: WindowRect) {
        self.viewport = viewport;
        for window in self.windows.values_mut() {
            let mut rect = window.rect;
            if window.collapsed {
                rect.height = window.expanded_height;
            }
            rect = rect.clamp_to(viewport, window.min_size, window.max_size);
            window.expanded_height = rect.height;
            if window.collapsed {
                rect.height = COLLAPSED_HEIGHT.min(viewport.height.max(0.0));
            }
            window.rect = rect.clamp_to(
                viewport,
                [
                    window.min_size[0],
                    if window.collapsed {
                        1.0
                    } else {
                        window.min_size[1]
                    },
                ],
                window.max_size,
            );
        }
    }

    /// Records the rectangle reported by egui, including its compact title-only state.
    pub fn set_rect(&mut self, kind: FloatingWindowKind, rect: WindowRect) {
        if let Some(window) = self.windows.get_mut(&kind) {
            if rect.height >= window.min_size[1] {
                window.expanded_height = rect.height;
            }
            window.rect = rect.clamp_to(self.viewport, [window.min_size[0], 1.0], window.max_size);
        }
    }

    pub fn drag_to(&mut self, kind: FloatingWindowKind, x: f32, y: f32) {
        let Some(window) = self.windows.get_mut(&kind) else {
            return;
        };
        let mut rect = window.rect;
        rect.x = x;
        rect.y = y;
        window.rect = rect.clamp_to(
            self.viewport,
            [
                window.min_size[0],
                if window.collapsed {
                    1.0
                } else {
                    window.min_size[1]
                },
            ],
            window.max_size,
        );
    }

    pub fn resize_to(&mut self, kind: FloatingWindowKind, width: f32, height: f32) {
        let Some(window) = self.windows.get_mut(&kind) else {
            return;
        };
        let mut rect = window.rect;
        rect.width = width;
        if window.collapsed {
            window.expanded_height = height;
            rect.height = COLLAPSED_HEIGHT;
        } else {
            rect.height = height;
            window.expanded_height = height;
        }
        window.rect = rect.clamp_to(
            self.viewport,
            [
                window.min_size[0],
                if window.collapsed {
                    1.0
                } else {
                    window.min_size[1]
                },
            ],
            window.max_size,
        );
        if !window.collapsed {
            window.expanded_height = window.rect.height;
        }
    }

    pub fn collapse(&mut self, kind: FloatingWindowKind) {
        let Some(window) = self.windows.get_mut(&kind) else {
            return;
        };
        if !window.collapsed {
            window.expanded_height = window.rect.height;
            window.collapsed = true;
            window.rect.height = COLLAPSED_HEIGHT;
            window.rect =
                window
                    .rect
                    .clamp_to(self.viewport, [window.min_size[0], 1.0], window.max_size);
        }
    }

    pub fn expand(&mut self, kind: FloatingWindowKind) {
        let Some(window) = self.windows.get_mut(&kind) else {
            return;
        };
        if window.collapsed {
            window.collapsed = false;
            window.rect.height = window.expanded_height;
            window.rect = window
                .rect
                .clamp_to(self.viewport, window.min_size, window.max_size);
            window.expanded_height = window.rect.height;
        }
    }

    pub fn topmost_at(&self, x: f32, y: f32) -> Option<FloatingWindowKind> {
        self.windows
            .iter()
            .filter(|(_, window)| window.visible && window.rect.contains(x, y))
            .max_by_key(|(_, window)| window.z_order)
            .map(|(kind, _)| *kind)
    }

    /// Returns false only when a visible floating window owns this pointer location.
    pub fn canvas_input_allowed(&self, x: f32, y: f32) -> bool {
        self.topmost_at(x, y).is_none()
    }
}

fn finite_positive(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn finite_non_negative(value: f32) -> f32 {
    finite_positive(value)
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> FloatingWindowManager {
        FloatingWindowManager::new(WindowRect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 800.0,
        })
    }

    #[test]
    fn non_finite_viewport_origins_are_sanitized_without_panicking() {
        let rect = WindowRect {
            x: f32::NAN,
            y: f32::INFINITY,
            width: 220.0,
            height: 240.0,
        };
        let viewport = WindowRect {
            x: f32::NAN,
            y: f32::NEG_INFINITY,
            width: 400.0,
            height: 800.0,
        };
        let clamped =
            std::panic::catch_unwind(|| rect.clamp_to(viewport, [180.0, 120.0], [420.0, 640.0]))
                .expect("non-finite viewport origins must not panic");
        assert!(clamped.x.is_finite());
        assert!(clamped.y.is_finite());
        assert!(clamped.width.is_finite());
        assert!(clamped.height.is_finite());
    }

    #[test]
    fn phone_drawer_dimensions_are_bounded_by_safe_viewport() {
        let (width, rotated_width, height) = phone_drawer_dimensions(WindowRect {
            x: 0.0,
            y: 0.0,
            width: 360.0,
            height: 640.0,
        });
        assert!((width - 316.8).abs() < 0.01);
        assert!(rotated_width <= 344.0);
        assert_eq!(height, 488.0);

        let (small_width, small_rotated_width, small_height) =
            phone_drawer_dimensions(WindowRect {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 240.0,
            });
        assert!(small_width <= 184.0);
        assert!(small_rotated_width <= 184.0);
        assert_eq!(small_height, 180.0);
    }

    #[test]
    fn dragging_is_clamped_to_all_viewport_edges() {
        let mut manager = manager();
        manager.drag_to(FloatingWindowKind::BrushSettings, -500.0, -500.0);
        let rect = manager
            .window(FloatingWindowKind::BrushSettings)
            .unwrap()
            .rect;
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.y, 0.0);

        manager.drag_to(FloatingWindowKind::BrushSettings, 900.0, 900.0);
        let rect = manager
            .window(FloatingWindowKind::BrushSettings)
            .unwrap()
            .rect;
        assert_eq!(rect.right(), 400.0);
        assert_eq!(rect.bottom(), 800.0);
    }

    #[test]
    fn resizing_obeys_minimum_and_maximum_dimensions() {
        let mut manager = manager();
        manager.resize_to(FloatingWindowKind::Layers, 1.0, 1.0);
        let rect = manager.window(FloatingWindowKind::Layers).unwrap().rect;
        assert_eq!([rect.width, rect.height], [180.0, 160.0]);

        manager.resize_to(FloatingWindowKind::Layers, 10_000.0, 10_000.0);
        let rect = manager.window(FloatingWindowKind::Layers).unwrap().rect;
        assert_eq!([rect.width, rect.height], [360.0, 720.0]);
        assert!(rect.right() <= 400.0);
        assert!(rect.bottom() <= 800.0);
    }

    #[test]
    fn viewport_rotation_reclamps_every_window() {
        let mut manager = manager();
        manager.drag_to(FloatingWindowKind::Layers, 250.0, 600.0);
        manager.set_viewport(WindowRect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 360.0,
        });
        for kind in [
            FloatingWindowKind::BrushSettings,
            FloatingWindowKind::Layers,
            FloatingWindowKind::Color,
        ] {
            let rect = manager.window(kind).unwrap().rect;
            assert!(rect.x >= 0.0 && rect.y >= 0.0);
            assert!(rect.right() <= 800.0);
            assert!(rect.bottom() <= 360.0);
        }
    }

    #[test]
    fn rotation_swaps_panel_aspect_and_second_rotation_restores_it() {
        let mut manager = manager();
        let original = manager.window(FloatingWindowKind::Layers).unwrap().rect;

        manager.rotate(FloatingWindowKind::Layers);
        let rotated = manager.window(FloatingWindowKind::Layers).unwrap();
        assert!(rotated.rotated);
        assert_eq!(rotated.rect.width, original.height);
        assert_eq!(rotated.rect.height, original.width);
        assert!(rotated.rect.right() <= 400.0);
        assert!(rotated.rect.bottom() <= 800.0);

        manager.rotate(FloatingWindowKind::Layers);
        let restored = manager.window(FloatingWindowKind::Layers).unwrap();
        assert!(!restored.rotated);
        assert_eq!(restored.rect.width, original.width);
        assert_eq!(restored.rect.height, original.height);
    }

    #[test]
    fn visible_windows_raise_on_open_and_hit_testing_respects_z_order() {
        let mut manager = manager();
        manager.set_rect(
            FloatingWindowKind::BrushSettings,
            WindowRect {
                x: 80.0,
                y: 80.0,
                width: 220.0,
                height: 240.0,
            },
        );
        manager.set_rect(
            FloatingWindowKind::Layers,
            WindowRect {
                x: 120.0,
                y: 100.0,
                width: 220.0,
                height: 240.0,
            },
        );
        manager.set_visible(FloatingWindowKind::BrushSettings, true);
        manager.set_visible(FloatingWindowKind::Layers, true);
        let brush = manager.window(FloatingWindowKind::BrushSettings).unwrap();
        let layers = manager.window(FloatingWindowKind::Layers).unwrap();
        assert!(layers.z_order > brush.z_order);

        let overlap_x = brush.rect.x.max(layers.rect.x) + 1.0;
        let overlap_y = brush.rect.y.max(layers.rect.y) + 1.0;
        if brush.rect.contains(overlap_x, overlap_y) && layers.rect.contains(overlap_x, overlap_y) {
            assert_eq!(
                manager.topmost_at(overlap_x, overlap_y),
                Some(FloatingWindowKind::Layers)
            );
            manager.bring_to_front(FloatingWindowKind::BrushSettings);
            assert_eq!(
                manager.topmost_at(overlap_x, overlap_y),
                Some(FloatingWindowKind::BrushSettings)
            );
            assert!(!manager.canvas_input_allowed(overlap_x, overlap_y));
        }
        assert!(manager.canvas_input_allowed(200.0, 700.0));
    }

    #[test]
    fn collapse_preserves_expanded_size_and_can_be_reopened() {
        let mut manager = manager();
        let original = manager.window(FloatingWindowKind::Color).unwrap().rect;
        manager.collapse(FloatingWindowKind::Color);
        let collapsed = manager.window(FloatingWindowKind::Color).unwrap();
        assert!(collapsed.collapsed);
        assert_eq!(collapsed.rect.height, COLLAPSED_HEIGHT);
        manager.expand(FloatingWindowKind::Color);
        let expanded = manager.window(FloatingWindowKind::Color).unwrap();
        assert!(!expanded.collapsed);
        assert_eq!(expanded.rect.height, original.height);
    }
}
