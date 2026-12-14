/// Maximum UTF-8 byte length for a sanitized path component.
/// Leaves headroom for prefixes/suffixes like `"01 - "` and `".flac.part"`
/// well within the 255-byte `NAME_MAX` limit on Linux, macOS, and Windows.
const MAX_COMPONENT_BYTES: usize = 200;

fn is_windows_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Sanitize a string for use in file/directory names.
///
/// - Strips all Unicode/ASCII control characters (including NUL, DEL, C1 controls).
/// - Replaces filesystem-reserved characters (`/ \ : * ? " < > |`) with `_`.
/// - Normalizes Unicode whitespace (e.g. NBSP) to plain ASCII spaces.
/// - Trims leading whitespace/dots (avoids hidden files on Unix) and trailing whitespace/dots.
/// - Truncates safely on a UTF-8 character boundary to stay within filesystem `NAME_MAX`.
/// - Guards against Windows/SMB/FAT reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`9`, `LPT1`-`9`).
pub fn sanitize(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter_map(|c| {
            if c.is_control() {
                None
            } else if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                Some('_')
            } else if c.is_whitespace() {
                Some(' ')
            } else {
                Some(c)
            }
        })
        .collect();

    let trimmed = cleaned
        .trim_start_matches(|c: char| c.is_whitespace() || c == '.')
        .trim_end_matches(|c: char| c.is_whitespace() || c == '.');

    let truncated = truncate_utf8(trimmed, MAX_COMPONENT_BYTES)
        .trim_end_matches(|c: char| c.is_whitespace() || c == '.');

    if truncated.is_empty() {
        return "_".into();
    }

    if is_windows_reserved(truncated) {
        return format!("_{truncated}");
    }

    truncated.to_string()
}

#[cfg(test)]
mod tests {
    use super::{MAX_COMPONENT_BYTES, sanitize};

    #[test]
    fn no_special_chars() {
        assert_eq!(sanitize("normal string"), "normal string");
    }

    #[test]
    fn slashes() {
        assert_eq!(sanitize("path/to/file"), "path_to_file");
        assert_eq!(sanitize("path\\to\\file"), "path_to_file");
    }

    #[test]
    fn colon() {
        assert_eq!(sanitize("title: subtitle"), "title_ subtitle");
    }

    #[test]
    fn all_special_chars() {
        let input = "/:*?\"<>|";
        let expected = "________";
        assert_eq!(sanitize(input), expected);
    }

    #[test]
    fn mixed_content() {
        assert_eq!(sanitize("Artist / Band: Vol. 1"), "Artist _ Band_ Vol. 1");
    }

    #[test]
    fn empty_string() {
        // Empty string becomes "_"
        assert_eq!(sanitize(""), "_");
    }

    #[test]
    fn control_chars_stripped() {
        assert_eq!(sanitize("foo\x00bar"), "foobar");
        assert_eq!(sanitize("hello\x1bworld"), "helloworld");
        assert_eq!(sanitize("del\x7fchar"), "delchar");
        assert_eq!(sanitize("c1\u{0085}ctrl"), "c1ctrl");
    }

    #[test]
    fn trailing_whitespace_and_periods_trimmed() {
        assert_eq!(sanitize("title   "), "title");
        assert_eq!(sanitize("album..."), "album");
        assert_eq!(sanitize("artist.  "), "artist");
    }

    #[test]
    fn leading_whitespace_and_dots_trimmed() {
        assert_eq!(sanitize("   title"), "title");
        assert_eq!(sanitize("...And Justice for All"), "And Justice for All");
        assert_eq!(sanitize(".hidden"), "hidden");
    }

    #[test]
    fn unicode_whitespace_normalized() {
        assert_eq!(sanitize("Track\u{00A0}One"), "Track One");
    }

    #[test]
    fn all_special_becomes_underscore() {
        // All invalid chars replaced with _, not empty
        let result = sanitize("///");
        assert!(!result.is_empty());
    }

    #[test]
    fn unicode() {
        assert_eq!(sanitize("Artisté – Album™"), "Artisté – Album™");
    }

    #[test]
    fn gravitational_constant_title_is_safe() {
        let title = "Gravitational Constant: G = 6.67 × 10⁻⁸ cm⁻³ gm⁻¹ sec⁻²";
        let sanitized = sanitize(title);
        assert_eq!(
            sanitized,
            "Gravitational Constant_ G = 6.67 × 10⁻⁸ cm⁻³ gm⁻¹ sec⁻²"
        );
        assert!(sanitized.len() <= MAX_COMPONENT_BYTES);
        assert!(!sanitized.contains(':'));
    }

    #[test]
    fn windows_reserved_names_are_prefixed() {
        assert_eq!(sanitize("CON"), "_CON");
        assert_eq!(sanitize("nul"), "_nul");
        assert_eq!(sanitize("Aux.live"), "_Aux.live");
        assert_eq!(sanitize("COM1"), "_COM1");
        assert_eq!(sanitize("lpt9"), "_lpt9");
        assert_eq!(sanitize("Console"), "Console");
    }

    #[test]
    fn long_multibyte_names_truncate_on_char_boundary() {
        let long_unicode = "⁻".repeat(100); // 300 UTF-8 bytes
        let sanitized = sanitize(&long_unicode);
        assert!(sanitized.len() <= MAX_COMPONENT_BYTES);
        assert!(sanitized.is_char_boundary(sanitized.len()));
        assert!(!sanitized.is_empty());
    }

    #[test]
    fn leading_trailing_special_chars() {
        let result = sanitize("/path/");
        assert!(result.starts_with('_'));
        assert!(result.ends_with('_'));
    }

    #[test]
    fn consecutive_special_chars() {
        assert_eq!(sanitize("a//b"), "a__b");
    }

    #[test]
    fn only_special_chars() {
        assert_eq!(sanitize("///"), "___");
    }

    #[test]
    fn dot_and_whitespace_only_names_become_underscore() {
        assert_eq!(sanitize("."), "_");
        assert_eq!(sanitize(".."), "_");
        assert_eq!(sanitize("..."), "_");
        assert_eq!(sanitize("   "), "_");
    }
}
