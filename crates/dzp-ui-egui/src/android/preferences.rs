//! Bounded persistence for lightweight editor interaction preferences.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

const HEADER: &str = "DZP_EDITOR_PREFERENCES_V1";
const MAX_PREFERENCES_BYTES: u64 = 256;
pub(super) const MIN_EYEDROPPER_DELAY_MS: u16 = 250;
pub(super) const MAX_EYEDROPPER_DELAY_MS: u16 = 1_500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct EditorPreferences {
    pub quick_eyedropper_enabled: bool,
    pub quick_eyedropper_delay_ms: u16,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            quick_eyedropper_enabled: true,
            quick_eyedropper_delay_ms: 600,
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
            _ => return EditorPreferences::default(),
        }
    }

    match (enabled, delay_ms) {
        (Some(quick_eyedropper_enabled), Some(quick_eyedropper_delay_ms)) => EditorPreferences {
            quick_eyedropper_enabled,
            quick_eyedropper_delay_ms,
        },
        _ => EditorPreferences::default(),
    }
}

fn encode(preferences: EditorPreferences) -> String {
    let delay_ms = preferences
        .quick_eyedropper_delay_ms
        .clamp(MIN_EYEDROPPER_DELAY_MS, MAX_EYEDROPPER_DELAY_MS);
    format!(
        "{HEADER}\nquick_eyedropper_enabled={}\nquick_eyedropper_delay_ms={delay_ms}\n",
        u8::from(preferences.quick_eyedropper_enabled)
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
        };
        assert_eq!(decode(&encode(preferences)), preferences);
    }

    #[test]
    fn invalid_or_incomplete_snapshots_use_safe_defaults() {
        let default = EditorPreferences::default();
        assert_eq!(decode("unknown\nquick_eyedropper_enabled=1\n"), default);
        assert_eq!(
            decode(
                "DZP_EDITOR_PREFERENCES_V1\nquick_eyedropper_enabled=1\n"
            ),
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
