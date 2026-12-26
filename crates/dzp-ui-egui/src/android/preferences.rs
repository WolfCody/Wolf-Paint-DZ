//! Bounded persistence for lightweight editor interaction preferences.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

const HEADER: &str = "DZP_EDITOR_PREFERENCES_V1";
const MAX_PREFERENCES_BYTES: u64 = 1024;
pub(super) const MIN_EYEDROPPER_DELAY_MS: u16 = 250;
pub(super) const MAX_EYEDROPPER_DELAY_MS: u16 = 1_500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct EditorPreferences {
    pub quick_eyedropper_enabled: bool,
    pub quick_eyedropper_delay_ms: u16,
    pub left_handed: bool,
    pub finger_drawing: bool,
    pub show_brush_rail: bool,
    pub show_brush_shelf: bool,
    pub debug_hud: bool,
    pub panel_opacity_percent: u8,
    pub stabilizer_level: u8,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            quick_eyedropper_enabled: true,
            quick_eyedropper_delay_ms: 600,
            left_handed: false,
            finger_drawing: true,
            show_brush_rail: true,
            show_brush_shelf: true,
            debug_hud: false,
            panel_opacity_percent: (super::DEFAULT_PANEL_OPACITY * 100.0).round() as u8,
            stabilizer_level: 0,
        }
    }
}

pub(super) fn load(path: &Path) -> EditorPreferences {
    let Ok(metadata) = fs::metadata(path) else {
        return EditorPreferences::default();
    };
    if metadata.len() > MAX_PREFERENCES_BYTES {
        return EditorPreferences::default();
    }
    let Ok(contents) = fs::read_to_string(path) else {
        return EditorPreferences::default();
    };
    decode(&contents)
}

fn decode(contents: &str) -> EditorPreferences {
    let mut lines = contents.lines();
    if lines.next() != Some(HEADER) {
        return EditorPreferences::default();
    }

    let mut enabled = None;
    let mut delay_ms = None;
    let mut result = EditorPreferences::default();
    for line in lines {
        let Some((key, value)) = line.split_once('=') else {
            return EditorPreferences::default();
        };
        match key {
            "quick_eyedropper_enabled" if enabled.is_none() => {
                enabled = match value {
                    "0" => Some(false),
                    "1" => Some(true),
                    _ => return EditorPreferences::default(),
                };
            }
            "quick_eyedropper_delay_ms" if delay_ms.is_none() => {
                let Ok(value) = value.parse::<u16>() else {
                    return EditorPreferences::default();
                };
                if !(MIN_EYEDROPPER_DELAY_MS..=MAX_EYEDROPPER_DELAY_MS).contains(&value) {
                    return EditorPreferences::default();
                }
                delay_ms = Some(value);
            }
            "left_handed" if matches!(value, "0" | "1") => result.left_handed = value == "1",
            "finger_drawing" if matches!(value, "0" | "1") => result.finger_drawing = value == "1",
            "show_brush_rail" if matches!(value, "0" | "1") => {
                result.show_brush_rail = value == "1"
            }
            "show_brush_shelf" if matches!(value, "0" | "1") => {
                result.show_brush_shelf = value == "1"
            }
            "debug_hud" if matches!(value, "0" | "1") => result.debug_hud = value == "1",
            "panel_opacity_percent" => {
                if let Ok(value) = value.parse::<u8>() {
                    result.panel_opacity_percent = value.clamp(35, 100);
                }
            }
            "stabilizer_level" => {
                if let Ok(value) = value.parse::<u8>() {
                    result.stabilizer_level = value.min(10);
                }
            }
            _ => return EditorPreferences::default(),
        }
    }

    match (enabled, delay_ms) {
        (Some(quick_eyedropper_enabled), Some(quick_eyedropper_delay_ms)) => EditorPreferences {
            quick_eyedropper_enabled,
            quick_eyedropper_delay_ms,
            ..result
        },
        _ => EditorPreferences::default(),
    }
}

fn encode(preferences: EditorPreferences) -> String {
    let delay_ms = preferences
        .quick_eyedropper_delay_ms
        .clamp(MIN_EYEDROPPER_DELAY_MS, MAX_EYEDROPPER_DELAY_MS);
    format!(
        concat!(
            "{}\nquick_eyedropper_enabled={}\nquick_eyedropper_delay_ms={}\n",
            "left_handed={}\nfinger_drawing={}\nshow_brush_rail={}\nshow_brush_shelf={}\ndebug_hud={}\n",
            "panel_opacity_percent={}\nstabilizer_level={}\n"
        ),
        HEADER,
        u8::from(preferences.quick_eyedropper_enabled),
        delay_ms,
        u8::from(preferences.left_handed),
        u8::from(preferences.finger_drawing),
        u8::from(preferences.show_brush_rail),
        u8::from(preferences.show_brush_shelf),
        u8::from(preferences.debug_hud),
        preferences.panel_opacity_percent.clamp(35, 100),
        preferences.stabilizer_level.min(10),
    )
}

/// Atomically replaces the small preference snapshot after syncing its contents.
pub(super) fn save(path: &Path, preferences: EditorPreferences) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary_path = path.with_extension("tmp");
    let write_result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary_path)?;
        file.write_all(encode(preferences).as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary_path, path)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }
    write_result
}

#[cfg(test)]
mod tests {
    use super::{
        EditorPreferences, MAX_EYEDROPPER_DELAY_MS, MIN_EYEDROPPER_DELAY_MS, decode, encode,
    };

    #[test]
    fn preferences_round_trip() {
        let preferences = EditorPreferences {
            quick_eyedropper_enabled: false,
            quick_eyedropper_delay_ms: 1_500,
            left_handed: true,
            finger_drawing: false,
            show_brush_rail: false,
            show_brush_shelf: false,
            debug_hud: true,
            panel_opacity_percent: 75,
            stabilizer_level: 7,
        };
        assert_eq!(decode(&encode(preferences)), preferences);
    }

    #[test]
    fn legacy_preferences_keep_new_defaults() {
        let legacy = "DZP_EDITOR_PREFERENCES_V1\nquick_eyedropper_enabled=0\nquick_eyedropper_delay_ms=700\n";
        assert_eq!(
            decode(legacy),
            EditorPreferences {
                quick_eyedropper_enabled: false,
                quick_eyedropper_delay_ms: 700,
                ..EditorPreferences::default()
            }
        );
    }

    #[test]
    fn invalid_or_incomplete_snapshots_use_safe_defaults() {
        let default = EditorPreferences::default();
        assert_eq!(decode("unknown\nquick_eyedropper_enabled=1\n"), default);
        assert_eq!(
            decode("DZP_EDITOR_PREFERENCES_V1\nquick_eyedropper_enabled=1\n"),
            default
        );
        assert_eq!(
            decode(
                "DZP_EDITOR_PREFERENCES_V1\nquick_eyedropper_enabled=2\nquick_eyedropper_delay_ms=600\n"
            ),
            default
        );
    }

    #[test]
    fn delay_bounds_are_explicit_and_default_is_valid() {
        let default = EditorPreferences::default();
        assert!(
            (MIN_EYEDROPPER_DELAY_MS..=MAX_EYEDROPPER_DELAY_MS)
                .contains(&default.quick_eyedropper_delay_ms)
        );
        assert_eq!(
            decode(
                "DZP_EDITOR_PREFERENCES_V1\nquick_eyedropper_enabled=1\nquick_eyedropper_delay_ms=1501\n"
            ),
            default
        );
    }
}
