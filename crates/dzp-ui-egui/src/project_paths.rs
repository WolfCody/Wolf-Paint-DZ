//! Safe, portable filename helpers for user-managed raster projects.

const MAX_PROJECT_STEM_BYTES: usize = 120;

/// Converts a UI-provided title into one safe app-private RPX filename stem.
///
/// Unicode letters and numbers are retained so names in Russian and other
/// languages survive Save/Open. Every character that is not a Unicode
/// alphanumeric or underscore becomes a separator. Path separators, dots,
/// control characters and platform-reserved punctuation can never enter the
/// resulting path. The UTF-8 byte bound leaves room for the ".rpx" suffix.
pub(crate) fn safe_project_stem(value: &str) -> String {
    let mut stem = String::with_capacity(value.len().min(MAX_PROJECT_STEM_BYTES));
    let mut pending_dash = false;

    for character in value.chars() {
        if character.is_alphanumeric() || character == '_' {
            let separator_bytes = usize::from(pending_dash && !stem.is_empty());
            let required_bytes = separator_bytes + character.len_utf8();
            if stem.len().saturating_add(required_bytes) > MAX_PROJECT_STEM_BYTES {
                break;
            }

            if pending_dash && !stem.is_empty() {
                stem.push('-');
            }
            pending_dash = false;
            stem.push(character);
        } else {
            pending_dash = true;
        }
    }

    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        "untitled-project".to_owned()
    } else {
        stem.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_PROJECT_STEM_BYTES, safe_project_stem};

    #[test]
    fn preserves_cyrillic_and_whitespace_separators() {
        assert_eq!(safe_project_stem("Мой волчий арт"), "Мой-волчий-арт");
    }

    #[test]
    fn preserves_other_unicode_scripts() {
        assert_eq!(safe_project_stem("夜の森 / 雪"), "夜の森-雪");
    }

    #[test]
    fn rejects_path_and_platform_punctuation() {
        assert_eq!(
            safe_project_stem("../wolf\\paint:final.rpx"),
            "wolf-paint-final-rpx"
        );
    }

    #[test]
    fn empty_or_unsupported_names_use_a_safe_fallback() {
        assert_eq!(safe_project_stem(" .:/\\ "), "untitled-project");
    }

    #[test]
    fn output_respects_utf8_byte_limit_without_truncating_a_codepoint() {
        let name = format!("{}🐺", "Ж".repeat(MAX_PROJECT_STEM_BYTES));
        let stem = safe_project_stem(&name);

        assert!(stem.len() <= MAX_PROJECT_STEM_BYTES);
        assert!(stem.chars().all(|character| character == 'Ж'));
    }

    #[test]
    fn normalizes_ascii_names_and_collapses_separators() {
        assert_eq!(safe_project_stem("  Wolf -- Paint DZ!  "), "Wolf-Paint-DZ");
    }
}
