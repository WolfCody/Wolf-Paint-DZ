//! Versioned, bounded persistence for the editor's floating-panel geometry.
//!
//! Only layout preferences are stored. Visibility and z-order intentionally reset
//! on launch so dialogs never unexpectedly cover a newly opened canvas.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::floating_windows::{FloatingWindowKind, FloatingWindowManager, WindowRect};

const HEADER_V1: &str = "DZP_WINDOW_LAYOUT_V1";
const HEADER_V2: &str = "DZP_WINDOW_LAYOUT_V2";
const MAX_LAYOUT_BYTES: usize = 1024;
const WINDOW_KINDS: [FloatingWindowKind; 3] = [
    FloatingWindowKind::BrushSettings,
    FloatingWindowKind::Layers,
    FloatingWindowKind::Color,
];

#[derive(Debug, Clone, Copy)]
struct LayoutEntry {
    rect: WindowRect,
    collapsed: bool,
    rotated: bool,
}

/// Encodes the three panel positions, sizes and collapsed states.
///
/// The expanded height is retained for collapsed windows. Visibility and z-order
/// are session state and are deliberately not persisted.
pub(crate) fn encode(manager: &FloatingWindowManager) -> String {
    let mut expanded = manager.clone();
    for kind in WINDOW_KINDS {
        if manager.window(kind).is_some_and(|window| window.collapsed) {
            expanded.expand(kind);
        }
    }

    let mut output = String::with_capacity(192);
    output.push_str(HEADER_V2);
    output.push('\n');

    for kind in WINDOW_KINDS {
        let (Some(window), Some(geometry)) = (manager.window(kind), expanded.window(kind)) else {
            continue;
        };
        let name = kind_name(kind);
        let rect = geometry.rect;
        let collapsed = if window.collapsed { 1 } else { 0 };
        let rotated = if window.rotated { 1 } else { 0 };
        let _ = writeln!(
            output,
            "{name} {} {} {} {} {collapsed} {rotated}",
            rect.x, rect.y, rect.width, rect.height
        );
    }

    output
}

/// Restores a complete, validated layout snapshot and clamps it to the current
/// viewport. Invalid or partial snapshots are rejected without changing manager.
pub(crate) fn restore(manager: &mut FloatingWindowManager, encoded: &str) -> bool {
    if encoded.len() > MAX_LAYOUT_BYTES {
        return false;
    }

    let mut lines = encoded.lines();
    let has_rotation = match lines.next() {
        Some(HEADER_V1) => false,
        Some(HEADER_V2) => true,
        _ => return false,
    };

    let mut entries = BTreeMap::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }

        let mut fields = line.split_whitespace();
        let Some(name) = fields.next() else {
            return false;
        };
        let Some(kind) = parse_kind(name) else {
            return false;
        };
        let Some(x) = parse_finite(fields.next()) else {
            return false;
        };
        let Some(y) = parse_finite(fields.next()) else {
            return false;
        };
        let Some(width) = parse_finite(fields.next()) else {
            return false;
        };
        let Some(height) = parse_finite(fields.next()) else {
            return false;
        };
        let collapsed = match fields.next() {
            Some("0") => false,
            Some("1") => true,
            _ => return false,
        };
        let rotated = if has_rotation {
            match fields.next() {
                Some("0") => false,
                Some("1") => true,
                _ => return false,
            }
        } else {
            false
        };
        if fields.next().is_some() || width <= 0.0 || height <= 0.0 {
            return false;
        }

        let entry = LayoutEntry {
            rect: WindowRect {
                x,
                y,
                width,
                height,
            },
            collapsed,
            rotated,
        };
        if entries.insert(kind, entry).is_some() {
            return false;
        }
    }

    if entries.len() != WINDOW_KINDS.len()
        || WINDOW_KINDS.iter().any(|kind| !entries.contains_key(kind))
    {
        return false;
    }

    for kind in WINDOW_KINDS {
        let Some(entry) = entries.get(&kind).copied() else {
            return false;
        };
        manager.expand(kind);
        manager.set_rotated(kind, entry.rotated);
        manager.set_rect(kind, entry.rect);
        if entry.collapsed {
            manager.collapse(kind);
        }
    }

    true
}

const fn kind_name(kind: FloatingWindowKind) -> &'static str {
    match kind {
        FloatingWindowKind::BrushSettings => "brush",
        FloatingWindowKind::Layers => "layers",
        FloatingWindowKind::Color => "color",
    }
}

fn parse_kind(name: &str) -> Option<FloatingWindowKind> {
    match name {
        "brush" => Some(FloatingWindowKind::BrushSettings),
        "layers" => Some(FloatingWindowKind::Layers),
        "color" => Some(FloatingWindowKind::Color),
        _ => None,
    }
}

fn parse_finite(value: Option<&str>) -> Option<f32> {
    let parsed = value?.parse::<f32>().ok()?;
    parsed.is_finite().then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::{encode, restore};
    use crate::floating_windows::{FloatingWindowKind, FloatingWindowManager, WindowRect};

    fn manager(width: f32, height: f32) -> FloatingWindowManager {
        FloatingWindowManager::new(WindowRect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        })
    }

    #[test]
    fn legacy_v1_snapshot_restores_without_rotation() {
        let mut restored = manager(400.0, 800.0);
        let legacy = "DZP_WINDOW_LAYOUT_V1\nbrush 12 60 200 320 0\nlayers 190 60 210 380 0\ncolor 180 500 200 260 1\n";

        assert!(restore(&mut restored, legacy));
        for kind in [
            FloatingWindowKind::BrushSettings,
            FloatingWindowKind::Layers,
            FloatingWindowKind::Color,
        ] {
            assert!(!restored.window(kind).unwrap().rotated);
        }
        assert!(
            restored
                .window(FloatingWindowKind::Color)
                .unwrap()
                .collapsed
        );
    }

    #[test]
    fn round_trip_preserves_positions_sizes_and_collapsed_state() {
        let mut original = manager(900.0, 700.0);
        original.set_rect(
            FloatingWindowKind::BrushSettings,
            WindowRect {
                x: 72.5,
                y: 94.25,
                width: 288.0,
                height: 412.0,
            },
        );
        original.set_rect(
            FloatingWindowKind::Layers,
            WindowRect {
                x: 510.0,
                y: 118.0,
                width: 300.0,
                height: 520.0,
            },
        );
        original.collapse(FloatingWindowKind::Layers);
        original.set_rect(
            FloatingWindowKind::Color,
            WindowRect {
                x: 486.0,
                y: 350.0,
                width: 280.0,
                height: 300.0,
            },
        );

        let snapshot = encode(&original);
        let mut restored = manager(900.0, 700.0);
        assert!(restore(&mut restored, &snapshot));

        let brush = restored.window(FloatingWindowKind::BrushSettings);
        assert!(brush.is_some_and(|window| {
            window.rect.x == 72.5
                && window.rect.y == 94.25
                && window.rect.width == 288.0
                && window.rect.height == 412.0
                && !window.collapsed
        }));

        let layers = restored.window(FloatingWindowKind::Layers);
        assert!(layers.is_some_and(|window| {
            window.rect.x == 510.0 && window.collapsed && window.rect.height == 48.0
        }));
        restored.expand(FloatingWindowKind::Layers);
        assert_eq!(
            restored
                .window(FloatingWindowKind::Layers)
                .map(|window| window.rect.height),
            Some(520.0)
        );

        let color = restored.window(FloatingWindowKind::Color);
        assert!(color.is_some_and(|window| {
            window.rect.x == 486.0
                && window.rect.y == 350.0
                && window.rect.width == 280.0
                && window.rect.height == 300.0
        }));
    }

    #[test]
    fn round_trip_preserves_rotated_panel_orientation() {
        let mut original = manager(900.0, 700.0);
        original.rotate(FloatingWindowKind::Layers);
        let snapshot = encode(&original);

        let mut restored = manager(900.0, 700.0);
        assert!(restore(&mut restored, &snapshot));
        let layers = restored.window(FloatingWindowKind::Layers).unwrap();
        assert!(layers.rotated);
        assert!(layers.rect.width > layers.rect.height);
    }

    #[test]
    fn restore_clamps_saved_geometry_after_orientation_or_size_change() {
        let mut original = manager(900.0, 700.0);
        original.set_rect(
            FloatingWindowKind::Layers,
            WindowRect {
                x: 700.0,
                y: 500.0,
                width: 340.0,
                height: 650.0,
            },
        );
        let snapshot = encode(&original);

        let mut restored = manager(400.0, 300.0);
        assert!(restore(&mut restored, &snapshot));
        let rect = restored
            .window(FloatingWindowKind::Layers)
            .map(|window| window.rect);

        assert!(rect.is_some_and(|rect| {
            rect.x >= 0.0 && rect.y >= 0.0 && rect.right() <= 400.0 && rect.bottom() <= 300.0
        }));
    }

    #[test]
    fn invalid_or_partial_snapshots_do_not_mutate_the_manager() {
        let mut restored = manager(400.0, 800.0);
        let before = encode(&restored);
        let invalid = "DZP_WINDOW_LAYOUT_V1\nbrush 10 20 200 300 0\nlayers 20 30 NaN 400 1\ncolor 5 6 200 300 0\n";

        assert!(!restore(&mut restored, invalid));
        assert_eq!(encode(&restored), before);
        assert!(!restore(&mut restored, "DZP_WINDOW_LAYOUT_V2\n"));
        assert_eq!(encode(&restored), before);
    }

    #[test]
    fn duplicate_unknown_and_oversized_records_are_rejected() {
        let mut restored = manager(400.0, 800.0);
        let before = encode(&restored);
        let duplicate = "DZP_WINDOW_LAYOUT_V1\nbrush 1 2 180 200 0\nbrush 3 4 180 200 0\nlayers 1 2 180 200 0\ncolor 1 2 180 200 0\n";
        let unknown = "DZP_WINDOW_LAYOUT_V1\nbrush 1 2 180 200 0\nlayers 1 2 180 200 0\nother 1 2 180 200 0\n";

        assert!(!restore(&mut restored, duplicate));
        assert!(!restore(&mut restored, unknown));
        assert!(!restore(&mut restored, &"x".repeat(2048)));
        assert_eq!(encode(&restored), before);
    }
}
